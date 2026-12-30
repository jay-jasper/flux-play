import { FluxEngine, PlayerController } from "fluxplay-native";

export type PlatformKey =
  | "douyin"
  | "tiktok"
  | "hongguo"
  | "bilibili"
  | "youtube"
  | "renren"
  | "mytv"
  | "mylive"
  | "fanqie"
  | "ximalaya";

export type ModeKey = PlatformKey | "library" | "downloads" | "plugins" | "settings";

export type ModeGroupKey =
  | "short_video"
  | "short_drama"
  | "long_video"
  | "cinema_tv"
  | "live"
  | "read_audio";

export type FavoriteCategoryKey = "video" | "drama" | "live" | "book" | "audio";

export interface PlatformDescriptor {
  id: PlatformKey;
  name: string;
  group: ModeGroupKey;
  route_policy: "direct" | "proxy";
  capabilities: {
    supports_feed: boolean;
    supports_search: boolean;
    supports_episodes: boolean;
    supports_comments: boolean;
    supports_danmaku: boolean;
    supports_subtitles: boolean;
    supports_download: boolean;
    supports_login: boolean;
  };
}

export interface MediaItem {
  id: string;
  platform: PlatformKey;
  title: string;
  author: string;
  author_id: string;
  cover_url: string;
  duration_secs: number;
  like_count: number;
  comment_count: number;
  tags: string[];
  episode_count?: number | null;
}

export interface ChapterMarker {
  title: string;
  start_ms: number;
}

export interface MediaDetail {
  item: MediaItem;
  description: string;
  publish_time?: number | null;
  chapters: ChapterMarker[];
}

export interface EpisodeItem {
  id: string;
  index: number;
  title: string;
  duration_secs: number;
  is_free: boolean;
}

export interface FeedPage {
  items: MediaItem[];
  next_cursor?: string | null;
  has_more: boolean;
}

export interface CommentItem {
  id: string;
  author: string;
  text: string;
  like_count: number;
  created_at: number;
  reply_count: number;
}

export interface CommentPage {
  items: CommentItem[];
  next_cursor?: string | null;
  has_more: boolean;
}

export interface DanmakuItem {
  time_ms: number;
  text: string;
  color_rgb: number;
  mode: number;
  sender?: string | null;
}

export interface SubtitleTrack {
  lang: string;
  label: string;
  format: string;
  url?: string | null;
  content?: string | null;
}

export interface ResolvedPlayback {
  session_id: string;
  local_url: string;
  quality_label: string;
  has_cenc: boolean;
  subtitles: SubtitleTrack[];
}

export interface LiveRoom {
  room_id: string;
  sub_platform: "huya" | "douyu" | "bilibili" | "douyin";
  title: string;
  streamer: string;
  cover_url: string;
  viewer_count: number;
  is_live: boolean;
  category: string;
}

export interface BookItem {
  id: string;
  title: string;
  author: string;
  cover_url?: string;
  summary: string;
  category: string;
  word_count: number;
}

export interface ChapterItem {
  id: string;
  index: number;
  title: string;
  word_count: number;
  is_free: boolean;
}

export interface ChapterContent {
  book_id: string;
  chapter_id: string;
  title: string;
  paragraphs: string[];
  next_chapter_id?: string | null;
  prev_chapter_id?: string | null;
}

export interface AudioAlbum {
  id: string;
  title: string;
  author: string;
  cover_url?: string;
  summary: string;
  track_count: number;
}

export interface AudioTrack {
  id: string;
  album_id: string;
  index: number;
  title: string;
  duration_secs: number;
  is_free: boolean;
}

export interface HistoryEntry {
  platform: PlatformKey;
  item_id: string;
  title: string;
  cover_url: string;
  episode_id?: string | null;
  position_ms: number;
  duration_ms: number;
  updated_at_secs: number;
}

export interface FavoriteEntry {
  category: FavoriteCategoryKey;
  platform: PlatformKey;
  item_id: string;
  title: string;
  author: string;
  cover_url: string;
  added_at_secs: number;
}

export interface DownloadTask {
  id: string;
  platform: string;
  title: string;
  url: string;
  save_path: string;
  downloaded_bytes: number;
  total_bytes: number;
  status: "queued" | "downloading" | "completed" | "failed" | "cancelled";
  error?: string | null;
}

export interface PluginState {
  manifest: {
    id: string;
    name: string;
    version: string;
    description: string;
    group: ModeGroupKey;
    allowed_hosts: string[];
    entry: string;
  };
  enabled: boolean;
  installed: boolean;
}

export interface DiagnosticsInfo {
  version: string;
  nsh_version: string;
  target_os: string;
  target_arch: string;
  stream_proxy_addr: string;
  storage_path: string;
  platform_count: number;
  plugin_count: number;
  overseas_proxy: string | null;
  zero_telemetry: boolean;
}

export interface PlayerSnapshot {
  player_id: string;
  backend_name: string;
  hardware_decode: boolean;
  zero_disk_cache: boolean;
  url: string | null;
  playing: boolean;
  suspended: boolean;
  rate: number;
  volume: number;
  scale_mode: string;
}

interface Envelope<T> {
  ok: boolean;
  data: T | null;
  error: string | null;
}

function unwrap<T>(raw: string): { ok: true; data: T } | { ok: false; error: string } {
  try {
    const parsed = JSON.parse(raw) as Envelope<T>;
    if (parsed.ok && parsed.data !== null) {
      return { ok: true, data: parsed.data };
    }
    return { ok: false, error: parsed.error ?? "Unknown Rust engine error" };
  } catch (e) {
    return { ok: false, error: String(e) };
  }
}

export const rustEngine = new FluxEngine();
export const playerController = new PlayerController();

export const bridge = {
  listPlatforms(): PlatformDescriptor[] {
    const r = unwrap<PlatformDescriptor[]>(rustEngine.listPlatforms());
    return r.ok ? r.data : [];
  },

  setOverseasProxy(url: string) {
    return unwrap<boolean>(rustEngine.setOverseasProxy(url));
  },

  saveSecret(key: string, value: string) {
    return unwrap<boolean>(rustEngine.saveSecret(key, value));
  },

  getSetting(key: string): string | null {
    const r = unwrap<string | null>(rustEngine.getSetting(key));
    return r.ok ? r.data : null;
  },

  setSetting(key: string, value: string) {
    return unwrap<boolean>(rustEngine.setSetting(key, value));
  },

  recordHistory(
    platform: PlatformKey,
    itemId: string,
    title: string,
    episodeId = "",
    positionMs = 0,
    durationMs = 0,
  ) {
    return unwrap<boolean>(
      rustEngine.recordHistory(platform, itemId, title, episodeId, positionMs, durationMs),
    );
  },

  listHistory(platform = "", limit = 50): HistoryEntry[] {
    const r = unwrap<HistoryEntry[]>(rustEngine.listHistory(platform, limit));
    return r.ok ? r.data : [];
  },

  clearHistory() {
    return unwrap<boolean>(rustEngine.clearHistory());
  },

  toggleFavorite(
    category: FavoriteCategoryKey,
    platform: PlatformKey,
    itemId: string,
    title: string,
    author = "",
  ) {
    return unwrap<{ favorited: boolean }>(
      rustEngine.toggleFavorite(category, platform, itemId, title, author),
    );
  },

  listFavorites(category = ""): FavoriteEntry[] {
    const r = unwrap<FavoriteEntry[]>(rustEngine.listFavorites(category));
    return r.ok ? r.data : [];
  },

  fetchFeed(platform: PlatformKey, cursor = "") {
    return unwrap<FeedPage>(rustEngine.fetchFeed(platform, cursor));
  },

  search(platform: PlatformKey, query: string) {
    return unwrap<FeedPage>(rustEngine.search(platform, query));
  },

  getDetail(platform: PlatformKey, itemId: string) {
    return unwrap<MediaDetail>(rustEngine.getDetail(platform, itemId));
  },

  listEpisodes(platform: PlatformKey, seriesId: string) {
    return unwrap<EpisodeItem[]>(rustEngine.listEpisodes(platform, seriesId));
  },

  fetchComments(platform: PlatformKey, itemId: string, cursor = "") {
    return unwrap<CommentPage>(rustEngine.fetchComments(platform, itemId, cursor));
  },

  fetchDanmaku(platform: PlatformKey, itemId: string) {
    return unwrap<DanmakuItem[]>(rustEngine.fetchDanmaku(platform, itemId));
  },

  resolvePlayback(platform: PlatformKey, itemId: string, episodeId = "") {
    return unwrap<ResolvedPlayback>(rustEngine.resolvePlayback(platform, itemId, episodeId));
  },

  fetchLiveRooms(sub: "huya" | "douyu" | "bilibili" | "douyin", category = "") {
    return unwrap<LiveRoom[]>(rustEngine.fetchLiveRooms(sub, category));
  },

  resolveLiveStream(sub: "huya" | "douyu" | "bilibili" | "douyin", roomId: string) {
    return unwrap<{ session_id: string; local_url: string; quality_label: string; danmaku_ws_url?: string }>(
      rustEngine.resolveLiveStream(sub, roomId),
    );
  },

  readerDiscover() {
    return unwrap<BookItem[]>(rustEngine.readerDiscover());
  },

  readerSearch(query: string) {
    return unwrap<BookItem[]>(rustEngine.readerSearch(query));
  },

  readerChapters(bookId: string) {
    return unwrap<ChapterItem[]>(rustEngine.readerChapters(bookId));
  },

  readerChapter(bookId: string, chapterId: string) {
    return unwrap<ChapterContent>(rustEngine.readerChapter(bookId, chapterId));
  },

  audioDiscover() {
    return unwrap<AudioAlbum[]>(rustEngine.audioDiscover());
  },

  audioSearch(query: string) {
    return unwrap<AudioAlbum[]>(rustEngine.audioSearch(query));
  },

  audioTracks(albumId: string) {
    return unwrap<AudioTrack[]>(rustEngine.audioTracks(albumId));
  },

  audioResolve(trackId: string) {
    return unwrap<{ session_id: string; local_url: string; transcript?: string | null }>(
      rustEngine.audioResolve(trackId),
    );
  },

  mytvLoadSubscription(url: string) {
    return unwrap<{ site_count: number; sites: { key: string; name: string; api: string }[] }>(
      rustEngine.mytvLoadSubscription(url),
    );
  },

  mytvLoadM3u(url: string) {
    return unwrap<{ channel_count: number }>(rustEngine.mytvLoadM3u(url));
  },

  mytvListWebdav(dirUrl: string) {
    return unwrap<{ name: string; href: string; is_dir: boolean }[]>(rustEngine.mytvListWebdav(dirUrl));
  },

  bilibiliQrGenerate() {
    return unwrap<{ url: string; qrcode_key: string }>(rustEngine.bilibiliQrGenerate());
  },

  bilibiliQrPoll(qrcodeKey: string) {
    return unwrap<{ code: number; message: string; logged_in: boolean }>(
      rustEngine.bilibiliQrPoll(qrcodeKey),
    );
  },

  listPlugins(): PluginState[] {
    const r = unwrap<PluginState[]>(rustEngine.listPlugins());
    return r.ok ? r.data : [];
  },

  setPluginEnabled(id: string, enabled: boolean) {
    return unwrap<PluginState>(rustEngine.setPluginEnabled(id, enabled));
  },

  startDownload(platform: PlatformKey, title: string, url: string) {
    return unwrap<DownloadTask>(rustEngine.startDownload(platform, title, url));
  },

  listDownloads(): DownloadTask[] {
    const r = unwrap<DownloadTask[]>(rustEngine.listDownloads());
    return r.ok ? r.data : [];
  },

  cancelDownload(taskId: string) {
    return unwrap<boolean>(rustEngine.cancelDownload(taskId));
  },

  getDiagnostics(): DiagnosticsInfo | null {
    const r = unwrap<DiagnosticsInfo>(rustEngine.getDiagnostics());
    return r.ok ? r.data : null;
  },

  loadPlayer(playerId: string, url: string) {
    return unwrap<PlayerSnapshot>(playerController.load(playerId, url));
  },

  play(playerId: string) {
    return unwrap<PlayerSnapshot>(playerController.play(playerId));
  },

  pause(playerId: string) {
    return unwrap<PlayerSnapshot>(playerController.pause(playerId));
  },

  setRate(playerId: string, rate: number) {
    return unwrap<PlayerSnapshot>(playerController.setRate(playerId, rate));
  },

  setScaleMode(playerId: string, mode: string) {
    return unwrap<PlayerSnapshot>(playerController.setScaleMode(playerId, mode));
  },
};
