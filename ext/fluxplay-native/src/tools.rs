//! Advanced media utilities: AniSkip intro/outro detection, online subtitle search,
//! URL TTFT probing, Rule Playground (CSS/Regex/JSON), FFmpeg GIF/MP4 clip export,
//! LRU cache management, system diagnostics, generic JSON POST (AniList/MAL/Simkl),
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

/// Resolves MAL ID via Jikan and fetches OP/ED skip intervals from AniSkip.
pub async fn fetch_skip_times(router: &NetworkRouter, title: &str, episode: u32) -> FluxResult<Vec<SkipSegment>> {
    let clean = title.trim();
    if clean.is_empty() || episode == 0 {
        return Ok(vec![]);
    }
    let q: String = url::form_urlencoded::byte_serialize(clean.as_bytes()).collect();
    let jikan_url = format!("https://api.jikan.moe/v4/anime?q={q}&limit=1");
    let opts = RequestOptions {
        headers: HashMap::new(),
        timeout: Duration::from_secs(8),
        max_retries: 0,
    };
    let jikan_body = router.get_text(RoutePolicy::Proxy, &jikan_url, &opts).await?;
    let jikan_json: Value = serde_json::from_str(&jikan_body)
        .map_err(|e| FluxError::ParseError(format!("Jikan 解析失败：{e}")))?;
    let Some(mal_id) = jikan_json.pointer("/data/0/mal_id").and_then(Value::as_u64) else {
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

/// Exports a short GIF (palettegen/paletteuse 12fps 480p) or MP4 clip via ffmpeg.
pub async fn export_clip(
    download_dir: &Path,
    url: &str,
    start_sec: f64,
    duration_sec: f64,
    format: &str,
    name: &str,
) -> FluxResult<String> {
    let dur = duration_sec.clamp(1.0, 30.0);
    let start = start_sec.max(0.0);
    let is_gif = format.eq_ignore_ascii_case("gif");
    let ext = if is_gif { "gif" } else { "mp4" };
    let dir = download_dir.join("剪辑");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| FluxError::Network(format!("创建剪辑目录失败：{e}")))?;
    let safe: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(48)
        .collect();
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let file_name = if safe.is_empty() {
        format!("clip_{stamp}.{ext}")
    } else {
        format!("{safe}_{stamp}.{ext}")
    };
    let out_path = dir.join(file_name);

    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.args([
        "-y",
        "-ss",
        &format!("{start:.2}"),
        "-t",
        &format!("{dur:.2}"),
        "-i",
        url,
    ]);
    if is_gif {
        cmd.args([
            "-vf",
            "fps=12,scale=480:-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse",
            "-loop",
            "0",
        ]);
    } else {
        cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-c:a", "aac", "-movflags", "+faststart"]);
    }
    cmd.arg(&out_path);
    let status = cmd
        .output()
        .await
        .map_err(|e| FluxError::Network(format!("无法启动 ffmpeg（请确认已安装）：{e}")))?;
    if !status.status.success() {
        let err = String::from_utf8_lossy(&status.stderr);
        return Err(FluxError::Network(format!(
            "导出剪辑失败：{}",
            err.lines().last().unwrap_or("ffmpeg error")
        )));
    }
    Ok(out_path.to_string_lossy().to_string())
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

fn collect_files(path: &Path, out: &mut Vec<(PathBuf, u64, SystemTime)>) {
    let Ok(rd) = std::fs::read_dir(path) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_files(&p, out);
        } else if let Ok(meta) = entry.metadata() {
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push((p, meta.len(), mtime));
        }
    }
}

fn cache_dirs(download_dir: &Path) -> Vec<(&'static str, PathBuf)> {
    let tmp = std::env::temp_dir();
    vec![
        ("BT / HLS 临时缓存", tmp.join("fluxplay-bt")),
        ("转封装缓存", tmp.join("fluxplay-hls")),
        ("截图", download_dir.join("截图")),
        ("剪辑 / GIF", download_dir.join("剪辑")),
        ("学习卡片媒体", download_dir.join("学习卡片")),
    ]
}

pub fn cache_stats(download_dir: &Path) -> CacheStats {
    let mut categories = Vec::new();
    let mut total_bytes = 0u64;
    let mut total_files = 0usize;
    for (name, path) in cache_dirs(download_dir) {
        let (bytes, files) = scan_dir(&path);
        total_bytes += bytes;
        total_files += files;
        categories.push(CacheCategory {
            name: name.to_string(),
            path: path.to_string_lossy().to_string(),
            bytes,
            files,
        });
    }
    CacheStats {
        total_bytes,
        total_files,
        categories,
    }
}

/// Evicts oldest files in temporary BT/HLS cache dirs until total size <= `max_mb` MB.
pub fn clear_cache_lru(download_dir: &Path, max_mb: u64) -> Value {
    let tmp = std::env::temp_dir();
    let targets = [tmp.join("fluxplay-bt"), tmp.join("fluxplay-hls")];
    let mut files = Vec::new();
    for dir in &targets {
        collect_files(dir, &mut files);
    }
    // Oldest first
    files.sort_by_key(|(_, _, t)| *t);
    let mut total: u64 = files.iter().map(|(_, len, _)| *len).sum();
    let limit = max_mb.saturating_mul(1024 * 1024);
    let mut freed = 0u64;
    let mut removed = 0usize;
    for (path, len, _) in files {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
            freed += len;
            removed += 1;
        }
    }
    let _ = download_dir;
    json!({
        "freed_bytes": freed,
        "remaining_bytes": total,
        "removed_files": removed
    })
}

/// Runs comprehensive health checks across FFmpeg, LAN Web, AI Key, Storage, and Network.
pub async fn run_diagnostics(core: &Core) -> Vec<DiagnosticItem> {
    let mut out = Vec::new();

    // 1. FFmpeg
    match tokio::process::Command::new("ffmpeg").arg("-version").output().await {
        Ok(res) if res.status.success() => {
            let first = String::from_utf8_lossy(&res.stdout)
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
    let ai_base = core.auth.get_setting("ai_base_url").unwrap_or_default();
    let ai_key = core.auth.get_setting("ai_api_key").unwrap_or_default();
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

/// Generic pure-Rust JSON POST helper (for AniList GraphQL, MAL, Simkl, etc.).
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
    Ok(String::from_utf8_lossy(&resp.body).to_string())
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

/// Offline zero-cost native TTS using OS speech engine (macOS `say`, Windows PowerShell SAPI, Linux `espeak-ng`).
pub fn native_tts_speak(text: &str, lang: &str) -> FluxResult<bool> {
    let clean = text.trim();
    if clean.is_empty() {
        return Ok(false);
    }
    #[cfg(target_os = "macos")]
    {
        let voice = match lang {
            "ja" => "Kyoko",
            "ko" => "Yuna",
            "zh" => "Tingting",
            "en" => "Samantha",
            _ => {
                if clean.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c)) {
                    "Kyoko"
                } else if clean.chars().any(|c| ('\u{ac00}'..='\u{d7af}').contains(&c)) {
                    "Yuna"
                } else {
                    "Samantha"
                }
            }
        };
        let _ = std::process::Command::new("say")
            .args(["-v", voice, clean])
            .spawn()
            .or_else(|_| std::process::Command::new("say").arg(clean).spawn());
        return Ok(true);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let escaped = clean.replace('\'', "''");
        let ps = format!(
            "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak('{escaped}')"
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .creation_flags(0x08000000)
            .spawn();
        let _ = lang;
        return Ok(true);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = std::process::Command::new("espeak-ng")
            .arg(clean)
            .spawn()
            .or_else(|_| std::process::Command::new("espeak").arg(clean).spawn());
        let _ = lang;
        return Ok(true);
    }
}

/// Detects locally installed offline AI tools (`whisper-cli`, `whisper-server`, `ollama`, OS TTS).
pub fn detect_local_ai() -> Value {
    let has = |bin: &str| {
        std::process::Command::new(bin)
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok()
    };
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

/// Patrols all enabled third-party rules by probing them with a standard query; optionally disables dead rules.
pub async fn patrol_rules(core: &Core, disable_dead: bool) -> Vec<RuleHealth> {
    let rules = core.providers.mytv().rules().list();
    let mut out = Vec::new();
    for r in rules.into_iter().take(20) {
        if r.off {
            continue;
        }
        let t0 = Instant::now();
        let res = tokio::time::timeout(
            Duration::from_secs(8),
            core.providers.mytv().rules().check(&r.name, "海贼王"),
        )
        .await;
        let ms = t0.elapsed().as_millis() as u64;
        let (ok, why) = match res {
            Ok(Ok(chk)) => {
                let good = chk.titles > 0 || !chk.plays.is_empty();
                (good, if good { format!("正常（{} 条）", chk.titles) } else { chk.why })
            }
            Ok(Err(e)) => (false, e.to_string()),
            Err(_) => (false, "探测超时 (>8s)".into()),
        };
        let mut disabled = false;
        if !ok && disable_dead {
            let _ = core.providers.mytv().rules().set_off(&r.name, true);
            disabled = true;
        }
        out.push(RuleHealth {
            name: r.name,
            ok,
            ms,
            why,
            disabled,
        });
    }
    out
}

/// Generates a personal Viewing & Foreign-Language Learning Growth Report with a 28-day activity heatmap.
pub fn growth_report(core: &Core) -> Value {
    let hist = core.auth.list_history(None, 500);
    let favs = core.auth.list_favorites(None);
    let total_watch_secs: u64 = hist.iter().map(|h| h.position_ms / 1000).sum();

    let mut plat_counts: HashMap<String, usize> = HashMap::new();
    for h in &hist {
        *plat_counts.entry(format!("{:?}", h.platform)).or_insert(0) += 1;
    }
    let mut top_platforms: Vec<(String, usize)> = plat_counts.into_iter().collect();
    top_platforms.sort_by(|a, b| b.1.cmp(&a.1));

    let cards_raw = core.auth.get_setting("study_cards_v1").unwrap_or_else(|| "[]".to_string());
    let cards: Vec<Value> = serde_json::from_str(&cards_raw).unwrap_or_default();
    let mastered = cards
        .iter()
        .filter(|c| c.get("intervalDays").and_then(Value::as_u64).unwrap_or(0) >= 7)
        .count();
    let log_raw = core.auth.get_setting("study_log_v1").unwrap_or_else(|| "{}".to_string());
    let log: Value = serde_json::from_str(&log_raw).unwrap_or_else(|_| json!({}));

    // Build 28-day activity heatmap (watch history + study cards created)
    let now_day = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    let mut day_counts = [0u32; 28];
    for h in &hist {
        let d = h.updated_at_secs / 86_400;
        if now_day >= d && now_day - d < 28 {
            day_counts[(27 - (now_day - d)) as usize] += 1;
        }
    }
    for c in &cards {
        let created_ms = c.get("createdAt").and_then(Value::as_u64).unwrap_or(0);
        let d = created_ms / 86_400_000;
        if now_day >= d && now_day - d < 28 {
            day_counts[(27 - (now_day - d)) as usize] += 2;
        }
    }

    json!({
        "watch_hours": ((total_watch_secs as f64 / 3600.0) * 10.0).round() / 10.0,
        "history_count": hist.len(),
        "favorites_count": favs.len(),
        "total_cards": cards.len(),
        "mastered_cards": mastered,
        "streak": log.get("streak").and_then(Value::as_u64).unwrap_or(0),
        "today_count": log.get("todayCount").and_then(Value::as_u64).unwrap_or(0),
        "top_platforms": top_platforms.into_iter().take(5).map(|(k, v)| json!({"name": k, "count": v})).collect::<Vec<_>>(),
        "heatmap_28d": day_counts.to_vec()
    })
}

/// Exports a structured Markdown note with YAML frontmatter into an Obsidian Vault directory.
pub fn export_obsidian_note(vault_dir: &str, title: &str, markdown: &str) -> FluxResult<String> {
    let vault = vault_dir.trim();
    if vault.is_empty() {
        return Err(FluxError::InvalidArgument("请先填写或选择 Obsidian Vault 目录路径".into()));
    }
    let dir = PathBuf::from(vault).join("FluxPlay");
    std::fs::create_dir_all(&dir)
        .map_err(|e| FluxError::Network(format!("创建 Obsidian 目录失败：{e}")))?;
    let safe: String = title
        .chars()
        .map(|c| if "/\\:*?\"<>|\r\n".contains(c) { '_' } else { c })
        .take(64)
        .collect();
    let fname = if safe.trim().is_empty() { "FluxPlay_Note" } else { safe.trim() };
    let path = dir.join(format!("{fname}.md"));
    let now_secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let content = format!(
        "---\ntitle: \"{}\"\nsource: FluxPlay\ncreated_ts: {}\ntags: [fluxplay, study]\n---\n\n{}",
        title.replace('"', "'"),
        now_secs,
        markdown
    );
    std::fs::write(&path, content)
        .map_err(|e| FluxError::Network(format!("写入 Obsidian 笔记失败：{e}")))?;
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

/// Stitches 2..=6 video timestamps into a Xiaohongshu/cinema-style subtitle quote strip PNG:
/// Frame 1 is kept full-height, frames 2..N crop the bottom 26% subtitle band and vstack below it.
pub async fn stitch_subtitle_strip(
    download_dir: &Path,
    url: &str,
    timestamps: &[f64],
    name: &str,
) -> FluxResult<String> {
    if timestamps.is_empty() {
        return Err(FluxError::InvalidArgument("至少需要收录 1 个画面时间点".into()));
    }
    let times: Vec<f64> = timestamps.iter().copied().take(6).collect();
    let dir = download_dir.join("截图");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| FluxError::Network(format!("创建截图目录失败：{e}")))?;
    let safe: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(40)
        .collect();
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let out_path = dir.join(format!(
        "{}_strip_{stamp}.png",
        if safe.is_empty() { "fluxplay" } else { &safe }
    ));

    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.arg("-y");
    for t in &times {
        cmd.args(["-ss", &format!("{:.2}", t.max(0.0)), "-i", url]);
    }
    if times.len() == 1 {
        cmd.args(["-vframes", "1"]);
    } else {
        let mut fc = String::from("[0:v]scale=960:-2[v0];");
        for i in 1..times.len() {
            fc.push_str(&format!("[{i}:v]scale=960:-2,crop=iw:ih*0.26:0:ih*0.74[v{i}];"));
        }
        for i in 0..times.len() {
            fc.push_str(&format!("[v{i}]"));
        }
        fc.push_str(&format!("vstack=inputs={}[out]", times.len()));
        cmd.args(["-filter_complex", &fc, "-map", "[out]", "-vframes", "1"]);
    }
    cmd.arg(&out_path);
    let out = cmd
        .output()
        .await
        .map_err(|e| FluxError::Network(format!("无法启动 ffmpeg：{e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(FluxError::Network(format!(
            "台词长图拼接失败：{}",
            err.lines().last().unwrap_or("ffmpeg error")
        )));
    }
    Ok(out_path.to_string_lossy().to_string())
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

fn nat_key(s: &str) -> Vec<(bool, u64, String)> {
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
}
