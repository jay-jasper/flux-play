//! The native half of FluxPlay: `FluxEngine`, what the TSX interface asks for data and streams.
//!
//! Methods that touch the network are `async` and run on the engine's own Tokio runtime, so the
//! interface never waits for them. Every method answers a JSON envelope: `{ ok, data, error }`.

mod book;
mod comic;
mod dlna;
mod lan_web;
mod plaza;
mod privacy;
mod speech;
mod study;
mod tools;
mod tunnel;
mod web_cookies;

use base64::Engine as _;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flux_auth::{
    default_app_data_dir, default_download_dir, FavoriteCategory, FavoriteEntry, HistoryEntry,
    LocalAuthStore, SecretStore,
};
use flux_core::{
    FeedRequest, Filters, FluxError, FluxResult, LiveProvider, LiveSubPlatform,
    MediaProvider, PlatformId, PlayableSource, PlaybackRequest, QualityOption, ReaderProvider,
    RoutePolicy, SearchRequest, SubtitleTrack,
};
use flux_net::{NetworkRouter, ProxyConfig};
use flux_providers::ProviderRegistry;
use flux_providers::accounts::Site;
use flux_providers::local;
use flux_stream::{DownloadManager, DownloadRequest, Files, Opened, StreamProxy};
use nsh_core::prelude::*;
use serde::Serialize;

#[native_module("fluxplay-native")]
fn native(registry: &mut Registry) {
    registry.class::<FluxEngine>();
}

#[derive(Serialize)]
struct Envelope<T: Serialize> {
    ok: bool,
    data: Option<T>,
    error: Option<String>,
}

pub(crate) fn answer<T: Serialize>(result: FluxResult<T>) -> String {
    let envelope = match result {
        Ok(data) => Envelope { ok: true, data: Some(data), error: None },
        Err(e) => Envelope { ok: false, data: None, error: Some(e.to_string()) },
    };
    serde_json::to_string(&envelope)
        .unwrap_or_else(|_| r#"{"ok":false,"data":null,"error":"内部错误"}"#.to_string())
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What was written to a temporary file, which goes also where that failed half-way.
fn taken(file: &std::path::Path, written: FluxResult<()>) -> FluxResult<Vec<u8>> {
    let bytes = written.and_then(|()| std::fs::read(file).map_err(|e| FluxError::Internal(e.to_string())));
    let _ = std::fs::remove_file(file);
    bytes
}

fn some(text: String) -> Option<String> {
    (!text.trim().is_empty()).then_some(text)
}

fn platform(raw: &str) -> FluxResult<PlatformId> {
    PlatformId::parse(raw).ok_or_else(|| FluxError::InvalidArgument(format!("未知平台：{raw}")))
}

fn live_platform(raw: &str) -> FluxResult<LiveSubPlatform> {
    LiveSubPlatform::parse(raw)
        .ok_or_else(|| FluxError::InvalidArgument(format!("未知直播平台：{raw}")))
}

/// How far the user is in each anime, `{ id: { n, done } }`, as the interface saves it.
const SEEN: &str = "ui_anime_seen";

/// Of two such, the one that is further in each anime.
fn further(a: &str, b: &str) -> String {
    let read = |s: &str| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(s).unwrap_or_default();
    let place = |v: &serde_json::Value| (v["n"].as_f64().unwrap_or(0.0), v["done"] == true);
    let mut out = read(a);
    for (id, seen) in read(b) {
        if out.get(&id).is_none_or(|now| place(&seen) > place(now)) {
            out.insert(id, seen);
        }
    }
    serde_json::Value::Object(out).to_string()
}

/// How good a quality is, by its name: the lines of its picture, as far as it tells them.
fn lines_of(label: &str) -> u32 {
    let label = label.to_uppercase();
    let number = |end: char| {
        label.match_indices(end).find_map(|(at, _)| {
            let digits = label[..at].chars().rev().take_while(char::is_ascii_digit).count();
            label[at - digits..at].parse::<u32>().ok()
        })
    };
    let named = || [("原画", 1080), ("蓝光", 1080), ("超清", 720), ("高清", 540), ("标清", 360)].iter().find(|(n, _)| label.contains(n)).map(|(_, l)| *l);
    number('P').or_else(|| number('K').map(|k| k * 540)).or_else(named).unwrap_or(0)
}

/// The quality to ask for instead, where one that is open is better than what was given.
fn better_quality(source: &PlayableSource) -> Option<String> {
    // One that plays in the site's page alone is no file.
    let open = source.qualities.iter().filter(|q| !q.locked && !q.label.contains("网页"));
    let best = open.max_by_key(|q| lines_of(&q.label))?;
    (lines_of(&best.label) > lines_of(&source.quality_label)).then(|| best.id.clone())
}

/// Chosen filters, a JSON object of names; empty for none.
fn filters(json: &str) -> FluxResult<Filters> {
    if json.is_empty() {
        return Ok(Filters::new());
    }
    serde_json::from_str(json).map_err(|e| FluxError::InvalidArgument(e.to_string()))
}

/// What the interface plays. `session_id` is empty for a url the player opens itself.
#[derive(Default, Serialize)]
struct Playable {
    session_id: String,
    url: String,
    /// `url` is a web page with its own player.
    page: bool,
    quality_label: String,
    qualities: Vec<QualityOption>,
    subtitles: Vec<SubtitleTrack>,
}

pub(crate) struct Core {
    pub(crate) router: Arc<NetworkRouter>,
    pub(crate) auth: Arc<LocalAuthStore>,
    pub(crate) streams: StreamProxy,
    pub(crate) downloads: DownloadManager,
    pub(crate) providers: ProviderRegistry,
    pub(crate) lan_web: lan_web::LanWebManager,
    pub(crate) tunnel: tunnel::TunnelManager,
    /// The streams a television plays: they go on once the app's own player lets go of them.
    cast: std::sync::Mutex<std::collections::HashSet<String>>,
}

impl Core {
    /// Where a picture of this name is kept.
    fn picture_file(&self, name: &str) -> FluxResult<std::path::PathBuf> {
        let dir = self.downloads.download_dir().join("截图");
        std::fs::create_dir_all(&dir).map_err(|e| FluxError::Internal(e.to_string()))?;
        let name: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).take(80).collect();
        Ok(dir.join(format!("{}.png", name.trim().trim_start_matches('.'))))
    }

    fn keep_picture(&self, data: &str, name: &str) -> FluxResult<std::path::PathBuf> {
        let bad = || FluxError::InvalidArgument("网页没有给出画面".to_string());
        let bytes = data.strip_prefix("data:image/png;base64,").and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).ok_or_else(bad)?;
        let file = self.picture_file(name)?;
        std::fs::write(&file, bytes).map_err(|e| FluxError::Internal(e.to_string()))?;
        Ok(file)
    }

    pub(crate) fn media(&self, raw: &str) -> FluxResult<Arc<dyn MediaProvider>> {
        self.providers
            .media(platform(raw)?)
            .ok_or_else(|| FluxError::InvalidArgument(format!("{raw} 不是视频平台")))
    }

    /// An address by which a device in the home network gets at what the app plays at `url`.
    async fn for_television(self: &Arc<Self>, url: &str) -> FluxResult<String> {
        let of_file = url::Url::parse(url).ok().filter(|u| u.scheme() == "file").and_then(|u| u.to_file_path().ok());
        let local = match of_file {
            Some(file) => self.streams.share_file(&file)?.local_url,
            None => url.to_string(),
        };
        let Some(rest) = local.strip_prefix(&format!("http://{}/", self.streams.addr())) else { return Ok(local) };
        // `s/s12?t=…`, `m/m3/index.m3u8?t=…`: the stream's name comes second.
        if let Some(id) = rest.split(['/', '?']).nth(1) {
            if let Ok(mut cast) = self.cast.lock() {
                cast.insert(id.to_string());
            }
            self.streams.close_when_idle(id, Duration::from_secs(1800));
        }
        Ok(format!("{}/stream/{rest}", self.lan_web.stream_base(self.clone()).await?))
    }

    /// Whether the user agreed to load videos by BitTorrent, which gives to others what it loads.
    pub(crate) fn may_bt(&self) -> FluxResult<()> {
        match self.auth.get_setting("bt_consent").as_deref() {
            Some("yes") => Ok(()),
            // The interface knows it by its beginning, and asks.
            _ => Err(FluxError::InvalidArgument("BT 播放要先在电脑上的 FluxPlay 里同意一次".to_string())),
        }
    }

    fn is_torrent(source: &PlayableSource) -> bool {
        source.mime_type == flux_providers::mytv::TORRENT || source.urls.first().is_some_and(|u| flux_stream::is_torrent_url(u))
    }

    pub(crate) async fn play(&self, mut source: PlayableSource) -> FluxResult<Playable> {
        let page = source.mime_type == "text/html";
        let mut playable = Playable {
            page,
            quality_label: std::mem::take(&mut source.quality_label),
            qualities: std::mem::take(&mut source.qualities),
            subtitles: std::mem::take(&mut source.subtitles),
            ..Default::default()
        };
        // A playlist names its segments relative to itself: the player must load it from its own url.
        if page || source.mime_type.contains("mpegurl") {
            // The player sends no headers and knows nothing of the user's proxy: where either is needed, all of
            // the stream goes through here.
            let needed = match source.route_policy {
                RoutePolicy::Direct => !source.headers.is_empty(),
                RoutePolicy::Proxy => self.router.overseas_proxy().is_some(),
            };
            if !page && needed {
                let stream = self.streams.register_playlist(source);
                return Ok(Playable { session_id: stream.session_id, url: stream.local_url, ..playable });
            }
            playable.url = source.urls.into_iter().next().unwrap_or_default();
            return Ok(playable);
        }
        if Self::is_torrent(&source) {
            self.may_bt()?;
            let stream = self.streams.register_torrent(&source.urls[0]).await?;
            return Ok(Playable { session_id: stream.session_id, url: stream.local_url, ..playable });
        }
        let stream = if source.tracks.is_empty() {
            self.streams.register(source)
        } else {
            self.streams.register_tracks(source)
        };
        Ok(Playable { session_id: stream.session_id, url: stream.local_url, ..playable })
    }

    /// What is downloaded of a video: the best quality that is open, told apart from what cannot be.
    async fn downloadable(&self, platform: &str, item_id: &str, episode_id: &str) -> FluxResult<PlayableSource> {
        let media = self.media(platform)?;
        let ask = |quality| PlaybackRequest { item_id: item_id.to_string(), episode_id: some(episode_id.to_string()), quality };
        let mut source = media.resolve_playback(ask(None)).await?;
        if let Some(better) = better_quality(&source) {
            // What was given does too, if the better one is not to be had after all.
            source = media.resolve_playback(ask(Some(better))).await.unwrap_or(source);
        }
        if source.mime_type == "text/html" {
            return Err(FluxError::InvalidArgument("这个平台只能在网页里播放，不能下载".to_string()));
        }
        let joins = flux_stream::probe::has_ffmpeg();
        let parted = !source.tracks.is_empty();
        if !joins {
            source.tracks.clear();
        }
        if !joins && (source.mime_type.contains("mpegurl") || (parted && source.urls.is_empty())) {
            return Err(FluxError::NotFound(format!("下载这个视频要先安装 ffmpeg（{}）", flux_core::GET_FFMPEG)));
        }
        if source.urls.is_empty() && source.tracks.is_empty() {
            return Err(FluxError::InvalidArgument("这个视频没有可以下载的文件".to_string()));
        }
        Ok(source)
    }

    /// Whether it is a torrent, and what opens it once it is its turn.
    async fn to_download(self: Arc<Self>, platform: String, item_id: String, episode_id: String) -> FluxResult<(bool, impl Future<Output = FluxResult<Opened>> + Send + 'static)> {
        let source = self.downloadable(&platform, &item_id, &episode_id).await?;
        let torrent = Self::is_torrent(&source);
        if torrent {
            self.may_bt()?;
        }
        let since = std::time::Instant::now();
        Ok((torrent, async move {
            // While others were downloaded, the address may have run out.
            let late = !torrent && since.elapsed() > Duration::from_secs(60);
            let source = if late { self.downloadable(&platform, &item_id, &episode_id).await? } else { source };
            self.open_download(source).await
        }))
    }

    /// Opens it through the loopback stream: it changes CDN on failure and decrypts.
    async fn open_download(self: Arc<Self>, mut source: PlayableSource) -> FluxResult<Opened> {
        let (mut ext, mut aside) = (String::new(), 0);
        let (what, sessions) = if Self::is_torrent(&source) {
            // The file itself: not what is made of it to be played.
            let (stream, end) = self.streams.register_torrent_file(&source.urls[0]).await?;
            aside = self.streams.torrent_stats(&stream.session_id).map_or(0, |s| s.total_bytes.saturating_sub(s.progress_bytes));
            ext = end;
            (Files::One(stream.local_url), vec![stream.session_id])
        } else if source.mime_type.contains("mpegurl") {
            let stream = self.streams.register_playlist_to_keep(source);
            let (core, id) = (self.clone(), stream.session_id.clone());
            (Files::Playlist { url: stream.local_url, missed: Box::new(move || core.streams.missed(&id)) }, vec![stream.session_id])
        } else {
            let tracks = std::mem::take(&mut source.tracks);
            let of = |is_audio| tracks.iter().find(|t| t.is_audio == is_audio);
            if let (Some(picture), Some(sound)) = (of(false), of(true)) {
                let [a, b] = [picture, sound].map(|t| self.streams.register(PlayableSource { urls: t.urls.clone(), drm: None, ..source.clone() }));
                let hevc = ["hvc1", "hev1"].iter().any(|c| picture.codecs.starts_with(c));
                (Files::Tracks { picture: a.local_url, sound: b.local_url, hevc }, vec![a.session_id, b.session_id])
            } else {
                let stream = self.streams.register(source);
                (Files::One(stream.local_url), vec![stream.session_id])
            }
        };
        Ok(Opened { what, ext, aside, done: Box::new(move || sessions.iter().for_each(|s| self.streams.unregister(s))) })
    }

    /// Plays a file of this computer; the sounds in it stand where the qualities of others do.
    pub(crate) async fn play_file(&self, req: &PlaybackRequest) -> FluxResult<Playable> {
        let plan = self.providers.local().plan(req).await?;
        let mut playable =
            Playable { quality_label: plan.label, qualities: plan.sounds, subtitles: plan.subtitles, ..Default::default() };
        // The system plays the first sound of a file it opens itself.
        let first = playable.qualities.first().map(|s| s.id.clone());
        let as_is = plan.audio.is_none_or(|a| Some(a.to_string()) == first);
        match plan.probe {
            Some(probe) if !(as_is && probe.plays()) => {
                let stream = self.streams.register_file(&plan.file, &probe, plan.audio).await?;
                playable.session_id = stream.session_id;
                playable.url = stream.local_url;
            }
            _ => playable.url = local::file_url(&plan.file),
        }
        Ok(playable)
    }

    /// The first of `urls` that answers with an HLS playlist, after `skip` of them.
    async fn working_playlist(&self, urls: Vec<String>, skip: usize) -> FluxResult<String> {
        let timeout = Duration::from_secs(6);
        for url in urls.into_iter().skip(skip) {
            let found = self
                .router
                .get_bytes_range(RoutePolicy::Direct, &url, 0, None, &Default::default(), timeout)
                .await;
            if found.is_ok_and(|r| r.status < 300 && r.body.starts_with(b"#EXTM3U")) {
                return Ok(url);
            }
        }
        Err(FluxError::NotFound("直播线路都连接不上，请稍后重试".to_string()))
    }
}

/// The FluxPlay engine (`new FluxEngine()`).
#[class]
pub struct FluxEngine {
    rt: tokio::runtime::Runtime,
    core: Arc<Core>,
}

impl Drop for FluxEngine {
    /// A request still under way may hold the rest a little longer.
    fn drop(&mut self) {
        self.core.tunnel.stop();
        self.core.lan_web.stop();
    }
}

impl FluxEngine {
    /// Runs `work` on the engine's runtime and answers its result.
    async fn run<T, Fut>(this: Instance<Self>, work: impl FnOnce(Arc<Core>) -> Fut) -> String
    where
        T: Serialize + Send + 'static,
        Fut: Future<Output = FluxResult<T>> + Send + 'static,
    {
        let task = this.with(|e| e.rt.handle().spawn(work(e.core.clone())));
        match task.await {
            Ok(result) => answer(result),
            Err(e) => answer::<()>(Err(FluxError::Internal(e.to_string()))),
        }
    }

    /// As `run`, for work that waits for the system or a large file: neither the interface nor the
    /// other requests wait with it.
    async fn aside<T: Serialize + Send + 'static>(
        this: Instance<Self>,
        work: impl FnOnce(&Core) -> FluxResult<T> + Send + 'static,
    ) -> String {
        Self::run(this, |core| async move {
            tokio::task::spawn_blocking(move || work(&core)).await.map_err(|e| FluxError::Internal(e.to_string()))?
        })
        .await
    }
}

#[class]
impl FluxEngine {
    /// Opens the engine. `data_dir` holds its state; empty for the user's own.
    pub fn new(data_dir: String) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(4)
            .build()
            .expect("tokio runtime");
        let dir = some(data_dir).map_or_else(default_app_data_dir, PathBuf::from);
        let auth =
            Arc::new(LocalAuthStore::open_or_forget(&dir));
        let proxy = auth.get_setting("overseas_proxy").and_then(some).map(|url| ProxyConfig { url });
        let router = NetworkRouter::new(proxy).or_else(|_| NetworkRouter::new(None));
        let router = Arc::new(router.expect("http client"));
        let core = Core {
            streams: rt.block_on(StreamProxy::start(router.clone())).expect("loopback port"),
            downloads: DownloadManager::new(
                router.clone(),
                auth.get_setting("download_dir").map_or_else(default_download_dir, PathBuf::from),
                Some(dir.join("downloads.json")),
            ),
            providers: ProviderRegistry::new(router.clone(), auth.clone()),
            lan_web: lan_web::LanWebManager::new(),
            tunnel: tunnel::TunnelManager::new(),
            cast: Default::default(),
            router,
            auth,
        };
        rt.spawn_blocking(local::clear_old_thumbs);
        Self { rt, core: Arc::new(core) }
    }

    /// What the user has to know about their data, or null: it could not be read, or will not be kept.
    pub fn storage_warning(&self) -> String {
        answer(Ok(self.core.auth.warning()))
    }

    /// The platforms and what each can do.
    pub fn list_platforms(&self) -> String {
        answer(Ok(self.core.providers.descriptors()))
    }

    // Settings and accounts

    /// A saved setting, `null` when unset.
    pub fn get_setting(&self, key: String) -> String {
        answer(Ok(self.core.auth.get_setting(&key)))
    }

    /// Saves a setting; empty clears it.
    pub fn set_setting(&self, key: String, value: String) -> String {
        answer(self.core.auth.set_setting(&key, &value))
    }

    /// Sets the proxy of the overseas platforms; empty clears it.
    pub fn set_overseas_proxy(&self, url: String) -> String {
        let url = url.trim().to_string();
        let proxy = some(url.clone()).map(|url| ProxyConfig { url });
        let set = self.core.router.set_overseas_proxy(proxy);
        answer(set.and_then(|()| self.core.auth.set_setting("overseas_proxy", &url)))
    }

    /// Whether an account of `platform` is saved.
    pub fn has_login(&self, platform: String) -> String {
        let cookie = self.core.auth.get(&format!("{platform}_cookie"));
        answer(cookie.map(|c| c.and_then(some).is_some()))
    }

    /// Saves the cookie of `platform`; empty signs out.
    pub fn set_login(&self, platform: String, cookie: String) -> String {
        let key = format!("{platform}_cookie");
        let cookie = cookie.trim();
        let cookie = cookie.strip_prefix("Cookie:").unwrap_or(cookie).trim();
        // A line break would make every request's header invalid.
        if cookie.contains(['\n', '\r']) {
            return answer::<()>(Err(FluxError::InvalidArgument("Cookie 不能换行".to_string())));
        }
        answer(if cookie.is_empty() {
            self.core.auth.delete(&key)
        } else if !Site::of(&platform).is_ok_and(|s| s.accepts(cookie)) {
            Err(FluxError::InvalidArgument("这段 Cookie 里没有登录信息，请在登录之后再复制".to_string()))
        } else {
            self.core.auth.set(&key, cookie)
        })
    }

    /// Looks whether the user signed in to `platform` in a web view, and saves the account: whether
    /// there is one.
    pub async fn take_web_login(this: Instance<Self>, platform: String) -> String {
        let site = match Site::of(&platform) {
            Ok(site) => site,
            Err(e) => return answer::<bool>(Err(e)),
        };
        let header = match web_cookies::all().await {
            Ok(cookies) => site.header(&cookies),
            Err(e) => return answer::<bool>(Err(e)),
        };
        let Some(header) = header else { return answer(Ok(false)) };
        let saved = this.with(|e| e.core.auth.set(&format!("{platform}_cookie"), &header));
        answer(saved.map(|()| true))
    }

    /// Signs out of `platform`, here and in the web views.
    pub async fn sign_out(this: Instance<Self>, platform: String) -> String {
        let site = match Site::of(&platform) {
            Ok(site) => site,
            Err(e) => return answer::<()>(Err(e)),
        };
        let gone = this.with(|e| e.core.auth.delete(&format!("{platform}_cookie")));
        // Without web views there is nothing to sign out of in them.
        let _ = web_cookies::forget(move |domain| site.owns(domain)).await;
        answer(gone)
    }

    /// Whose account of `platform` is saved: `{ name, avatar, note }`, empty where the platform does
    /// not tell, `null` once it has expired.
    pub async fn account(this: Instance<Self>, platform: String) -> String {
        Self::run(this, |core| async move { core.providers.profile(&platform).await }).await
    }

    /// Starts a Bilibili QR login: `{ qrcode_key, rows }`, a string of `0` and `1` per row.
    pub async fn bilibili_qr(this: Instance<Self>) -> String {
        Self::run(this, |core| async move {
            let session = core.providers.bilibili().generate_qr_login().await?;
            let code = qrcode::QrCode::new(session.url.as_bytes())
                .map_err(|e| FluxError::Internal(e.to_string()))?;
            let rows: Vec<String> = code
                .to_colors()
                .chunks(code.width())
                .map(|row| row.iter().map(|c| c.select('1', '0')).collect())
                .collect();
            Ok(serde_json::json!({ "qrcode_key": session.qrcode_key, "rows": rows }))
        })
        .await
    }

    /// Asks whether the QR code was scanned; saves the account once confirmed.
    pub async fn bilibili_qr_poll(this: Instance<Self>, qrcode_key: String) -> String {
        Self::run(this, |core| async move {
            core.providers.bilibili().poll_qr_login(&qrcode_key).await
        })
        .await
    }

    /// Writes the history, favorites and settings to a file, without the logins.
    pub fn export_data(&self, file: String, with_secrets: bool) -> String {
        answer(self.core.auth.export_to(file.as_ref(), with_secrets))
    }

    /// Adds what `export_data` wrote: `[history, favorites]`, how many are new.
    pub fn import_data(&self, file: String) -> String {
        // The cards and playlists of the file are added to the ones here.
        let kept = match study::before_import(&self.core.auth) {
            Ok(kept) => kept,
            Err(e) => return answer::<(usize, usize)>(Err(e)),
        };
        let seen = self.core.auth.get_setting(SEEN).unwrap_or_default();
        let added = self.core.auth.import_from(file.as_ref());
        let added = added.and_then(|n| {
            // Each is put back, even when another could not be.
            let rules = self.core.providers.mytv().rules().join_saved();
            let both = further(&seen, &self.core.auth.get_setting(SEEN).unwrap_or_default());
            let seen = self.core.auth.set_setting(SEEN, &both);
            study::after_import(&self.core.auth, kept).and(rules).and(seen).map(|()| n)
        });
        // Its folder may not be there on this machine.
        if added.is_ok() {
            self.set_overseas_proxy(self.core.auth.get_setting("overseas_proxy").unwrap_or_default());
            let dir = self.core.auth.get_setting("download_dir").unwrap_or_default();
            if !self.set_download_dir(dir).contains("\"ok\":true") {
                self.set_download_dir(String::new());
            }
        }
        answer(added)
    }

    // Library

    /// Saves where the user is in an item.
    pub fn record_history(
        &self,
        platform_id: String,
        item_id: String,
        title: String,
        cover_url: String,
        episode_id: String,
        position_ms: f64,
        duration_ms: f64,
    ) -> String {
        answer(platform(&platform_id).and_then(|platform| {
            self.core.auth.upsert_history(HistoryEntry {
                platform,
                item_id,
                title,
                cover_url,
                episode_id: some(episode_id),
                position_ms: position_ms.max(0.0) as u64,
                duration_ms: duration_ms.max(0.0) as u64,
                updated_at_secs: now_secs(),
            })
        }))
    }

    /// The history, latest first.
    pub fn list_history(&self) -> String {
        answer(Ok(self.core.auth.list_history(None, usize::MAX)))
    }

    /// Forgets one item of the history.
    pub fn remove_history(&self, platform_id: String, item_id: String) -> String {
        answer(platform(&platform_id).and_then(|p| self.core.auth.remove_history(p, &item_id)))
    }

    /// Deletes the whole history.
    pub fn clear_history(&self) -> String {
        answer(self.core.auth.clear_history())
    }

    /// Adds a favorite, or removes it: whether it is one now.
    pub fn toggle_favorite(
        &self,
        category: String,
        platform_id: String,
        item_id: String,
        title: String,
        author: String,
        cover_url: String,
    ) -> String {
        let category = FavoriteCategory::parse(&category)
            .ok_or_else(|| FluxError::InvalidArgument(format!("未知分类：{category}")));
        answer(category.and_then(|category| {
            self.core.auth.toggle_favorite(FavoriteEntry {
                category,
                platform: platform(&platform_id)?,
                item_id,
                title,
                author,
                cover_url,
                added_at_secs: now_secs(),
            })
        }))
    }

    /// The favorites, latest first.
    pub fn list_favorites(&self) -> String {
        answer(Ok(self.core.auth.list_favorites(None)))
    }

    // Video

    /// How a list can be narrowed: `[{ key, name, options: [{ id, name }] }]`, the first option
    /// of each being what holds without a choice. `scope` is a channel, or `search`.
    pub async fn list_filters(this: Instance<Self>, platform: String, scope: String) -> String {
        Self::run(this, |core| async move {
            match platform.as_str() {
                "fanqie" => core.providers.reader().list_filters(&scope).await,
                "ximalaya" | "podcast" => core.providers.audio(&platform).list_filters(&scope).await,
                _ => core.media(&platform)?.list_filters(&scope).await,
            }
        })
        .await
    }

    /// Searches that begin with `query`; for an empty one, what others search now.
    pub async fn suggest(this: Instance<Self>, platform: String, query: String) -> String {
        Self::run(this, |core| async move {
            match platform.as_str() {
                "ximalaya" | "podcast" => core.providers.audio(&platform).suggest(&query).await,
                _ => core.media(&platform)?.suggest(&query).await,
            }
        })
        .await
    }

    /// A page of a platform's feed; `channel` empty for its default. `chosen` is a JSON object of
    /// the filters' keys and chosen options, here and below.
    pub async fn fetch_feed(
        this: Instance<Self>,
        platform: String,
        channel: String,
        chosen: String,
        cursor: String,
    ) -> String {
        Self::run(this, |core| async move {
            let filters = filters(&chosen)?;
            let req = FeedRequest { cursor: some(cursor), channel: some(channel), filters, count: 24 };
            core.media(&platform)?.fetch_feed(req).await
        })
        .await
    }

    /// A page of search results.
    pub async fn search(
        this: Instance<Self>,
        platform: String,
        query: String,
        chosen: String,
        cursor: String,
    ) -> String {
        Self::run(this, |core| async move {
            let filters = filters(&chosen)?;
            let req = SearchRequest { query, cursor: some(cursor), filters, count: 24 };
            core.media(&platform)?.search(req).await
        })
        .await
    }

    /// A page of what the platform shows beside an item.
    pub async fn fetch_related(
        this: Instance<Self>,
        platform: String,
        item_id: String,
        cursor: String,
    ) -> String {
        Self::run(this, |core| async move {
            core.media(&platform)?.fetch_related(&item_id, some(cursor)).await
        })
        .await
    }

    /// A page of an author's videos, by the `author_id` of an item.
    pub async fn fetch_author(
        this: Instance<Self>,
        platform: String,
        author_id: String,
        cursor: String,
    ) -> String {
        Self::run(this, |core| async move {
            core.media(&platform)?.fetch_author(&author_id, some(cursor)).await
        })
        .await
    }

    /// An item's details.
    pub async fn get_detail(this: Instance<Self>, platform: String, item_id: String) -> String {
        Self::run(this, |core| async move { core.media(&platform)?.get_detail(&item_id).await }).await
    }

    /// The episodes of an item.
    pub async fn list_episodes(this: Instance<Self>, platform: String, item_id: String) -> String {
        Self::run(this, |core| async move { core.media(&platform)?.list_episodes(&item_id).await })
            .await
    }

    /// A page of an item's comments.
    pub async fn fetch_comments(
        this: Instance<Self>,
        platform: String,
        item_id: String,
        cursor: String,
    ) -> String {
        Self::run(this, |core| async move {
            core.media(&platform)?.fetch_comments(&item_id, some(cursor)).await
        })
        .await
    }

    /// More replies to a comment, from its `reply_cursor` or the cursor of a page of them.
    pub async fn fetch_replies(
        this: Instance<Self>,
        platform: String,
        item_id: String,
        comment_id: String,
        cursor: String,
    ) -> String {
        Self::run(this, |core| async move {
            core.media(&platform)?.fetch_replies(&item_id, &comment_id, &cursor).await
        })
        .await
    }

    /// The danmaku of an item, or of one of its episodes.
    pub async fn fetch_danmaku(
        this: Instance<Self>,
        platform: String,
        item_id: String,
        episode_id: String,
    ) -> String {
        Self::run(this, |core| async move {
            let id = some(episode_id).unwrap_or(item_id);
            core.media(&platform)?.fetch_danmaku(&id).await
        })
        .await
    }

    /// Finds an item's stream: `{ session_id, url, page, quality_label, qualities, subtitles }`.
    /// `quality` is the id of one of the qualities, empty for the best.
    pub async fn resolve_playback(
        this: Instance<Self>,
        platform: String,
        item_id: String,
        episode_id: String,
        quality: String,
    ) -> String {
        Self::run(this, |core| async move {
            let req = PlaybackRequest { item_id, episode_id: some(episode_id), quality: some(quality) };
            if platform == PlatformId::Local.as_str() {
                return core.play_file(&req).await;
            }
            core.play(core.media(&platform)?.resolve_playback(req).await?).await
        })
        .await
    }

    /// As `resolve_playback`, for what may play next: a torrent is not opened before its turn.
    pub async fn resolve_ahead(this: Instance<Self>, platform: String, item_id: String, episode_id: String, quality: String) -> String {
        Self::run(this, |core| async move {
            let req = PlaybackRequest { item_id, episode_id: some(episode_id), quality: some(quality) };
            // Looked at first, so that no service of the user is asked for a torrent either.
            if platform == PlatformId::MyTv.as_str() && req.item_id.starts_with(flux_providers::mytv::RULE) {
                let found = core.providers.mytv().rules().look(&req).await?;
                if Core::is_torrent(&found) {
                    return Err(FluxError::NotFound("BT 视频不提前加载".to_string()));
                }
                return core.play(found).await;
            }
            core.play(core.media(&platform)?.resolve_playback(req).await?).await
        })
        .await
    }

    /// Whether an episode plays, without opening its stream: `{ page, torrent }`.
    pub async fn check_playback(this: Instance<Self>, platform: String, item_id: String, episode_id: String) -> String {
        Self::run(this, |core| async move {
            let req = PlaybackRequest { item_id, episode_id: some(episode_id), quality: None };
            let told = |page: bool, torrent: bool| serde_json::json!({ "page": page, "torrent": torrent });
            if platform == PlatformId::Local.as_str() {
                core.providers.local().plan(&req).await?;
                return Ok(told(false, false));
            }
            let found = if req.item_id.starts_with(flux_providers::mytv::RULE) {
                core.providers.mytv().rules().look(&req).await?
            } else {
                core.media(&platform)?.resolve_playback(req).await?
            };
            Ok(told(found.mime_type == "text/html", Core::is_torrent(&found)))
        })
        .await
    }

    /// Opens a stream that a web page plays, found by the page's own requests, as the page asks for it.
    /// `lists` are playlists it loaded, a JSON list, of which one that lasts as long as the page's
    /// video (`secs`) is taken; `file` is the video's own address, where it has one.
    pub async fn open_from_page(this: Instance<Self>, lists: String, file: String, page: String, agent: String, secs: f64) -> String {
        Self::run(this, |core| async move {
            let lists: Vec<String> = serde_json::from_str(&lists).unwrap_or_default();
            let headers = std::collections::HashMap::from([("Referer".to_string(), page), ("User-Agent".to_string(), agent)]);
            let source = |url: String, kind: &str| PlayableSource { mime_type: kind.to_string(), headers: headers.clone(), ..PlayableSource::page(url, RoutePolicy::Direct) };
            for url in lists.into_iter().filter(|u| u.starts_with("http")).take(6) {
                let lasts = flux_stream::relay::seconds(&core.router, &url, &headers).await;
                if lasts.is_some_and(|l| (l - secs).abs() < (secs * 0.01).max(3.0)) {
                    return core.play(source(url, "application/vnd.apple.mpegurl")).await;
                }
            }
            if file.starts_with("http") && core.providers.mytv().rules().answers(&file, &headers).await {
                return core.play(source(file, "video/mp4")).await;
            }
            Err(FluxError::NotFound("网页的视频没有可以直接播放的地址".to_string()))
        })
        .await
    }

    /// The cues of a subtitle of `resolve_playback`: `[{ start_ms, end_ms, text }]`.
    pub async fn fetch_subtitle(this: Instance<Self>, platform_id: String, url: String) -> String {
        Self::run(this, |core| async move {
            let platform = platform(&platform_id)?;
            if platform == PlatformId::Local {
                return core.providers.local().subtitle(&url).await;
            }
            let route = platform.default_route_policy();
            let file = core.router.get_text(route, &url, &Default::default()).await?;
            Ok(flux_providers::subtitles::parse(&file))
        })
        .await
    }

    /// Loads the start of a stream of `resolve_playback` that will probably play next.
    pub fn warm_stream(&self, session_id: String) {
        let _in_runtime = self.rt.enter();
        self.core.streams.prefetch(&session_id, 1 << 20);
    }

    /// Why the site last gave nothing for a stream, such as `HTTP 503`; empty when it always did.
    pub fn stream_refused(&self, session_id: String) -> String {
        answer(Ok(self.core.streams.refused(&session_id)))
    }

    /// Waits until a stream can be played from `seconds` on, which a torrent takes its time for.
    pub async fn stream_ready(this: Instance<Self>, session_id: String, seconds: f64) -> String {
        Self::run(this, move |core| async move { core.streams.ready(&session_id, seconds).await }).await
    }

    /// Ends a stream of `resolve_playback` or `audio_resolve` that no longer plays.
    pub fn release_stream(&self, session_id: String) {
        if self.core.cast.lock().is_ok_and(|c| c.contains(&session_id)) {
            return;
        }
        self.core.streams.unregister(&session_id);
    }

    // Live

    /// The categories of a live platform.
    pub async fn live_categories(this: Instance<Self>, live: String) -> String {
        Self::run(this, |core| async move {
            core.providers.live().list_categories(live_platform(&live)?).await
        })
        .await
    }

    /// The filters of a category, as `list_filters`.
    pub async fn live_filters(this: Instance<Self>, live: String, category: String) -> String {
        Self::run(this, |core| async move {
            core.providers.live().list_filters(live_platform(&live)?, &category).await
        })
        .await
    }

    /// A page of the rooms on air, from page 1.
    pub async fn live_rooms(
        this: Instance<Self>,
        live: String,
        category: String,
        chosen: String,
        page: u32,
    ) -> String {
        Self::run(this, |core| async move {
            let live = live_platform(&live)?;
            core.providers.live().fetch_rooms(live, some(category), &filters(&chosen)?, page).await
        })
        .await
    }

    /// Finds a room's stream, as `resolve_playback`.
    /// `skip`: how many of its lines were tried and did not play. `quality`: one of its `qualities`, empty for the best.
    pub async fn live_resolve(this: Instance<Self>, live: String, room_id: String, skip: u32, quality: String) -> String {
        Self::run(this, |core| async move {
            let source =
                core.providers.live().resolve_live_stream(live_platform(&live)?, &room_id, &quality).await?;
            Ok(Playable {
                session_id: String::new(),
                url: core.working_playlist(source.stream_urls, skip as usize).await?,
                quality_label: source.quality_label,
                qualities: source.qualities,
                ..Default::default()
            })
        })
        .await
    }

    /// Listens to what people say in a room: a number for `live_chat_next`.
    pub async fn live_chat_open(this: Instance<Self>, live: String, room_id: String) -> String {
        Self::run(this, |core| async move { core.providers.live().chat_open(live_platform(&live)?, &room_id).await }).await
    }

    /// What was said since the last call, waiting for it up to 20 seconds: `{ items, state }`.
    pub async fn live_chat_next(this: Instance<Self>, id: u32) -> String {
        Self::run(this, |core| async move { core.providers.live().chat_next(id.into()).await }).await
    }

    /// Stops to listen.
    pub fn live_chat_close(&self, id: u32) {
        self.core.providers.live().chat_close(id.into());
    }

    /// Searches the rooms on air of a live platform, from page 1.
    pub async fn live_search(this: Instance<Self>, live: String, query: String, page: u32) -> String {
        Self::run(this, |core| async move {
            core.providers.live().search_rooms(live_platform(&live)?, &query, page).await
        })
        .await
    }

    // Novels

    /// A page of novels, from page 1.
    pub async fn reader_discover(
        this: Instance<Self>,
        category: String,
        chosen: String,
        page: u32,
    ) -> String {
        Self::run(this, |core| async move {
            core.providers.reader().fetch_discover(some(category), &filters(&chosen)?, page).await
        })
        .await
    }

    /// The novel of a link or number.
    pub async fn reader_search(this: Instance<Self>, query: String) -> String {
        Self::run(this, |core| async move { core.providers.reader().search_books(&query).await })
            .await
    }

    /// The chapters of a novel.
    pub async fn reader_chapters(this: Instance<Self>, book_id: String) -> String {
        Self::run(this, |core| async move { core.providers.reader().list_chapters(&book_id).await })
            .await
    }

    /// The text of a chapter.
    pub async fn reader_chapter(
        this: Instance<Self>,
        book_id: String,
        chapter_id: String,
    ) -> String {
        Self::run(this, |core| async move {
            core.providers.reader().fetch_chapter_content(&book_id, &chapter_id).await
        })
        .await
    }

    // Audio: `platform` is `ximalaya` or `podcast`

    /// The categories of albums: `[{ id, name }]`.
    pub async fn audio_categories(this: Instance<Self>, platform: String) -> String {
        Self::run(this, |core| async move { core.providers.audio(&platform).list_categories().await }).await
    }

    /// A page of albums, from page 1.
    pub async fn audio_discover(
        this: Instance<Self>,
        platform: String,
        category: String,
        chosen: String,
        page: u32,
    ) -> String {
        Self::run(this, |core| async move {
            core.providers.audio(&platform).fetch_discover(some(category), &filters(&chosen)?, page).await
        })
        .await
    }

    /// Searches albums, from page 1.
    pub async fn audio_search(this: Instance<Self>, platform: String, query: String, chosen: String, page: u32) -> String {
        Self::run(this, |core| async move {
            core.providers.audio(&platform).search_albums(&query, &filters(&chosen)?, page).await
        })
        .await
    }

    /// The albums of the author with this `author_id`, from page 1.
    pub async fn audio_author(this: Instance<Self>, platform: String, author_id: String, page: u32) -> String {
        Self::run(this, |core| async move { core.providers.audio(&platform).fetch_author(&author_id, page).await })
            .await
    }

    /// A page of an album's tracks, from page 1.
    pub async fn audio_tracks(this: Instance<Self>, platform: String, album_id: String, page: u32) -> String {
        Self::run(this, |core| async move { core.providers.audio(&platform).list_tracks(&album_id, page).await })
            .await
    }

    /// Finds the stream of a track `audio_tracks` listed, as `resolve_playback`.
    pub async fn audio_resolve(this: Instance<Self>, platform: String, track_id: String) -> String {
        Self::run(this, |core| async move {
            let audio = core.providers.audio(&platform).resolve_audio_stream(&track_id).await?;
            core.play(PlayableSource {
                urls: audio.urls,
                audio_urls: vec![],
                headers: audio.headers,
                route_policy: RoutePolicy::Direct,
                mime_type: audio.mime_type,
                quality_label: String::new(),
                drm: None,
                subtitles: vec![],
                tracks: vec![],
                qualities: vec![],
            })
            .await
        })
        .await
    }

    // Files of this computer

    /// `{ folders, ffmpeg }`: the folders whose videos `fetch_feed` lists for `local`, and whether
    /// ffmpeg is there to play what the system does not.
    pub fn local_state(&self) -> String {
        answer(Ok(serde_json::json!({
            "folders": self.core.providers.local().folders(),
            "ffmpeg": flux_stream::probe::has_ffmpeg(),
        })))
    }

    /// Adds a folder: all of them.
    pub fn local_add_folder(&self, path: String) -> String {
        answer(self.core.providers.local().add_folder(&path))
    }

    /// Leaves a folder out from now on, its files stay: all that are left.
    pub fn local_remove_folder(&self, path: String) -> String {
        answer(self.core.providers.local().remove_folder(&path))
    }

    /// The item of a file or folder: `{ item, episode }`, `episode` empty when it is the only video.
    pub async fn local_open(this: Instance<Self>, path: String) -> String {
        Self::run(this, |core| async move { core.providers.local().open(&path).await }).await
    }

    // The user's own TV sources

    /// The sources in use: `{ sites, channel_count, server }`, `server` the name of the media server or `null`.
    pub async fn tv_sources(this: Instance<Self>) -> String {
        Self::run(this, |core| async move {
            let tv = core.providers.mytv();
            tv.restore().await;
            Ok(serde_json::json!({ "sites": tv.list_sites(), "channel_count": tv.channel_count(), "server": tv.server().name(), "rules": tv.rules().list() }))
        })
        .await
    }

    /// Loads and saves a source, `kind` `m3u` or `tvbox`: how many channels or sites it has.
    pub async fn tv_add_source(this: Instance<Self>, kind: String, url: String) -> String {
        Self::run(this, |core| async move {
            let tv = core.providers.mytv();
            match kind.as_str() {
                "m3u" => tv.load_m3u(url.trim()).await,
                _ => tv.load_subscription(url.trim()).await,
            }
        })
        .await
    }

    /// Signs in to a Jellyfin or Emby server and keeps it: its name.
    pub async fn tv_add_server(this: Instance<Self>, url: String, user: String, password: String) -> String {
        Self::run(this, |core| async move { core.providers.mytv().server().connect(&url, &user, &password).await }).await
    }

    /// Signs out of the server of `tv_add_server`.
    pub fn tv_forget_server(&self) -> String {
        answer(self.core.providers.mytv().server().forget())
    }

    /// The source rules at an address, or pasted: `{ entries, skipped }`. None is added yet.
    pub async fn tv_preview_rules(this: Instance<Self>, what: String) -> String {
        Self::run(this, |core| async move { core.providers.mytv().rules().preview(&what).await }).await
    }

    /// Adds those of the last preview whose names are in `names`, a JSON list: how many.
    pub fn tv_add_rules(&self, names: String) -> String {
        let names: Vec<String> = serde_json::from_str(&names).unwrap_or_default();
        answer(self.core.providers.mytv().rules().add(&names))
    }

    /// Brings all rules anew from where they came: how many.
    pub async fn tv_refresh_rules(this: Instance<Self>) -> String {
        Self::run(this, |core| async move { core.providers.mytv().rules().refresh().await }).await
    }

    /// The added rules as text that `tv_preview_rules` reads again.
    pub fn tv_export_rules(&self) -> String {
        answer(Ok(self.core.providers.mytv().rules().export()))
    }

    /// How far a rule comes with `words`: `{ titles, episodes, plays, why }`.
    pub async fn tv_check_rule(this: Instance<Self>, name: String, words: String) -> String {
        Self::run(this, |core| async move { core.providers.mytv().rules().check(&name, &words).await }).await
    }

    /// Leaves a rule out of searches, or takes it in again.
    pub fn tv_set_rule(&self, name: String, off: bool) -> String {
        answer(self.core.providers.mytv().rules().set_off(&name, off))
    }

    /// Forgets a rule; all of them for an empty name.
    pub fn tv_remove_rule(&self, name: String) -> String {
        answer(self.core.providers.mytv().rules().remove(&name))
    }

    /// Where an anime of Bangumi may be watched: `{ names, places }`.
    pub async fn anime_places(this: Instance<Self>, id: String) -> String {
        Self::run(this, |core| async move { core.providers.places().of(&id).await }).await
    }

    /// Forgets a source, `kind` as `tv_add_source`.
    pub fn tv_clear_source(&self, kind: String) -> String {
        answer(self.core.providers.mytv().clear_source(kind == "m3u"))
    }

    /// The files and folders of a WebDAV folder.
    pub async fn tv_list_webdav(this: Instance<Self>, url: String) -> String {
        Self::run(this, |core| async move { core.providers.mytv().list_webdav_dir(url.trim()).await })
            .await
    }

    // Downloads

    /// Starts to download an item or episode.
    pub async fn start_download(
        this: Instance<Self>,
        platform: String,
        item_id: String,
        episode_id: String,
        title: String,
    ) -> String {
        Self::run(this, |core| async move {
            let (torrent, open) = core.clone().to_download(platform.clone(), item_id.clone(), episode_id.clone()).await?;
            core.downloads.enqueue(DownloadRequest { platform, item_id, episode_id, title }, torrent, open)
        })
        .await
    }

    /// Stops a download for now; what there is of it stays.
    pub fn pause_download(&self, task_id: String) -> String {
        answer(Ok(self.core.downloads.pause(&task_id)))
    }

    /// Goes on with a paused or failed download, its address asked for again.
    pub async fn resume_download(this: Instance<Self>, task_id: String) -> String {
        Self::run(this, |core| async move {
            let Some(task) = core.downloads.list().into_iter().find(|t| t.id == task_id) else { return Ok(false) };
            let (torrent, open) = core.clone().to_download(task.platform, task.item_id, task.episode_id).await?;
            Ok(core.downloads.resume(&task_id, torrent, open))
        })
        .await
    }

    /// The downloads, latest first.
    pub fn list_downloads(&self) -> String {
        answer(Ok(self.core.downloads.list()))
    }

    /// Sets the folder of the next downloads; empty for the usual one.
    pub fn set_download_dir(&self, dir: String) -> String {
        let to = some(dir.clone()).map_or_else(default_download_dir, PathBuf::from);
        let set = self.core.downloads.set_download_dir(to);
        answer(set.and_then(|()| self.core.auth.set_setting("download_dir", &dir)))
    }

    /// Stops a running or paused download and deletes what there is of it.
    pub fn cancel_download(&self, task_id: String) -> String {
        answer(Ok(self.core.downloads.cancel(&task_id)))
    }

    /// Takes an ended or paused download off the list; its file stays, a partial one goes.
    pub fn remove_download(&self, task_id: String) {
        self.core.downloads.remove(&task_id);
    }

    /// Saves the picture at `seconds` of what plays at `url` beside the downloads: the file.
    pub async fn save_frame(this: Instance<Self>, url: String, seconds: f64, name: String) -> String {
        Self::run(this, |core| async move {
            let file = core.picture_file(&name)?;
            flux_stream::probe::save_frame(&url, seconds, &file).await.map(|()| file)
        })
        .await
    }

    /// Clips an audio snippet from `url` (`[start_secs, start_secs + duration_secs]`) as `.mp3` for study flashcards.
    pub async fn clip_audio(this: Instance<Self>, url: String, start_secs: f64, duration_secs: f64, name: String) -> String {
        Self::run(this, |core| async move {
            let dir = core.downloads.download_dir().join("学习卡片");
            std::fs::create_dir_all(&dir).map_err(|e| FluxError::Internal(e.to_string()))?;
            let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).take(80).collect();
            let file = dir.join(format!("{}.mp3", clean.trim().trim_start_matches('.')));
            flux_stream::probe::clip_audio(&url, start_secs, duration_secs, &file).await.map(|()| file)
        })
        .await
    }

    /// Reads a local media file as base64 (for AnkiConnect `storeMediaFile` uploads).
    pub fn read_file_base64(&self, path: String) -> String {
        answer(
            std::fs::read(&path)
                .map(|b| base64::engine::general_purpose::STANDARD.encode(b))
                .map_err(|e| FluxError::Internal(e.to_string())),
        )
    }

    /// Extracts speech audio via FFmpeg and transcribes it using an OpenAI/Groq/whisper.cpp compatible ASR endpoint.
    pub async fn transcribe_audio(
        this: Instance<Self>,
        url: String,
        endpoint: String,
        api_key: String,
        model: String,
        lang: String,
    ) -> String {
        Self::run(this, |core| async move {
            let endpoint = endpoint.trim().to_string();
            if !endpoint.starts_with("http") {
                return Err(FluxError::InvalidArgument("请先配置 Whisper 语音识别接口地址".to_string()));
            }
            let tmp = std::env::temp_dir().join(format!("flux_asr_{}.mp3", now_secs()));
            let bytes = taken(&tmp, flux_stream::probe::extract_speech_audio(&url, &tmp).await)?;

            let boundary = format!("----FluxBoundary{}", now_secs());
            let mut body: Vec<u8> = Vec::with_capacity(bytes.len() + 1024);
            let push_field = |buf: &mut Vec<u8>, name: &str, val: &str| {
                buf.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{val}\r\n").as_bytes());
            };
            if !model.trim().is_empty() {
                push_field(&mut body, "model", model.trim());
            }
            push_field(&mut body, "response_format", "verbose_json");
            if !lang.trim().is_empty() {
                push_field(&mut body, "language", lang.trim());
            }
            body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.mp3\"\r\nContent-Type: audio/mpeg\r\n\r\n").as_bytes());
            body.extend_from_slice(&bytes);
            body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

            let mut headers = std::collections::HashMap::new();
            if !api_key.trim().is_empty() {
                headers.insert("Authorization".to_string(), format!("Bearer {}", api_key.trim()));
            }
            let opts = flux_net::RequestOptions {
                headers,
                timeout: Duration::from_secs(120),
                max_retries: 0,
            };
            let resp = core
                .router
                .post_bytes(
                    RoutePolicy::Direct,
                    &endpoint,
                    &format!("multipart/form-data; boundary={boundary}"),
                    body,
                    &opts,
                )
                .await?;
            let json: serde_json::Value = serde_json::from_slice(&resp.body)
                .map_err(|_| FluxError::ParseError("Whisper 返回的不是有效 JSON".to_string()))?;
            if let Some(err) = json.pointer("/error/message").and_then(|v| v.as_str()) {
                return Err(FluxError::Network(format!("Whisper 报错：{err}")));
            }
            let segs = json.get("segments").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let cues: Vec<serde_json::Value> = segs
                .into_iter()
                .filter_map(|s| {
                    let start = (s.get("start")?.as_f64()? * 1000.0).round() as u64;
                    let end = (s.get("end")?.as_f64()? * 1000.0).round() as u64;
                    let text = s.get("text")?.as_str()?.trim().to_string();
                    if text.is_empty() { return None; }
                    Some(serde_json::json!({ "start_ms": start, "end_ms": end.max(start + 500), "text": text }))
                })
                .collect();
            if cues.is_empty() {
                if let Some(text) = json.get("text").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                    return Ok(vec![serde_json::json!({ "start_ms": 0, "end_ms": 15000, "text": text.trim() })]);
                }
                return Err(FluxError::NotFound("没有识别出语音内容".to_string()));
            }
            Ok(cues)
        })
        .await
    }

    /// Saves a picture that a page drew, `data` a base64 `data:` URL, beside those of `save_frame`: its file.
    pub fn save_picture(&self, data: String, name: String) -> String {
        answer(self.core.keep_picture(&data, &name))
    }

    /// Where the app keeps things: `{ data_path, download_dir }`.
    pub fn paths(&self) -> String {
        answer(Ok(serde_json::json!({
            "data_path": self.core.auth.storage_path(),
            "download_dir": self.core.downloads.download_dir(),
        })))
    }

    /// Real-time peer count, download speed, and progress for an active BitTorrent stream session.
    pub fn torrent_stats(&self, session_id: String) -> String {
        answer(Ok(self.core.streams.torrent_stats(&session_id)))
    }

    /// Status of the built-in LAN Web server: `{ running, port, url, has_pin, qr_svg }`.
    pub fn lan_web_status(&self) -> String {
        answer(Ok(self.core.lan_web.status()))
    }

    /// Starts the built-in LAN Web server on `port` (default 18999) with optional `pin`.
    pub async fn lan_web_start(this: Instance<Self>, port: u32, pin: String) -> String {
        Self::run(this, |core| async move {
            let port = u16::try_from(port).unwrap_or(18999);
            if core.tunnel.status().running {
                if !lan_web::is_strong(&pin) {
                    return Err(FluxError::InvalidArgument("公网隧道还开着，PIN 码至少要 6 位。请换一个 PIN 码，或先停止公网隧道".to_string()));
                }
                // It leads to the port there was.
                if core.lan_web.tunnel_port().ok() != Some(port) {
                    core.tunnel.stop();
                }
            }
            core.lan_web.start(core.clone(), port, pin).await
        })
        .await
    }

    /// Stops the built-in LAN Web server.
    pub fn lan_web_stop(&self) -> String {
        self.core.tunnel.stop();
        self.core.lan_web.stop();
        answer(Ok(self.core.lan_web.status()))
    }

    /// Saves the desktop's currently playing media so a phone on LAN can resume via `/#handoff`.
    pub fn lan_web_handoff(&self, platform: String, item_id: String, episode_id: String, title: String, seconds: f64) -> String {
        self.core.lan_web.set_handoff(lan_web::HandoffState {
            platform,
            item_id,
            episode_id,
            title,
            seconds,
        });
        answer(Ok(true))
    }

    /// Discovers DLNA MediaRenderers on the local network.
    pub async fn dlna_discover(this: Instance<Self>) -> String {
        Self::run(this, |core| async move {
            let found = dlna::discover(&core.router).await?;
            core.lan_web.remember_televisions(&found);
            Ok(found)
        })
        .await
    }

    /// Casts a media URL to a DLNA device's AVTransport control URL.
    pub async fn dlna_cast(this: Instance<Self>, control_url: String, media_url: String, title: String) -> String {
        Self::run(this, |core| async move {
            let lan_url = core.for_television(&media_url).await?;
            dlna::cast(&control_url, &lan_url, &title).await
        })
        .await
    }

    /// Runs a live extractor expression (`css:` / `xpath:` / `json:` / `regex:`) against `url` for rule debugging.
    pub async fn rule_debug(this: Instance<Self>, url: String, expr: String) -> String {
        Self::run(this, |core| async move {
            core.providers.mytv().rules().debug_extract(&url, &expr).await
        })
        .await
    }

    /// What of the following works on this system: `{ capture, click_through, opacity, dock, guards, camera, microphone }`.
    pub fn privacy_support(&self) -> String {
        answer(Ok(privacy::support()))
    }

    /// Sets window opacity (`0.25` .. `1.0`).
    pub fn set_window_alpha(&self, alpha: f64) -> String {
        privacy::set_window_alpha(alpha);
        answer(Ok(true))
    }

    /// Enables or disables mouse click-through on the window (macOS / Windows).
    pub fn set_click_through(&self, enabled: bool) -> String {
        privacy::set_click_through(enabled);
        answer(Ok(true))
    }

    /// Hides the app from the Dock or the taskbar and from the switcher.
    pub fn set_dock_hidden(&self, hidden: bool) -> String {
        privacy::set_dock_hidden(hidden);
        answer(Ok(true))
    }

    /// Listens for the screen being locked and for sound going to the computer's own speakers (macOS).
    pub fn install_system_guards(&self) -> String {
        privacy::install_system_guards();
        answer(Ok(true))
    }

    /// Whether an app for meetings or recording runs (Zoom, Tencent Meeting, Lark, Teams, Webex, OBS).
    pub async fn meeting_app_running(this: Instance<Self>) -> String {
        Self::aside(this, |_| Ok(privacy::meeting_app_running())).await
    }

    /// Starts the camera to look for gestures and further faces, asking the user the first time:
    /// `on`, `denied`, `missing`, or `taken_back` when it was stopped before it began. `turn` grows
    /// with every start and stop, which may arrive in another order.
    pub async fn vision_start(this: Instance<Self>, turn: f64, gestures: bool, face_guard: bool) -> String {
        Self::aside(this, move |_| Ok(privacy::vision_start(turn as i64, gestures, face_guard))).await
    }

    /// Lets the camera go.
    pub async fn vision_stop(this: Instance<Self>, turn: f64) -> String {
        Self::aside(this, move |_| {
            privacy::vision_stop(turn as i64);
            Ok(true)
        })
        .await
    }

    /// Records the user's voice, two minutes at most: `{ state, file }`, `state` as `vision_start`.
    pub async fn record_start(this: Instance<Self>, turn: f64) -> String {
        Self::aside(this, move |_| {
            let file = std::env::temp_dir().join(format!("fluxplay-voice-{}.m4a", study::now_ms()));
            let file = file.to_string_lossy().into_owned();
            Ok(serde_json::json!({ "state": privacy::record_start(turn as i64, &file), "file": file }))
        })
        .await
    }

    /// Ends the recording and lets the microphone go: whether there was one.
    pub async fn record_stop(this: Instance<Self>, turn: f64) -> String {
        Self::aside(this, move |_| Ok(privacy::record_stop(turn as i64))).await
    }

    /// Deletes a recording of `record_start`.
    pub fn record_forget(&self, file: String) {
        let file = std::path::Path::new(&file);
        let ours = file.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("fluxplay-voice-"));
        if ours && file.parent() == Some(std::env::temp_dir().as_path()) {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Drains pending camera Vision events (`[{ kind, name, count }]`) and reports whether camera is active.
    pub fn vision_poll(&self) -> String {
        answer(Ok(serde_json::json!({
            "running": privacy::vision_running(),
            "events": privacy::drain_events(),
        })))
    }

    // ---- Advanced Media Tools, Watch Party, Remote Companion & Local Scraper ----

    /// Fetches AniSkip OP/ED intervals for an anime title and episode number.
    pub async fn fetch_skip_times(this: Instance<Self>, title: String, episode: u32) -> String {
        Self::run(this, |core| async move {
            tools::fetch_skip_times(&core.router, &title, episode).await
        })
        .await
    }

    /// Searches public online subtitle databases for an episode or movie.
    pub async fn search_online_subtitles(this: Instance<Self>, query: String) -> String {
        Self::run(this, |core| async move {
            tools::search_online_subtitles(&core.router, &query).await
        })
        .await
    }

    /// Downloads and parses an online SRT/VTT/ASS subtitle into cues.
    pub async fn download_online_subtitle(this: Instance<Self>, url: String) -> String {
        Self::run(this, |core| async move {
            tools::download_online_subtitle(&core.router, &url).await
        })
        .await
    }

    /// Exports a GIF or MP4 clip from a media URL using ffmpeg.
    pub async fn export_clip(
        this: Instance<Self>,
        url: String,
        start_sec: f64,
        duration_sec: f64,
        format: String,
        name: String,
    ) -> String {
        Self::run(this, |core| async move {
            let dir = core.downloads.download_dir();
            tools::export_clip(&dir, &url, start_sec, duration_sec, &format, &name).await
        })
        .await
    }

    /// Reports disk usage across FluxPlay's cache and media output directories.
    pub async fn cache_stats(this: Instance<Self>) -> String {
        Self::run(this, |core| async move {
            tokio::task::spawn_blocking(move || tools::cache_stats(&core)).await.map_err(|e| FluxError::Internal(e.to_string()))
        })
        .await
    }

    /// Evicts oldest temporary BT/HLS cache files until below `max_mb` MB.
    pub fn clear_cache_lru(&self, max_mb: u32) -> String {
        answer(Ok(self.rt.block_on(tools::clear_cache_lru(&self.core, max_mb.into()))))
    }

    /// Runs system health diagnostics (FFmpeg, LAN Web, AI Key, Storage, Rules).
    pub async fn run_diagnostics(this: Instance<Self>) -> String {
        Self::run(this, |core| async move {
            Ok(tools::run_diagnostics(&core).await)
        })
        .await
    }

    /// Posts JSON, for AniList and Simkl; an answer that refuses is an error.
    pub async fn http_post_json(
        this: Instance<Self>,
        url: String,
        body: String,
        headers_json: String,
    ) -> String {
        Self::run(this, |core| async move {
            tools::http_post_json(&core.router, &url, &body, &headers_json).await
        })
        .await
    }

    /// Scrapes Bangumi metadata/posters for local filenames or anime titles.
    pub async fn scrape_local_metadata(this: Instance<Self>, titles_json: String) -> String {
        Self::run(this, |core| async move {
            let titles: Vec<String> = serde_json::from_str(&titles_json).unwrap_or_default();
            tools::scrape_local_metadata(&core, titles).await
        })
        .await
    }

    /// Updates the desktop player's live playback & subtitle state for the mobile remote/companion screen;
    /// `null` once nothing plays.
    pub fn remote_update_now_playing(&self, state_json: String) -> String {
        let v: serde_json::Value = serde_json::from_str(&state_json).unwrap_or_default();
        self.core.lan_web.set_now_playing(v);
        answer(Ok(true))
    }

    /// Drains queued wireless remote commands sent from the mobile PWA.
    pub fn remote_poll_player_commands(&self) -> String {
        answer(Ok(self.core.lan_web.drain_remote_commands()))
    }

    // ---- Public Tunnel, Offline TTS/AI, Rule Patrol, Growth Report & Obsidian ----

    /// Reports status of the public HTTPS tunnel (`cloudflared` or `tailscale`).
    pub fn tunnel_status(&self) -> String {
        answer(Ok(self.core.tunnel.status()))
    }

    /// Starts a public HTTPS tunnel (`"cloudflared"` or `"tailscale"`) forwarding to the LAN Web server.
    pub async fn tunnel_start(this: Instance<Self>, provider: String) -> String {
        Self::run(this, |core| async move {
            core.tunnel.start(&provider, core.lan_web.tunnel_port()?).await
        })
        .await
    }

    /// Stops any active public tunnel process.
    pub fn tunnel_stop(&self) -> String {
        answer(Ok(self.core.tunnel.stop()))
    }

    /// Reads a text aloud with the system's voice, to its end: `false` when it was stopped before.
    /// The next one ends the one before.
    pub async fn native_tts_speak(this: Instance<Self>, text: String, lang: String) -> String {
        Self::run(this, |_| async move { speech::speak(&text, &lang).await }).await
    }

    /// Falls silent at once.
    pub fn native_tts_stop(&self) {
        speech::stop();
    }

    /// Detects locally installed offline AI tools (`whisper-cpp`, `ollama`, native TTS).
    pub fn detect_local_ai(&self) -> String {
        answer(Ok(tools::detect_local_ai()))
    }

    /// Patrols all enabled third-party rules for latency/availability and optionally disables dead ones.
    pub async fn patrol_rules(this: Instance<Self>, disable_dead: bool) -> String {
        Self::run(this, |core| async move {
            Ok(tools::patrol_rules(&core, disable_dead).await)
        })
        .await
    }

    /// What was watched and learned. `today` is the user's day (`YYYY-MM-DD`), `zone` by how many
    /// minutes their clock is ahead of UTC.
    pub fn growth_report(&self, today: String, zone: i32) -> String {
        answer(tools::growth_report(&self.core, &today, zone.into()))
    }

    // The vocabulary cards: one copy for the desktop and the phone, changed card by card

    /// `{ version, cards, gone, log }`: `gone` tells when cards were deleted, by their id.
    pub fn study_state(&self) -> String {
        answer(study::state(&self.core.auth).map(|s| {
            serde_json::json!({ "version": study::version(), "cards": s.cards, "gone": s.gone, "log": s.log })
        }))
    }

    /// Another number after every change, also one made on the phone.
    pub fn study_version(&self) -> f64 {
        study::version() as f64
    }

    /// Adds a card, a JSON object: the card as it was kept.
    pub fn study_add(&self, card: String) -> String {
        let card = serde_json::from_str(&card).map_err(|e| FluxError::InvalidArgument(e.to_string()));
        answer(card.and_then(|c| study::add(&self.core.auth, c)))
    }

    /// Notes how well a card was known, `quality` 0, 3, 4 or 5, on the user's day `today`.
    pub fn study_review(&self, id: String, quality: u32, today: String) -> String {
        answer(study::review(&self.core.auth, &id, quality.into(), &today))
    }

    /// Deletes a card: whether it was there.
    pub fn study_remove(&self, id: String) -> String {
        answer(study::remove(&self.core.auth, &id))
    }

    /// Notes that Anki has a card.
    pub fn study_mark_synced(&self, id: String) -> String {
        answer(study::mark_synced(&self.core.auth, &id))
    }

    /// Puts a copy from elsewhere, `{ cards, gone, log }`, together with what is here.
    pub fn study_merge(&self, theirs: String) -> String {
        let theirs = serde_json::from_str(&theirs).map_err(|e| FluxError::InvalidArgument(e.to_string()));
        answer(theirs.and_then(|t| study::merge(&self.core.auth, study::from_json(&t))))
    }

    /// Writes a text to a file the user chose.
    pub fn write_text(&self, file: String, text: String) -> String {
        answer(std::fs::write(&file, text).map_err(|e| FluxError::Internal(format!("没能写入文件：{e}"))))
    }

    /// Exports a YAML-frontmatter Markdown note into `<vault_dir>/FluxPlay/<title>.md`.
    pub fn export_obsidian_note(&self, vault_dir: String, title: String, markdown: String) -> String {
        answer(tools::export_obsidian_note(&vault_dir, &title, &markdown))
    }

    /// Checks GitHub Releases for a newer version of FluxPlay.
    pub async fn check_update(this: Instance<Self>, repo: String, current_version: String) -> String {
        Self::run(this, |core| async move {
            tools::check_github_update(&core.router, &repo, &current_version).await
        })
        .await
    }

    /// Stitches 2-6 video timestamps into a cinema-style subtitle quote strip PNG via ffmpeg.
    pub async fn stitch_subtitle_strip(
        this: Instance<Self>,
        url: String,
        timestamps_json: String,
        name: String,
    ) -> String {
        Self::run(this, |core| async move {
            let times: Vec<f64> = serde_json::from_str(&timestamps_json).unwrap_or_default();
            let dir = core.downloads.download_dir();
            tools::stitch_subtitle_strip(&dir, &url, &times, &name).await
        })
        .await
    }

    /// Opens a comic of this computer, a folder of pictures or a CBZ or ZIP: `{ title, images }`.
    pub async fn open_comic(this: Instance<Self>, path: String) -> String {
        Self::aside(this, move |_| comic::open(&path, &std::env::temp_dir().join("fluxplay-comics"))).await
    }

    /// Scans a local folder for comic/manga images sorted naturally by filename.
    pub fn list_comic_images(&self, dir: String) -> String {
        answer(tools::list_comic_images(&dir))
    }

    // ---- Non-Video Entertainment Plaza (WaifuX Wallpapers, Global Radio, Hot Boards, Local Ebook) ----

    /// Searches wallpapers across Wallhaven (4K/8K), Bing Daily 4K UHD, and Konachan Safe.
    pub async fn search_wallpapers(
        this: Instance<Self>,
        source: String,
        query: String,
        categories: String,
        sorting: String,
        color: String,
        atleast: String,
        ratios: String,
        page: u32,
    ) -> String {
        Self::run(this, |core| async move {
            plaza::search_wallpapers(&core.router, &source, &query, &categories, &sorting, &color, &atleast, &ratios, page).await
        })
        .await
    }

    /// The displays a wallpaper can be set on: `[{ index, name }]`, `-1` for all.
    pub async fn list_desktop_monitors(this: Instance<Self>) -> String {
        Self::aside(this, |_| Ok(plaza::list_desktop_monitors())).await
    }

    /// Downloads a wallpaper into `downloads/壁纸/` without applying it immediately.
    pub async fn download_wallpaper(this: Instance<Self>, url: String, name: String) -> String {
        Self::run(this, |core| async move {
            let dir = core.downloads.download_dir();
            plaza::download_wallpaper_only(&core.router, &dir, &url, &name).await
        })
        .await
    }

    /// Downloads (if remote) and sets the OS desktop wallpaper on the chosen monitor (`-1` = all).
    pub async fn set_desktop_wallpaper(
        this: Instance<Self>,
        url_or_path: String,
        name: String,
        monitor_index: i32,
    ) -> String {
        Self::run(this, |core| async move {
            let dir = core.downloads.download_dir();
            plaza::set_desktop_wallpaper(&core.router, &dir, &url_or_path, &name, monitor_index).await
        })
        .await
    }

    /// A page of 30 stations of the Radio Browser directory, from page 1.
    pub async fn search_radio_stations(this: Instance<Self>, query: String, tag: String, page: u32) -> String {
        Self::run(this, |core| async move {
            plaza::search_radio_stations(&core.router, &query, &tag, page).await
        })
        .await
    }

    /// Fetches live trending topics from Hacker News, V2EX, GitHub Trending, or Bangumi.
    pub async fn fetch_hot_board(this: Instance<Self>, source: String) -> String {
        Self::run(this, |core| async move {
            plaza::fetch_hot_board(&core.router, &source).await
        })
        .await
    }

    /// Reads a book of this computer, EPUB, TXT or Markdown: `{ title, chapters: [{ id, title, paragraphs }] }`.
    pub async fn parse_local_ebook(this: Instance<Self>, path: String) -> String {
        Self::aside(this, move |_| book::read(&path)).await
    }

    /// Lists or searches songs from a Navidrome / Subsonic / Airsonic server with direct stream URLs.
    pub async fn subsonic_list_songs(
        this: Instance<Self>,
        server: String,
        user: String,
        password: String,
        query: String,
    ) -> String {
        Self::run(this, |core| async move {
            plaza::subsonic_list_songs(&core.router, &server, &user, &password, &query).await
        })
        .await
    }

    /// Fetches and parses a custom RSS 2.0 or Atom XML subscription feed.
    pub async fn fetch_rss_feed(this: Instance<Self>, url: String) -> String {
        Self::run(this, |core| async move {
            plaza::fetch_rss_feed(&core.router, &url).await
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_takes_nobody_back_in_an_anime() {
        let here = r#"{"1":{"n":5,"done":false},"2":{"n":3,"done":false},"3":{"n":9,"done":true}}"#;
        let brought = r#"{"1":{"n":2,"done":true},"2":{"n":3,"done":true},"4":{"n":1,"done":false}}"#;
        let both: serde_json::Value = serde_json::from_str(&further(here, brought)).unwrap();
        assert_eq!((&both["1"]["n"], &both["2"]["done"], &both["3"]["n"], &both["4"]["n"]), (&5.into(), &true.into(), &9.into(), &1.into()));
        assert_eq!(further("", ""), "{}");
    }

    #[test]
    fn engine_keeps_login_and_library_in_its_directory() {
        let dir = std::env::temp_dir().join(format!("flux_engine_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.display().to_string();
        let engine = FluxEngine::new(path.clone());
        assert!(engine.set_login("douyin".into(), "sessionid=1\nb".into()).contains("\"ok\":false"));
        assert!(engine.set_login("douyin".into(), "ttwid=1".into()).contains("没有登录信息"));
        assert!(engine.set_login("douyin".into(), " Cookie: a=1; sessionid=2 ".into()).contains("\"ok\":true"));
        let saved = engine.record_history(
            "bilibili".into(), "BV1".into(), "标题".into(), "c".into(), String::new(), 1500.7, -1.0,
        );
        assert!(saved.contains("\"ok\":true"));
        let folder = dir.join("films").display().to_string();
        assert!(engine.set_download_dir(folder.clone()).contains("\"ok\":true"));
        assert!(engine.set_download_dir(std::env::current_exe().unwrap().join("x").display().to_string()).contains("\"ok\":false"));
        drop(engine);

        let engine = FluxEngine::new(path);
        assert!(engine.has_login("douyin".into()).contains("\"data\":true"));
        assert!(engine.list_history().contains("\"position_ms\":1500"));
        assert!(engine.paths().contains(&serde_json::to_string(&folder).unwrap()));
        engine.remove_history("bilibili".into(), "BV1".into());
        assert!(engine.list_history().contains("\"data\":[]"));
        assert_eq!(filters(r#"{"sort":"new"}"#).unwrap()["sort"], "new");
        assert!(filters("[]").is_err() && filters("").unwrap().is_empty());
        engine.set_login("douyin".into(), String::new());
        assert!(engine.has_login("douyin".into()).contains("\"data\":false"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_temporary_file_goes_also_after_a_failure() {
        let file = std::env::temp_dir().join(format!("flux_taken_{}", std::process::id()));
        for written in [Ok(()), Err(FluxError::ParseError("x".into()))] {
            std::fs::write(&file, "ab").unwrap();
            let worked = written.is_ok();
            assert_eq!(taken(&file, written).is_ok_and(|b| b == b"ab"), worked);
            assert!(!file.exists());
        }
    }

    fn engine_in(name: &str) -> (PathBuf, FluxEngine) {
        let dir = std::env::temp_dir().join(format!("flux_engine_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let engine = FluxEngine::new(dir.display().to_string());
        engine.set_download_dir(dir.join("films").display().to_string());
        (dir, engine)
    }

    #[test]
    fn a_broken_data_file_is_told() {
        let (dir, engine) = engine_in("broken");
        assert!(engine.storage_warning().contains("\"data\":null"));
        drop(engine);
        std::fs::write(dir.join("fluxplay_state.json"), "{broken").unwrap();
        assert!(FluxEngine::new(dir.display().to_string()).storage_warning().contains("数据文件损坏"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_playlist_goes_by_the_users_proxy() {
        let (dir, engine) = engine_in("proxied");
        let core = engine.core.clone();
        let play = |policy| {
            let source = PlayableSource { mime_type: "application/vnd.apple.mpegurl".into(), ..PlayableSource::page("https://video.example/a.m3u8".into(), policy) };
            engine.rt.block_on(core.play(source)).unwrap().url
        };
        // Without one the system's own may still lead there.
        assert_eq!(play(RoutePolicy::Proxy), "https://video.example/a.m3u8");
        core.router.set_overseas_proxy(Some(ProxyConfig { url: "http://127.0.0.1:9".into() })).unwrap();
        assert!(play(RoutePolicy::Proxy).starts_with("http://127.0.0.1:"));
        assert_eq!(play(RoutePolicy::Direct), "https://video.example/a.m3u8");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_best_open_quality_is_downloaded() {
        let source = |given: &str, all: &[(&str, bool)]| PlayableSource {
            quality_label: given.into(),
            qualities: all.iter().map(|(l, locked)| QualityOption { id: format!("id {l}"), label: l.to_string(), locked: *locked }).collect(),
            ..PlayableSource::page(String::new(), RoutePolicy::Direct)
        };
        let better = |given, all| better_quality(&source(given, all));
        assert_eq!(better("标清", &[("标清", false), ("高清", false), ("原画", true)]).as_deref(), Some("id 高清"));
        assert_eq!(better("高清 720P", &[("高清 720P", false), ("超清 1080P", false)]).as_deref(), Some("id 超清 1080P"));
        assert_eq!(better("1080P 高清", &[("4K 超清", true), ("1080P 高清", false), ("720P", false)]), None);
        assert_eq!(better("4K 超清", &[("1080P 60帧", false), ("4K 超清", false)]), None);
        assert_eq!(better("360P", &[("720P 网页", false), ("360P", false)]), None);
        assert_eq!(better("720P", &[("720P", false), ("VIP 1080P", false)]).as_deref(), Some("id VIP 1080P"));
        assert_eq!(better("", &[]), None);
    }

    #[test]
    fn a_download_is_opened_as_what_it_is_and_closed_after() {
        let (dir, engine) = engine_in("open");
        let core = engine.core.clone();
        let of = |is_audio: bool| flux_core::DashTrack { urls: vec!["http://127.0.0.1:9/x".into()], is_audio, codecs: "hev1.1".into(), bandwidth: 1, width: 1, height: 1, fps: 1, init: (0, 1), index: (1, 2) };
        let file = PlayableSource { mime_type: "video/mp4".into(), ..PlayableSource::page("http://127.0.0.1:9/a".into(), RoutePolicy::Direct) };
        let tracks = PlayableSource { tracks: vec![of(false), of(true)], ..file.clone() };
        let list = PlayableSource { mime_type: "application/vnd.apple.mpegurl".into(), ..file.clone() };
        let open = |source| engine.rt.block_on(core.clone().open_download(source)).unwrap();
        assert!(matches!(open(file).what, Files::One(_)));
        assert!(matches!(open(list).what, Files::Playlist { .. }));
        let opened = open(tracks);
        let Files::Tracks { picture, sound, hevc } = opened.what else { panic!("apart") };
        assert!(hevc && picture != sound);
        (opened.done)();
        for url in [picture, sound] {
            let got = engine.rt.block_on(core.router.get_bytes_range(RoutePolicy::Direct, &url, 0, None, &Default::default(), Duration::from_secs(5))).unwrap();
            assert_eq!(got.status, 404);
        }
        assert!(engine.pause_download("none".into()).contains("\"data\":false"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
