use std::collections::HashMap;
use std::sync::Arc;

use flux_auth::LocalAuthStore;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};

use crate::accounts::{Profile, Site, passport_profile, signed_in, ximalaya_profile};
use crate::bangumi::{BangumiProvider, PlaceIndex};
use crate::bilibili::BilibiliProvider;
use crate::douyin::DouyinProvider;
use crate::fanqie::FanqieProvider;
use crate::hongguo::HongguoProvider;
use crate::local::LocalProvider;
use crate::mylive::MyLiveAggregator;
use crate::mytv::MyTvProvider;
use crate::podcast::PodcastProvider;
use crate::renren::RenrenProvider;
use crate::tiktok::TikTokProvider;
use crate::ximalaya::XimalayaProvider;
use crate::youtube::YouTubeProvider;

/// Unified registry holding the built-in FluxPlay platforms.
pub struct ProviderRegistry {
    media: HashMap<PlatformId, Arc<dyn MediaProvider>>,
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
    bilibili: Arc<BilibiliProvider>,
    douyin: Arc<DouyinProvider>,
    renren: Arc<RenrenProvider>,
    live: Arc<MyLiveAggregator>,
    reader: Arc<FanqieProvider>,
    audio: Arc<XimalayaProvider>,
    podcasts: Arc<PodcastProvider>,
    local: Arc<LocalProvider>,
    mytv: Arc<MyTvProvider>,
    places: Arc<PlaceIndex>,
}

impl ProviderRegistry {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        let mut media: HashMap<PlatformId, Arc<dyn MediaProvider>> = HashMap::new();
        let douyin = Arc::new(DouyinProvider::new(router.clone(), auth.clone()));
        media.insert(PlatformId::Douyin, douyin.clone());
        media.insert(
            PlatformId::TikTok,
            Arc::new(TikTokProvider::new(router.clone())),
        );
        media.insert(
            PlatformId::Hongguo,
            Arc::new(HongguoProvider::new(router.clone(), auth.clone())),
        );
        let bilibili = Arc::new(BilibiliProvider::new(router.clone(), auth.clone()));
        media.insert(PlatformId::Bilibili, bilibili.clone());
        media.insert(
            PlatformId::YouTube,
            Arc::new(YouTubeProvider::new(router.clone())),
        );
        let renren = Arc::new(RenrenProvider::new(router.clone(), auth.clone()));
        media.insert(PlatformId::Renren, renren.clone());

        let mytv = Arc::new(MyTvProvider::new(router.clone(), auth.clone()));
        media.insert(PlatformId::MyTv, mytv.clone());

        media.insert(PlatformId::Bangumi, Arc::new(BangumiProvider::new(router.clone())));
        let local = Arc::new(LocalProvider::new(auth.clone()));
        media.insert(PlatformId::Local, local.clone());

        let path = std::path::PathBuf::from(auth.storage_path());
        let places = Arc::new(PlaceIndex::new(router.clone(), path.parent().filter(|d| d.is_dir()).map(Into::into)));

        let live = Arc::new(MyLiveAggregator::new(router.clone(), bilibili.clone()));
        let reader = Arc::new(FanqieProvider::new(router.clone(), auth.clone()));
        let audio = Arc::new(XimalayaProvider::new(router.clone(), auth.clone()));
        let podcasts = Arc::new(PodcastProvider::new(router.clone()));

        Self {
            media,
            router,
            auth,
            bilibili,
            douyin,
            renren,
            live,
            reader,
            audio,
            podcasts,
            local,
            mytv,
            places,
        }
    }

    pub fn bilibili(&self) -> Arc<BilibiliProvider> {
        self.bilibili.clone()
    }

    /// Whose account of `platform` is saved: `None` once it has expired, without a name where the
    /// platform does not tell.
    pub async fn profile(&self, platform: &str) -> FluxResult<Option<Profile>> {
        let (route, url) = match platform {
            "bilibili" => return self.bilibili.profile().await,
            "douyin" => return self.douyin.profile().await,
            "renren" => return self.renren.profile().await,
            "ximalaya" => {
                let options = RequestOptions { headers: signed_in(&self.auth, platform), ..Default::default() };
                let url = "https://www.ximalaya.com/revision/main/getCurrentUser";
                return ximalaya_profile(&self.router.get_json(RoutePolicy::Direct, url, &options).await?);
            }
            "tiktok" => (RoutePolicy::Proxy, "https://www.tiktok.com/passport/web/account/info/?aid=1459"),
            "fanqie" => (RoutePolicy::Direct, "https://fanqienovel.com/passport/web/account/info/?aid=2503"),
            _ => return Ok(Some(Profile::default())),
        };
        let options = RequestOptions { headers: signed_in(&self.auth, platform), ..Default::default() };
        passport_profile(&self.router.get_json(route, url, &options).await?)
    }

    pub fn media(&self, id: PlatformId) -> Option<Arc<dyn MediaProvider>> {
        self.media.get(&id).cloned()
    }

    pub fn live(&self) -> Arc<MyLiveAggregator> {
        self.live.clone()
    }

    pub fn reader(&self) -> Arc<FanqieProvider> {
        self.reader.clone()
    }

    /// 喜马拉雅, or the podcasts for `podcast`.
    pub fn audio(&self, platform: &str) -> Arc<dyn AudioProvider> {
        if platform == "podcast" { self.podcasts.clone() } else { self.audio.clone() }
    }

    pub fn local(&self) -> Arc<LocalProvider> {
        self.local.clone()
    }

    /// Where an anime of Bangumi may be watched.
    pub fn places(&self) -> Arc<PlaceIndex> {
        self.places.clone()
    }

    pub fn mytv(&self) -> Arc<MyTvProvider> {
        self.mytv.clone()
    }

    pub fn descriptors(&self) -> Vec<PlatformDescriptor> {
        PlatformId::ALL
            .iter()
            .map(|&id| {
                let capabilities = if let Some(m) = self.media.get(&id) {
                    m.capabilities()
                } else {
                    ProviderCapabilities {
                        supports_feed: true,
                        supports_search: true,
                        supports_episodes: matches!(id, PlatformId::Fanqie | PlatformId::Ximalaya | PlatformId::Podcast),
                        supports_comments: false,
                        supports_danmaku: id == PlatformId::MyLive,
                        supports_subtitles: false,
                        supports_download: false,
                        supports_login: Site::of(id.as_str()).is_ok(),
                        route_policy: Some(id.default_route_policy()),
                    }
                };
                PlatformDescriptor {
                    id,
                    name: id.display_name().to_string(),
                    group: id.group(),
                    route_policy: id.default_route_policy(),
                    capabilities,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_exposes_all_platforms() {
        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let auth = Arc::new(LocalAuthStore::in_memory());
        let reg = ProviderRegistry::new(router, auth);

        let desc = reg.descriptors();
        assert_eq!(desc.len(), PlatformId::ALL.len());
        for id in [
            PlatformId::Douyin,
            PlatformId::TikTok,
            PlatformId::Hongguo,
            PlatformId::Bilibili,
            PlatformId::YouTube,
            PlatformId::Renren,
            PlatformId::MyTv,
            PlatformId::Bangumi,
            PlatformId::Local,
        ] {
            assert!(reg.media(id).is_some(), "missing media provider {id:?}");
        }
        for d in desc {
            assert_eq!(d.capabilities.supports_login, Site::of(d.id.as_str()).is_ok(), "{:?}", d.id);
        }
    }
}
