//! Where an anime may be watched, by its Bangumi id, from the community's bangumi-data
//! (https://github.com/bangumi-data/bangumi-data, CC BY 4.0). A copy is kept on disk, so a day
//! without the network changes nothing.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::json::{encode, list, text};

const MIRRORS: [&str; 2] =
    ["https://cdn.jsdelivr.net/npm/bangumi-data@0.3/dist/data.json", "https://unpkg.com/bangumi-data@0.3/dist/data.json"];
const FRESH: Duration = Duration::from_secs(24 * 3600);
/// After a failure the old copy serves this long before another try.
const AGAIN: Duration = Duration::from_secs(600);

/// Those that play in the app, then those most people here can open. Others follow.
const ORDER: [&str; 23] = [
    "bilibili", "bilibili_hk_mo_tw", "bilibili_hk_mo", "bilibili_tw", "muse_hk", "muse_tw", "ani_one", "ani_one_asia", "tropics",
    "mighty", "youtube", "iqiyi", "qq", "youku", "mgtv", "gamer", "gamer_hk", "viu", "netflix", "crunchyroll", "disneyplus", "prime", "abema",
];
const YOUTUBE: [&str; 7] = ["muse_hk", "muse_tw", "ani_one", "ani_one_asia", "tropics", "mighty", "youtube"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    pub site: String,
    pub name: String,
    pub url: String,
    /// The countries it is licensed for; empty for no limit known.
    pub regions: Vec<String>,
    /// The app's own platform and the item there; empty for a site that only its page plays.
    pub platform: String,
    pub item_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Places {
    /// All its titles: the platforms list it by any of them.
    pub names: Vec<String>,
    pub places: Vec<Place>,
}

type Index = HashMap<String, Places>;

pub struct PlaceIndex {
    router: Arc<NetworkRouter>,
    file: Option<PathBuf>,
    kept: Mutex<Option<(SystemTime, Arc<Index>)>>,
    /// The season of a 哔哩哔哩 media id, which never changes.
    seasons: Mutex<HashMap<String, String>>,
}

fn parse(json: &Value) -> FluxResult<Index> {
    let mut index = Index::new();
    for anime in list(json, "/items") {
        let sites = list(anime, "/sites");
        let Some(id) = sites.iter().find(|s| text(s, "/site") == "bangumi").map(|s| text(s, "/id")) else { continue };
        let mut names = vec![text(anime, "/title")];
        for lang in ["zh-Hans", "zh-Hant", "en"] {
            names.extend(list(anime, &format!("/titleTranslate/{lang}")).iter().filter_map(|n| n.as_str().map(str::to_string)));
        }
        let mut places: Vec<Place> = sites.iter().filter_map(|s| parse_place(json, s)).collect();
        places.sort_by_key(|p| ORDER.iter().position(|o| *o == p.site).unwrap_or(ORDER.len()));
        index.insert(id, Places { names, places });
    }
    if index.is_empty() { Err(FluxError::ParseError("bangumi-data 里没有内容".to_string())) } else { Ok(index) }
}

fn parse_place(json: &Value, site: &Value) -> Option<Place> {
    let key = text(site, "/site");
    let meta = json.pointer(&format!("/siteMeta/{key}"))?;
    let id = text(site, "/id");
    // The rest tell about it, or share copies of it.
    if text(meta, "/type") != "onair" || id.is_empty() {
        return None;
    }
    let own = |v: &Value| list(v, "/regions").iter().filter_map(|r| r.as_str().map(str::to_string)).collect::<Vec<_>>();
    let regions = Some(own(site)).filter(|r| !r.is_empty()).unwrap_or_else(|| own(meta));
    let (platform, item_id) = if YOUTUBE.contains(&key.as_str()) {
        ("youtube", format!("pl:{id}"))
    } else if key.starts_with("bilibili") {
        ("bilibili", format!("md{id}"))
    } else {
        ("", String::new())
    };
    let url = Some(text(site, "/url")).filter(|u| !u.is_empty()).unwrap_or_else(|| text(meta, "/urlTemplate").replace("{{id}}", &id));
    Some(Place { name: text(meta, "/title"), site: key, url, regions, platform: platform.to_string(), item_id })
}

impl PlaceIndex {
    /// `dir` is where the copy is kept, if anywhere.
    pub fn new(router: Arc<NetworkRouter>, dir: Option<PathBuf>) -> Self {
        Self { router, file: dir.map(|d| d.join("bangumi-data.json")), kept: Mutex::new(None), seasons: Mutex::new(HashMap::new()) }
    }

    async fn fetch(&self) -> FluxResult<(String, Index)> {
        let options = RequestOptions { timeout: Duration::from_secs(40), max_retries: 0, ..Default::default() };
        let mut problem = FluxError::Network("没有镜像".to_string());
        for url in MIRRORS {
            let answer = self.router.get_text(RoutePolicy::Direct, url, &options).await;
            let read = answer.and_then(|raw| {
                let json = serde_json::from_str(&raw).map_err(|e| FluxError::ParseError(e.to_string()))?;
                Ok((raw, parse(&json)?))
            });
            match read {
                Ok(found) => return Ok(found),
                Err(e) => problem = e,
            }
        }
        Err(problem)
    }

    fn from_disk(&self) -> Option<(SystemTime, Index)> {
        let file = self.file.as_ref()?;
        let at = std::fs::metadata(file).ok()?.modified().ok()?;
        let json = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        Some((at, parse(&json).ok()?))
    }

    async fn index(&self) -> FluxResult<Arc<Index>> {
        let old = |at: SystemTime| at.elapsed().unwrap_or_default() >= FRESH;
        let mut kept = self.kept.lock().await;
        if kept.is_none() {
            *kept = self.from_disk().map(|(at, index)| (at, Arc::new(index)));
        }
        if let Some((_, index)) = kept.as_ref().filter(|(at, _)| !old(*at)) {
            return Ok(index.clone());
        }
        match self.fetch().await {
            Ok((raw, index)) => {
                if let Some(file) = &self.file {
                    // Written aside first: a crash leaves the old copy whole.
                    let aside = file.with_extension("part");
                    let _ = std::fs::write(&aside, raw).and_then(|()| std::fs::rename(&aside, file));
                }
                let index = Arc::new(index);
                *kept = Some((SystemTime::now(), index.clone()));
                Ok(index)
            }
            Err(e) => match kept.as_mut() {
                Some((at, index)) => {
                    *at = SystemTime::now() - FRESH + AGAIN;
                    Ok(index.clone())
                }
                None => Err(e),
            },
        }
    }

    async fn season(&self, media: &str) -> Option<String> {
        if let Some(known) = self.seasons.lock().await.get(media) {
            return Some(known.clone());
        }
        let url = format!("https://api.bilibili.com/pgc/review/user?media_id={}", encode(media));
        let options = RequestOptions { timeout: Duration::from_secs(8), ..Default::default() };
        let json: Value = self.router.get_json(RoutePolicy::Direct, &url, &options).await.ok()?;
        let season = Some(text(&json, "/result/media/season_id")).filter(|s| !s.is_empty() && s != "0")?;
        let id = format!("ss{season}");
        self.seasons.lock().await.insert(media.to_string(), id.clone());
        Some(id)
    }

    /// Empty for one the list does not have.
    pub async fn of(&self, id: &str) -> FluxResult<Places> {
        let mut found = self.index().await?.get(id).cloned().unwrap_or_default();
        let seasons = found.places.iter().map(|p| async {
            match p.item_id.strip_prefix("md") {
                Some(media) => self.season(media).await,
                None => Some(p.item_id.clone()),
            }
        });
        let ids = futures_util::future::join_all(seasons).await;
        for (place, id) in found.places.iter_mut().zip(ids) {
            // Without its season it is still a page to open.
            if id.is_none() {
                place.platform.clear();
            }
            place.item_id = id.unwrap_or_default();
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Value {
        serde_json::json!({
            "siteMeta": {
                "bangumi": { "title": "番组计划", "type": "info" },
                "mikan": { "title": "蜜柑", "type": "resource", "urlTemplate": "https://m/{{id}}" },
                "netflix": { "title": "Netflix", "type": "onair", "urlTemplate": "https://n/{{id}}" },
                "muse_hk": { "title": "木棉花 HK", "type": "onair", "regions": ["HK"], "urlTemplate": "https://y/{{id}}" },
                "bilibili": { "title": "哔哩哔哩", "type": "onair", "regions": ["CN"], "urlTemplate": "https://b/md{{id}}" },
            },
            "items": [{
                "title": "葬送のフリーレン", "titleTranslate": { "zh-Hans": ["葬送的芙莉莲"], "zh-Hant": ["葬送的芙莉蓮"] },
                "sites": [{ "site": "netflix", "id": "8" }, { "site": "bangumi", "id": "400602" }, { "site": "mikan", "id": "3" }, { "site": "muse_hk", "id": "PLx" }, { "site": "bilibili", "id": "21" }],
            }],
        })
    }

    #[test]
    fn reads_licensed_places_alone() {
        let index = parse(&data()).unwrap();
        let it = &index["400602"];
        assert_eq!(it.names, ["葬送のフリーレン", "葬送的芙莉莲", "葬送的芙莉蓮"]);
        let told: Vec<_> = it.places.iter().map(|p| (p.site.as_str(), p.platform.as_str(), p.item_id.as_str(), p.url.as_str())).collect();
        assert_eq!(told, [("bilibili", "bilibili", "md21", "https://b/md21"), ("muse_hk", "youtube", "pl:PLx", "https://y/PLx"), ("netflix", "", "", "https://n/8")]);
        assert_eq!(it.places[1].regions, ["HK"]);
        assert!(parse(&serde_json::json!({ "items": [] })).is_err());
    }

    #[test]
    fn keeps_a_copy_on_disk() {
        let dir = std::env::temp_dir().join(format!("flux-places-{}", crate::json::random()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bangumi-data.json"), data().to_string()).unwrap();
        let index = PlaceIndex::new(Arc::new(NetworkRouter::new(None).unwrap()), Some(dir.clone()));
        assert!(index.from_disk().unwrap().1.contains_key("400602"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
