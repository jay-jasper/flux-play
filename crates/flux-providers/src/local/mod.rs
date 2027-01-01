//! The user's own video files: folders they added, and single files they open.
//!
//! An item's id is its path. A folder below an added one that holds several videos is one item,
//! with the files as its episodes.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use flux_auth::LocalAuthStore;
use flux_core::*;
use flux_stream::probe::{self, Probe, has_ffmpeg};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};

use crate::bilibili::parse_bili_danmaku_xml;
use crate::subtitles::{self, Cue, language};

const VIDEOS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "flv", "wmv", "ts", "m2ts", "mts", "mpg", "mpeg", "rmvb", "rm", "3gp", "ogv", "vob", "asf", "f4v",
];
const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "vtt"];
const POSTERS: &[&str] = &["poster.jpg", "cover.jpg", "folder.jpg", "poster.png", "cover.png", "folder.png"];
const FOLDERS: &str = "local_folders";
/// How deep folders are looked through, and for how many files.
const DEPTH: usize = 6;
const MOST: usize = 5000;
/// Subtitles FFmpeg can tell as text; those of discs are pictures.
const TEXTS: &[&str] = &["subrip", "ass", "ssa", "mov_text", "webvtt", "text"];

#[derive(Debug, Clone, PartialEq)]
struct Found {
    path: PathBuf,
    /// Of a folder of episodes.
    videos: Vec<PathBuf>,
    bytes: u64,
    changed: u64,
}

/// What to play of a file, and how.
#[derive(Debug, Clone)]
pub struct LocalPlay {
    pub file: PathBuf,
    /// Known where FFmpeg is installed.
    pub probe: Option<Probe>,
    /// The sound the user chose, by its stream's index.
    pub audio: Option<usize>,
    pub sounds: Vec<QualityOption>,
    pub subtitles: Vec<SubtitleTrack>,
    pub label: String,
}

/// What opening a path comes to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Opened {
    pub item: MediaItem,
    /// The file among the item's episodes; empty for an item of one.
    pub episode: String,
}

pub struct LocalProvider {
    auth: Arc<LocalAuthStore>,
    thumbs: PathBuf,
    probes: Mutex<HashMap<PathBuf, (u64, Probe)>>,
    /// Subtitles taken out of files, by their address.
    cues: Mutex<HashMap<String, Vec<Cue>>>,
}

fn has_extension(path: &Path, of: &[&str]) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| of.contains(&e.to_ascii_lowercase().as_str()))
}

fn shown(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    !name.starts_with('.') && !has_extension(path, &["app", "photoslibrary", "fcpbundle", "imovielibrary"])
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| shown(p)).collect();
    all.sort_by_key(|a| natural(a));
    all
}

fn videos_in(dir: &Path) -> Vec<PathBuf> {
    entries(dir).into_iter().filter(|p| has_extension(p, VIDEOS) && p.is_file()).collect()
}

/// Orders `第2集` before `第10集`.
fn natural(path: &Path) -> Vec<(u64, String)> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut out: Vec<(u64, String)> = vec![(0, String::new())];
    let mut digits = false;
    for c in name.chars() {
        if let Some(d) = c.to_digit(10) {
            if !digits {
                out.push((0, String::new()));
            }
            let last = out.last_mut().expect("never empty");
            last.0 = last.0.saturating_mul(10).saturating_add(u64::from(d));
            digits = true;
        } else {
            if digits {
                out.push((0, String::new()));
            }
            out.last_mut().expect("never empty").1.push(c);
            digits = false;
        }
    }
    out
}

fn size_and_time(path: &Path) -> (u64, u64) {
    let Ok(m) = std::fs::metadata(path) else { return (0, 0) };
    (m.len(), m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()))
}

fn found(path: PathBuf, videos: Vec<PathBuf>) -> Found {
    let of = if videos.is_empty() { std::slice::from_ref(&path) } else { &videos };
    let (bytes, changed) = of.iter().map(|v| size_and_time(v)).fold((0, 0), |(b, t), (b2, t2)| (b + b2, t.max(t2)));
    Found { path, videos, bytes, changed }
}

fn scan(dir: &Path, depth: usize, root: bool, out: &mut Vec<Found>) {
    if out.len() >= MOST {
        return;
    }
    let videos = videos_in(dir);
    if root || videos.len() == 1 {
        out.extend(videos.into_iter().map(|v| found(v, vec![])));
    } else if videos.len() > 1 {
        out.push(found(dir.to_path_buf(), videos));
    }
    if depth > 0 {
        entries(dir).iter().filter(|p| p.is_dir() && !p.is_symlink()).for_each(|d| scan(d, depth - 1, false, out));
    }
}

fn title(path: &Path) -> String {
    let name = if path.is_dir() { path.file_name() } else { path.file_stem() };
    name.map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

fn channels(n: u32) -> String {
    match n {
        0 => String::new(),
        1 => "单声道".to_string(),
        2 => "立体声".to_string(),
        6 => "5.1".to_string(),
        8 => "7.1".to_string(),
        n => format!("{n} 声道"),
    }
}

fn joined(parts: &[String]) -> String {
    parts.iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(" · ")
}

fn sounds(p: &Probe) -> Vec<QualityOption> {
    let all: Vec<_> = p.of("audio").collect();
    if all.len() < 2 {
        return vec![];
    }
    all.iter()
        .enumerate()
        .map(|(n, a)| {
            let name = if a.lang.is_empty() || a.lang == "und" { format!("音轨 {}", n + 1) } else { language(&a.lang) };
            QualityOption { id: a.index.to_string(), label: joined(&[name, a.title.clone(), channels(a.channels)]), locked: false }
        })
        .collect()
}

/// The language told between a file's name and its extension, as in `film.zh.srt`.
fn told_language(tail: &str) -> &'static str {
    let t = tail.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if any(&["cht", "tc", "big5", "hant", "繁"]) {
        "zh-Hant"
    } else if any(&["chs", "sc", "zh", "chi", "gb", "hans", "简", "中"]) {
        "zh-Hans"
    } else if any(&["jp", "ja", "日"]) {
        "ja"
    } else if any(&["en", "英"]) {
        "en"
    } else {
        ""
    }
}

fn subtitle_tracks(file: &Path, p: Option<&Probe>) -> Vec<SubtitleTrack> {
    let mut out: Vec<SubtitleTrack> = Vec::new();
    let mut add = |lang: String, label: String, format: &str, url: String| {
        let count = out.iter().filter(|s| s.lang == lang || s.lang.starts_with(&format!("{lang}#"))).count();
        let lang = if count == 0 { lang } else { format!("{lang}#{}", count + 1) };
        out.push(SubtitleTrack { lang, label, format: format.to_string(), url: Some(url), content: None });
    };
    let stem = title(file);
    for sub in entries(file.parent().unwrap_or(Path::new("/"))).iter().filter(|s| has_extension(s, SUBTITLES)) {
        let name = title(sub);
        let Some(tail) = name.strip_prefix(&stem).filter(|t| t.is_empty() || !t.starts_with(|c: char| c.is_ascii_digit())) else { continue };
        let kind = sub.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
        let lang = told_language(tail);
        let said = if lang.is_empty() { tail.trim_matches(['.', ' ', '-', '_']).to_string() } else { language(lang) };
        add(if lang.is_empty() { "zh".into() } else { lang.into() }, joined(&[if said.is_empty() { "外挂字幕".into() } else { said }, kind]), "file", sub.to_string_lossy().to_string());
    }
    for (n, s) in p.into_iter().flat_map(|p| p.of("subtitle")).filter(|s| TEXTS.contains(&s.codec.as_str())).enumerate() {
        let known = !s.lang.is_empty() && s.lang != "und";
        let name = if known { language(&s.lang) } else { format!("内嵌字幕 {}", n + 1) };
        let lang = match s.lang.as_str() {
            "chi" | "zho" => "zh".to_string(),
            _ if known => s.lang.clone(),
            _ => "und".to_string(),
        };
        add(lang, joined(&[name, s.title.clone()]), "stream", format!("{}#stream={}", file.to_string_lossy(), s.index));
    }
    out
}

impl LocalProvider {
    pub fn new(auth: Arc<LocalAuthStore>) -> Self {
        Self { auth, thumbs: std::env::temp_dir().join("fluxplay-thumbs"), probes: Mutex::default(), cues: Mutex::default() }
    }

    pub fn folders(&self) -> Vec<String> {
        self.auth.get_setting(FOLDERS).and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default()
    }

    fn keep(&self, folders: &[String]) -> FluxResult<Vec<String>> {
        let json = serde_json::to_string(folders).map_err(|e| FluxError::Internal(e.to_string()))?;
        self.auth.set_setting(FOLDERS, &json)?;
        Ok(folders.to_vec())
    }

    pub fn add_folder(&self, path: &str) -> FluxResult<Vec<String>> {
        let path = path.trim_end_matches('/');
        if !Path::new(path).is_dir() {
            return Err(FluxError::NotFound("找不到这个文件夹".to_string()));
        }
        let mut all = self.folders();
        if !all.iter().any(|f| f == path) {
            all.push(path.to_string());
        }
        self.keep(&all)
    }

    /// Takes a folder off the list; its files stay.
    pub fn remove_folder(&self, path: &str) -> FluxResult<Vec<String>> {
        let all: Vec<String> = self.folders().into_iter().filter(|f| f != path).collect();
        self.keep(&all)
    }

    async fn probe(&self, file: &Path) -> Option<Probe> {
        let (_, changed) = size_and_time(file);
        let known = self.probes.lock().ok()?.get(file).filter(|(t, _)| *t == changed).map(|(_, p)| p.clone());
        if known.is_some() {
            return known;
        }
        let p = probe::probe(file).await.ok()?;
        self.probes.lock().ok()?.insert(file.to_path_buf(), (changed, p.clone()));
        Some(p)
    }

    /// A picture out of the file, kept until the system clears its temporary files.
    async fn thumb(&self, file: &Path, secs: f64) -> Option<String> {
        use md5::{Digest, Md5};
        let (bytes, changed) = size_and_time(file);
        let name: String = Md5::digest(format!("{}|{bytes}|{changed}", file.display())).iter().map(|b| format!("{b:02x}")).collect();
        let to = self.thumbs.join(format!("{name}.jpg"));
        if !to.exists() {
            std::fs::create_dir_all(&self.thumbs).ok()?;
            let at = format!("{:.1}", (secs * 0.15).min(300.0));
            let (from, out) = (file.to_string_lossy(), to.to_string_lossy());
            let args = ["-v", "error", "-y", "-ss", &at, "-i", &from, "-frames:v", "1", "-vf", "scale=640:-2", "-q:v", "4", &out];
            probe::run_tool("ffmpeg", &args, Duration::from_secs(15)).await.ok()?;
        }
        to.exists().then(|| file_url(&to))
    }

    async fn item(&self, f: &Found) -> MediaItem {
        let first = f.videos.first().unwrap_or(&f.path);
        let p = if has_ffmpeg() { self.probe(first).await } else { None };
        let secs = p.as_ref().map_or(0.0, |p| p.secs);
        let dir = if f.videos.is_empty() { None } else { Some(&f.path) };
        let poster = dir.and_then(|d| POSTERS.iter().map(|n| d.join(n)).find(|p| p.is_file())).map(|p| file_url(&p));
        let cover_url = match poster {
            Some(p) => p,
            None if p.as_ref().is_some_and(|p| p.video().is_some()) => self.thumb(first, secs).await.unwrap_or_default(),
            None => String::new(),
        };
        MediaItem {
            id: f.path.to_string_lossy().to_string(),
            platform: PlatformId::Local,
            title: title(&f.path),
            author: f.path.parent().map(title).unwrap_or_default(),
            author_id: String::new(),
            cover_url,
            duration_secs: if f.videos.is_empty() { secs as u64 } else { 0 },
            like_count: 0,
            comment_count: 0,
            tags: vec![],
            episode_count: (!f.videos.is_empty()).then_some(f.videos.len() as u32),
        }
    }

    async fn page(&self, mut all: Vec<Found>, filters: &Filters, cursor: Option<String>, count: u32) -> FeedPage {
        match chosen(filters, "sort", "new") {
            "name" => all.sort_by_key(|f| natural(&f.path)),
            "big" => all.sort_by_key(|f| Reverse(f.bytes)),
            _ => all.sort_by_key(|f| Reverse(f.changed)),
        }
        let from: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let to = (from + count.max(1) as usize).min(all.len());
        let mut items = Vec::new();
        // A few at a time: each starts FFmpeg twice.
        for some in all.get(from..to).unwrap_or_default().chunks(6) {
            items.extend(join_all(some.iter().map(|f| self.item(f))).await);
        }
        let has_more = to < all.len();
        FeedPage { items, next_cursor: has_more.then(|| to.to_string()), has_more }
    }

    async fn all(&self, channel: Option<String>) -> FluxResult<Vec<Found>> {
        let roots = channel.map_or_else(|| self.folders(), |c| vec![c]);
        let missing: Vec<String> = roots.iter().filter(|r| !Path::new(r).is_dir()).cloned().collect();
        let look = move || {
            let mut out = Vec::new();
            roots.iter().for_each(|r| scan(Path::new(r), DEPTH, true, &mut out));
            let mut seen = std::collections::HashSet::new();
            out.retain(|f| seen.insert(f.path.clone()));
            out
        };
        let found = tokio::task::spawn_blocking(look).await.map_err(|e| FluxError::Internal(e.to_string()))?;
        if found.is_empty() && !missing.is_empty() {
            return Err(FluxError::NotFound(format!("找不到文件夹 {}，它可能被移走了，或者硬盘没有接上", missing.join("、"))));
        }
        Ok(found)
    }

    /// Opens a video file, as one of its folder's episodes where that is one of a series, or a folder of videos.
    pub async fn open(&self, path: &str) -> FluxResult<Opened> {
        let path = PathBuf::from(path);
        if path.is_dir() {
            let videos = videos_in(&path);
            if videos.is_empty() {
                return Err(FluxError::NotFound("这个文件夹里没有视频".to_string()));
            }
            return Ok(Opened { item: self.item(&found(path, videos)).await, episode: String::new() });
        }
        if !path.is_file() {
            return Err(FluxError::NotFound("找不到这个文件，它可能被移走或删除了".to_string()));
        }
        if !has_extension(&path, VIDEOS) {
            return Err(FluxError::InvalidArgument("这不是能播放的视频文件".to_string()));
        }
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let folders = self.folders();
        let root = folders.iter().any(|f| Path::new(f) == dir);
        let inside = folders.iter().any(|f| dir.starts_with(f));
        let videos = videos_in(&dir);
        if inside && !root && videos.len() > 1 {
            return Ok(Opened { item: self.item(&found(dir, videos)).await, episode: path.to_string_lossy().to_string() });
        }
        Ok(Opened { item: self.item(&found(path, vec![])).await, episode: String::new() })
    }

    /// The file an item or episode stands for.
    fn file(id: &str) -> FluxResult<PathBuf> {
        let path = PathBuf::from(id);
        let file = if path.is_dir() { videos_in(&path).into_iter().next() } else { Some(path) };
        file.filter(|f| f.is_file()).ok_or_else(|| FluxError::NotFound("找不到这个文件，它可能被移走了，或者硬盘没有接上".to_string()))
    }

    pub async fn plan(&self, req: &PlaybackRequest) -> FluxResult<LocalPlay> {
        let file = Self::file(req.episode_id.as_deref().unwrap_or(&req.item_id))?;
        let probe = if has_ffmpeg() { self.probe(&file).await } else { None };
        if probe.is_none() && !has_extension(&file, &["mp4", "m4v", "mov"]) {
            let why = if has_ffmpeg() { "这个文件读不出来，可能已经损坏".to_string() } else { format!("播放这种格式要先安装 ffmpeg（{GET_FFMPEG}）") };
            return Err(FluxError::InvalidArgument(why));
        }
        let sounds = probe.as_ref().map(sounds).unwrap_or_default();
        let audio = req.quality.as_ref().filter(|q| sounds.iter().any(|s| s.id == **q)).and_then(|q| q.parse().ok());
        let playing = audio.map(|a: usize| a.to_string());
        let label = sounds.iter().find(|s| playing.as_ref().is_none_or(|p| s.id == *p)).map(|s| s.label.clone()).unwrap_or_default();
        let subtitles = subtitle_tracks(&file, probe.as_ref());
        Ok(LocalPlay { file, probe, audio, sounds, subtitles, label })
    }

    /// The cues of a subtitle of `plan`, or of a file the user chose.
    pub async fn subtitle(&self, address: &str) -> FluxResult<Vec<Cue>> {
        if let Some(known) = self.cues.lock().ok().and_then(|c| c.get(address).cloned()) {
            return Ok(known);
        }
        let cues = match address.rsplit_once("#stream=") {
            Some((file, stream)) => {
                let map = format!("0:{stream}");
                let args = ["-v", "error", "-i", file, "-map", &map, "-f", "webvtt", "-"];
                // It has to go through the whole file.
                let out = probe::run_tool("ffmpeg", &args, Duration::from_secs(180)).await?;
                subtitles::parse(&String::from_utf8_lossy(&out))
            }
            None => {
                let bytes = std::fs::read(address).map_err(|e| FluxError::NotFound(format!("字幕文件读不出来：{e}")))?;
                subtitles::parse(&subtitles::decode(&bytes))
            }
        };
        if cues.is_empty() {
            return Err(FluxError::ParseError("这个字幕里没有内容".to_string()));
        }
        if let Ok(mut known) = self.cues.lock() {
            if known.len() > 16 {
                known.clear();
            }
            // A file on its own may be edited; what is inside a video stays.
            if address.contains("#stream=") {
                known.insert(address.to_string(), cues.clone());
            }
        }
        Ok(cues)
    }
}

pub fn file_url(path: &Path) -> String {
    url::Url::from_file_path(path).map(String::from).unwrap_or_default()
}

fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / f64::from(1 << 20);
    if mb >= 1024.0 { format!("{:.2} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

#[async_trait]
impl MediaProvider for LocalProvider {
    fn id(&self) -> PlatformId {
        PlatformId::Local
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities { supports_feed: true, supports_search: true, supports_episodes: true, supports_danmaku: true, supports_subtitles: true, ..Default::default() }
    }

    /// `channel` is one of the folders; without it, all of them.
    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let all = self.all(req.channel).await?;
        Ok(self.page(all, &req.filters, req.cursor, req.count).await)
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let words: Vec<String> = req.query.to_lowercase().split_whitespace().map(String::from).collect();
        let mut hits = Vec::new();
        for f in self.all(None).await? {
            let says = |p: &Path| {
                let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                words.iter().all(|w| name.contains(w))
            };
            if says(&f.path) {
                hits.push(f);
            } else {
                // Single episodes by their own names.
                hits.extend(f.videos.iter().filter(|v| says(v)).map(|v| found(v.clone(), vec![])));
            }
        }
        Ok(self.page(hits, &req.filters, req.cursor, req.count).await)
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let path = PathBuf::from(item_id);
        let videos = if path.is_dir() { videos_in(&path) } else { vec![] };
        let f = found(path, videos);
        let item = self.item(&f).await;
        let first = f.videos.first().unwrap_or(&f.path);
        let mut lines = Vec::new();
        if let Some(p) = self.probe(first).await {
            let picture = p.video().map(|v| format!("{}×{} {}", v.width, v.height, v.codec.to_uppercase())).unwrap_or_default();
            let sound = p.of("audio").next().map(|a| a.codec.to_uppercase()).unwrap_or_default();
            let count = |kind: &str, name: &str| match p.of(kind).count() {
                0 | 1 => String::new(),
                n => format!("{n} 条{name}"),
            };
            lines.push(joined(&[picture, sound, count("audio", "音轨"), count("subtitle", "字幕"), size_text(f.bytes)]));
        }
        lines.push(f.path.to_string_lossy().to_string());
        Ok(MediaDetail { item, description: lines.join("\n"), publish_time: None, chapters: vec![], extra: HashMap::new() })
    }

    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        let path = PathBuf::from(series_id);
        if !path.is_dir() {
            return Ok(vec![]);
        }
        let episode = |(n, v): (usize, &PathBuf)| EpisodeItem { id: v.to_string_lossy().to_string(), index: n as u32 + 1, title: title(v), duration_secs: 0, is_free: true };
        Ok(videos_in(&path).iter().enumerate().map(episode).collect())
    }

    async fn resolve_playback(&self, _req: PlaybackRequest) -> FluxResult<PlayableSource> {
        Err(FluxError::InvalidArgument("这已经是电脑里的文件".to_string()))
    }

    async fn fetch_comments(&self, _item_id: &str, _cursor: Option<String>) -> FluxResult<CommentPage> {
        Ok(CommentPage { items: vec![], next_cursor: None, has_more: false })
    }

    /// Those of a file of the same name, as downloaders of 哔哩哔哩 save them.
    async fn fetch_danmaku(&self, item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        let file = Self::file(item_id)?;
        let beside = [file.with_extension("xml"), file.with_extension("danmaku.xml")];
        let xml = beside.iter().find_map(|p| std::fs::read(p).ok()).unwrap_or_default();
        Ok(parse_bili_danmaku_xml(&subtitles::decode(&xml)))
    }

    async fn list_filters(&self, _scope: &str) -> FluxResult<Vec<FilterGroup>> {
        Ok(vec![FilterGroup::new("sort", "排序", [("new", "最近更新"), ("name", "名称"), ("big", "最大")])])
    }
}

/// Clears away old thumbnails of files that changed or went.
pub fn clear_old_thumbs() {
    let old = Duration::from_secs(60 * 86400);
    for f in std::fs::read_dir(std::env::temp_dir().join("fluxplay-thumbs")).into_iter().flatten().flatten() {
        let time = f.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::now());
        if time.elapsed().is_ok_and(|e| e > old) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }

    #[tokio::test]
    async fn folders_of_episodes_are_one_item() {
        let root = std::env::temp_dir().join(format!("flux_local_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for f in ["电影.mp4", "剧/第10集.mkv", "剧/第2集.mkv", "剧/第2集.zh.srt", "剧/第2集.en.ass", "剧/第2集2.srt", "单/片.avi", "单/说明.txt", ".藏/a.mp4", "剧/第2集.xml"] {
            touch(&root.join(f));
        }
        std::fs::write(root.join("剧/第2集.xml"), r#"<i><d p="1.5,1,25,16777215,0,0,0,0">来了</d></i>"#).unwrap();
        let local = LocalProvider::new(Arc::new(LocalAuthStore::in_memory()));
        let id = root.to_string_lossy().to_string();
        assert!(local.add_folder("/nowhere").is_err());
        assert_eq!(local.add_folder(&format!("{id}/")).unwrap(), vec![id.clone()]);
        let filters = Filters::from([("sort".to_string(), "name".to_string())]);
        let page = local.fetch_feed(FeedRequest { filters, count: 24, ..Default::default() }).await.unwrap();
        let told: Vec<_> = page.items.iter().map(|i| (i.title.as_str(), i.episode_count)).collect();
        assert_eq!(told.len(), 3);
        assert!(told.contains(&("剧", Some(2))) && told.contains(&("片", None)) && told.contains(&("电影", None)));

        let show = root.join("剧").to_string_lossy().to_string();
        let episodes = local.list_episodes(&show).await.unwrap();
        assert_eq!(episodes.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["第2集", "第10集"]);
        assert_eq!(local.fetch_danmaku(&show).await.unwrap()[0].time_ms, 1500);
        let subs = subtitle_tracks(&root.join("剧/第2集.mkv"), None);
        assert_eq!(subs.iter().map(|s| (s.lang.as_str(), s.label.as_str())).collect::<Vec<_>>(), [("en", "英语 · ASS"), ("zh-Hans", "中文 · SRT")]);

        let opened = local.open(&episodes[1].id).await.unwrap();
        assert_eq!((opened.item.id.as_str(), opened.episode.as_str()), (show.as_str(), episodes[1].id.as_str()));
        assert!(local.open(&root.join("单/说明.txt").to_string_lossy()).await.is_err());
        let hits = local.search(SearchRequest { query: "第10".into(), count: 9, ..Default::default() }).await.unwrap();
        assert_eq!(hits.items.len(), 1);
        // What a folder that went away held is not simply gone: with nothing else to show, it is told.
        let gone = [root.join("空"), root.join("走了")].map(|d| { std::fs::create_dir_all(&d).unwrap(); d.to_string_lossy().to_string() });
        let other = LocalProvider::new(Arc::new(LocalAuthStore::in_memory()));
        gone.iter().for_each(|d| { other.add_folder(d).unwrap(); });
        assert!(other.fetch_feed(FeedRequest { count: 9, ..Default::default() }).await.unwrap().items.is_empty());
        std::fs::remove_dir(&gone[1]).unwrap();
        assert!(other.fetch_feed(FeedRequest { count: 9, ..Default::default() }).await.unwrap_err().to_string().contains("走了"));
        assert!(local.remove_folder(&id).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
