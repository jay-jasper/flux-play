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

/// Searches Wallhaven v1 public API (SFW purity `100` by default).
pub async fn search_wallpapers(
    router: &NetworkRouter,
    query: &str,
    categories: &str,
    sorting: &str,
    color: &str,
    page: u32,
) -> FluxResult<Vec<WallpaperItem>> {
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
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay/0.2".into());
    let opts = RequestOptions {
        headers,
        timeout: Duration::from_secs(12),
        max_retries: 0,
    };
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

/// Downloads a wallpaper (if remote URL) into `downloads/壁纸/` and applies it to all desktops.
pub async fn set_desktop_wallpaper(
    router: &NetworkRouter,
    download_dir: &Path,
    url_or_path: &str,
    name: &str,
) -> FluxResult<String> {
    let target_path = if url_or_path.starts_with("http://") || url_or_path.starts_with("https://") {
        let dir = download_dir.join("壁纸");
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|e| FluxError::Network(format!("创建壁纸目录失败：{e}")))?;
        let ext = if url_or_path.ends_with(".png") { "png" } else { "jpg" };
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
        let resp = router
            .get_bytes_range(RoutePolicy::Proxy, url_or_path, 0, None, &headers, Duration::from_secs(25))
            .await?;
        tokio::fs::write(&file, &resp.body)
            .await
            .map_err(|e| FluxError::Network(format!("保存壁纸失败：{e}")))?;
        file.to_string_lossy().to_string()
    } else {
        url_or_path.trim().to_string()
    };

    apply_os_wallpaper(&target_path)?;
    Ok(target_path)
}

fn apply_os_wallpaper(path: &str) -> FluxResult<()> {
    #[cfg(target_os = "macos")]
    {
        let escaped = path.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            r#"tell application "System Events" to tell every desktop to set picture to "{escaped}""#
        );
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

/// Parses a local TXT / Markdown ebook into structured chapters & paragraphs.
pub fn parse_local_ebook(path: &str) -> FluxResult<Value> {
    let p = Path::new(path.trim());
    let raw = std::fs::read_to_string(p)
        .map_err(|e| FluxError::Network(format!("无法读取电子书文件：{e}")))?;
    let title = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("本地电子书")
        .to_string();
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
