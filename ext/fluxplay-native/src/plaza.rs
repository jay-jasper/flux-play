//! Non-video entertainment backends:
//! - wallpapers of several sites, saved and set on the desktop (macOS, Windows, Linux)
//! - the stations of the Radio Browser directory
//! - what is talked about on Hacker News, V2EX, GitHub Trending and Bangumi, and any RSS or Atom feed
//! - the songs of a Navidrome or Subsonic server

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use flux_core::{FluxError, FluxResult, RoutePolicy};
use flux_net::{NetworkRouter, RequestOptions};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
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

/// The displays a wallpaper can be set on: `-1` for all. Only macOS sets them one by one.
pub fn list_desktop_monitors() -> Vec<Value> {
    let mut out = vec![json!({ "index": -1, "name": "所有显示器" })];
    #[cfg(target_os = "macos")]
    out.extend(crate::privacy::screen_names().into_iter().enumerate().map(|(i, name)| json!({ "index": i, "name": name })));
    out
}

/// The kind of picture `bytes` are, by how they begin; `None` for anything else, as an error page.
fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

/// Downloads a wallpaper into `壁纸` beside the downloads. The same picture has the same file: it is
/// loaded once, however often it comes up.
pub async fn download_wallpaper_only(
    router: &NetworkRouter,
    download_dir: &Path,
    url: &str,
    name: &str,
) -> FluxResult<String> {
    let dir = download_dir.join("壁纸");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| FluxError::Internal(format!("创建壁纸目录失败：{e}")))?;
    let safe: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(40)
        .collect();
    // FNV-1a: the same in every version, unlike the standard library's.
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let stem = format!("{}_{hash:016x}", if safe.is_empty() { "wallpaper" } else { &safe });
    let ending = format!("_{hash:016x}.");
    if let Ok(mut there) = tokio::fs::read_dir(&dir).await {
        while let Ok(Some(file)) = there.next_entry().await {
            if file.file_name().to_string_lossy().contains(&ending) {
                return Ok(file.path().to_string_lossy().to_string());
            }
        }
    }
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay/0.2".into());
    let policy = if url.contains("bing.com") { RoutePolicy::Direct } else { RoutePolicy::Proxy };
    let resp = router
        .get_bytes_range(policy, url, 0, None, &headers, Duration::from_secs(60))
        .await?;
    if resp.status >= 400 {
        return Err(FluxError::Network(format!("壁纸没有下载下来（HTTP {}）", resp.status)));
    }
    let kind = picture_kind(&resp.body).ok_or_else(|| FluxError::ParseError("网站给出的不是图片".into()))?;
    let file = dir.join(format!("{stem}.{kind}"));
    // Whole or not at all: half a picture would be taken for it the next time.
    let part = dir.join(format!("{stem}.part"));
    let saved = async {
        tokio::fs::write(&part, &resp.body).await?;
        tokio::fs::rename(&part, &file).await
    };
    saved.await.map_err(|e| FluxError::Internal(format!("保存壁纸失败：{e}")))?;
    Ok(file.to_string_lossy().to_string())
}

/// Sets a wallpaper, downloading it first when it is remote, on one display or (`-1`) on all.
pub async fn set_desktop_wallpaper(
    router: &NetworkRouter,
    download_dir: &Path,
    url_or_path: &str,
    name: &str,
    monitor_index: i32,
) -> FluxResult<String> {
    let target = if url_or_path.starts_with("http://") || url_or_path.starts_with("https://") {
        download_wallpaper_only(router, download_dir, url_or_path, name).await?
    } else {
        url_or_path.trim().to_string()
    };
    if !Path::new(&target).is_file() {
        return Err(FluxError::NotFound(format!("找不到这张图片：{target}")));
    }
    let path = target.clone();
    tokio::task::spawn_blocking(move || apply_os_wallpaper(&path, monitor_index))
        .await
        .map_err(|e| FluxError::Internal(e.to_string()))??;
    Ok(target)
}

#[cfg(target_os = "macos")]
fn apply_os_wallpaper(path: &str, monitor_index: i32) -> FluxResult<()> {
    crate::privacy::set_wallpaper(path, monitor_index).map_err(FluxError::Internal)
}

#[cfg(target_os = "windows")]
fn apply_os_wallpaper(path: &str, _monitor_index: i32) -> FluxResult<()> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, data: *const u16, flags: u32) -> i32;
    }
    const SPI_SETDESKWALLPAPER: u32 = 20;
    const SAVE_AND_TELL: u32 = 3;
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    if unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, wide.as_ptr(), SAVE_AND_TELL) } == 0 {
        return Err(FluxError::Internal(format!("Windows 没有接受这张壁纸：{}", std::io::Error::last_os_error())));
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn apply_os_wallpaper(path: &str, _monitor_index: i32) -> FluxResult<()> {
    let ran = |name: &str, args: &[&str]| std::process::Command::new(name).args(args).status().is_ok_and(|s| s.success());
    let uri = url::Url::from_file_path(path).map_err(|()| FluxError::InvalidArgument("图片地址不对".into()))?.to_string();
    let gnome = ran("gsettings", &["set", "org.gnome.desktop.background", "picture-uri", &uri]);
    if gnome {
        // Only newer versions know this one.
        let _ = ran("gsettings", &["set", "org.gnome.desktop.background", "picture-uri-dark", &uri]);
    }
    if gnome || ran("feh", &["--bg-fill", path]) {
        return Ok(());
    }
    Err(FluxError::Internal("没有设置成功：目前只支持 GNOME 桌面，或装有 feh 的窗口管理器".into()))
}

/// A page of 30 stations of the Radio Browser directory, from page 1.
pub async fn search_radio_stations(
    router: &NetworkRouter,
    query: &str,
    tag: &str,
    page: u32,
) -> FluxResult<Vec<RadioStation>> {
    let mut qs = vec!["limit=30".to_string(), format!("offset={}", page.saturating_sub(1) * 30), "hidebroken=true".to_string(), "order=clickcount".to_string(), "reverse=true".to_string()];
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
        format!("https://de2.api.radio-browser.info/json/stations/search?{query_str}"),
        format!("https://all.api.radio-browser.info/json/stations/search?{query_str}"),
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
        let stream = ["url_resolved", "url"]
            .iter()
            .filter_map(|k| s.get(*k).and_then(Value::as_str))
            .find(|u| !u.is_empty())
            .unwrap_or_default();
        // AVFoundation opens no Ogg.
        let ogg = s.get("codec").and_then(Value::as_str).is_some_and(|c| ["OGG", "OPUS"].contains(&c.to_uppercase().as_str()));
        if stream.is_empty() || (ogg && cfg!(target_os = "macos")) {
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
            let arr: Vec<Value> = serde_json::from_str(&text).map_err(|_| FluxError::ParseError("热榜的格式变了".into()))?;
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
            let v: Value = serde_json::from_str(&text).map_err(|_| FluxError::ParseError("热榜的格式变了".into()))?;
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
            let days: Vec<Value> = serde_json::from_str(&text).map_err(|_| FluxError::ParseError("放送表的格式变了".into()))?;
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
    let status = v.pointer("/subsonic-response/status").and_then(Value::as_str);
    if status != Some("ok") {
        let why = v.pointer("/subsonic-response/error/message").and_then(Value::as_str);
        return Err(FluxError::Network(why.map_or_else(|| "这个地址不是 Subsonic 服务器".to_string(), |w| format!("服务器没有接受：{w}"))));
    }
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

/// The entries of an RSS or Atom feed.
pub async fn fetch_rss_feed(router: &NetworkRouter, url: &str) -> FluxResult<Vec<HotTopic>> {
    let clean = url.trim();
    if !clean.starts_with("http://") && !clean.starts_with("https://") {
        return Err(FluxError::InvalidArgument("请输入 http 或 https 开头的订阅地址".into()));
    }
    let mut headers = HashMap::new();
    headers.insert("User-Agent".into(), "FluxPlay-RSS/0.2".into());
    let opts = RequestOptions {
        headers,
        timeout: Duration::from_secs(12),
        max_retries: 0,
    };
    let xml = router.get_text(RoutePolicy::Proxy, clean, &opts).await?;
    let found = feed_entries(&xml, clean)?;
    if found.is_empty() {
        return Err(FluxError::NotFound("这个地址里没有 RSS 或 Atom 条目".into()));
    }
    Ok(found)
}

#[derive(Default)]
struct Entry {
    title: String,
    /// The page of the entry, then what stands in for it.
    link: String,
    guid: String,
    date: String,
}

fn feed_entries(xml: &str, address: &str) -> FluxResult<Vec<HotTopic>> {
    let wrong = |e: String| FluxError::ParseError(format!("订阅内容读不出来：{e}"));
    let attribute = |tag: &BytesStart, name: &str| {
        let found = tag.attributes().flatten().find(|a| a.key.as_ref() == name.as_bytes());
        found.and_then(|a| a.unescape_value().ok()).map(|v| v.into_owned())
    };
    let base = url::Url::parse(address).ok();
    let mut reader = Reader::from_str(xml.trim_start_matches('\u{feff}').trim_start());
    reader.config_mut().check_end_names = false;
    let mut out: Vec<HotTopic> = vec![];
    let mut entry: Option<Entry> = None;
    // The names of the elements open inside the entry.
    let mut inside: Vec<String> = vec![];
    while out.len() < 30 {
        let event = reader.read_event().map_err(|e| wrong(e.to_string()))?;
        let mut said = String::new();
        match &event {
            Event::Start(tag) | Event::Empty(tag) => {
                let name = String::from_utf8_lossy(tag.name().as_ref()).to_ascii_lowercase();
                let Some(now) = &mut entry else {
                    if name == "item" || name == "entry" {
                        entry = Some(Entry::default());
                        inside.clear();
                    }
                    continue;
                };
                // Atom's stands in an attribute, beside others to the comments or a file.
                if name == "link" && inside.is_empty() && attribute(tag, "rel").is_none_or(|r| r == "alternate") {
                    if let Some(href) = attribute(tag, "href") {
                        now.link = href;
                    }
                }
                if matches!(event, Event::Start(_)) {
                    inside.push(name);
                }
                continue;
            }
            Event::Text(t) => said.push_str(&t.unescape().map_or_else(|_| String::from_utf8_lossy(t).into_owned(), |t| t.into_owned())),
            Event::CData(t) => said.push_str(&String::from_utf8_lossy(t)),
            Event::End(tag) => {
                let name = String::from_utf8_lossy(tag.name().as_ref()).to_ascii_lowercase();
                if name == "item" || name == "entry" {
                    let Some(done) = entry.take() else { continue };
                    let title = done.title.split_whitespace().collect::<Vec<_>>().join(" ");
                    // Only pages: a feed is not to open anything else on this computer.
                    let page = [done.link.trim(), done.guid.trim()].into_iter().filter(|l| !l.is_empty()).find_map(|l| {
                        let page = url::Url::parse(l).ok().or_else(|| base.as_ref()?.join(l).ok())?;
                        matches!(page.scheme(), "http" | "https").then(|| page.to_string())
                    });
                    if !title.is_empty() {
                        out.push(HotTopic {
                            id: format!("rss-{}", out.len()),
                            title,
                            url: page.unwrap_or_default(),
                            source: "RSS".into(),
                            hot: done.date.trim().chars().take(16).collect(),
                            sub: address.to_string(),
                        });
                    }
                } else if inside.last() == Some(&name) {
                    inside.pop();
                }
                continue;
            }
            Event::Eof => break,
            _ => continue,
        }
        let (Some(now), [name]) = (&mut entry, inside.as_slice()) else { continue };
        match name.as_str() {
            "title" => now.title.push_str(&said),
            "link" => now.link.push_str(&said),
            "guid" if said.trim().starts_with("http") => now.guid.push_str(&said),
            "pubdate" | "updated" | "published" | "dc:date" if now.date.is_empty() => now.date = said,
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn feeds_lead_to_their_pages() {
        let rss = r#"<?xml version="1.0"?><rss><channel><title>S</title><link>https://ex.com</link>
            <item><title>Plain &amp; simple</title><link>https://ex.com/a?x=1&amp;y=2</link><pubDate>Thu, 31 Dec 2026 10:00</pubDate><media:content><title>not this</title></media:content></item>
            <item><title><![CDATA[CDATA 标题]]></title><link><![CDATA[/b]]></link></item>
            <item><title>by guid</title><guid>https://ex.com/c</guid></item>
            <item><title>bad</title><link>file:///etc/passwd</link></item></channel></rss>"#;
        let all = feed_entries(rss, "https://ex.com/feed").unwrap();
        let of = |i: usize| (all[i].title.as_str(), all[i].url.as_str());
        assert_eq!(of(0), ("Plain & simple", "https://ex.com/a?x=1&y=2"));
        assert_eq!(all[0].hot, "Thu, 31 Dec 2026");
        assert_eq!(of(1), ("CDATA 标题", "https://ex.com/b"));
        assert_eq!(of(2), ("by guid", "https://ex.com/c"));
        assert_eq!(of(3), ("bad", ""));

        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><link href="https://ex.com"/><entry><title>One</title>
            <link rel="replies" href="https://ex.com/r"/><link href="https://ex.com/one"/><updated>2026-12-31T00:00:00Z</updated></entry></feed>"#;
        let all = feed_entries(atom, "https://ex.com/atom").unwrap();
        assert_eq!((all[0].url.as_str(), all[0].hot.as_str()), ("https://ex.com/one", "2026-12-31T00:00"));
        assert!(feed_entries("<html><body>no feed</body></html>", "https://ex.com").unwrap().is_empty());
    }

    /// Answers each request in turn with a status and a body.
    async fn server(answers: Vec<(&'static str, Vec<u8>)>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            for (status, body) in answers {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0u8; 2048]).await;
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            }
        });
        address
    }

    #[tokio::test]
    async fn only_pictures_are_kept_and_each_once() {
        let dir = std::env::temp_dir().join(format!("flux_wall_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let router = NetworkRouter::new(None).unwrap();
        let png = vec![0x89, b'P', b'N', b'G', 1, 2];
        let at = server(vec![("404 Not Found", b"<html>".to_vec()), ("200 OK", b"<html>".to_vec()), ("200 OK", png)]).await;
        let url = format!("{at}/a.jpg");
        assert!(download_wallpaper_only(&router, &dir, &url, "a b").await.is_err());
        assert!(download_wallpaper_only(&router, &dir, &url, "a b").await.is_err());
        let file = download_wallpaper_only(&router, &dir, &url, "a b").await.unwrap();
        assert!(file.ends_with(".png"));
        // The server answers no more: it is taken from the folder.
        assert_eq!(download_wallpaper_only(&router, &dir, &url, "auto").await.unwrap(), file);
        assert_eq!(std::fs::read_dir(dir.join("壁纸")).unwrap().count(), 1);
        assert!(set_desktop_wallpaper(&router, &dir, "/no/such/picture.png", "x", -1).await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_refused_login_is_said() {
        let no = br#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong username or password"}}}"#;
        let yes = br#"{"subsonic-response":{"status":"ok","randomSongs":{"song":[{"id":"1","title":"T"}]}}}"#;
        let at = server(vec![("200 OK", no.to_vec()), ("200 OK", yes.to_vec())]).await;
        let router = NetworkRouter::new(None).unwrap();
        let refused = subsonic_list_songs(&router, &at, "u", "bad", "").await.unwrap_err();
        assert!(refused.to_string().contains("Wrong username"));
        assert_eq!(subsonic_list_songs(&router, &at, "u", "good", "").await.unwrap().len(), 1);
    }
}
