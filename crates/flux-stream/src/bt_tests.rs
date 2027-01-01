//! Torrents from opening to closing, with a seeder of our own on this computer and nothing else.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use flux_core::{PlayableSource, RoutePolicy};
use flux_net::{NetworkRouter, RequestOptions};
use librqbit::spawn_utils::BlockingSpawner;
use librqbit::{AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::probe::{probe_at, tool};
use crate::{DownloadManager, DownloadRequest, DownloadStatus, Files, Opened, StreamProxy, TorrentEngine};

const LINGER: Duration = Duration::from_millis(300);

/// A page that is never answered.
const NEVER: &[u8] = b"never";

/// Answers by path; what is not there is a 404.
async fn site(pages: HashMap<String, Vec<u8>>, needs: Option<&'static str>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let pages = Arc::new(pages);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let pages = pages.clone();
            tokio::spawn(async move {
                let mut head = [0u8; 8192];
                let n = socket.read(&mut head).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&head[..n]).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or("/");
                let good = needs.is_none_or(|h| head.to_lowercase().contains(&h.to_lowercase()));
                let (status, body) = match pages.get(path).filter(|_| good) {
                    Some(body) => ("200 OK", body.as_slice()),
                    None => ("403 Forbidden", &b"no"[..]),
                };
                if body == NEVER {
                    return std::future::pending().await;
                }
                let _ = socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).await;
                let _ = socket.write_all(body).await;
            });
        }
    });
    format!("http://{at}")
}

fn noise(seed: u8, len: usize) -> Vec<u8> {
    let mut x = u32::from(seed) + 1;
    (0..len).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect()
}

struct Shared {
    dir: PathBuf,
    /// `None` where nobody has it.
    seeder: Option<Arc<Session>>,
    peer: Vec<SocketAddr>,
    torrent: String,
    magnet: String,
    hash: String,
}

impl Drop for Shared {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A torrent of these files, and someone who has it if `seeded`.
async fn share(name: &str, files: &[(&str, Vec<u8>)], seeded: bool) -> Shared {
    let dir = std::env::temp_dir().join(format!("flux_seed_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let content = dir.join("show");
    std::fs::create_dir_all(&content).unwrap();
    for (file, data) in files {
        std::fs::write(content.join(file), data).unwrap();
    }
    let options = CreateTorrentOptions { name: Some("show"), trackers: vec![], piece_length: Some(65536) };
    let made = librqbit::create_torrent(&content, options, &BlockingSpawner::new(2)).await.unwrap();
    let bytes = made.as_bytes().unwrap();
    let (mut seeder, mut peer) = (None, vec![]);
    if seeded {
        let options = SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions { mode: ListenerMode::TcpOnly, listen_addr: "127.0.0.1:0".parse().unwrap(), ipv4_only: true, ..Default::default() }),
            ..Default::default()
        };
        let session = Session::new_with_opts(dir.clone(), options).await.unwrap();
        let options = AddTorrentOptions { overwrite: true, output_folder: Some(content.to_string_lossy().into_owned()), ..Default::default() };
        let handle = session.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(options)).await.unwrap().into_handle().unwrap();
        handle.wait_until_initialized().await.unwrap();
        assert!(handle.stats().finished, "the seeder has it all");
        peer.push(session.listen_addr().unwrap());
        seeder = Some(session);
    }
    let magnet = crate::magnet_of(&bytes).unwrap();
    let at = site(HashMap::from([("/a.torrent".to_string(), bytes.to_vec())]), None).await;
    Shared { dir, seeder, peer, torrent: format!("{at}/a.torrent"), hash: magnet.rsplit(':').next().unwrap().to_string(), magnet }
}

async fn player(of: &Shared) -> (Arc<NetworkRouter>, StreamProxy, PathBuf) {
    let router = Arc::new(NetworkRouter::new(None).unwrap());
    let engine = TorrentEngine::alone(of.peer.clone(), LINGER);
    let dir = engine.dir();
    (router.clone(), StreamProxy::start_with(router, engine).await.unwrap(), dir)
}

async fn get(router: &NetworkRouter, url: &str) -> Vec<u8> {
    let options = RequestOptions { timeout: Duration::from_secs(60), max_retries: 0, ..Default::default() };
    router.get_response(RoutePolicy::Direct, url, &options).await.unwrap().body.to_vec()
}

/// Asks for a stream as a player does, and does not wait for it.
async fn ask(url: &str) -> TcpStream {
    let (host, path) = url.trim_start_matches("http://").split_once('/').unwrap();
    let mut socket = TcpStream::connect(host).await.unwrap();
    socket.write_all(format!("GET /{path} HTTP/1.1\r\nRange: bytes=0-\r\n\r\n").as_bytes()).await.unwrap();
    socket
}

async fn until(what: &str, mut holds: impl AsyncFnMut() -> bool) {
    let start = Instant::now();
    while !holds().await {
        assert!(start.elapsed() < Duration::from_secs(20), "never: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn streams_closed_while_they_wait_leave_room_for_others() {
    // Nobody has it: every reader waits for ever.
    let of = share("waits", &[("E01.mp4", noise(1, 400_000))], false).await;
    let (_, proxy, _) = player(&of).await;
    for i in 0..60 {
        let open = tokio::time::timeout(Duration::from_secs(10), proxy.register_torrent(&of.torrent));
        let stream = open.await.unwrap_or_else(|_| panic!("opening hangs at {i}")).unwrap();
        let mut socket = ask(&stream.local_url).await;
        let mut head = [0u8; 12];
        socket.read_exact(&mut head).await.unwrap();
        assert_eq!(&head, b"HTTP/1.1 206");
        tokio::time::sleep(Duration::from_millis(20)).await;
        // The player goes first, or the stream is closed under it.
        if i % 2 == 0 {
            drop(socket);
            proxy.unregister(&stream.session_id);
        } else {
            proxy.unregister(&stream.session_id);
            let mut rest = vec![];
            let ended = tokio::time::timeout(Duration::from_secs(5), socket.read_to_end(&mut rest)).await;
            assert!(ended.is_ok(), "the connection is let go");
        }
    }
    // Who waits for it to be ready is let go too.
    let stream = proxy.register_torrent(&of.torrent).await.unwrap();
    let (waits, _) = tokio::join!(tokio::time::timeout(Duration::from_secs(5), proxy.ready(&stream.session_id, 0.0)), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        proxy.unregister(&stream.session_id);
    });
    assert!(waits.expect("let go").is_err());
    // A player that only goes, its stream still open, frees its place too.
    let stream = proxy.register_torrent(&of.torrent).await.unwrap();
    for _ in 0..60 {
        let mut socket = ask(&stream.local_url).await;
        tokio::time::timeout(Duration::from_secs(5), socket.read_exact(&mut [0u8; 12])).await.expect("answers").unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_wanted_file_is_loaded() {
    let (one, two) = (noise(1, 700_000), noise(2, 500_000));
    let of = share("wanted", &[("E01.mp4", one.clone()), ("E02.mp4", two.clone()), ("extras.zip", noise(3, 3_000_000))], true).await;
    let (router, proxy, dir) = player(&of).await;
    // By a magnet link, whose content only a peer can tell; the smaller of the two.
    let at = |name: &str| if name == "E02.mp4" { &two } else { &one };
    let engine = TorrentEngine::alone(of.peer.clone(), LINGER);
    let mut order = vec![];
    for so in 0..3 {
        let h = engine.open(&format!("{}&so={so}", of.magnet)).await.unwrap();
        order.push(h.file_len);
        assert_eq!(h.chosen(), Some(vec![h.file_idx]), "nothing else is loaded");
        drop(h);
        tokio::time::sleep(LINGER * 3).await;
    }
    let second = order.iter().position(|l| *l == two.len() as u64).expect("the second episode can be asked for");
    let stream = proxy.register_torrent(&format!("{}#so={second}", of.torrent)).await.unwrap();
    proxy.ready(&stream.session_id, 0.0).await.unwrap();
    assert!(get(&router, &stream.local_url).await == *at("E02.mp4"));
    let stats = proxy.torrent_stats(&stream.session_id).unwrap();
    assert_eq!((stats.progress_bytes, stats.total_bytes), (two.len() as u64, two.len() as u64));
    // Windows gives a file its room only once it writes it out.
    let on_disk = || proxy.torrent_stats(&stream.session_id).unwrap().disk_bytes;
    until("the file is on the disk", async || on_disk() >= two.len() as u64).await;
    assert!(on_disk() < 1_200_000, "{} bytes on the disk", on_disk());
    proxy.unregister(&stream.session_id);
    let folder = dir.join(&of.hash);
    until("the folder goes", async || !folder.exists()).await;
    drop(of.seeder.clone());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_torrent_opened_twice_stays_until_the_last_goes() {
    let data = noise(4, 900_000);
    let of = share("twice", &[("E01.mp4", data.clone())], true).await;
    let router = Arc::new(NetworkRouter::new(None).unwrap());
    let engine = TorrentEngine::alone(of.peer.clone(), LINGER);
    let folder = engine.dir().join(&of.hash);
    let proxy = StreamProxy::start_with(router.clone(), engine).await.unwrap();
    let (first, second) = tokio::join!(proxy.register_torrent(&of.torrent), proxy.register_torrent(&of.magnet));
    let (first, second) = (first.unwrap(), second.unwrap());
    proxy.unregister(&first.session_id);
    tokio::time::sleep(LINGER * 4).await;
    assert_eq!(proxy.torrent_stats(&second.session_id).unwrap().state, "Live");
    assert!(get(&router, &second.local_url).await == data);

    // Closed and at once opened again, as after a break: what is there is not loaded anew.
    proxy.unregister(&second.session_id);
    let third = proxy.register_torrent(&of.torrent).await.unwrap();
    assert_eq!(proxy.torrent_stats(&third.session_id).unwrap().progress_bytes, data.len() as u64);
    tokio::time::sleep(LINGER * 4).await;
    assert!(get(&router, &third.local_url).await == data);
    // What is in use is not cleared, whatever is asked.
    let alone = CLEARING.write().await;
    proxy.clear_cache(0).await;
    drop(alone);
    assert!(get(&router, &third.local_url).await == data);
    proxy.unregister(&third.session_id);
    until("it goes with the last", async || !folder.exists()).await;

    // Again and again, while the one before is still going.
    for _ in 0..12 {
        let s = proxy.register_torrent(&of.torrent).await.unwrap();
        tokio::time::sleep(LINGER).await;
        assert!(get(&router, &s.local_url).await == data);
        proxy.unregister(&s.session_id);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stream_nobody_asks_for_is_closed() {
    let of = share("idle", &[("E01.mp4", noise(5, 200_000))], true).await;
    let engine = TorrentEngine::alone(of.peer.clone(), LINGER);
    let folder = engine.dir().join(&of.hash);
    let proxy = StreamProxy::start_with(Arc::new(NetworkRouter::new(None).unwrap()), engine).await.unwrap();
    let stream = proxy.register_torrent(&of.torrent).await.unwrap();
    proxy.close_when_idle(&stream.session_id, Duration::from_millis(500));
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        // To ask how it stands counts.
        assert!(proxy.torrent_stats(&stream.session_id).is_some());
        proxy.close_idle();
    }
    tokio::time::sleep(Duration::from_millis(600)).await;
    proxy.close_idle();
    assert!(proxy.torrent_stats(&stream.session_id).is_none());
    until("its files go", async || !folder.exists()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_download_is_the_file_itself() {
    let data = noise(6, 600_000);
    let of = share("download", &[("[Sub] Show - 01.mkv", data.clone())], true).await;
    let (router, proxy, _) = player(&of).await;
    let proxy = Arc::new(proxy);
    let dir = of.dir.join("saved");
    let downloads = DownloadManager::new(router, dir, None);
    let (open, close, url) = (proxy.clone(), proxy.clone(), of.torrent.clone());
    let request = DownloadRequest { title: "第1话".into(), ..Default::default() };
    downloads.enqueue(request, true, async move {
        let (stream, ext) = open.register_torrent_file(&url).await?;
        Ok(Opened { what: Files::One(stream.local_url), ext, aside: 0, done: Box::new(move || close.unregister(&stream.session_id)) })
    }).unwrap();
    until("it is there", async || downloads.list()[0].status == DownloadStatus::Completed).await;
    let task = downloads.list().remove(0);
    assert!(task.save_path.ends_with("第1话.mkv"), "{}", task.save_path);
    assert!(std::fs::read(task.save_path).unwrap() == data);
}

/// What FFmpeg makes with these arguments, or `None` where it is not installed.
fn film(name: &str, args: &[&str]) -> Option<Vec<u8>> {
    let file = std::env::temp_dir().join(format!("flux_film_{}_{name}", std::process::id()));
    let source = ["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=24:d=40", "-f", "lavfi", "-i", "sine=440:d=40"];
    let made = std::process::Command::new(tool("ffmpeg")?).args(source).args(args).arg(&file).status().ok()?;
    let data = made.success().then(|| std::fs::read(&file).ok()).flatten();
    let _ = std::fs::remove_file(file);
    data
}

/// Clearing takes all that the server asked knows nothing of, so also what those of other tests play.
static CLEARING: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());

/// Plays a film out of a torrent from its start and from far in: the codec of its picture and its tag.
async fn plays(name: &str, film: Vec<u8>) -> (String, bool) {
    let _kept = CLEARING.read().await;
    let of = share(name, &[("E01.mkv", film)], true).await;
    let (router, proxy, _) = player(&of).await;
    let stream = proxy.register_torrent(&of.torrent).await.unwrap();
    proxy.ready(&stream.session_id, 30.0).await.unwrap();
    let list = String::from_utf8(get(&router, &stream.local_url).await).unwrap();
    assert!(list.starts_with("#EXTM3U\n") && list.contains("#EXT-X-ENDLIST"), "all of it can be jumped to: {list}");
    let names: Vec<&str> = list.lines().filter(|l| !l.starts_with('#')).collect();
    let at = |name: &str| stream.local_url.replace(&format!("index.m3u8?t={}", stream.token), name);
    let init = get(&router, &at(&format!("init.mp4?t={}", stream.token))).await;
    let tagged = init.windows(4).any(|w| w == b"hvc1");
    let mut codec = String::new();
    for segment in [names[0], names[names.len() - 2], names[1]] {
        let mut whole = init.clone();
        whole.extend(get(&router, &at(segment)).await);
        let file = of.dir.join("part.mp4");
        std::fs::write(&file, whole).unwrap();
        let found = probe_at(&file.to_string_lossy(), Duration::from_secs(20)).await.unwrap();
        assert!(found.picture_plays() && found.of("audio").next().is_some(), "{found:?}");
        codec = found.video().unwrap().codec.clone();
    }
    proxy.unregister(&stream.session_id);
    (codec, tagged)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hevc_out_of_a_torrent_comes_as_the_system_shows_it() {
    let Some(film) = film("hevc.mkv", &["-c:v", "libx265", "-x265-params", "log-level=error:keyint=48", "-pix_fmt", "yuv420p10le", "-c:a", "flac"]) else { return };
    assert_eq!(plays("hevc", film).await, ("hevc".to_string(), true));
}

#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ten_bit_h264_out_of_a_torrent_is_encoded_anew() {
    let Some(film) = film("ten.mkv", &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p10le", "-g", "48", "-c:a", "aac"]) else { return };
    assert_eq!(plays("ten", film).await, ("h264".to_string(), false));
}

#[tokio::test]
async fn a_playlist_gets_the_headers_its_server_asks_for() {
    let pages = HashMap::from([
        ("/v/index.m3u8".to_string(), b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nlow/list.m3u8?a=1\n".to_vec()),
        ("/v/low/list.m3u8?a=1".to_string(), b"#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"/key\"\n#EXTINF:4,\n1.ts\n#EXT-X-ENDLIST\n".to_vec()),
        ("/key".to_string(), b"0123456789abcdef".to_vec()),
        ("/v/low/1.ts".to_string(), noise(7, 300_000)),
    ]);
    let at = site(pages, Some("referer: https://page.example/")).await;
    let router = Arc::new(NetworkRouter::new(None).unwrap());
    let proxy = StreamProxy::start_with(router.clone(), TorrentEngine::alone(vec![], LINGER)).await.unwrap();
    let mut source = PlayableSource::page(format!("{at}/v/index.m3u8"), RoutePolicy::Direct);
    source.headers.insert("Referer".into(), "https://page.example/".into());
    assert_eq!(crate::relay::seconds(&router, &source.urls[0], &source.headers).await, Some(4.0));
    assert_eq!(crate::relay::seconds(&router, &source.urls[0], &HashMap::new()).await, None);
    let stream = proxy.register_playlist(source);
    let beside = |name: &str| format!("{}/{name}", stream.local_url.rsplit_once('/').unwrap().0);
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    let master = text(get(&router, &stream.local_url).await);
    let list = text(get(&router, &beside(master.lines().last().unwrap())).await);
    let key = list.split('"').nth(1).unwrap();
    assert_eq!(get(&router, &beside(key)).await, b"0123456789abcdef");
    let segment = list.lines().find(|l| l.starts_with("x.ts")).unwrap();
    assert!(get(&router, &beside(segment)).await == noise(7, 300_000));
    // Without its token it passes nothing on.
    let open = router.get_response(RoutePolicy::Direct, &beside(&segment.replace("t=", "t=0")), &RequestOptions::default()).await.unwrap();
    assert_eq!(open.status, 404);
    proxy.unregister(&stream.session_id);
    let gone = router.get_response(RoutePolicy::Direct, &beside(segment), &RequestOptions::default()).await.unwrap();
    assert_eq!(gone.status, 404);
}

/// Downloads what `open` gives until it ended: the task.
async fn kept(router: &Arc<NetworkRouter>, dir: &std::path::Path, what: Files) -> crate::DownloadTask {
    let downloads = DownloadManager::new(router.clone(), dir.to_path_buf(), None);
    downloads.enqueue(DownloadRequest { title: "片".into(), ..Default::default() }, false, async { Ok(Opened { what, ext: String::new(), aside: 0, done: Box::new(|| {}) }) }).unwrap();
    until("it ended", async || !matches!(downloads.list()[0].status, DownloadStatus::Queued | DownloadStatus::Downloading)).await;
    downloads.list().remove(0)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn picture_and_sound_become_one_file() {
    let (Some(picture), Some(sound)) = (film("only.mp4", &["-an", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]), film("only.m4a", &["-vn", "-c:a", "aac"])) else { return };
    let dir = std::env::temp_dir().join(format!("flux_tracks_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = site(HashMap::from([("/v".to_string(), picture), ("/a".to_string(), sound)]), None).await;
    let router = Arc::new(NetworkRouter::new(None).unwrap());
    let task = kept(&router, &dir, Files::Tracks { picture: format!("{at}/v"), sound: format!("{at}/a"), hevc: false }).await;
    assert_eq!(task.status, DownloadStatus::Completed, "{task:?}");
    let found = probe_at(&task.save_path, Duration::from_secs(20)).await.unwrap();
    assert!(found.picture_plays() && found.of("audio").next().is_some() && (found.secs - 40.0).abs() < 1.0, "{found:?}");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// A film of 40 seconds as an HLS stream, `/list.m3u8` with its `/list0.ts` and so on, and a folder to keep it in.
fn segments(name: &str) -> Option<(PathBuf, HashMap<String, Vec<u8>>)> {
    let film = film(&format!("{name}.ts"), &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "48", "-c:a", "aac"])?;
    let dir = std::env::temp_dir().join(format!("flux_hls_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("film.ts"), film).unwrap();
    let cut = std::process::Command::new(tool("ffmpeg").unwrap()).args(["-v", "error", "-i"]).arg(dir.join("film.ts")).args(["-c", "copy", "-hls_time", "4", "-hls_playlist_type", "vod"]).arg(dir.join("list.m3u8")).status().unwrap();
    assert!(cut.success());
    std::fs::remove_file(dir.join("film.ts")).unwrap();
    let pages: HashMap<String, Vec<u8>> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| (format!("/{}", e.file_name().to_string_lossy()), std::fs::read(e.path()).unwrap())).collect();
    let _ = std::fs::remove_dir_all(&dir);
    Some((dir, pages))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_paused_hls_download_ends_ffmpeg_and_says_that_it_starts_over() {
    let Some((dir, mut pages)) = segments("paused") else { return };
    pages.insert("/list6.ts".into(), NEVER.to_vec());
    let at = site(pages, None).await;
    let router = Arc::new(NetworkRouter::new(None).unwrap());
    let proxy = StreamProxy::start_with(router.clone(), TorrentEngine::alone(vec![], LINGER)).await.unwrap();
    let url = proxy.register_playlist_to_keep(PlayableSource::page(format!("{at}/list.m3u8"), RoutePolicy::Direct)).local_url;
    let downloads = DownloadManager::new(router, dir.clone(), None);
    let what = Files::Playlist { url, missed: Box::new(|| 0) };
    let id = downloads.enqueue(DownloadRequest { title: "片".into(), ..Default::default() }, false, async { Ok(Opened { what, ext: String::new(), aside: 0, done: Box::new(|| {}) }) }).unwrap().id;
    let runs = || {
        let all = std::process::Command::new("ps").args(["-axww", "-o", "command"]).output().unwrap().stdout;
        String::from_utf8_lossy(&all).contains(&format!("{}/", dir.display()))
    };
    until("it is under way", async || downloads.list()[0].downloaded_bytes > 0).await;
    assert!(runs() && downloads.pause(&id));
    until("it has ended", async || !runs() && std::fs::read_dir(&dir).unwrap().count() == 0).await;
    let task = downloads.list().remove(0);
    assert!(task.status == DownloadStatus::Paused && task.downloaded_bytes == 0 && task.error.as_ref().unwrap().contains("从头"), "{task:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_hls_stream_becomes_one_file_or_says_what_it_lacks() {
    let Some((dir, mut pages)) = segments("whole") else { return };
    let router = Arc::new(NetworkRouter::new(None).unwrap());
    let proxy = Arc::new(StreamProxy::start_with(router.clone(), TorrentEngine::alone(vec![], LINGER)).await.unwrap());
    for whole in [true, false] {
        if !whole {
            pages.remove("/list3.ts").unwrap();
        }
        let at = site(pages.clone(), Some("referer: https://page.example/")).await;
        let mut source = PlayableSource::page(format!("{at}/list.m3u8"), RoutePolicy::Direct);
        source.headers.insert("Referer".into(), "https://page.example/".into());
        let stream = proxy.register_playlist_to_keep(source);
        let (asked, id) = (proxy.clone(), stream.session_id.clone());
        let task = kept(&router, &dir, Files::Playlist { url: stream.local_url, missed: Box::new(move || asked.missed(&id)) }).await;
        if whole {
            assert_eq!(task.status, DownloadStatus::Completed, "{task:?}");
            let found = probe_at(&task.save_path, Duration::from_secs(20)).await.unwrap();
            assert!(found.picture_plays() && found.of("audio").next().is_some() && (found.secs - 40.0).abs() < 1.0, "{found:?}");
            std::fs::remove_file(task.save_path).unwrap();
        } else {
            assert!(task.status == DownloadStatus::Failed && task.error.as_ref().unwrap().contains("片段"), "{task:?}");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }
    let _ = std::fs::remove_dir_all(dir);
}
