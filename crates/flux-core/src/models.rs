use std::collections::HashMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlatformId {
    Douyin,
    TikTok,
    Hongguo,
    Bilibili,
    YouTube,
    Renren,
    MyTv,
    MyLive,
    Fanqie,
    Ximalaya,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeGroup {
    ShortVideo,
    ShortDrama,
    LongVideo,
    CinemaTv,
    Live,
    ReadAudio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoutePolicy {
    Direct,
    Proxy,
}

impl PlatformId {
    pub const ALL: [PlatformId; 10] = [
        PlatformId::Douyin,
        PlatformId::TikTok,
        PlatformId::Hongguo,
        PlatformId::Bilibili,
        PlatformId::YouTube,
        PlatformId::Renren,
        PlatformId::MyTv,
        PlatformId::MyLive,
        PlatformId::Fanqie,
        PlatformId::Ximalaya,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            PlatformId::Douyin => "douyin",
            PlatformId::TikTok => "tiktok",
            PlatformId::Hongguo => "hongguo",
            PlatformId::Bilibili => "bilibili",
            PlatformId::YouTube => "youtube",
            PlatformId::Renren => "renren",
            PlatformId::MyTv => "mytv",
            PlatformId::MyLive => "mylive",
            PlatformId::Fanqie => "fanqie",
            PlatformId::Ximalaya => "ximalaya",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            PlatformId::Douyin => "抖音",
            PlatformId::TikTok => "TikTok",
            PlatformId::Hongguo => "红果短剧",
            PlatformId::Bilibili => "哔哩哔哩",
            PlatformId::YouTube => "YouTube",
            PlatformId::Renren => "人人视频",
            PlatformId::MyTv => "影视 TVBox",
            PlatformId::MyLive => "聚合直播",
            PlatformId::Fanqie => "番茄小说",
            PlatformId::Ximalaya => "喜马拉雅",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "douyin" => Some(PlatformId::Douyin),
            "tiktok" => Some(PlatformId::TikTok),
            "hongguo" => Some(PlatformId::Hongguo),
            "bilibili" | "bili" => Some(PlatformId::Bilibili),
            "youtube" | "yt" => Some(PlatformId::YouTube),
            "renren" => Some(PlatformId::Renren),
            "mytv" | "tvbox" => Some(PlatformId::MyTv),
            "mylive" | "live" => Some(PlatformId::MyLive),
            "fanqie" => Some(PlatformId::Fanqie),
            "ximalaya" => Some(PlatformId::Ximalaya),
            _ => None,
        }
    }

    pub fn group(&self) -> ModeGroup {
        match self {
            PlatformId::Douyin | PlatformId::TikTok => ModeGroup::ShortVideo,
            PlatformId::Hongguo => ModeGroup::ShortDrama,
            PlatformId::Bilibili | PlatformId::YouTube => ModeGroup::LongVideo,
            PlatformId::Renren | PlatformId::MyTv => ModeGroup::CinemaTv,
            PlatformId::MyLive => ModeGroup::Live,
            PlatformId::Fanqie | PlatformId::Ximalaya => ModeGroup::ReadAudio,
        }
    }

    pub fn default_route_policy(&self) -> RoutePolicy {
        match self {
            PlatformId::TikTok | PlatformId::YouTube => RoutePolicy::Proxy,
            _ => RoutePolicy::Direct,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformDescriptor {
    pub id: PlatformId,
    pub name: String,
    pub group: ModeGroup,
    pub route_policy: RoutePolicy,
    pub capabilities: ProviderCapabilities,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub supports_feed: bool,
    pub supports_search: bool,
    pub supports_episodes: bool,
    pub supports_comments: bool,
    pub supports_danmaku: bool,
    pub supports_subtitles: bool,
    pub supports_download: bool,
    pub supports_login: bool,
    pub route_policy: Option<RoutePolicy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: String,
    pub platform: PlatformId,
    pub title: String,
    pub author: String,
    pub author_id: String,
    pub cover_url: String,
    pub duration_secs: u64,
    pub like_count: u64,
    pub comment_count: u64,
    pub tags: Vec<String>,
    pub episode_count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaDetail {
    pub item: MediaItem,
    pub description: String,
    pub publish_time: Option<i64>,
    pub chapters: Vec<ChapterMarker>,
    pub extra: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterMarker {
    pub title: String,
    pub start_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeItem {
    pub id: String,
    pub index: u32,
    pub title: String,
    pub duration_secs: u64,
    pub is_free: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedRequest {
    pub cursor: Option<String>,
    pub channel: Option<String>,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedPage {
    pub items: Vec<MediaItem>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    pub cursor: Option<String>,
    pub sort: Option<String>,
    pub count: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackRequest {
    pub item_id: String,
    pub episode_id: Option<String>,
    pub quality: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CencKey {
    /// 16-byte AES-128 content key encoded as 32 lowercase hex chars.
    pub key_hex: String,
    /// Optional 16-byte KID encoded as hex.
    pub kid_hex: Option<String>,
}

impl CencKey {
    pub fn key_bytes(&self) -> Result<[u8; 16], crate::FluxError> {
        let s = self.key_hex.trim();
        if s.len() != 32 {
            return Err(crate::FluxError::DrmKeyError(format!(
                "expected 32 hex chars for AES-128 key, got {}",
                s.len()
            )));
        }
        let mut out = [0u8; 16];
        for i in 0..16 {
            out[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)
                .map_err(|e| crate::FluxError::DrmKeyError(format!("invalid hex key: {e}")))?;
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleTrack {
    pub lang: String,
    pub label: String,
    pub format: String,
    pub url: Option<String>,
    pub content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayableSource {
    pub urls: Vec<String>,
    pub audio_urls: Vec<String>,
    pub headers: HashMap<String, String>,
    pub route_policy: RoutePolicy,
    pub mime_type: String,
    pub quality_label: String,
    pub drm: Option<CencKey>,
    pub subtitles: Vec<SubtitleTrack>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentItem {
    pub id: String,
    pub author: String,
    pub text: String,
    pub like_count: u64,
    pub created_at: i64,
    pub reply_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentPage {
    pub items: Vec<CommentItem>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DanmakuItem {
    pub time_ms: u64,
    pub text: String,
    pub color_rgb: u32,
    pub mode: u8,
    pub sender: Option<String>,
}

// --- Live Aggregator Models ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveSubPlatform {
    Huya,
    Douyu,
    Bilibili,
    Douyin,
}

impl LiveSubPlatform {
    pub const ALL: [LiveSubPlatform; 4] = [
        LiveSubPlatform::Huya,
        LiveSubPlatform::Douyu,
        LiveSubPlatform::Bilibili,
        LiveSubPlatform::Douyin,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            LiveSubPlatform::Huya => "huya",
            LiveSubPlatform::Douyu => "douyu",
            LiveSubPlatform::Bilibili => "bilibili",
            LiveSubPlatform::Douyin => "douyin",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "huya" => Some(LiveSubPlatform::Huya),
            "douyu" => Some(LiveSubPlatform::Douyu),
            "bilibili" | "bili" => Some(LiveSubPlatform::Bilibili),
            "douyin" => Some(LiveSubPlatform::Douyin),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveCategory {
    pub id: String,
    pub name: String,
    pub sub_platform: LiveSubPlatform,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveRoom {
    pub room_id: String,
    pub sub_platform: LiveSubPlatform,
    pub title: String,
    pub streamer: String,
    pub cover_url: String,
    pub viewer_count: u64,
    pub is_live: bool,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveStreamSource {
    pub room_id: String,
    pub sub_platform: LiveSubPlatform,
    pub stream_urls: Vec<String>,
    pub headers: HashMap<String, String>,
    pub quality_label: String,
    pub danmaku_ws_url: Option<String>,
}

// --- Reader (Novel) Models ---

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookItem {
    pub id: String,
    pub title: String,
    pub author: String,
    pub cover_url: String,
    pub summary: String,
    pub category: String,
    pub word_count: u64,
    pub status: String,
    pub source_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterItem {
    pub id: String,
    pub index: u32,
    pub title: String,
    pub word_count: u32,
    pub is_free: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterContent {
    pub book_id: String,
    pub chapter_id: String,
    pub title: String,
    pub paragraphs: Vec<String>,
    pub next_chapter_id: Option<String>,
    pub prev_chapter_id: Option<String>,
}

// --- Audio (Audiobook / Podcast) Models ---

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioAlbum {
    pub id: String,
    pub title: String,
    pub author: String,
    pub cover_url: String,
    pub summary: String,
    pub track_count: u32,
    pub play_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioTrack {
    pub id: String,
    pub album_id: String,
    pub index: u32,
    pub title: String,
    pub duration_secs: u64,
    pub is_free: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioStreamSource {
    pub track_id: String,
    pub urls: Vec<String>,
    pub headers: HashMap<String, String>,
    pub mime_type: String,
    pub transcript: Option<String>,
}

// --- Plugin Models ---

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub group: ModeGroup,
    pub min_core_version: String,
    pub allowed_hosts: Vec<String>,
    pub entry: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginState {
    pub manifest: PluginManifest,
    pub enabled: bool,
    pub installed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_policy_isolates_overseas_from_domestic() {
        assert_eq!(PlatformId::Douyin.default_route_policy(), RoutePolicy::Direct);
        assert_eq!(PlatformId::Hongguo.default_route_policy(), RoutePolicy::Direct);
        assert_eq!(PlatformId::Bilibili.default_route_policy(), RoutePolicy::Direct);
        assert_eq!(PlatformId::TikTok.default_route_policy(), RoutePolicy::Proxy);
        assert_eq!(PlatformId::YouTube.default_route_policy(), RoutePolicy::Proxy);
    }

    #[test]
    fn platform_groups_match_six_group_navigation() {
        assert_eq!(PlatformId::ALL.len(), 10);
        assert_eq!(PlatformId::Douyin.group(), ModeGroup::ShortVideo);
        assert_eq!(PlatformId::TikTok.group(), ModeGroup::ShortVideo);
        assert_eq!(PlatformId::Hongguo.group(), ModeGroup::ShortDrama);
        assert_eq!(PlatformId::Bilibili.group(), ModeGroup::LongVideo);
        assert_eq!(PlatformId::YouTube.group(), ModeGroup::LongVideo);
        assert_eq!(PlatformId::Renren.group(), ModeGroup::CinemaTv);
        assert_eq!(PlatformId::MyTv.group(), ModeGroup::CinemaTv);
        assert_eq!(PlatformId::MyLive.group(), ModeGroup::Live);
        assert_eq!(PlatformId::Fanqie.group(), ModeGroup::ReadAudio);
        assert_eq!(PlatformId::Ximalaya.group(), ModeGroup::ReadAudio);
    }

    #[test]
    fn cenc_key_parses_valid_aes128_hex() {
        let key = CencKey {
            key_hex: "00112233445566778899aabbccddeeff".to_string(),
            kid_hex: None,
        };
        let bytes = key.key_bytes().expect("valid key");
        assert_eq!(bytes[0], 0x00);
        assert_eq!(bytes[15], 0xff);

        let bad = CencKey {
            key_hex: "1234".to_string(),
            kid_hex: None,
        };
        assert!(bad.key_bytes().is_err());
    }
}
