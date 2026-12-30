//! FluxPlay NSH native extension (`nshm`) bridging TSX UI to the pure-Rust FluxPlay engine.

pub mod player;

use std::sync::Arc;

use flux_auth::{LocalAuthStore, SecretStore};
use flux_core::{
    AudioProvider, FeedRequest, LiveProvider, LiveSubPlatform, PlatformId, PlaybackRequest,
    PluginHost, ReaderProvider, SearchRequest,
};
use flux_net::{NetworkRouter, ProxyConfig};
use flux_plugin::LocalPluginHost;
use flux_providers::ProviderRegistry;
use flux_stream::{StreamMode, StreamProxy};
use nsh_base::theme;
use nsh_core::prelude::*;
use serde::Serialize;

use crate::player::{PlayerPool, ScaleMode};

#[native_module("fluxplay-native")]
fn native(registry: &mut Registry) {
    registry
        .register::<NativeVideoView>()
        .class::<FluxEngine>()
        .class::<PlayerController>();
}

/// Props for the cross-platform hardware-accelerated `<NativeVideoView>` surface.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct NativeVideoViewProps {
    /// Player instance identifier (e.g. "main" or "live-cell-0").
    pub player_id: Prop<SharedString>,
    /// Current stream title displayed on the overlay HUD.
    pub title: Prop<SharedString>,
    /// Stream URL served via local `flux-stream` proxy.
    pub stream_url: Prop<SharedString>,
    /// Active platform label (e.g. "抖音", "红果短剧").
    pub platform_label: Prop<SharedString>,
    /// Playback status badge ("播放中" / "已暂停" / "缓冲中").
    pub status_label: Prop<SharedString>,
}

/// Events emitted by `<NativeVideoView>`.
#[derive(Debug, Clone, PartialEq, Event)]
pub enum NativeVideoViewEvent {
    /// Emitted when the user taps the video viewport to toggle playback.
    TogglePlay,
}

/// Native video viewport surface backed by `NativePlayerBackend` (AVFoundation / MF / GStreamer / Media3).
#[component]
pub fn NativeVideoView(
    props: NativeVideoViewProps,
    cx: Scope<NativeVideoViewEvent>,
) -> impl IntoElement {
    view()
        .flex_1()
        .rounded_xl()
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .p_4()
        .flex_col()
        .justify_between()
        .on_press(move || cx.emit(NativeVideoViewEvent::TogglePlay))
        .child(
            view()
                .flex_row()
                .justify_between()
                .items_center()
                .child(text(props.platform_label).text_color(move || theme().primary))
                .child(text(props.status_label).text_color(move || theme().muted_foreground)),
        )
        .child(
            view()
                .flex_col()
                .gap_2()
                .child(text(props.title).text_color(move || theme().foreground))
                .child(text(props.stream_url).text_color(move || theme().muted_foreground)),
        )
}

#[derive(Serialize)]
struct JsonEnvelope<T: Serialize> {
    ok: bool,
    data: Option<T>,
    error: Option<String>,
}

fn to_json_ok<T: Serialize>(data: T) -> String {
    serde_json::to_string(&JsonEnvelope {
        ok: true,
        data: Some(data),
        error: None,
    })
    .unwrap_or_else(|_| r#"{"ok":false,"data":null,"error":"serialize error"}"#.to_string())
}

fn to_json_err(msg: impl Into<String>) -> String {
    serde_json::to_string(&JsonEnvelope::<serde_json::Value> {
        ok: false,
        data: None,
        error: Some(msg.into()),
    })
    .unwrap_or_else(|_| r#"{"ok":false,"data":null,"error":"unknown error"}"#.to_string())
}

/// Main Rust engine exported to TSX (`new FluxEngine()`).
#[class]
pub struct FluxEngine {
    rt: tokio::runtime::Runtime,
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
    stream_proxy: Arc<StreamProxy>,
    providers: Arc<ProviderRegistry>,
    plugins: Arc<LocalPluginHost>,
}

#[class]
impl FluxEngine {
    /// Initializes the FluxPlay Rust core, local loopback streaming proxy, all 10 platforms, and plugin host.
    pub fn new() -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .build()
            .expect("fluxplay tokio runtime");
        let router = Arc::new(NetworkRouter::new(None).expect("network router"));
        let auth = Arc::new(LocalAuthStore::in_memory());
        let stream_proxy = Arc::new(
            rt.block_on(StreamProxy::start(router.clone()))
                .expect("stream proxy"),
        );
        let providers = Arc::new(ProviderRegistry::new(router.clone(), auth.clone()));
        let plugins = Arc::new(LocalPluginHost::with_builtin_catalog());

        Self {
            rt,
            router,
            auth,
            stream_proxy,
            providers,
            plugins,
        }
    }

    /// Returns JSON array of all 10 built-in platform descriptors.
    pub fn list_platforms(&self) -> String {
        to_json_ok(self.providers.descriptors())
    }

    /// Updates the isolated overseas proxy URL (e.g. `http://127.0.0.1:7890`); empty string clears it.
    pub fn set_overseas_proxy(&self, proxy_url: String) -> String {
        let cfg = if proxy_url.trim().is_empty() {
            None
        } else {
            Some(ProxyConfig { url: proxy_url })
        };
        match self.router.set_overseas_proxy(cfg) {
            Ok(()) => to_json_ok(true),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Saves a platform cookie/credential in the local zero-telemetry SecretStore.
    pub fn save_secret(&self, key: String, value: String) -> String {
        match self.auth.set(&key, &value) {
            Ok(()) => to_json_ok(true),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Fetches feed items for any video/drama/tv platform.
    pub fn fetch_feed(&self, platform: String, cursor: String) -> String {
        let Some(pid) = PlatformId::parse(&platform) else {
            return to_json_err(format!("unknown platform: {platform}"));
        };
        let Some(provider) = self.providers.media(pid) else {
            return to_json_err(format!("platform {platform} is not a MediaProvider"));
        };
        let req = FeedRequest {
            cursor: if cursor.is_empty() { None } else { Some(cursor) },
            channel: None,
            count: 12,
        };
        match self.rt.block_on(provider.fetch_feed(req)) {
            Ok(page) => to_json_ok(page),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Searches content on any video/drama/tv platform.
    pub fn search(&self, platform: String, query: String) -> String {
        let Some(pid) = PlatformId::parse(&platform) else {
            return to_json_err(format!("unknown platform: {platform}"));
        };
        let Some(provider) = self.providers.media(pid) else {
            return to_json_err(format!("platform {platform} is not a MediaProvider"));
        };
        let req = SearchRequest {
            query,
            cursor: None,
            sort: None,
            count: 12,
        };
        match self.rt.block_on(provider.search(req)) {
            Ok(page) => to_json_ok(page),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Lists episodes for drama/series platforms (Hongguo, Bilibili, Renren, MyTV).
    pub fn list_episodes(&self, platform: String, series_id: String) -> String {
        let Some(pid) = PlatformId::parse(&platform) else {
            return to_json_err(format!("unknown platform: {platform}"));
        };
        let Some(provider) = self.providers.media(pid) else {
            return to_json_err(format!("platform {platform} is not a MediaProvider"));
        };
        match self.rt.block_on(provider.list_episodes(&series_id)) {
            Ok(eps) => to_json_ok(eps),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Resolves playback source and registers it with the local loopback `flux-stream` proxy (zero disk cache, CENC auto-decrypt).
    pub fn resolve_playback(&self, platform: String, item_id: String, episode_id: String) -> String {
        let Some(pid) = PlatformId::parse(&platform) else {
            return to_json_err(format!("unknown platform: {platform}"));
        };
        let Some(provider) = self.providers.media(pid) else {
            return to_json_err(format!("platform {platform} is not a MediaProvider"));
        };
        let req = PlaybackRequest {
            item_id,
            episode_id: if episode_id.is_empty() {
                None
            } else {
                Some(episode_id)
            },
            quality: None,
        };
        match self.rt.block_on(provider.resolve_playback(req)) {
            Ok(source) => {
                let reg = self.stream_proxy.register(source.clone(), StreamMode::CachedVod);
                to_json_ok(serde_json::json!({
                    "session_id": reg.session_id,
                    "local_url": reg.local_url,
                    "quality_label": source.quality_label,
                    "has_cenc": source.drm.is_some(),
                    "subtitles": source.subtitles,
                }))
            }
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Fetches live rooms for one of the 4 live platforms (`huya`, `douyu`, `bilibili`, `douyin`).
    pub fn fetch_live_rooms(&self, sub_platform: String, category: String) -> String {
        let Some(sub) = LiveSubPlatform::parse(&sub_platform) else {
            return to_json_err(format!("unknown live platform: {sub_platform}"));
        };
        let cat = if category.is_empty() {
            None
        } else {
            Some(category)
        };
        match self.rt.block_on(self.providers.live().fetch_rooms(sub, cat, 1)) {
            Ok(rooms) => to_json_ok(rooms),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Resolves a live stream and registers it in zero-buffer passthrough mode on `flux-stream`.
    pub fn resolve_live_stream(&self, sub_platform: String, room_id: String) -> String {
        let Some(sub) = LiveSubPlatform::parse(&sub_platform) else {
            return to_json_err(format!("unknown live platform: {sub_platform}"));
        };
        match self
            .rt
            .block_on(self.providers.live().resolve_live_stream(sub, &room_id))
        {
            Ok(live) => {
                let source = flux_core::PlayableSource {
                    urls: live.stream_urls,
                    audio_urls: vec![],
                    headers: live.headers,
                    route_policy: flux_core::RoutePolicy::Direct,
                    mime_type: "video/x-flv".to_string(),
                    quality_label: live.quality_label.clone(),
                    drm: None,
                    subtitles: vec![],
                };
                let reg = self
                    .stream_proxy
                    .register(source, StreamMode::LivePassthrough);
                to_json_ok(serde_json::json!({
                    "session_id": reg.session_id,
                    "local_url": reg.local_url,
                    "quality_label": live.quality_label,
                    "danmaku_ws_url": live.danmaku_ws_url,
                }))
            }
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Discovers free novels on Fanqie.
    pub fn reader_discover(&self) -> String {
        match self.rt.block_on(self.providers.reader().fetch_discover(None, 1)) {
            Ok(books) => to_json_ok(books),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Searches novels on Fanqie.
    pub fn reader_search(&self, query: String) -> String {
        match self.rt.block_on(self.providers.reader().search_books(&query)) {
            Ok(books) => to_json_ok(books),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Fetches chapter content for a Fanqie book.
    pub fn reader_chapter(&self, book_id: String, chapter_id: String) -> String {
        match self
            .rt
            .block_on(self.providers.reader().fetch_chapter_content(&book_id, &chapter_id))
        {
            Ok(ch) => to_json_ok(ch),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Discovers audiobooks on Ximalaya.
    pub fn audio_discover(&self) -> String {
        match self.rt.block_on(self.providers.audio().fetch_discover(None, 1)) {
            Ok(albums) => to_json_ok(albums),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Resolves an audiobook track stream on Ximalaya via `flux-stream`.
    pub fn audio_resolve(&self, track_id: String) -> String {
        match self
            .rt
            .block_on(self.providers.audio().resolve_audio_stream(&track_id))
        {
            Ok(audio) => {
                let source = flux_core::PlayableSource {
                    urls: audio.urls,
                    audio_urls: vec![],
                    headers: audio.headers,
                    route_policy: flux_core::RoutePolicy::Direct,
                    mime_type: audio.mime_type,
                    quality_label: "高清音频".to_string(),
                    drm: None,
                    subtitles: vec![],
                };
                let reg = self.stream_proxy.register(source, StreamMode::CachedVod);
                to_json_ok(serde_json::json!({
                    "session_id": reg.session_id,
                    "local_url": reg.local_url,
                    "transcript": audio.transcript,
                }))
            }
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Loads a user-provided TVBox JSON subscription URL into MyTV.
    pub fn mytv_load_subscription(&self, url: String) -> String {
        match self.rt.block_on(self.providers.mytv().load_subscription(&url)) {
            Ok(count) => to_json_ok(serde_json::json!({
                "site_count": count,
                "sites": self.providers.mytv().list_sites(),
            })),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Lists all registered plugins in the plugin market (Dongpian, Xiaohongshu, Zhihu, etc.).
    pub fn list_plugins(&self) -> String {
        to_json_ok(self.plugins.list_plugins())
    }

    /// Enables or disables a plugin in the sandboxed HostGuard host.
    pub fn set_plugin_enabled(&self, plugin_id: String, enabled: bool) -> String {
        match self.plugins.set_enabled(&plugin_id, enabled) {
            Ok(state) => to_json_ok(state),
            Err(e) => to_json_err(e.to_string()),
        }
    }

    /// Returns diagnostic information (stream proxy address, OS target, platform count, plugin count).
    pub fn get_diagnostics(&self) -> String {
        to_json_ok(serde_json::json!({
            "version": "0.1.0",
            "nsh_version": "0.11.1",
            "target_os": std::env::consts::OS,
            "target_arch": std::env::consts::ARCH,
            "stream_proxy_addr": self.stream_proxy.addr().to_string(),
            "platform_count": self.providers.descriptors().len(),
            "plugin_count": self.plugins.list_plugins().len(),
            "overseas_proxy": self.router.overseas_proxy().map(|p| p.url),
            "zero_telemetry": true,
        }))
    }
}

/// Multi-instance native player controller exported to TSX (`new PlayerController()`).
#[class]
pub struct PlayerController {
    pool: PlayerPool,
}

#[class]
impl PlayerController {
    pub fn new() -> Self {
        Self {
            pool: PlayerPool::new(),
        }
    }

    pub fn load(&self, player_id: String, url: String) -> String {
        let p = self.pool.get_or_create(&player_id);
        p.load(&url);
        to_json_ok(p.snapshot(&player_id))
    }

    pub fn play(&self, player_id: String) -> String {
        let p = self.pool.get_or_create(&player_id);
        p.play();
        to_json_ok(p.snapshot(&player_id))
    }

    pub fn pause(&self, player_id: String) -> String {
        let p = self.pool.get_or_create(&player_id);
        p.pause();
        to_json_ok(p.snapshot(&player_id))
    }

    pub fn set_rate(&self, player_id: String, rate: f64) -> String {
        let p = self.pool.get_or_create(&player_id);
        p.set_rate(rate);
        to_json_ok(p.snapshot(&player_id))
    }

    pub fn set_volume(&self, player_id: String, volume: f64) -> String {
        let p = self.pool.get_or_create(&player_id);
        p.set_volume(volume);
        to_json_ok(p.snapshot(&player_id))
    }

    pub fn set_scale_mode(&self, player_id: String, mode: String) -> String {
        let p = self.pool.get_or_create(&player_id);
        p.set_scale_mode(ScaleMode::parse(&mode));
        to_json_ok(p.snapshot(&player_id))
    }

    pub fn suspend(&self, player_id: String, suspended: bool) -> String {
        let p = self.pool.get_or_create(&player_id);
        p.set_background_suspended(suspended);
        to_json_ok(p.snapshot(&player_id))
    }

    pub fn snapshot(&self, player_id: String) -> String {
        to_json_ok(self.pool.snapshot(&player_id))
    }

    pub fn destroy(&self, player_id: String) -> u32 {
        self.pool.destroy(&player_id);
        self.pool.active_count() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_lists_ten_platforms_and_three_plugins() {
        let engine = FluxEngine::new();
        let plats: serde_json::Value = serde_json::from_str(&engine.list_platforms()).unwrap();
        assert_eq!(plats["ok"], true);
        assert_eq!(plats["data"].as_array().unwrap().len(), 10);

        let plugins: serde_json::Value = serde_json::from_str(&engine.list_plugins()).unwrap();
        assert_eq!(plugins["data"].as_array().unwrap().len(), 3);

        let ctrl = PlayerController::new();
        let snap: serde_json::Value =
            serde_json::from_str(&ctrl.load("main".to_string(), "http://127.0.0.1:9999/s/1".to_string()))
                .unwrap();
        assert_eq!(snap["data"]["playing"], true);
        assert_eq!(snap["data"]["zero_disk_cache"], true);
    }
}
