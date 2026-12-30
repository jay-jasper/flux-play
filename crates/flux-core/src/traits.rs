use async_trait::async_trait;

use crate::error::FluxResult;
use crate::models::*;

#[async_trait]
pub trait MediaProvider: Send + Sync {
    fn id(&self) -> PlatformId;
    fn capabilities(&self) -> ProviderCapabilities;

    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage>;
    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage>;
    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail>;
    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>>;
    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource>;
    async fn fetch_comments(&self, item_id: &str, cursor: Option<String>) -> FluxResult<CommentPage>;
    async fn fetch_danmaku(&self, item_id: &str) -> FluxResult<Vec<DanmakuItem>>;
}

#[async_trait]
pub trait LiveProvider: Send + Sync {
    async fn list_categories(&self, sub: LiveSubPlatform) -> FluxResult<Vec<LiveCategory>>;
    async fn fetch_rooms(&self, sub: LiveSubPlatform, category: Option<String>, page: u32) -> FluxResult<Vec<LiveRoom>>;
    async fn search_rooms(&self, sub: LiveSubPlatform, query: &str) -> FluxResult<Vec<LiveRoom>>;
    async fn resolve_live_stream(&self, sub: LiveSubPlatform, room_id: &str) -> FluxResult<LiveStreamSource>;
}

#[async_trait]
pub trait ReaderProvider: Send + Sync {
    async fn fetch_discover(&self, category: Option<String>, page: u32) -> FluxResult<Vec<BookItem>>;
    async fn search_books(&self, query: &str) -> FluxResult<Vec<BookItem>>;
    async fn list_chapters(&self, book_id: &str) -> FluxResult<Vec<ChapterItem>>;
    async fn fetch_chapter_content(&self, book_id: &str, chapter_id: &str) -> FluxResult<ChapterContent>;
    async fn fetch_paragraph_comments(&self, book_id: &str, chapter_id: &str, para_idx: u32) -> FluxResult<Vec<CommentItem>>;
}

#[async_trait]
pub trait AudioProvider: Send + Sync {
    async fn fetch_discover(&self, category: Option<String>, page: u32) -> FluxResult<Vec<AudioAlbum>>;
    async fn search_albums(&self, query: &str) -> FluxResult<Vec<AudioAlbum>>;
    async fn list_tracks(&self, album_id: &str, page: u32) -> FluxResult<Vec<AudioTrack>>;
    async fn resolve_audio_stream(&self, track_id: &str) -> FluxResult<AudioStreamSource>;
}

pub trait PluginHost: Send + Sync {
    fn list_plugins(&self) -> Vec<PluginState>;
    fn register_manifest(&self, manifest: PluginManifest) -> FluxResult<()>;
    fn set_enabled(&self, plugin_id: &str, enabled: bool) -> FluxResult<PluginState>;
    fn check_host_allowed(&self, plugin_id: &str, url: &str) -> FluxResult<()>;
}
