//! Non-video entertainment backends:
//! - Wallhaven 4K/8K Wallpaper search + cross-platform desktop wallpaper setter (macOS/Windows/Linux)
//! - Radio Browser 30,000+ free global internet radio stations
//! - Multi-platform Hot Boards (Hacker News, V2EX, GitHub Trending, Bangumi, Reddit)
//! - Local TXT / Markdown ebook chapter parser

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

use flux_core::{FluxError, FluxResult, RoutePolicy};
use flux_net::{NetworkRouter, RequestOptions};
use scraper::{Html, Selector};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize)]
pub struct WallpaperItem {
    pub id: String,
    pub url: String,
    pub thumb: String,
    pub resolution: String,
    pub category: String,
    pub views: u64,
    pub colors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RadioStation {
    pub id: String,
    pub name: String,
    pub url: String,
    pub country: String,
    pub tags: String,
    pub favicon: String,
    pub bitrate: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct HotTopic {
    pub id: String,
    pub title: String,
    pub url: String,
    pub source: String,
    pub hot: String,
    pub sub: String,
}

/// Searches wallpapers across Wallhaven (4K/8K with resolution & ratio filters),
/// Bing Daily 4K UHD (direct access), and Konachan Safe (anime illustrations).
pub async fn search_wallpapers(
    router: &NetworkRouter,
    source: &str,
    query: &str,
    categories: &str,
    sorting: &str,
    color: &str,
    atleast: &str,
    ratios: &str,
    page: u32,
) -> FluxResult<Vec<WallpaperItem>> {
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay/0.2".into());
    let opts = RequestOptions {
        headers,
        timeout: Duration::from_secs(12),
        max_retries: 0,
    };

    if source == "bing" {
        let idx = page.saturating_sub(1) * 8;
        let url = format!("https://www.bing.com/HPImageArchive.aspx?format=js&idx={idx}&n=8&mkt=zh-CN");
        let text = router.get_text(RoutePolicy::Direct, &url, &opts).await?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| FluxError::ParseError(format!("Bing 壁纸解析失败：{e}")))?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("images").and_then(Value::as_array) {
            for it in arr {
                let base = it.get("urlbase").and_then(Value::as_str).unwrap_or_default();
                if base.is_empty() {
                    continue;
                }
                let full = format!("https://www.bing.com{base}_UHD.jpg");
                let thumb = format!("https://www.bing.com{base}_1920x1080.jpg");
                let title = it.get("title").and_then(Value::as_str).unwrap_or("Bing 4K");
                let date = it.get("startdate").and_then(Value::as_str).unwrap_or_default();
                out.push(WallpaperItem {
                    id: format!("bing-{date}"),
                    url: full,
                    thumb,
                    resolution: "3840x2160 (UHD)".into(),
                    category: title.to_string(),
                    views: 0,
                    colors: vec![],
                });
            }
        }
        return Ok(out);
    }

    if source == "konachan" {
        let mut tags = vec!["rating:safe".to_string()];
        if !query.trim().is_empty() {
            tags.push(query.trim().replace(' ', "_"));
        }
        let encoded_tags: String = url::form_urlencoded::byte_serialize(tags.join(" ").as_bytes()).collect();
        let url = format!("https://konachan.net/post.json?limit=24&page={}&tags={encoded_tags}", page.max(1));
        let text = router.get_text(RoutePolicy::Proxy, &url, &opts).await?;
        let arr: Vec<Value> = serde_json::from_str(&text)
            .map_err(|e| FluxError::ParseError(format!("Konachan 解析失败：{e}")))?;
        let mut out = Vec::new();
        for it in arr {
            let full = it.get("file_url").and_then(Value::as_str).unwrap_or_default();
            let thumb = it
                .get("sample_url")
                .or_else(|| it.get("preview_url"))
                .and_then(Value::as_str)
                .unwrap_or(full);
            let w = it.get("width").and_then(Value::as_u64).unwrap_or(0);
            let h = it.get("height").and_then(Value::as_u64).unwrap_or(0);
            let id = it.get("id").and_then(Value::as_u64).unwrap_or(0);
            if !full.is_empty() {
                out.push(WallpaperItem {
                    id: format!("kona-{id}"),
                    url: full.to_string(),
                    thumb: thumb.to_string(),
                    resolution: if w > 0 && h > 0 { format!("{w}x{h}") } else { "HD".into() },
                    category: "anime".into(),
                    views: it.get("score").and_then(Value::as_u64).unwrap_or(0),
                    colors: vec![],
                });
            }
        }
        return Ok(out);
    }

    let cats = match categories {
        "anime" => "010",
        "general" => "100",
        "people" => "001",
        _ => "111",
    };
    let sort = match sorting {
        "random" | "date_added" | "favorites" | "views" | "toplist" => sorting,
        _ => "toplist",
    };
    let mut url = format!(
        "https://wallhaven.cc/api/v1/search?purity=100&categories={cats}&sorting={sort}&page={}",
        page.max(1)
    );
    if !query.trim().is_empty() {
        let q: String = url::form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
        url.push_str(&format!("&q={q}"));
    }
    if !color.trim().is_empty() {
        let c = color.trim().trim_start_matches('#');
        url.push_str(&format!("&colors={c}"));
    }
    if !atleast.trim().is_empty() {
        url.push_str(&format!("&atleast={}", atleast.trim()));
    }
    if !ratios.trim().is_empty() {
        url.push_str(&format!("&ratios={}", ratios.trim()));
    }
    let text = router.get_text(RoutePolicy::Proxy, &url, &opts).await?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| FluxError::ParseError(format!("Wallhaven 解析失败：{e}")))?;
    let mut out = Vec::new();
    if let Some(arr) = v.get("data").and_then(Value::as_array) {
        for it in arr {
            let id = it.get("id").and_then(Value::as_str).unwrap_or_default();
            let full = it.get("path").and_then(Value::as_str).unwrap_or_default();
            let thumb = it
                .pointer("/thumbs/large")
                .or_else(|| it.pointer("/thumbs/original"))
                .and_then(Value::as_str)
                .unwrap_or(full);
            let res = it.get("resolution").and_then(Value::as_str).unwrap_or_default();
            let cat = it.get("category").and_then(Value::as_str).unwrap_or("anime");
            let views = it.get("views").and_then(Value::as_u64).unwrap_or(0);
            let colors = it
                .get("colors")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            if !full.is_empty() {
                out.push(WallpaperItem {
                    id: id.to_string(),
                    url: full.to_string(),
                    thumb: thumb.to_string(),
                    resolution: res.to_string(),
                    category: cat.to_string(),
                    views,
                    colors,
                });
            }
        }
    }
    Ok(out)
}

/// Lists connected desktop monitors (`-1` means all monitors).
pub fn list_desktop_monitors() -> Vec<Value> {
    let mut out = vec![json!({ "index": -1, "name": "所有显示器" })];
    #[cfg(target_os = "macos")]
    {
        if let Ok(res) = std::process::Command::new("osascript")
            .args(["-e", r#"tell application "System Events" to count of desktops"#])
            .output()
        {
            let count = String::from_utf8_lossy(&res.stdout)
                .trim()
                .parse::<i32>()
                .unwrap_or(1)
                .clamp(1, 8);
            for i in 0..count {
                out.push(json!({ "index": i, "name": if i == 0 { "主显示器 (屏 1)".to_string() } else { format!("副显示器 (屏 {})", i + 1) } }));
            }
            return out;
        }
    }
    out.push(json!({ "index": 0, "name": "主显示器 (屏 1)" }));
    out
}

/// Downloads a wallpaper into `downloads/壁纸/` without applying it as desktop background.
pub async fn download_wallpaper_only(
    router: &NetworkRouter,
    download_dir: &Path,
    url: &str,
    name: &str,
) -> FluxResult<String> {
    let dir = download_dir.join("壁纸");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| FluxError::Network(format!("创建壁纸目录失败：{e}")))?;
    let ext = if url.ends_with(".png") { "png" } else { "jpg" };
    let safe: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(40)
        .collect();
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let file = dir.join(format!("{}_{stamp}.{ext}", if safe.is_empty() { "waifu" } else { &safe }));
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay/0.2".into());
    let policy = if url.contains("bing.com") { RoutePolicy::Direct } else { RoutePolicy::Proxy };
    let resp = router
        .get_bytes_range(policy, url, 0, None, &headers, Duration::from_secs(25))
        .await?;
    tokio::fs::write(&file, &resp.body)
        .await
        .map_err(|e| FluxError::Network(format!("保存壁纸失败：{e}")))?;
    Ok(file.to_string_lossy().to_string())
}

/// Downloads a wallpaper (if remote URL) into `downloads/壁纸/` and applies it to the chosen monitor (`-1` = all).
pub async fn set_desktop_wallpaper(
    router: &NetworkRouter,
    download_dir: &Path,
    url_or_path: &str,
    name: &str,
    monitor_index: i32,
) -> FluxResult<String> {
    let target_path = if url_or_path.starts_with("http://") || url_or_path.starts_with("https://") {
        download_wallpaper_only(router, download_dir, url_or_path, name).await?
    } else {
        url_or_path.trim().to_string()
    };

    apply_os_wallpaper(&target_path, monitor_index)?;
    Ok(target_path)
}

fn apply_os_wallpaper(path: &str, monitor_index: i32) -> FluxResult<()> {
    #[cfg(target_os = "macos")]
    {
        let escaped = path.replace('\\', "\\\\").replace('"', "\\\"");
        let script = if monitor_index >= 0 {
            format!(
                r#"tell application "System Events" to set picture of desktop {} to "{escaped}""#,
                monitor_index + 1
            )
        } else {
            format!(
                r#"tell application "System Events" to tell every desktop to set picture to "{escaped}""#
            )
        };
        let st = std::process::Command::new("osascript")
            .args(["-e", &script])
            .status()
            .map_err(|e| FluxError::Network(format!("设置 macOS 壁纸失败：{e}")))?;
        if !st.success() {
            return Err(FluxError::Network("osascript 设置壁纸失败，请检查系统自动化权限".into()));
        }
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        let _ = monitor_index;
        use std::os::windows::process::CommandExt;
        let escaped = path.replace('\'', "''");
        let ps = format!(
            "Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public class W {{ [DllImport(\"user32.dll\", CharSet=CharSet.Auto)] public static extern int SystemParametersInfo(int uAction, int uParam, string lpvParam, int fuWinIni); }}'; [W]::SystemParametersInfo(20, 0, '{escaped}', 3)"
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .creation_flags(0x08000000)
            .status();
        return Ok(());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = monitor_index;
        let uri = format!("file://{path}");
        let _ = std::process::Command::new("gsettings")
            .args(["set", "org.gnome.desktop.background", "picture-uri", &uri])
            .status();
        let _ = std::process::Command::new("gsettings")
            .args(["set", "org.gnome.desktop.background", "picture-uri-dark", &uri])
            .status();
        let _ = std::process::Command::new("feh")
            .args(["--bg-fill", path])
            .status();
        Ok(())
    }
}

/// Searches Radio Browser public directory (30,000+ free global internet radio stations).
pub async fn search_radio_stations(
    router: &NetworkRouter,
    query: &str,
    tag: &str,
) -> FluxResult<Vec<RadioStation>> {
    let mut qs = vec!["limit=30".to_string(), "hidebroken=true".to_string(), "order=clickcount".to_string(), "reverse=true".to_string()];
    if !query.trim().is_empty() {
        let q: String = url::form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
        qs.push(format!("name={q}"));
    }
    if !tag.trim().is_empty() {
        let t: String = url::form_urlencoded::byte_serialize(tag.trim().as_bytes()).collect();
        qs.push(format!("tag={t}"));
    }
    let query_str = qs.join("&");
    let mirrors = [
        format!("https://de1.api.radio-browser.info/json/stations/search?{query_str}"),
        format!("https://nl1.api.radio-browser.info/json/stations/search?{query_str}"),
    ];
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay/0.2".into());
    let opts = RequestOptions {
        headers,
        timeout: Duration::from_secs(10),
        max_retries: 0,
    };
    let mut body = String::new();
    for url in &mirrors {
        if let Ok(t) = router.get_text(RoutePolicy::Direct, url, &opts).await {
            body = t;
            break;
        }
    }
    if body.is_empty() {
        return Err(FluxError::Network("无法连接全球电台目录，请稍后重试".into()));
    }
    let arr: Vec<Value> = serde_json::from_str(&body)
        .map_err(|e| FluxError::ParseError(format!("电台目录解析失败：{e}")))?;
    let mut out = Vec::new();
    for s in arr {
        let stream = s
            .get("url_resolved")
            .or_else(|| s.get("url"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if stream.is_empty() {
            continue;
        }
        out.push(RadioStation {
            id: s.get("stationuuid").and_then(Value::as_str).unwrap_or_default().to_string(),
            name: s.get("name").and_then(Value::as_str).unwrap_or("电台").trim().to_string(),
            url: stream.to_string(),
            country: s.get("country").and_then(Value::as_str).unwrap_or_default().to_string(),
            tags: s.get("tags").and_then(Value::as_str).unwrap_or_default().to_string(),
            favicon: s.get("favicon").and_then(Value::as_str).unwrap_or_default().to_string(),
            bitrate: s.get("bitrate").and_then(Value::as_u64).unwrap_or(0),
        });
    }
    Ok(out)
}

/// Fetches live trending topics from V2EX, Hacker News, GitHub Trending, or Bangumi.
pub async fn fetch_hot_board(router: &NetworkRouter, source: &str) -> FluxResult<Vec<HotTopic>> {
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay/0.2".into());
    let opts = RequestOptions {
        headers,
        timeout: Duration::from_secs(12),
        max_retries: 0,
    };
    let mut out = Vec::new();
    match source {
        "v2ex" => {
            let text = router
                .get_text(RoutePolicy::Proxy, "https://www.v2ex.com/api/topics/hot.json", &opts)
                .await?;
            let arr: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
            for it in arr.into_iter().take(25) {
                out.push(HotTopic {
                    id: it.get("id").and_then(Value::as_u64).unwrap_or(0).to_string(),
                    title: it.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
                    url: it.get("url").and_then(Value::as_str).unwrap_or_default().to_string(),
                    source: "V2EX".into(),
                    hot: format!("{} 回复", it.get("replies").and_then(Value::as_u64).unwrap_or(0)),
                    sub: it.pointer("/node/title").and_then(Value::as_str).unwrap_or_default().to_string(),
                });
            }
        }
        "github" => {
            let html = router
                .get_text(RoutePolicy::Proxy, "https://github.com/trending", &opts)
                .await?;
            let doc = Html::parse_document(&html);
            if let Ok(art_sel) = Selector::parse("article.Box-row") {
                let h2_sel = Selector::parse("h2 a").unwrap();
                let p_sel = Selector::parse("p").unwrap();
                for (i, art) in doc.select(&art_sel).take(25).enumerate() {
                    if let Some(a) = art.select(&h2_sel).next() {
                        let href = a.value().attr("href").unwrap_or_default();
                        let name = a.text().collect::<Vec<_>>().join("").split_whitespace().collect::<Vec<_>>().join(" ");
                        let desc = art
                            .select(&p_sel)
                            .next()
                            .map(|p| p.text().collect::<Vec<_>>().join(" ").trim().to_string())
                            .unwrap_or_default();
                        out.push(HotTopic {
                            id: format!("gh-{i}"),
                            title: name,
                            url: format!("https://github.com{href}"),
                            source: "GitHub Trending".into(),
                            hot: format!("#{}", i + 1),
                            sub: desc,
                        });
                    }
                }
            }
        }
        "hn" => {
            let text = router
                .get_text(
                    RoutePolicy::Proxy,
                    "https://hn.algolia.com/api/v1/search?tags=front_page&hitsPerPage=25",
                    &opts,
                )
                .await?;
            let v: Value = serde_json::from_str(&text).unwrap_or_default();
            if let Some(hits) = v.get("hits").and_then(Value::as_array) {
                for it in hits {
                    let oid = it.get("objectID").and_then(Value::as_str).unwrap_or_default();
                    let url = it
                        .get("url")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("https://news.ycombinator.com/item?id={oid}"));
                    out.push(HotTopic {
                        id: oid.to_string(),
                        title: it.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
                        url,
                        source: "Hacker News".into(),
                        hot: format!("{} 分", it.get("points").and_then(Value::as_u64).unwrap_or(0)),
                        sub: format!("{} 评论", it.get("num_comments").and_then(Value::as_u64).unwrap_or(0)),
                    });
                }
            }
        }
        _ => {
            // Bangumi daily trending
            let text = router
                .get_text(RoutePolicy::Direct, "https://api.bgm.tv/calendar", &opts)
                .await?;
            let days: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
            for day in days {
                if let Some(items) = day.get("items").and_then(Value::as_array) {
                    for it in items.iter().take(5) {
                        let name = it
                            .get("name_cn")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .or_else(|| it.get("name").and_then(Value::as_str))
                            .unwrap_or_default();
                        let id = it.get("id").and_then(Value::as_u64).unwrap_or(0);
                        let score = it.pointer("/rating/score").and_then(Value::as_f64).unwrap_or(0.0);
                        out.push(HotTopic {
                            id: format!("bgm-{id}"),
                            title: name.to_string(),
                            url: format!("https://bgm.tv/subject/{id}"),
                            source: "Bangumi".into(),
                            hot: if score > 0.0 { format!("★ {score:.1}") } else { "新番".into() },
                            sub: day.pointer("/weekday/cn").and_then(Value::as_str).unwrap_or_default().to_string(),
                        });
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Parses a local TXT / Markdown / EPUB ebook into structured chapters & paragraphs.
pub fn parse_local_ebook(path: &str) -> FluxResult<Value> {
    let p = Path::new(path.trim());
    let title = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("本地电子书")
        .to_string();

    if p.extension().and_then(|s| s.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("epub")) {
        return parse_epub_ebook(p, &title);
    }

    let raw = std::fs::read_to_string(p)
        .map_err(|e| FluxError::Network(format!("无法读取电子书文件：{e}")))?;
    let ch_re = regex::Regex::new(r"^(第[零一二三四五六七八九十百千万0-9]+[章回节卷].*|#+\s+.+|Chapter\s+\d+.*)$").unwrap();

    let mut chapters: Vec<(String, Vec<String>)> = Vec::new();
    let mut cur_title = "正文".to_string();
    let mut cur_paras: Vec<String> = Vec::new();

    for line in raw.replace("\r\n", "\n").lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if ch_re.is_match(t) && t.chars().count() <= 60 {
            if !cur_paras.is_empty() {
                chapters.push((cur_title, std::mem::take(&mut cur_paras)));
            }
            cur_title = t.trim_start_matches('#').trim().to_string();
        } else {
            cur_paras.push(t.to_string());
            if cur_paras.len() >= 120 && chapters.is_empty() {
                // Auto-split plain books without chapter headings every 120 paragraphs
                chapters.push((format!("第 {} 节", chapters.len() + 1), std::mem::take(&mut cur_paras)));
                cur_title = format!("第 {} 节", chapters.len() + 1);
            }
        }
    }
    if !cur_paras.is_empty() || chapters.is_empty() {
        chapters.push((cur_title, cur_paras));
    }
    let out_chapters: Vec<Value> = chapters
        .into_iter()
        .enumerate()
        .map(|(i, (t, paras))| {
            json!({
                "id": format!("ch_{i}"),
                "title": t,
                "paragraphs": paras
            })
        })
        .collect();
    Ok(json!({ "title": title, "chapters": out_chapters }))
}

fn parse_epub_ebook(path: &Path, title: &str) -> FluxResult<Value> {
    let list_out = std::process::Command::new("unzip")
        .args(["-Z1", &path.to_string_lossy()])
        .output()
        .map_err(|e| FluxError::Network(format!("解析 EPUB 需要系统 unzip 工具：{e}")))?;
    if !list_out.status.success() {
        return Err(FluxError::ParseError("无法读取 EPUB 压缩目录".into()));
    }
    let mut entries: Vec<String> = String::from_utf8_lossy(&list_out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            (low.ends_with(".xhtml") || low.ends_with(".html") || low.ends_with(".htm"))
                && !low.contains("nav.")
                && !low.contains("toc.")
        })
        .map(str::to_string)
        .collect();
    entries.sort();

    let p_sel = Selector::parse("p, h1, h2, h3, div").unwrap();
    let h_sel = Selector::parse("h1, h2, h3, title").unwrap();
    let mut chapters = Vec::new();
    for (idx, entry) in entries.into_iter().take(120).enumerate() {
        let Ok(out) = std::process::Command::new("unzip")
            .args(["-p", &path.to_string_lossy(), &entry])
            .output()
        else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let html = String::from_utf8_lossy(&out.stdout);
        let doc = Html::parse_document(&html);
        let ch_title = doc
            .select(&h_sel)
            .next()
            .map(|el| el.text().collect::<Vec<_>>().join(" ").trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("第 {} 章", idx + 1));
        let mut paras = Vec::new();
        for el in doc.select(&p_sel) {
            if el.value().name() == "div" && el.children().count() > 2 {
                continue;
            }
            let txt = el.text().collect::<Vec<_>>().join("").split_whitespace().collect::<Vec<_>>().join(" ");
            if !txt.is_empty() && txt.chars().count() >= 2 {
                paras.push(txt);
            }
        }
        if !paras.is_empty() {
            chapters.push(json!({
                "id": format!("epub_{idx}"),
                "title": ch_title,
                "paragraphs": paras
            }));
        }
    }
    if chapters.is_empty() {
        return Err(FluxError::ParseError("未能在 EPUB 中提取到正文文本".into()));
    }
    Ok(json!({ "title": title, "chapters": chapters }))
}

#[derive(Debug, Clone, Serialize)]
pub struct SubsonicSong {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: u64,
    pub stream_url: String,
}

/// Connects to a Navidrome / Subsonic / Airsonic server and lists/searches songs with direct stream URLs.
pub async fn subsonic_list_songs(
    router: &NetworkRouter,
    server: &str,
    user: &str,
    password: &str,
    query: &str,
) -> FluxResult<Vec<SubsonicSong>> {
    let base = server.trim().trim_end_matches('/');
    if base.is_empty() || user.trim().is_empty() {
        return Err(FluxError::InvalidArgument("请填写 Navidrome/Subsonic 服务器地址与用户名".into()));
    }
    let u: String = url::form_urlencoded::byte_serialize(user.trim().as_bytes()).collect();
    let p: String = url::form_urlencoded::byte_serialize(password.as_bytes()).collect();
    let auth_qs = format!("u={u}&p={p}&v=1.16.1&c=FluxPlay&f=json");
    let endpoint = if query.trim().is_empty() {
        format!("{base}/rest/getRandomSongs.view?size=30&{auth_qs}")
    } else {
        let q: String = url::form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
        format!("{base}/rest/search3.view?query={q}&songCount=30&albumCount=0&artistCount=0&{auth_qs}")
    };
    let opts = RequestOptions {
        headers: HashMap::new(),
        timeout: Duration::from_secs(12),
        max_retries: 0,
    };
    let text = router.get_text(RoutePolicy::Direct, &endpoint, &opts).await?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| FluxError::ParseError(format!("Subsonic 响应解析失败：{e}")))?;
    let songs_arr = v
        .pointer("/subsonic-response/randomSongs/song")
        .or_else(|| v.pointer("/subsonic-response/searchResult3/song"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for s in songs_arr {
        let id = s.get("id").and_then(Value::as_str).unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        out.push(SubsonicSong {
            id: id.to_string(),
            title: s.get("title").and_then(Value::as_str).unwrap_or("未知曲目").to_string(),
            artist: s.get("artist").and_then(Value::as_str).unwrap_or("未知歌手").to_string(),
            album: s.get("album").and_then(Value::as_str).unwrap_or_default().to_string(),
            duration: s.get("duration").and_then(Value::as_u64).unwrap_or(0),
            stream_url: format!("{base}/rest/stream.view?id={id}&{auth_qs}"),
        });
    }
    Ok(out)
}

/// Fetches and parses a generic RSS 2.0 or Atom XML feed into HotTopic entries.
pub async fn fetch_rss_feed(router: &NetworkRouter, url: &str) -> FluxResult<Vec<HotTopic>> {
    let clean = url.trim();
    if clean.is_empty() {
        return Err(FluxError::InvalidArgument("请输入 RSS 订阅地址".into()));
    }
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay-RSS/0.2".into());
    let opts = RequestOptions {
        headers,
        timeout: Duration::from_secs(12),
        max_retries: 0,
    };
    let xml = router.get_text(RoutePolicy::Proxy, clean, &opts).await?;
    let doc = Html::parse_fragment(&xml);
    let item_sel = Selector::parse("item, entry").unwrap();
    let title_sel = Selector::parse("title").unwrap();
    let link_sel = Selector::parse("link").unwrap();
    let date_sel = Selector::parse("pubdate, updated, published").unwrap();

    let mut out = Vec::new();
    for (i, node) in doc.select(&item_sel).take(30).enumerate() {
        let title = node
            .select(&title_sel)
            .next()
            .map(|el| el.text().collect::<Vec<_>>().join("").trim().to_string())
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let link = node
            .select(&link_sel)
            .next()
            .map(|el| {
                el.value()
                    .attr("href")
                    .map(str::to_string)
                    .unwrap_or_else(|| el.text().collect::<Vec<_>>().join("").trim().to_string())
            })
            .unwrap_or_default();
        let date = node
            .select(&date_sel)
            .next()
            .map(|el| el.text().collect::<Vec<_>>().join("").trim().chars().take(16).collect::<String>())
            .unwrap_or_default();
        out.push(HotTopic {
            id: format!("rss-{i}"),
            title,
            url: link,
            source: "RSS".into(),
            hot: date,
            sub: clean.to_string(),
        });
    }
    Ok(out)
}
