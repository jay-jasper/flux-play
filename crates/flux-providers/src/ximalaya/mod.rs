use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use flux_auth::LocalAuthStore;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use futures_util::future::join_all;
use serde_json::Value;
use tokio::sync::OnceCell;

use crate::accounts::signed_in;
use crate::bilibili::mine::MINE;
use crate::json::{accepted, encode, first_text, list, number, text};

const SITE: &str = "https://www.ximalaya.com/";

/// Ximalaya audiobook & podcast provider with transcript & persistent mini-player support.
pub struct XimalayaProvider {
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
    /// Audio urls by track id, from the album lists.
    urls: RwLock<HashMap<String, Vec<String>>>,
    categories: OnceCell<Value>,
}

impl XimalayaProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self { router, auth, urls: RwLock::new(HashMap::new()), categories: OnceCell::new() }
    }

    async fn categories(&self) -> FluxResult<&Value> {
        let options = RequestOptions { timeout: Duration::from_secs(20), ..Default::default() };
        let url = format!("{SITE}revision/category/allCategoryInfo");
        self.categories.get_or_try_init(|| async { self.router.get_json(RoutePolicy::Direct, &url, &options).await }).await
    }

    async fn albums(&self, url: &str) -> FluxResult<Vec<AudioAlbum>> {
        let json: Value = self.router.get_json(RoutePolicy::Direct, url, &RequestOptions::default()).await?;
        // Some of its services say 0 where others say 200.
        let json = if text(&json, "/ret") == "0" { json } else { accepted(json, "/ret", 200, "喜马拉雅")? };
        Ok(parse_ximalaya_albums(&json))
    }

    /// As the user's account, if there is one.
    fn as_user(&self) -> RequestOptions {
        let mut headers = signed_in(&self.auth, "ximalaya");
        headers.insert("Referer".to_string(), SITE.to_string());
        RequestOptions { headers, ..Default::default() }
    }

    /// The albums the user follows, or has bought.
    async fn mine(&self, which: &str, page: u32) -> FluxResult<Vec<AudioAlbum>> {
        let list = if which == "follow" { "getSubscriptionSynthesize" } else { "getHasBroughtAlbums" };
        let url = format!("{SITE}revision/my/{list}?pageNum={}&pageSize=30", page.max(1));
        parse_mine(&self.router.get_json(RoutePolicy::Direct, &url, &self.as_user()).await?)
    }

    /// A page of a list. The free albums are picked out here, so a page of them is made of five.
    async fn pages(&self, filters: &Filters, page: u32, url: impl Fn(u32) -> String) -> FluxResult<Vec<AudioAlbum>> {
        let page = page.max(1);
        if chosen(filters, "price", "") != "free" {
            return self.albums(&url(page)).await;
        }
        // An empty page ends the list for who asked, so where all are paid the next ones are looked through.
        for part in page..page + 4 {
            let urls: Vec<String> = (part * 5 - 4..=part * 5).map(&url).collect();
            let pages: FluxResult<Vec<_>> = join_all(urls.iter().map(|u| self.albums(u))).await.into_iter().collect();
            let pages = pages?;
            let ended = pages.iter().any(Vec::is_empty);
            let free: Vec<_> = pages.into_iter().flatten().filter(|a| !a.is_paid).collect();
            if ended || !free.is_empty() {
                return Ok(free);
            }
        }
        Ok(vec![])
    }
}

#[async_trait]
impl AudioProvider for XimalayaProvider {
    /// `category` is one of `list_categories`, or `my:follow` and `my:bought`.
    async fn fetch_discover(&self, category: Option<String>, filters: &Filters, page: u32) -> FluxResult<Vec<AudioAlbum>> {
        let category = category.unwrap_or_else(|| "youshengshu".to_string());
        if let Some(which) = category.strip_prefix(MINE) {
            return self.mine(which, page).await;
        }
        let base = format!(
            "{SITE}revision/category/queryCategoryPageAlbums?category={}&subcategory={}&meta=&sort={}&perPage=30",
            encode(&category),
            encode(chosen(filters, "sub", "")),
            encode(chosen(filters, "sort", "0")),
        );
        self.pages(filters, page, |p| format!("{base}&page={p}")).await
    }

    async fn search_albums(&self, query: &str, filters: &Filters, page: u32) -> FluxResult<Vec<AudioAlbum>> {
        let base = format!(
            "https://search.ximalaya.com/front/v1?appid=0&condition={}&device=android&core=album&kw={}&rows=30",
            encode(chosen(filters, "sort", "relation")),
            encode(query.trim()),
        );
        self.pages(filters, page, |p| format!("{base}&page={p}")).await
    }

    async fn list_categories(&self) -> FluxResult<Vec<FilterOption>> {
        let groups = self.categories().await?;
        let all = list(groups, "/data").iter().flat_map(|g| list(g, "/categories"));
        Ok(all.map(|c| FilterOption { id: text(c, "/pinyin"), name: text(c, "/displayName") }).collect())
    }

    async fn list_filters(&self, scope: &str) -> FluxResult<Vec<FilterGroup>> {
        if scope.starts_with(MINE) {
            return Ok(vec![]);
        }
        let price = FilterGroup::new("price", "费用", [("", "全部"), ("free", "只看免费")]);
        if scope == "search" {
            let sort = FilterGroup::new("sort", "排序", [("relation", "最相关"), ("play", "最多播放"), ("recent", "最近更新")]);
            return Ok(vec![sort, price]);
        }
        let mut all = list(self.categories().await?, "/data").iter().flat_map(|g| list(g, "/categories"));
        let of = all.find(|c| text(c, "/pinyin") == scope).map_or(&[][..], |c| list(c, "/subcategories"));
        let subs = of.iter().map(|s| (text(s, "/code"), text(s, "/displayValue")));
        let subs = std::iter::once((String::new(), "全部类型".to_string())).chain(subs);
        let sort = FilterGroup::new("sort", "排序", [("0", "综合"), ("1", "最近更新"), ("2", "最多播放")]);
        Ok(vec![FilterGroup::new("sub", "类型", subs), sort, price])
    }

    async fn fetch_author(&self, author_id: &str, page: u32) -> FluxResult<Vec<AudioAlbum>> {
        let url = format!("{SITE}revision/user/pub?page={}&pageSize=30&keyWord=&uid={}&orderType=2", page.max(1), encode(author_id));
        self.albums(&url).await
    }

    async fn suggest(&self, query: &str) -> FluxResult<Vec<String>> {
        let query = query.trim();
        let (url, words, word) = if query.is_empty() {
            ("https://search.ximalaya.com/hotWordBillboard?categoryId=-1&size=10".to_string(), "/hotWordResultList", "/word")
        } else {
            let url = format!("https://search.ximalaya.com/suggest?kw={}&spellchecker=true", encode(query));
            (url, "/queryResultList", "/keyword")
        };
        let json: Value = self.router.get_json(RoutePolicy::Direct, &url, &RequestOptions::default()).await?;
        Ok(list(&json, words).iter().map(|w| text(w, word)).filter(|w| !w.is_empty()).collect())
    }

    async fn list_tracks(&self, album_id: &str, page: u32) -> FluxResult<Vec<AudioTrack>> {
        let url = format!(
            "https://mobwsa.ximalaya.com/mobile/playlist/album/page?albumId={album_id}&pageId={}",
            page.max(1)
        );
        // The service now and then answers "busy" to a request it takes a moment later.
        // The last time as a visitor: an expired account must not keep the free tracks away.
        for (wait, options) in [(0, self.as_user()), (400, self.as_user()), (1200, RequestOptions::default())] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let json: Value = self.router.get_json(RoutePolicy::Direct, &url, &options).await?;
            if json.get("ret").and_then(Value::as_i64) == Some(0) {
                let list = parse_ximalaya_tracks(album_id, page.max(1), &json);
                if let Ok(mut known) = self.urls.write() {
                    known.extend(list.iter().map(|(t, urls)| (t.id.clone(), urls.clone())));
                }
                return Ok(list.into_iter().map(|(t, _)| t).collect());
            }
        }
        Err(FluxError::Network("喜马拉雅繁忙，请稍后重试".to_string()))
    }

    async fn resolve_audio_stream(&self, track_id: &str) -> FluxResult<AudioStreamSource> {
        let urls = self
            .urls
            .read()
            .ok()
            .and_then(|known| known.get(track_id).cloned())
            .filter(|urls| !urls.is_empty())
            .ok_or_else(|| FluxError::NotFound("喜马拉雅没有给出这一集的声音，要会员或购买后才能听".to_string()))?;
        let mime_type = if urls[0].ends_with(".mp3") { "audio/mpeg" } else { "audio/mp4" };
        Ok(AudioStreamSource {
            track_id: track_id.to_string(),
            urls,
            headers: HashMap::from([(
                "Referer".to_string(),
                "https://www.ximalaya.com/".to_string(),
            )]),
            mime_type: mime_type.to_string(),
            transcript: None,
        })
    }
}

/// The user's own albums, which say who made them in a part of their own.
fn parse_mine(json: &Value) -> FluxResult<Vec<AudioAlbum>> {
    match text(json, "/ret").as_str() {
        "200" | "0" => {}
        "401" => return Err(FluxError::AuthRequired("喜马拉雅的登录过期了，请重新登录".to_string())),
        ret => return Err(FluxError::Network(format!("喜马拉雅没有给出你的列表（{ret}）：{}", text(json, "/msg")))),
    }
    let found = ["albumsInfo", "albumList", "albums", "list"].iter().find_map(|k| json.pointer(&format!("/data/{k}"))?.as_array());
    let found = found.ok_or_else(|| FluxError::ParseError("喜马拉雅的列表换了格式".to_string()))?;
    let own = found.iter().map(|a| {
        let mut a = a.clone();
        for (key, from) in [("nickname", ["/anchor/anchorNickName", "/anchor/nickName"]), ("anchorUid", ["/anchor/anchorUid", "/anchor/id"])] {
            let told = first_text(&a, &from);
            if !told.is_empty() {
                a[key] = Value::String(told);
            }
        }
        a
    });
    Ok(parse_ximalaya_albums(&serde_json::json!({ "data": { "albums": own.collect::<Vec<_>>() } })))
}

pub fn parse_ximalaya_albums(json: &Value) -> Vec<AudioAlbum> {
    let arr = json
        .pointer("/data/albums")
        .or_else(|| json.pointer("/response/docs"))
        .or_else(|| json.pointer("/data/albumList"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    arr.iter()
        .filter_map(|a| {
            let id = a
                .get("albumId")
                .or_else(|| a.get("id"))
                .and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(|s| s.to_string())))?;
            let raw_cover = a
                .get("albumCoverPath")
                .or_else(|| a.get("coverPath"))
                .or_else(|| a.get("cover_path"))
                .or_else(|| a.get("cover"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let cover_url = if raw_cover.is_empty() {
                String::new()
            } else if raw_cover.starts_with("http") {
                raw_cover.replacen("http://", "https://", 1)
            } else if raw_cover.starts_with("//") {
                format!("https:{raw_cover}")
            } else {
                format!("https://imagev2.xmcdn.com/{raw_cover}")
            };
            Some(AudioAlbum {
                id,
                title: a
                    .get("albumTitle")
                    .or_else(|| a.get("title"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("有声专辑")
                    .to_string(),
                author: a
                    .get("albumUserNickName")
                    .or_else(|| a.get("anchorName"))
                    .or_else(|| a.get("anchorNickName"))
                    .or_else(|| a.get("nickname"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("主播")
                    .to_string(),
                cover_url,
                summary: first_text(a, &["/intro", "/description", "/subTitle"]),
                track_count: number(a, "/albumTrackCount").max(number(a, "/trackCount")).max(number(a, "/tracks")) as u32,
                play_count: number(a, "/albumPlayCount").max(number(a, "/playCount")).max(number(a, "/play")),
                author_id: first_text(a, &["/uid", "/anchorUid"]),
                is_paid: ["isPaid", "is_paid"].iter().any(|k| a.get(*k).and_then(Value::as_bool) == Some(true)),
            })
        })
        .collect()
}

/// The tracks of an album page with the urls each plays from (none when it must be paid for).
pub fn parse_ximalaya_tracks(album_id: &str, page: u32, json: &Value) -> Vec<(AudioTrack, Vec<String>)> {
    let size = json.get("pageSize").and_then(Value::as_u64).unwrap_or(20) as u32;
    json.get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, t)| {
            let urls: Vec<String> = ["playPathAacv164", "playUrl64", "playUrl32"]
                .iter()
                .filter_map(|k| t.get(*k)?.as_str())
                .filter(|u| !u.is_empty())
                .map(|u| u.replacen("http://", "https://", 1))
                .collect();
            let track = AudioTrack {
                id: t.get("trackId")?.as_i64()?.to_string(),
                album_id: album_id.to_string(),
                index: (page - 1) * size + i as u32 + 1,
                title: t.get("title")?.as_str()?.to_string(),
                duration_secs: t.get("duration").and_then(Value::as_u64).unwrap_or(0),
                is_free: !urls.is_empty(),
            };
            Some((track, urls))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_albums_name_their_maker() {
        let json = serde_json::json!({ "ret": 200, "data": { "albumsInfo": [
            { "id": 5, "title": "专辑", "coverPath": "//x/a.jpg", "isPaid": true, "trackCount": 9, "anchor": { "anchorNickName": "主播甲", "anchorUid": 8 } }
        ]}});
        let album = &parse_mine(&json).unwrap()[0];
        assert_eq!((album.id.as_str(), album.author.as_str(), album.author_id.as_str()), ("5", "主播甲", "8"));
        assert!(album.is_paid && album.track_count == 9);
        assert!(matches!(parse_mine(&serde_json::json!({ "ret": 401 })), Err(FluxError::AuthRequired(_))));
        assert!(parse_mine(&serde_json::json!({ "ret": 200, "data": {} })).is_err());
    }

    #[test]
    fn tracks_know_whether_they_play() {
        let json = serde_json::json!({ "pageSize": 20, "list": [
            { "trackId": 1, "title": "免费", "duration": 60, "playUrl64": "http://x/a.mp3", "playPathAacv164": "" },
            { "trackId": 2, "title": "付费", "playUrl64": "" }
        ]});
        let list = parse_ximalaya_tracks("9", 2, &json);
        assert_eq!((list[0].0.index, list[0].0.is_free), (21, true));
        assert_eq!(list[0].1, vec!["https://x/a.mp3"]);
        assert!(!list[1].0.is_free);
    }

    #[tokio::test]
    async fn free_albums_are_looked_for_past_paid_ones_and_a_refusal_is_told() {
        let at = crate::testing::site(|path, _| {
            let page: u32 = path.strip_prefix("/?page=")?.parse().ok()?;
            Some(match page {
                1..=7 => serde_json::json!({ "ret": 200, "data": { "albums": [{ "albumId": page, "isPaid": page < 7 }] } }).to_string(),
                99.. => r#"{"ret":403,"msg":"慢点"}"#.to_string(),
                _ => r#"{"ret":200,"data":{"albums":[]}}"#.to_string(),
            })
        })
        .await;
        let site = XimalayaProvider::new(Arc::new(NetworkRouter::new(None).unwrap()), Arc::new(LocalAuthStore::in_memory()));
        let free = Filters::from([("price".to_string(), "free".to_string())]);
        let url = |p: u32| format!("{at}/?page={p}");
        assert_eq!(site.pages(&free, 1, url).await.unwrap()[0].id, "7");
        assert!(site.pages(&free, 3, url).await.unwrap().is_empty());
        assert!(site.pages(&Filters::new(), 99, url).await.unwrap_err().to_string().contains("慢点"));
    }
}
