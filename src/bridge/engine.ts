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

export type ModeKey = PlatformKey | "plugins" | "settings";

export type ModeGroupKey =
  | "short_video"
  | "short_drama"
  | "long_video"
  | "cinema_tv"
  | "live"
  | "read_audio";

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

export interface FeedPage {
  items: MediaItem[];
  next_cursor?: string | null;
  has_more: boolean;
}

export interface ResolvedPlayback {
  session_id: string;
  local_url: string;
  quality_label: string;
  has_cenc: boolean;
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
  summary: string;
  category: string;
  word_count: number;
}

export interface AudioAlbum {
  id: string;
  title: string;
  author: string;
  summary: string;
  track_count: number;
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

  listEpisodes(platform: PlatformKey, seriesId: string) {
    return unwrap<{ id: string; index: number; title: string; duration_secs: number; is_free: boolean }[]>(
      rustEngine.listEpisodes(platform, seriesId),
    );
  },

  mytvLoadSubscription(url: string) {
    return unwrap<{ site_count: number; sites: { key: string; name: string; api: string }[] }>(
      rustEngine.mytvLoadSubscription(url),
    );
  },

  fetchFeed(platform: PlatformKey, cursor = "") {
    return unwrap<FeedPage>(rustEngine.fetchFeed(platform, cursor));
  },

  search(platform: PlatformKey, query: string) {
    return unwrap<FeedPage>(rustEngine.search(platform, query));
  },

  resolvePlayback(platform: PlatformKey, itemId: string, episodeId = "") {
    return unwrap<ResolvedPlayback>(rustEngine.resolvePlayback(platform, itemId, episodeId));
  },

  fetchLiveRooms(sub: "huya" | "douyu" | "bilibili" | "douyin", category = "") {
    return unwrap<LiveRoom[]>(rustEngine.fetchLiveRooms(sub, category));
  },

  resolveLiveStream(sub: "huya" | "douyu" | "bilibili" | "douyin", roomId: string) {
    return unwrap<{ session_id: string; local_url: string; quality_label: string }>(
      rustEngine.resolveLiveStream(sub, roomId),
    );
  },

  readerDiscover() {
    return unwrap<BookItem[]>(rustEngine.readerDiscover());
  },

  audioDiscover() {
    return unwrap<AudioAlbum[]>(rustEngine.audioDiscover());
  },

  listPlugins(): PluginState[] {
    const r = unwrap<PluginState[]>(rustEngine.listPlugins());
    return r.ok ? r.data : [];
  },

  setPluginEnabled(id: string, enabled: boolean) {
    return unwrap<PluginState>(rustEngine.setPluginEnabled(id, enabled));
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
