use async_trait::async_trait;

use crate::error::{FluxError, FluxResult};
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

    /// How a list can be narrowed; `scope` is a channel of the feed, or `search`.
    async fn list_filters(&self, _scope: &str) -> FluxResult<Vec<FilterGroup>> {
        Ok(vec![])
    }
    /// What the platform shows beside an item.
    async fn fetch_related(&self, _item_id: &str, _cursor: Option<String>) -> FluxResult<FeedPage> {
        Ok(FeedPage { items: vec![], next_cursor: None, has_more: false })
    }
    /// The videos of the author with this `MediaItem::author_id`.
    async fn fetch_author(&self, _author_id: &str, _cursor: Option<String>) -> FluxResult<FeedPage> {
        Err(FluxError::InvalidArgument("这个平台不能按作者查看".to_string()))
    }
    /// More replies to a comment, from its `reply_cursor` or the cursor of a page of them.
    async fn fetch_replies(&self, _item_id: &str, _comment_id: &str, _cursor: &str) -> FluxResult<CommentPage> {
        Ok(CommentPage { items: vec![], next_cursor: None, has_more: false })
    }
    /// Searches that begin with `query`; for an empty one, what others search now.
    async fn suggest(&self, _query: &str) -> FluxResult<Vec<String>> {
        Ok(vec![])
    }
}

#[async_trait]
pub trait LiveProvider: Send + Sync {
    async fn list_categories(&self, sub: LiveSubPlatform) -> FluxResult<Vec<LiveCategory>>;
    async fn fetch_rooms(&self, sub: LiveSubPlatform, category: Option<String>, filters: &Filters, page: u32) -> FluxResult<Vec<LiveRoom>>;
    async fn list_filters(&self, sub: LiveSubPlatform, category: &str) -> FluxResult<Vec<FilterGroup>>;
    async fn search_rooms(&self, sub: LiveSubPlatform, query: &str, page: u32) -> FluxResult<Vec<LiveRoom>>;
    async fn resolve_live_stream(&self, sub: LiveSubPlatform, room_id: &str) -> FluxResult<LiveStreamSource>;
}

#[async_trait]
pub trait ReaderProvider: Send + Sync {
    async fn fetch_discover(&self, category: Option<String>, filters: &Filters, page: u32) -> FluxResult<Vec<BookItem>>;
    async fn list_filters(&self, category: &str) -> FluxResult<Vec<FilterGroup>>;
    async fn search_books(&self, query: &str) -> FluxResult<Vec<BookItem>>;
    async fn list_chapters(&self, book_id: &str) -> FluxResult<Vec<ChapterItem>>;
    async fn fetch_chapter_content(&self, book_id: &str, chapter_id: &str) -> FluxResult<ChapterContent>;
    async fn fetch_paragraph_comments(&self, book_id: &str, chapter_id: &str, para_idx: u32) -> FluxResult<Vec<CommentItem>>;
}

#[async_trait]
pub trait AudioProvider: Send + Sync {
    async fn fetch_discover(&self, category: Option<String>, filters: &Filters, page: u32) -> FluxResult<Vec<AudioAlbum>>;
    async fn search_albums(&self, query: &str, filters: &Filters, page: u32) -> FluxResult<Vec<AudioAlbum>>;
    async fn list_categories(&self) -> FluxResult<Vec<FilterOption>>;
    /// `scope` is a category, or `search`.
    async fn list_filters(&self, scope: &str) -> FluxResult<Vec<FilterGroup>>;
    async fn fetch_author(&self, author_id: &str, page: u32) -> FluxResult<Vec<AudioAlbum>>;
    async fn suggest(&self, query: &str) -> FluxResult<Vec<String>>;
    async fn list_tracks(&self, album_id: &str, page: u32) -> FluxResult<Vec<AudioTrack>>;
    async fn resolve_audio_stream(&self, track_id: &str) -> FluxResult<AudioStreamSource>;
}

pub trait PluginHost: Send + Sync {
    fn list_plugins(&self) -> Vec<PluginState>;
    fn register_manifest(&self, manifest: PluginManifest) -> FluxResult<()>;
    fn set_enabled(&self, plugin_id: &str, enabled: bool) -> FluxResult<PluginState>;
    fn check_host_allowed(&self, plugin_id: &str, url: &str) -> FluxResult<()>;
}
