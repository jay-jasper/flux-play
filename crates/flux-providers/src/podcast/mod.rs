//! Podcasts: found in Apple's public directory, heard from the feeds their makers publish.
//!
//! An album's id is its number in the directory, or the address of a feed the user pasted. A track's
//! id is the address of its sound.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::json::{encode, first_text, list, number, plain, text};

const ROUTE: RoutePolicy = RoutePolicy::Direct;
const PAGE: usize = 50;
const GENRES: &[(&str, &str)] = &[
    ("", "热门"),
    ("1489", "新闻"),
    ("1303", "喜剧"),
    ("1324", "社会与文化"),
    ("1321", "商务"),
    ("1318", "科技"),
    ("1304", "教育"),
    ("1487", "历史"),
    ("1488", "真实犯罪"),
    ("1310", "音乐"),
    ("1309", "影视"),
    ("1301", "艺术"),
    ("1533", "科学"),
    ("1512", "健康与健身"),
    ("1502", "休闲"),
    ("1545", "体育"),
    ("1305", "儿童与家庭"),
    ("1483", "小说"),
];

#[derive(Debug, Clone, Default)]
struct Feed {
    title: String,
    author: String,
    about: String,
    cover: String,
    tracks: Vec<AudioTrack>,
}

pub struct PodcastProvider {
    router: Arc<NetworkRouter>,
    /// The feeds heard lately: some are of many megabytes.
    feeds: Mutex<Vec<(String, Instant, Arc<Feed>)>>,
}

fn options() -> RequestOptions {
    RequestOptions { timeout: Duration::from_secs(40), ..Default::default() }
}

/// `1:02:03`, `62:03` or a number of seconds.
fn seconds(raw: &str) -> u64 {
    raw.trim().split(':').fold(0, |n, part| n * 60 + part.parse::<f64>().unwrap_or(0.0) as u64)
}

fn attribute(e: &BytesStart, name: &str) -> String {
    e.try_get_attribute(name).ok().flatten().and_then(|a| a.unescape_value().ok().map(|v| v.to_string())).unwrap_or_default()
}

fn parse_feed(album: &str, xml: &str) -> FluxResult<Feed> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().check_end_names = false;
    let mut feed = Feed::default();
    let mut item: Option<AudioTrack> = None;
    let mut path: Vec<String> = Vec::new();
    let mut said = String::new();
    loop {
        let event = reader.read_event().map_err(|e| FluxError::ParseError(e.to_string()))?;
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "item" {
                    item = Some(AudioTrack { id: String::new(), album_id: album.to_string(), index: 0, title: String::new(), duration_secs: 0, is_free: true });
                } else if name == "enclosure" {
                    if let Some(t) = item.as_mut().filter(|t| t.id.is_empty()) {
                        t.id = attribute(e, "url");
                    }
                } else if name == "itunes:image" && item.is_none() && feed.cover.is_empty() {
                    feed.cover = attribute(e, "href");
                }
                if matches!(event, Event::Start(_)) {
                    path.push(name);
                }
                said.clear();
            }
            Event::Text(t) => said.push_str(&t.unescape().unwrap_or_default()),
            Event::CData(t) => said.push_str(&String::from_utf8_lossy(&t)),
            Event::End(_) => {
                let name = path.pop().unwrap_or_default();
                let value = std::mem::take(&mut said).trim().to_string();
                let parent = path.last().map_or("", String::as_str);
                match (name.as_str(), item.as_mut()) {
                    ("item", _) => feed.tracks.extend(item.take().filter(|t| !t.id.is_empty())),
                    ("title", Some(t)) if parent == "item" => t.title = value,
                    ("itunes:duration", Some(t)) => t.duration_secs = seconds(&value),
                    ("title", None) if parent == "channel" => feed.title = value,
                    ("itunes:author", None) => feed.author = value,
                    ("description", None) if parent == "channel" => feed.about = plain(&value),
                    ("url", None) if parent == "image" && feed.cover.is_empty() => feed.cover = value,
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if feed.title.is_empty() && feed.tracks.is_empty() {
        return Err(FluxError::ParseError("这个地址不是播客订阅".to_string()));
    }
    for (n, t) in feed.tracks.iter_mut().enumerate() {
        t.index = n as u32 + 1;
    }
    Ok(feed)
}

fn parse_found(json: &Value) -> Vec<AudioAlbum> {
    let of = |v: &Value| AudioAlbum {
        id: text(v, "/collectionId"),
        title: text(v, "/collectionName"),
        author: text(v, "/artistName"),
        cover_url: first_text(v, &["/artworkUrl600", "/artworkUrl100"]),
        summary: list(v, "/genres").iter().filter_map(Value::as_str).filter(|g| *g != "播客" && *g != "Podcasts").collect::<Vec<_>>().join(" · "),
        track_count: number(v, "/trackCount") as u32,
        play_count: 0,
        author_id: text(v, "/artistId"),
        is_paid: false,
    };
    list(json, "/results").iter().filter(|v| !text(v, "/feedUrl").is_empty()).map(of).collect()
}

/// The latest episodes as the directory lists them, 200 at most.
fn parse_episodes(album: &str, json: &Value) -> Feed {
    let show = json.pointer("/results/0").unwrap_or(&Value::Null);
    let tracks = list(json, "/results").iter().filter(|v| is_address(&text(v, "/episodeUrl"))).enumerate();
    Feed {
        title: text(show, "/collectionName"),
        author: text(show, "/artistName"),
        about: String::new(),
        cover: first_text(show, &["/artworkUrl600", "/artworkUrl100"]),
        tracks: tracks
            .map(|(n, v)| AudioTrack {
                id: text(v, "/episodeUrl"),
                album_id: album.to_string(),
                index: n as u32 + 1,
                title: text(v, "/trackName"),
                duration_secs: number(v, "/trackTimeMillis") / 1000,
                is_free: true,
            })
            .collect(),
    }
}

fn parse_top(json: &Value) -> Vec<AudioAlbum> {
    let of = |v: &Value| AudioAlbum {
        id: text(v, "/id/attributes/im:id"),
        title: text(v, "/im:name/label"),
        author: text(v, "/im:artist/label"),
        // The address says the size.
        cover_url: list(v, "/im:image").last().map(|i| text(i, "/label").replace("170x170bb", "600x600bb")).unwrap_or_default(),
        summary: text(v, "/summary/label"),
        track_count: 0,
        play_count: 0,
        author_id: String::new(),
        is_paid: false,
    };
    list(json, "/feed/entry").iter().map(of).filter(|a| !a.id.is_empty()).collect()
}

fn is_address(id: &str) -> bool {
    id.starts_with("http://") || id.starts_with("https://")
}

impl PodcastProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router, feeds: Mutex::default() }
    }

    async fn read(&self, album: &str, url: &str) -> FluxResult<Feed> {
        parse_feed(album, &self.router.get_text(ROUTE, url, &options()).await?)
    }

    /// The feed of a podcast in the directory. Some hosts do not show theirs to everyone: the
    /// directory then says the latest episodes itself.
    async fn listed(&self, album: &str) -> FluxResult<Feed> {
        let lookup = format!("https://itunes.apple.com/lookup?id={}", encode(album));
        let json: Value = self.router.get_json(ROUTE, &lookup, &options()).await?;
        let url = text(&json, "/results/0/feedUrl");
        let failed = if url.is_empty() {
            FluxError::NotFound("这个播客没有公开的订阅地址".to_string())
        } else {
            match self.read(album, &url).await {
                Ok(feed) => return Ok(feed),
                Err(e) => e,
            }
        };
        let json: FluxResult<Value> = self.router.get_json(ROUTE, &format!("{lookup}&country=cn&entity=podcastEpisode&limit=200"), &options()).await;
        json.ok().map(|j| parse_episodes(album, &j)).filter(|f| !f.tracks.is_empty()).ok_or(failed)
    }

    async fn feed(&self, album: &str) -> FluxResult<Arc<Feed>> {
        let mut kept = self.feeds.lock().await;
        kept.retain(|(_, at, _)| at.elapsed() < Duration::from_secs(1800));
        if let Some((_, _, feed)) = kept.iter().find(|(id, _, _)| id == album) {
            return Ok(feed.clone());
        }
        let feed = Arc::new(if is_address(album) { self.read(album, album).await? } else { self.listed(album).await? });
        if kept.len() >= 8 {
            kept.remove(0);
        }
        kept.push((album.to_string(), Instant::now(), feed.clone()));
        Ok(feed)
    }
}

#[async_trait]
impl AudioProvider for PodcastProvider {
    async fn fetch_discover(&self, category: Option<String>, filters: &Filters, page: u32) -> FluxResult<Vec<AudioAlbum>> {
        if page > 1 {
            return Ok(vec![]);
        }
        let genre = category.map(|c| format!("/genre={}", encode(&c))).unwrap_or_default();
        let url = format!("https://itunes.apple.com/{}/rss/toppodcasts/limit=100{genre}/json", encode(chosen(filters, "country", "cn")));
        Ok(parse_top(&self.router.get_json(ROUTE, &url, &options()).await?))
    }

    /// Finds podcasts by words, or opens the feed at an address.
    async fn search_albums(&self, query: &str, filters: &Filters, page: u32) -> FluxResult<Vec<AudioAlbum>> {
        let query = query.trim();
        if page > 1 {
            return Ok(vec![]);
        }
        if is_address(query) {
            let feed = self.feed(query).await?;
            return Ok(vec![AudioAlbum {
                id: query.to_string(),
                title: feed.title.clone(),
                author: feed.author.clone(),
                cover_url: feed.cover.clone(),
                summary: feed.about.clone(),
                track_count: feed.tracks.len() as u32,
                play_count: 0,
                author_id: String::new(),
                is_paid: false,
            }]);
        }
        let country = encode(chosen(filters, "country", "cn"));
        let url = format!("https://itunes.apple.com/search?media=podcast&country={country}&limit=100&term={}", encode(query));
        Ok(parse_found(&self.router.get_json(ROUTE, &url, &options()).await?))
    }

    async fn list_categories(&self) -> FluxResult<Vec<FilterOption>> {
        Ok(GENRES.iter().map(|(id, name)| FilterOption { id: id.to_string(), name: name.to_string() }).collect())
    }

    async fn list_filters(&self, _scope: &str) -> FluxResult<Vec<FilterGroup>> {
        let countries = [("cn", "中国大陆"), ("tw", "台湾"), ("hk", "香港"), ("us", "美国"), ("jp", "日本"), ("gb", "英国")];
        Ok(vec![FilterGroup::new("country", "地区", countries)])
    }

    async fn fetch_author(&self, author_id: &str, page: u32) -> FluxResult<Vec<AudioAlbum>> {
        if page > 1 {
            return Ok(vec![]);
        }
        let url = format!("https://itunes.apple.com/lookup?id={}&entity=podcast&country=cn&limit=100", encode(author_id));
        Ok(parse_found(&self.router.get_json(ROUTE, &url, &options()).await?))
    }

    async fn suggest(&self, _query: &str) -> FluxResult<Vec<String>> {
        Ok(vec![])
    }

    /// The latest first, as the feed lists them.
    async fn list_tracks(&self, album_id: &str, page: u32) -> FluxResult<Vec<AudioTrack>> {
        let feed = self.feed(album_id).await?;
        let from = (page.max(1) as usize - 1) * PAGE;
        Ok(feed.tracks.iter().skip(from).take(PAGE).cloned().collect())
    }

    async fn resolve_audio_stream(&self, track_id: &str) -> FluxResult<AudioStreamSource> {
        if !is_address(track_id) {
            return Err(FluxError::InvalidArgument("这一集没有声音地址".to_string()));
        }
        let path = track_id.split('?').next().unwrap_or("").to_lowercase();
        let mime_type = if path.ends_with(".m4a") || path.ends_with(".mp4") || path.ends_with(".aac") { "audio/mp4" } else { "audio/mpeg" };
        Ok(AudioStreamSource { track_id: track_id.to_string(), urls: vec![track_id.to_string()], headers: HashMap::new(), mime_type: mime_type.to_string(), transcript: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_directory_s_episodes() {
        let json = serde_json::json!({ "results": [
            { "kind": "podcast", "collectionName": "播客", "artistName": "某人", "artworkUrl600": "https://i/c.jpg" },
            { "kind": "podcast-episode", "trackName": "第二集", "episodeUrl": "https://a/2.m4a", "trackTimeMillis": 90500 },
            { "kind": "podcast-episode", "trackName": "付费的一集" },
        ] });
        let feed = parse_episodes("7", &json);
        assert_eq!((feed.title.as_str(), feed.author.as_str(), feed.tracks.len()), ("播客", "某人", 1));
        assert_eq!((feed.tracks[0].index, feed.tracks[0].title.as_str(), feed.tracks[0].duration_secs), (1, "第二集", 90));
    }

    #[test]
    fn reads_a_feed() {
        let xml = r#"<?xml version="1.0"?><rss><channel><title><![CDATA[早咖啡]]></title><itunes:author>声动 &amp; 活泼</itunes:author>
            <description><![CDATA[<p>每天<br>一集</p>]]></description><itunes:image href="https://i/c.png"/>
            <item><title>第二集 &lt;上&gt;</title><itunes:image href="x"/><enclosure url="https://a/2.mp3?x=1&amp;y=2" type="audio/mpeg"/><itunes:duration>1:02:03</itunes:duration></item>
            <item><title>没有声音</title></item>
            <item><title><![CDATA[第一集]]></title><enclosure url="https://a/1.m4a"></enclosure><itunes:duration>90</itunes:duration></item></channel></rss>"#;
        let feed = parse_feed("7", xml).unwrap();
        assert_eq!((feed.title.as_str(), feed.author.as_str(), feed.about.as_str(), feed.cover.as_str()), ("早咖啡", "声动 & 活泼", "每天一集", "https://i/c.png"));
        let told: Vec<_> = feed.tracks.iter().map(|t| (t.index, t.title.as_str(), t.id.as_str(), t.duration_secs)).collect();
        assert_eq!(told, [(1, "第二集 <上>", "https://a/2.mp3?x=1&y=2", 3723), (2, "第一集", "https://a/1.m4a", 90)]);
        assert!(parse_feed("7", "<html><body>404</body></html>").is_err());
    }
}
