//! Advanced media utilities: AniSkip intro/outro detection, online subtitle search,
//! URL TTFT probing, Rule Playground (CSS/Regex/JSON), FFmpeg GIF/MP4 clip export,
//! LRU cache management, system diagnostics, generic JSON POST (AniList, Simkl),
//! and local library metadata scraping.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use flux_core::{FluxError, FluxResult, RoutePolicy, SearchRequest, Filters};
use flux_net::{NetworkRouter, RequestOptions};
use regex::Regex;
use scraper::{Html, Selector};
use serde::Serialize;
use serde_json::{Value, json};

use crate::Core;

#[derive(Debug, Clone, Serialize)]
pub struct SkipSegment {
    pub skip_type: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OnlineSubtitle {
    pub title: String,
    pub lang: String,
    pub format: String,
    pub url: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubtitleCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProbeResult {
    pub ok: bool,
    pub ms: u64,
    pub status: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleTestResult {
    pub ok: bool,
    pub count: usize,
    pub matches: Vec<String>,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheCategory {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub files: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheStats {
    pub total_bytes: u64,
    pub total_files: usize,
    pub categories: Vec<CacheCategory>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticItem {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScrapedMeta {
    pub query: String,
    pub title: String,
    pub cover_url: String,
    pub summary: String,
    pub bangumi_id: String,
}

/// The anime of exactly this name among what a search found: the nearest one is often another, or
/// another season, whose openings are elsewhere.
fn same_named(found: &Value, title: &str) -> Option<u64> {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let wanted = plain(title);
    found.get("data")?.as_array()?.iter().find_map(|a| {
        let told = ["title", "title_english", "title_japanese"].iter().filter_map(|k| a.get(*k)?.as_str());
        let more = a.get("title_synonyms").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        told.chain(more).any(|t| plain(t) == wanted).then(|| a.get("mal_id")?.as_u64()).flatten()
    })
}

/// Resolves MAL ID via Jikan and fetches OP/ED skip intervals from AniSkip.
pub async fn fetch_skip_times(router: &NetworkRouter, title: &str, episode: u32) -> FluxResult<Vec<SkipSegment>> {
    let clean = title.trim();
    if clean.is_empty() || episode == 0 {
        return Ok(vec![]);
    }
    let q: String = url::form_urlencoded::byte_serialize(clean.as_bytes()).collect();
    let jikan_url = format!("https://api.jikan.moe/v4/anime?q={q}&limit=8");
    let opts = RequestOptions {
        headers: HashMap::new(),
        timeout: Duration::from_secs(8),
        max_retries: 0,
    };
    let jikan_body = router.get_text(RoutePolicy::Proxy, &jikan_url, &opts).await?;
    let jikan_json: Value = serde_json::from_str(&jikan_body)
        .map_err(|e| FluxError::ParseError(format!("Jikan 解析失败：{e}")))?;
    let Some(mal_id) = same_named(&jikan_json, clean) else {
        return Ok(vec![]);
    };
    let skip_url = format!(
        "https://api.aniskip.com/v2/skip-times/{mal_id}/{episode}?types=op&types=ed&episodeLength=0"
    );
    let Ok(skip_body) = router.get_text(RoutePolicy::Proxy, &skip_url, &opts).await else {
        return Ok(vec![]);
    };
    let Ok(skip_json) = serde_json::from_str::<Value>(&skip_body) else {
        return Ok(vec![]);
    };
    let mut out = Vec::new();
    if let Some(arr) = skip_json.get("results").and_then(Value::as_array) {
        for item in arr {
            let kind = item.get("skipType").and_then(Value::as_str).unwrap_or_default();
            let start = item.pointer("/interval/startTime").and_then(Value::as_f64).unwrap_or(0.0);
            let end = item.pointer("/interval/endTime").and_then(Value::as_f64).unwrap_or(0.0);
            if end > start {
                out.push(SkipSegment {
                    skip_type: kind.to_string(),
                    start,
                    end,
                });
            }
        }
    }
    Ok(out)
}

/// Searches public subtitle indices (OpenSubtitles REST + SubHD/Zimuku fallback).
pub async fn search_online_subtitles(router: &NetworkRouter, query: &str) -> FluxResult<Vec<OnlineSubtitle>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(vec![]);
    }
    let encoded: String = url::form_urlencoded::byte_serialize(q.as_bytes()).collect();
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay v1.0".into());
    let opts = RequestOptions {
        headers,
        timeout: Duration::from_secs(10),
        max_retries: 0,
    };
    let mut results = Vec::new();

    // 1. OpenSubtitles legacy REST search (public, no key required for basic search)
    let os_url = format!("https://rest.opensubtitles.org/search/query-{encoded}");
    if let Ok(text) = router.get_text(RoutePolicy::Proxy, &os_url, &opts).await {
        if let Ok(arr) = serde_json::from_str::<Vec<Value>>(&text) {
            for item in arr.into_iter().take(12) {
                let title = item.get("SubFileName").and_then(Value::as_str).unwrap_or_default();
                let lang = item.get("LanguageName").and_then(Value::as_str).unwrap_or("Unknown");
                let format = item.get("SubFormat").and_then(Value::as_str).unwrap_or("srt");
                let dl = item.get("SubDownloadLink").and_then(Value::as_str).unwrap_or_default();
                // OpenSubtitles .gz link can be converted to plain UTF-8 by stripping .gz or using SubDownloadLink
                let plain = dl.trim_end_matches(".gz").to_string();
                if !title.is_empty() && !plain.is_empty() {
                    results.push(OnlineSubtitle {
                        title: title.to_string(),
                        lang: lang.to_string(),
                        format: format.to_string(),
                        url: plain,
                        source: "OpenSubtitles".into(),
                    });
                }
            }
        }
    }
    Ok(results)
}

/// Downloads an SRT/VTT/ASS subtitle from URL and parses it into cues.
pub async fn download_online_subtitle(router: &NetworkRouter, url: &str) -> FluxResult<Vec<SubtitleCue>> {
    let opts = RequestOptions {
        headers: HashMap::new(),
        timeout: Duration::from_secs(15),
        max_retries: 1,
    };
    let text = router.get_text(RoutePolicy::Proxy, url, &opts).await?;
    Ok(parse_subtitle_text(&text))
}

pub fn parse_subtitle_text(raw: &str) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    // ASS / SSA dialogue lines
    if normalized.contains("[Events]") && normalized.contains("Dialogue:") {
        for line in normalized.lines() {
            if let Some(rest) = line.strip_prefix("Dialogue:") {
                let parts: Vec<&str> = rest.splitn(10, ',').collect();
                if parts.len() == 10 {
                    let start = parse_ts_ms(parts[1].trim());
                    let end = parse_ts_ms(parts[2].trim());
                    let text = strip_ass_tags(parts[9].trim());
                    if !text.is_empty() && end >= start {
                        cues.push(SubtitleCue { start_ms: start, end_ms: end, text });
                    }
                }
            }
        }
        return cues;
    }
    // SRT / WebVTT blocks
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        let Some(arrow_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let Some((s_str, e_str)) = lines[arrow_idx].split_once("-->") else {
            continue;
        };
        let start = parse_ts_ms(s_str.trim());
        let end = parse_ts_ms(e_str.split_whitespace().next().unwrap_or_default());
        let text = lines[arrow_idx + 1..].join("\n");
        if !text.is_empty() && end >= start {
            cues.push(SubtitleCue { start_ms: start, end_ms: end, text });
        }
    }
    cues
}

fn parse_ts_ms(ts: &str) -> u64 {
    let clean = ts.replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    let (h, m, s) = match parts.len() {
        3 => (
            parts[0].parse::<u64>().unwrap_or(0),
            parts[1].parse::<u64>().unwrap_or(0),
            parts[2].parse::<f64>().unwrap_or(0.0),
        ),
        2 => (
            0,
            parts[0].parse::<u64>().unwrap_or(0),
            parts[1].parse::<f64>().unwrap_or(0.0),
        ),
        _ => return 0,
    };
    (h * 3600 + m * 60) * 1000 + (s * 1000.0).round() as u64
}

fn strip_ass_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_brace = false;
    for ch in s.chars() {
        match ch {
            '{' => in_brace = true,
            '}' => in_brace = false,
            _ if !in_brace => out.push(ch),
            _ => {}
        }
    }
    out.replace("\\N", "\n").replace("\\n", "\n")
}

/// Measures HTTP TTFT latency in milliseconds.
pub async fn probe_url_ttft(router: &NetworkRouter, url: &str) -> ProbeResult {
    let t0 = Instant::now();
    let headers = HashMap::new();
    match router
        .get_bytes_range(RoutePolicy::Direct, url, 0, Some(64), &headers, Duration::from_secs(4))
        .await
    {
        Ok(resp) => ProbeResult {
            ok: resp.status < 400,
            ms: t0.elapsed().as_millis() as u64,
            status: resp.status,
        },
        Err(_) => ProbeResult {
            ok: false,
            ms: t0.elapsed().as_millis() as u64,
            status: 0,
        },
    }
}

/// Visual Rule Playground: tests CSS selector, Regex, or JSON dot-path against a live URL.
pub async fn test_rule_selector(
    router: &NetworkRouter,
    url: &str,
    mode: &str,
    expr: &str,
) -> FluxResult<RuleTestResult> {
    let opts = RequestOptions {
        headers: HashMap::new(),
        timeout: Duration::from_secs(12),
        max_retries: 0,
    };
    let body = router.get_text(RoutePolicy::Direct, url.trim(), &opts).await?;
    let preview: String = body.chars().take(600).collect();
    let expr = expr.trim();
    if expr.is_empty() {
        return Ok(RuleTestResult { ok: true, count: 0, matches: vec![], preview });
    }

    let matches = match mode {
        "css" => {
            let doc = Html::parse_document(&body);
            let sel = Selector::parse(expr)
                .map_err(|e| FluxError::InvalidArgument(format!("CSS 选择器语法错误：{e:?}")))?;
            doc.select(&sel)
                .take(40)
                .map(|el| {
                    let txt = el.text().collect::<Vec<_>>().join(" ").trim().to_string();
                    let href = el.value().attr("href").or_else(|| el.value().attr("src"));
                    match (txt.is_empty(), href) {
                        (false, Some(h)) => format!("{txt}  →  {h}"),
                        (true, Some(h)) => h.to_string(),
                        _ => txt,
                    }
                })
                .filter(|s| !s.is_empty())
                .collect()
        }
        "regex" => {
            let re = Regex::new(expr)
                .map_err(|e| FluxError::InvalidArgument(format!("正则表达式语法错误：{e}")))?;
            re.captures_iter(&body)
                .take(40)
                .map(|cap| {
                    cap.get(1)
                        .or_else(|| cap.get(0))
                        .map(|m| m.as_str().trim().to_string())
                        .unwrap_or_default()
                })
                .filter(|s| !s.is_empty())
                .collect()
        }
        "json" => {
            let val: Value = serde_json::from_str(&body)
                .map_err(|e| FluxError::ParseError(format!("响应不是有效 JSON：{e}")))?;
            let segs: Vec<&str> = expr.split('.').filter(|s| !s.is_empty()).collect();
            let mut out = Vec::new();
            collect_json_path(&val, &segs, &mut out);
            out.truncate(40);
            out
        }
        _ => return Err(FluxError::InvalidArgument(format!("不支持的模式：{mode}"))),
    };

    Ok(RuleTestResult {
        ok: !matches.is_empty(),
        count: matches.len(),
        matches,
        preview,
    })
}

fn collect_json_path(val: &Value, segs: &[&str], out: &mut Vec<String>) {
    if out.len() >= 40 {
        return;
    }
    if segs.is_empty() {
        match val {
            Value::String(s) => out.push(s.clone()),
            Value::Number(n) => out.push(n.to_string()),
            Value::Bool(b) => out.push(b.to_string()),
            _ => out.push(val.to_string()),
        }
        return;
    }
    let head = segs[0];
    let rest = &segs[1..];
    if head == "*" {
        if let Some(arr) = val.as_array() {
            for item in arr {
                collect_json_path(item, rest, out);
            }
        }
    } else if let Ok(idx) = head.parse::<usize>() {
        if let Some(item) = val.get(idx) {
            collect_json_path(item, rest, out);
        }
    } else if let Some(item) = val.get(head) {
        collect_json_path(item, rest, out);
    }
}

/// What ffmpeg opens for an address the player plays: the file itself for `file:`, whose address
/// has its spaces and Chinese characters written out.
fn input_of(url: &str) -> FluxResult<String> {
    match url::Url::parse(url) {
        Ok(u) if u.scheme() == "file" => {
            let path = u.to_file_path().map_err(|()| FluxError::InvalidArgument("文件地址不对".into()))?;
            Ok(path.to_string_lossy().into_owned())
        }
        Ok(u) if matches!(u.scheme(), "http" | "https") => Ok(url.to_string()),
        _ => Err(FluxError::InvalidArgument("这个视频不能导出".into())),
    }
}

/// Runs ffmpeg to write `out`; what is left of a try that failed goes.
async fn write_with_ffmpeg(args: &[String], out: &Path, limit: Duration) -> FluxResult<String> {
    let file = out.to_string_lossy().into_owned();
    let mut all: Vec<&str> = vec!["-v", "error", "-y"];
    all.extend(args.iter().map(String::as_str));
    all.push(&file);
    let done = flux_stream::probe::run_tool("ffmpeg", &all, limit).await;
    if done.is_ok() && std::fs::metadata(out).is_ok_and(|m| m.len() > 0) {
        return Ok(file);
    }
    let _ = std::fs::remove_file(out);
    done.and(Err(FluxError::ParseError("这里没有可以导出的画面".into())))
}

fn stamp() -> u128 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

fn file_name_of(title: &str) -> String {
    let safe: String = title
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(48)
        .collect();
    if safe.is_empty() { "fluxplay".into() } else { safe }
}

/// Exports a short GIF (12 frames a second, 480 wide) or MP4 of what plays at `url`.
pub async fn export_clip(
    download_dir: &Path,
    url: &str,
    start_sec: f64,
    duration_sec: f64,
    format: &str,
    name: &str,
) -> FluxResult<String> {
    let input = input_of(url)?;
    let is_gif = format.eq_ignore_ascii_case("gif");
    let dir = download_dir.join("剪辑");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| FluxError::Internal(format!("创建剪辑目录失败：{e}")))?;
    let out = dir.join(format!("{}_{}.{}", file_name_of(name), stamp(), if is_gif { "gif" } else { "mp4" }));
    let mut args: Vec<String> = ["-ss", &format!("{:.2}", start_sec.max(0.0)), "-t", &format!("{:.2}", duration_sec.clamp(1.0, 30.0)), "-i", &input]
        .map(str::to_string)
        .to_vec();
    let how: &[&str] = if is_gif {
        &["-vf", "fps=12,scale=480:-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse", "-loop", "0"]
    } else {
        &["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p", "-c:a", "aac", "-movflags", "+faststart"]
    };
    args.extend(how.iter().map(|a| a.to_string()));
    write_with_ffmpeg(&args, &out, Duration::from_secs(180)).await
}

fn scan_dir(path: &Path) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut files = 0usize;
    let Ok(rd) = std::fs::read_dir(path) else {
        return (0, 0);
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let (b, f) = scan_dir(&p);
            bytes += b;
            files += f;
        } else if let Ok(meta) = entry.metadata() {
            bytes += meta.len();
            files += 1;
        }
    }
    (bytes, files)
}

/// What waits to be played, and what the user keeps of what they saw.
pub fn cache_stats(core: &Core) -> CacheStats {
    let tmp = std::env::temp_dir();
    let waits = core.streams.cache_use();
    let own = |name: &str| {
        let path = core.downloads.download_dir().join(name);
        let (bytes, files) = scan_dir(&path);
        (path, bytes, files)
    };
    let all = [
        ("BT 临时缓存", (tmp.join("fluxplay-bt-*"), waits.bt_bytes, waits.bt_files)),
        ("转封装临时缓存", (tmp.join("fluxplay-segments"), waits.segment_bytes, waits.segment_files)),
        ("截图", own("截图")),
        ("剪辑 / GIF", own("剪辑")),
        ("学习卡片媒体", own("学习卡片")),
    ];
    let categories: Vec<CacheCategory> = all
        .into_iter()
        .map(|(name, (path, bytes, files))| CacheCategory { name: name.to_string(), path: path.to_string_lossy().to_string(), bytes, files })
        .collect();
    CacheStats { total_bytes: categories.iter().map(|c| c.bytes).sum(), total_files: categories.iter().map(|c| c.files).sum(), categories }
}

/// Clears what nothing plays from, the oldest first, until no more than `max_mb` MB of it are left.
pub async fn clear_cache_lru(core: &Core, max_mb: u64) -> Value {
    let (freed, removed) = core.streams.clear_cache(max_mb.saturating_mul(1024 * 1024)).await;
    let left = core.streams.cache_use();
    json!({ "freed_bytes": freed, "remaining_bytes": left.bt_bytes + left.segment_bytes, "removed_files": removed })
}

/// Runs comprehensive health checks across FFmpeg, LAN Web, AI Key, Storage, and Network.
pub async fn run_diagnostics(core: &Core) -> Vec<DiagnosticItem> {
    let mut out = Vec::new();

    // 1. FFmpeg
    match flux_stream::probe::run_tool("ffmpeg", &["-version"], Duration::from_secs(10)).await {
        Ok(res) => {
            let first = String::from_utf8_lossy(&res)
                .lines()
                .next()
                .unwrap_or("ffmpeg ok")
                .to_string();
            out.push(DiagnosticItem { name: "FFmpeg 媒体引擎".into(), ok: true, detail: first });
        }
        _ => {
            out.push(DiagnosticItem {
                name: "FFmpeg 媒体引擎".into(),
                ok: false,
                detail: "未检测到 ffmpeg（MKV 直播转封装、截图、GIF 剪辑与学习切片需要安装 ffmpeg）".into(),
            });
        }
    }

    // 2. Downloads directory writable
    let dl = core.downloads.download_dir();
    let writable = std::fs::create_dir_all(&dl).is_ok();
    out.push(DiagnosticItem {
        name: "下载与缓存目录".into(),
        ok: writable,
        detail: dl.to_string_lossy().to_string(),
    });

    // 3. LAN Web status
    let lan = core.lan_web.status();
    out.push(DiagnosticItem {
        name: "局域网 Web / 手机 PWA".into(),
        ok: lan.running,
        detail: if lan.running { format!("运行中：{}", lan.url) } else { "未启动".into() },
    });

    // 4. AI Key
    let ai_base = crate::study::ui_setting(&core.auth, "ai_base_url");
    let ai_key = crate::study::ui_setting(&core.auth, "ai_api_key");
    let ai_ok = !ai_key.trim().is_empty() || ai_base.contains("127.0.0.1") || ai_base.contains("localhost");
    out.push(DiagnosticItem {
        name: "AI 外语学习与总结".into(),
        ok: ai_ok,
        detail: if ai_ok {
            format!("已配置（{}）", if ai_base.is_empty() { "DeepSeek 默认" } else { &ai_base })
        } else {
            "未配置 API Key（可在 设置 → AI 外语学习 中填写）".into()
        },
    });

    // 5. Third-party rules count
    let rules = core.providers.mytv().rules().list();
    let active = rules.iter().filter(|r| !r.off).count();
    out.push(DiagnosticItem {
        name: "第三方片源规则".into(),
        ok: active > 0,
        detail: format!("已启用 {active} / 共 {} 个规则", rules.len()),
    });

    out
}

/// Posts JSON, for AniList and Simkl; an answer that refuses is an error.
pub async fn http_post_json(
    router: &NetworkRouter,
    url: &str,
    body: &str,
    headers_json: &str,
) -> FluxResult<String> {
    let mut headers = HashMap::new();
    if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(headers_json) {
        headers.extend(map);
    }
    let opts = RequestOptions {
        headers,
        timeout: Duration::from_secs(15),
        max_retries: 0,
    };
    let resp = router
        .post_bytes(
            RoutePolicy::Proxy,
            url,
            "application/json",
            body.as_bytes().to_vec(),
            &opts,
        )
        .await?;
    let text = String::from_utf8_lossy(&resp.body).to_string();
    if resp.status >= 400 {
        let told: Value = serde_json::from_str(&text).unwrap_or_default();
        let why = ["/errors/0/message", "/message", "/error"].iter().find_map(|p| told.pointer(p)?.as_str().filter(|s| !s.is_empty()));
        return Err(FluxError::Network(format!("HTTP {}{}", resp.status, why.map(|w| format!("：{w}")).unwrap_or_default())));
    }
    Ok(text)
}

/// Scrapes Bangumi metadata/posters for a batch of local filenames/anime titles.
pub async fn scrape_local_metadata(core: &Core, titles: Vec<String>) -> FluxResult<Vec<ScrapedMeta>> {
    let bgm = core.media("bangumi")?;
    let mut out = Vec::new();
    for raw in titles.into_iter().take(25) {
        let q = clean_media_filename(&raw);
        if q.is_empty() {
            continue;
        }
        let req = SearchRequest {
            query: q.clone(),
            cursor: None,
            filters: Filters::new(),
            count: 1,
        };
        if let Ok(page) = bgm.search(req).await {
            if let Some(first) = page.items.into_iter().next() {
                out.push(ScrapedMeta {
                    query: raw,
                    title: first.title,
                    cover_url: first.cover_url,
                    summary: first.tags.join(" · "),
                    bangumi_id: first.id,
                });
            }
        }
    }
    Ok(out)
}

/// Extracts a clean anime/movie title from a typical fansub filename like
/// `[SubGroup] Frieren - 01 [1080p][HEVC].mkv`.
pub fn clean_media_filename(name: &str) -> String {
    let base = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    let bracket_re = Regex::new(r"[\[\(【][^\]\)】]*[\]\)】]").unwrap();
    let no_brackets = bracket_re.replace_all(base, " ").replace('.', " ").replace('_', " ");
    let ep_re = Regex::new(r"(?i)(\s*-\s*\d{1,3}.*$|\s+S\d+E\d+.*$|\s+EP?\d+.*$|\s+第\d+[话集].*$)").unwrap();
    let cleaned = ep_re.replace(&no_brackets, "");
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Detects locally installed offline AI tools (`whisper-cli`, `whisper-server`, `ollama`, OS TTS).
pub fn detect_local_ai() -> Value {
    // Looked for, not run: some take seconds to tell their version.
    let has = |bin: &str| flux_stream::probe::tool(bin).is_some() || flux_stream::probe::tool(&format!("{bin}.exe")).is_some();
    let has_whisper = has("whisper-cli") || has("whisper-server") || has("whisper");
    let has_ollama = has("ollama");
    let has_tts = cfg!(target_os = "macos") || cfg!(target_os = "windows") || has("espeak-ng");
    json!({
        "has_whisper": has_whisper,
        "has_ollama": has_ollama,
        "has_tts": has_tts,
        "whisper_install": if cfg!(target_os = "macos") { "brew install whisper-cpp" } else { "https://github.com/ggml-org/whisper.cpp/releases" },
        "ollama_install": if cfg!(target_os = "macos") { "brew install ollama && ollama pull qwen2.5:7b" } else { "https://ollama.com/download" }
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleHealth {
    pub name: String,
    pub ok: bool,
    pub ms: u64,
    pub why: String,
    pub disabled: bool,
}

/// How long a site may take to answer a search; slower ones are kept.
const PATROL: Duration = Duration::from_secs(14);

/// Whether a failure says that a source is no more, and not that it is slow, asks something of the
/// visitor or cannot be reached from here just now.
fn is_dead(e: &FluxError) -> bool {
    match e {
        // A page in place of the answer may only ask who is there.
        FluxError::ParseError(why) => !why.contains("验证"),
        FluxError::Network(why) => why.contains("HTTP 404") || why.contains("HTTP 410"),
        _ => false,
    }
}

/// Searches with every source in use, a few at once. With `disable_dead` those are left out from now
/// on that failed for good, twice; one that is slow, or knows no such title, stays.
pub async fn patrol_rules(core: &Core, disable_dead: bool) -> Vec<RuleHealth> {
    let tv = core.providers.mytv();
    let turns = std::sync::Arc::new(tokio::sync::Semaphore::new(4));
    let mut asks = tokio::task::JoinSet::new();
    for (at, name) in tv.rules().list().into_iter().filter(|r| !r.off).map(|r| r.name).enumerate() {
        let (tv, turns) = (tv.clone(), turns.clone());
        asks.spawn(async move {
            let _turn = turns.acquire_owned().await;
            let rules = tv.rules();
            let t0 = Instant::now();
            let ask = || async { tokio::time::timeout(PATROL, rules.titles(&name, "海贼王")).await.unwrap_or_else(|_| Err(FluxError::NetworkTimeout("回答得慢".into()))) };
            let mut found = ask().await;
            let ms = t0.elapsed().as_millis() as u64;
            if found.as_ref().is_err_and(is_dead) {
                found = ask().await;
            }
            let dead = found.as_ref().is_err_and(is_dead);
            let (ok, why) = match &found {
                Ok(0) => (true, "有回应，没有搜到《海贼王》".to_string()),
                Ok(n) => (true, format!("正常（{n} 条）")),
                Err(e) if dead => (false, e.to_string()),
                Err(e) => (false, format!("{e}（不停用）")),
            };
            (at, RuleHealth { name, ok, ms, why, disabled: dead && disable_dead })
        });
    }
    let mut out = asks.join_all().await;
    out.sort_by_key(|(at, _)| *at);
    let out: Vec<RuleHealth> = out.into_iter().map(|(_, r)| r).collect();
    for r in out.iter().filter(|r| r.disabled) {
        let _ = tv.rules().set_off(&r.name, true);
    }
    out
}

/// What was watched and learned, with the last 28 days one by one. `today` is the user's day
/// (`YYYY-MM-DD`), `zone` by how many minutes their clock is ahead of UTC.
pub fn growth_report(core: &Core, today: &str, zone: i64) -> FluxResult<Value> {
    let hist = core.auth.list_history(None, 500);
    let favs = core.auth.list_favorites(None);
    let total_watch_secs: u64 = hist.iter().map(|h| h.position_ms / 1000).sum();

    let mut plat_counts: HashMap<String, usize> = HashMap::new();
    for h in &hist {
        *plat_counts.entry(format!("{:?}", h.platform)).or_insert(0) += 1;
    }
    let mut top_platforms: Vec<(String, usize)> = plat_counts.into_iter().collect();
    top_platforms.sort_by(|a, b| b.1.cmp(&a.1));

    let study = crate::study::state(&core.auth)?;
    let cards = study.cards;
    let mastered = cards
        .iter()
        .filter(|c| c.get("intervalDays").and_then(Value::as_u64).unwrap_or(0) >= 7)
        .count();
    let (streak, today_count) = crate::study::standing(&study.log, today);

    // A day begins at the user's midnight.
    let day = |secs: u64| (secs as i64 + zone.clamp(-840, 840) * 60).div_euclid(86_400);
    let now_day = day(crate::study::now_ms() / 1000);
    let mut day_counts = [0u32; 28];
    let mut mark = |secs: u64, by: u32| {
        if let Some(n) = usize::try_from(now_day - day(secs)).ok().filter(|n| *n < 28) {
            day_counts[27 - n] += by;
        }
    };
    for h in &hist {
        mark(h.updated_at_secs, 1);
    }
    for c in &cards {
        mark(c.get("createdAt").and_then(Value::as_u64).unwrap_or(0) / 1000, 2);
    }

    Ok(json!({
        "watch_hours": ((total_watch_secs as f64 / 3600.0) * 10.0).round() / 10.0,
        "history_count": hist.len(),
        "favorites_count": favs.len(),
        "total_cards": cards.len(),
        "mastered_cards": mastered,
        "streak": streak,
        "today_count": today_count,
        "top_platforms": top_platforms.into_iter().take(5).map(|(k, v)| json!({"name": k, "count": v})).collect::<Vec<_>>(),
        "heatmap_28d": day_counts.to_vec()
    }))
}

/// What stands around the part of a note that FluxPlay writes: the rest is the user's and stays.
const NOTE_FROM: &str = "<!-- FluxPlay 开始：重新导出时只更新这一段 -->";
const NOTE_TO: &str = "<!-- FluxPlay 结束 -->";

/// Writes a note into the `FluxPlay` folder of an Obsidian vault. A note of that name keeps what the
/// user wrote in it.
pub fn export_obsidian_note(vault_dir: &str, title: &str, markdown: &str) -> FluxResult<String> {
    let typed = vault_dir.trim();
    let vault = match typed.strip_prefix("~/").zip(std::env::var_os("HOME")) {
        Some((rest, home)) => PathBuf::from(home).join(rest),
        None => PathBuf::from(typed),
    };
    // A path with a slip in it must not become a new folder somewhere.
    if typed.is_empty() || !vault.is_absolute() || !vault.is_dir() {
        return Err(FluxError::InvalidArgument("找不到这个 Obsidian 文件夹，请填写它的完整路径".into()));
    }
    let failed = |what: &str, e: std::io::Error| FluxError::Internal(format!("{what}：{e}"));
    let dir = vault.join("FluxPlay");
    std::fs::create_dir_all(&dir).map_err(|e| failed("没能在笔记库里建文件夹", e))?;
    let safe: String = title
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|#^[]".contains(c) { '_' } else { c })
        .take(64)
        .collect();
    let name = safe.trim().trim_start_matches('.');
    let path = dir.join(format!("{}.md", if name.is_empty() { "FluxPlay 笔记" } else { name }));
    let part = format!("{NOTE_FROM}\n{}\n{NOTE_TO}", markdown.trim());
    let there = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(failed("已有的笔记读不出来，没有改动它", e)),
    };
    let content = match there {
        None => format!(
            "---\ntitle: \"{}\"\nsource: FluxPlay\ncreated_ts: {}\ntags: [fluxplay, study]\n---\n\n{part}\n",
            title.replace(['"', '\\', '\n', '\r'], "'"),
            crate::study::now_ms() / 1000,
        ),
        Some(text) => match text.find(NOTE_FROM).and_then(|a| Some((a, a + text[a..].find(NOTE_TO)? + NOTE_TO.len()))) {
            Some((from, to)) => format!("{}{part}{}", &text[..from], &text[to..]),
            // Written by an older version, or by the user: below what is there.
            None => format!("{}\n\n{part}\n", text.trim_end()),
        },
    };
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, content).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| failed("笔记没能写入", e))?;
    Ok(path.to_string_lossy().to_string())
}

/// Checks GitHub Releases API for the latest tag and release notes.
pub async fn check_github_update(
    router: &NetworkRouter,
    repo: &str,
    current_version: &str,
) -> FluxResult<Value> {
    let clean_repo = repo.trim().trim_matches('/');
    if clean_repo.is_empty() || !clean_repo.contains('/') {
        return Err(FluxError::InvalidArgument("仓库格式应为 owner/repo".into()));
    }
    let url = format!("https://api.github.com/repos/{clean_repo}/releases/latest");
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay-Updater".into());
    headers.insert("Accept".into(), "application/vnd.github+json".into());
    let opts = RequestOptions {
        headers,
        timeout: Duration::from_secs(10),
        max_retries: 0,
    };
    let text = router.get_text(RoutePolicy::Proxy, &url, &opts).await?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| FluxError::ParseError(format!("解析 GitHub Release 失败：{e}")))?;
    let tag = v.get("tag_name").and_then(Value::as_str).unwrap_or_default();
    let latest = tag.trim_start_matches('v');
    let cur = current_version.trim().trim_start_matches('v');
    let has_update = !latest.is_empty() && latest != cur;
    Ok(json!({
        "has_update": has_update,
        "current": cur,
        "latest": latest,
        "name": v.get("name").and_then(Value::as_str).unwrap_or(tag),
        "url": v.get("html_url").and_then(Value::as_str).unwrap_or_default(),
        "notes": v.get("body").and_then(Value::as_str).unwrap_or_default().chars().take(600).collect::<String>(),
    }))
}

/// Puts 2 to 6 moments of a video into one tall picture: the first whole, of the others the lowest
/// part, where words in the picture stand. Subtitles the player draws are not in the video, nor here.
pub async fn stitch_subtitle_strip(
    download_dir: &Path,
    url: &str,
    timestamps: &[f64],
    name: &str,
) -> FluxResult<String> {
    if timestamps.len() < 2 {
        return Err(FluxError::InvalidArgument("至少需要收录 2 个画面".into()));
    }
    let input = input_of(url)?;
    let times: Vec<f64> = timestamps.iter().copied().take(6).collect();
    let dir = download_dir.join("截图");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| FluxError::Internal(format!("创建截图目录失败：{e}")))?;
    let out = dir.join(format!("{}_strip_{}.png", file_name_of(name), stamp()));
    let mut args: Vec<String> = vec![];
    for t in &times {
        args.extend(["-ss".to_string(), format!("{:.2}", t.max(0.0)), "-i".to_string(), input.clone()]);
    }
    let mut graph = String::from("[0:v]scale=960:-2[v0];");
    for i in 1..times.len() {
        graph.push_str(&format!("[{i}:v]scale=960:-2,crop=iw:ih*0.26:0:ih*0.74[v{i}];"));
    }
    for i in 0..times.len() {
        graph.push_str(&format!("[v{i}]"));
    }
    graph.push_str(&format!("vstack=inputs={}[out]", times.len()));
    args.extend(["-filter_complex", &graph, "-map", "[out]", "-frames:v", "1"].map(str::to_string));
    write_with_ffmpeg(&args, &out, Duration::from_secs(120)).await
}

/// Scans a local folder for comic/manga image files sorted naturally by filename.
pub fn list_comic_images(dir: &str) -> FluxResult<Vec<String>> {
    let path = Path::new(dir.trim());
    if !path.is_dir() {
        return Err(FluxError::InvalidArgument("请选择包含漫画图片的文件夹".into()));
    }
    let mut imgs = Vec::new();
    let rd = std::fs::read_dir(path)
        .map_err(|e| FluxError::Network(format!("无法读取漫画目录：{e}")))?;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif") {
            imgs.push(p.to_string_lossy().to_string());
        }
    }
    imgs.sort_by(|a, b| nat_key(a).cmp(&nat_key(b)));
    Ok(imgs)
}

pub(crate) fn nat_key(s: &str) -> Vec<(bool, u64, String)> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            let mut num = 0u64;
            while let Some(&d) = chars.peek() {
                if let Some(v) = d.to_digit(10) {
                    num = num.saturating_mul(10).saturating_add(v as u64);
                    chars.next();
                } else {
                    break;
                }
            }
            out.push((true, num, String::new()));
        } else {
            let mut txt = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_ascii_digit() {
                    break;
                }
                txt.push(ch.to_ascii_lowercase());
                chars.next();
            }
            out.push((false, 0, txt));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_failed_for_good_is_dead() {
        assert!(is_dead(&FluxError::ParseError("网站的回答不是 JSON".into())) && is_dead(&FluxError::Network("HTTP 404".into())));
        for e in [
            FluxError::NetworkTimeout("慢".into()),
            FluxError::Network("HTTP 503".into()),
            FluxError::Network("connection refused".into()),
            FluxError::AuthRequired("人机验证".into()),
            FluxError::NotFound("没有".into()),
        ] {
            assert!(!is_dead(&e), "{e}");
        }
    }

    #[test]
    fn cleans_fansub_filenames() {
        assert_eq!(
            clean_media_filename("[Lilith-Raws] Sousou no Frieren - 12 [Baha][WebDL 1080p].mkv"),
            "Sousou no Frieren"
        );
        assert_eq!(
            clean_media_filename("进击的巨人.S04E05.1080p.mp4"),
            "进击的巨人"
        );
    }

    #[test]
    fn parses_srt_and_ass_subtitles() {
        let srt = "1\n00:00:01,500 --> 00:00:04,000\nHello world\n\n";
        let cues = parse_subtitle_text(srt);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].start_ms, 1500);
        assert_eq!(cues[0].text, "Hello world");

        let ass = "[Events]\nDialogue: 0,0:00:02.50,0:00:05.00,Default,,0,0,0,,{\\i1}Test\\NLine\n";
        let cues2 = parse_subtitle_text(ass);
        assert_eq!(cues2.len(), 1);
        assert_eq!(cues2[0].start_ms, 2500);
        assert_eq!(cues2[0].text, "Test\nLine");
    }

    #[test]
    fn openings_are_those_of_the_same_title() {
        let found = json!({ "data": [
            { "mal_id": 1, "title": "Sousou no Frieren 2nd Season", "title_japanese": "葬送のフリーレン 第2期" },
            { "mal_id": 2, "title": "Sousou no Frieren", "title_english": "Frieren: Beyond Journey's End", "title_japanese": "葬送のフリーレン", "title_synonyms": ["Frieren"] },
        ] });
        assert_eq!(same_named(&found, "葬送のフリーレン"), Some(2));
        assert_eq!(same_named(&found, "frieren  beyond journeys end"), Some(2));
        assert_eq!(same_named(&found, "How to cook rice"), None);
    }

    #[tokio::test]
    async fn clips_of_files_with_chinese_names_and_spaces() {
        if !flux_stream::probe::has_ffmpeg() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("flux 剪辑 {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let film = dir.join("片 1.mp4");
        let made = flux_stream::probe::run_tool("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=d=3:s=320x240", &film.to_string_lossy()], Duration::from_secs(60)).await;
        assert!(made.is_ok());
        let url = url::Url::from_file_path(&film).unwrap().to_string();
        assert!(url.contains('%'));
        let gif = export_clip(&dir, &url, 0.0, 1.0, "gif", "片 1").await.unwrap();
        assert!(std::fs::read(gif).unwrap().starts_with(b"GIF8"));
        assert!(export_clip(&dir, &url, 0.5, 1.0, "mp4", "片 1").await.is_ok());
        let strip = stitch_subtitle_strip(&dir, &url, &[0.2, 1.0, 2.0], "片").await.unwrap();
        assert!(std::fs::read(strip).unwrap().starts_with(b"\x89PNG"));
        // Past the end there is no picture: that is said, and no empty file stays.
        let before = std::fs::read_dir(dir.join("剪辑")).unwrap().count();
        assert!(export_clip(&dir, &url, 60.0, 1.0, "gif", "x").await.is_err());
        assert_eq!(std::fs::read_dir(dir.join("剪辑")).unwrap().count(), before);
        assert!(export_clip(&dir, "javascript:1", 0.0, 1.0, "gif", "x").await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_note_written_again_keeps_what_the_user_added() {
        let vault = std::env::temp_dir().join(format!("flux_vault_{}", std::process::id()));
        let at = vault.to_string_lossy().into_owned();
        assert!(export_obsidian_note(&at, "一/集", "# 旧").is_err());
        assert!(export_obsidian_note("notes", "x", "y").is_err());
        std::fs::create_dir_all(&vault).unwrap();
        let file = export_obsidian_note(&at, "一/集", "# 旧").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{text}\n我自己的想法\n")).unwrap();
        assert_eq!(export_obsidian_note(&at, "一/集", "# 新").unwrap(), file);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("# 新") && !text.contains("# 旧") && text.contains("我自己的想法"));
        // One from before there were marks.
        std::fs::write(&file, "手写的").unwrap();
        export_obsidian_note(&at, "一/集", "# 三").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("手写的") && text.contains("# 三"));
        let _ = std::fs::remove_dir_all(&vault);
    }

    #[tokio::test]
    async fn an_answer_that_refuses_is_no_success() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            for (status, body) in [("412 Precondition Failed", r#"{"error":"client_id_failed"}"#), ("200 OK", "{}")] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0u8; 2048]).await;
                let _ = socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            }
        });
        let router = NetworkRouter::new(None).unwrap();
        let refused = http_post_json(&router, &url, "{}", "{}").await.unwrap_err().to_string();
        assert!(refused.contains("412") && refused.contains("client_id_failed"));
        assert_eq!(http_post_json(&router, &url, "{}", "{}").await.unwrap(), "{}");
    }
}
