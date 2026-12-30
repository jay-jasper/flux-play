use std::collections::HashMap;
use std::sync::Arc;

use flux_auth::LocalAuthStore;
use flux_core::*;
use flux_net::NetworkRouter;

use crate::bilibili::BilibiliProvider;
use crate::douyin::DouyinProvider;
use crate::fanqie::FanqieProvider;
use crate::hongguo::HongguoProvider;
use crate::mylive::MyLiveAggregator;
use crate::mytv::MyTvProvider;
use crate::renren::RenrenProvider;
use crate::tiktok::TikTokProvider;
use crate::ximalaya::XimalayaProvider;
use crate::youtube::YouTubeProvider;

/// Unified registry holding all 10 built-in FluxPlay platforms.
pub struct ProviderRegistry {
    media: HashMap<PlatformId, Arc<dyn MediaProvider>>,
    bilibili: Arc<BilibiliProvider>,
    live: Arc<MyLiveAggregator>,
    reader: Arc<FanqieProvider>,
    audio: Arc<XimalayaProvider>,
    mytv: Arc<MyTvProvider>,
}

impl ProviderRegistry {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        let mut media: HashMap<PlatformId, Arc<dyn MediaProvider>> = HashMap::new();
        media.insert(
            PlatformId::Douyin,
            Arc::new(DouyinProvider::new(router.clone(), auth.clone())),
        );
        media.insert(
            PlatformId::TikTok,
            Arc::new(TikTokProvider::new(router.clone())),
        );
        media.insert(
            PlatformId::Hongguo,
            Arc::new(HongguoProvider::new(router.clone(), auth.clone())),
        );
        let bilibili = Arc::new(BilibiliProvider::new(router.clone(), auth));
        media.insert(PlatformId::Bilibili, bilibili.clone());
        media.insert(
            PlatformId::YouTube,
            Arc::new(YouTubeProvider::new(router.clone())),
        );
        media.insert(
            PlatformId::Renren,
            Arc::new(RenrenProvider::new(router.clone())),
        );

        let mytv = Arc::new(MyTvProvider::new(router.clone()));
        media.insert(PlatformId::MyTv, mytv.clone());

        let live = Arc::new(MyLiveAggregator::new(router.clone()));
        let reader = Arc::new(FanqieProvider::new(router.clone()));
        let audio = Arc::new(XimalayaProvider::new(router));

        Self {
            media,
            bilibili,
            live,
            reader,
            audio,
            mytv,
        }
    }

    pub fn bilibili(&self) -> Arc<BilibiliProvider> {
        self.bilibili.clone()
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

    pub fn audio(&self) -> Arc<XimalayaProvider> {
        self.audio.clone()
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
                        supports_episodes: id == PlatformId::Fanqie || id == PlatformId::Ximalaya,
                        supports_comments: id == PlatformId::Fanqie,
                        supports_danmaku: id == PlatformId::MyLive,
                        supports_subtitles: false,
                        supports_download: false,
                        supports_login: false,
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
    fn registry_exposes_all_ten_platforms() {
        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let auth = Arc::new(LocalAuthStore::in_memory());
        let reg = ProviderRegistry::new(router, auth);

        let desc = reg.descriptors();
        assert_eq!(desc.len(), 10);
        for id in [
            PlatformId::Douyin,
            PlatformId::TikTok,
            PlatformId::Hongguo,
            PlatformId::Bilibili,
            PlatformId::YouTube,
            PlatformId::Renren,
            PlatformId::MyTv,
        ] {
            assert!(reg.media(id).is_some(), "missing media provider {id:?}");
        }
    }
}
