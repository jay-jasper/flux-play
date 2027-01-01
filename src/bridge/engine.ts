import { FluxEngine } from "fluxplay-native";

// What the Rust engine answers (`crates/flux-core/src/models.rs`).

export interface MediaItem {
  id: string;
  platform: string;
  title: string;
  author: string;
  /** Asks for the author's videos; empty when unknown. */
  author_id: string;
  cover_url: string;
  duration_secs: number;
  like_count: number;
  comment_count: number;
  tags: string[];
  episode_count: number | null;
}
export interface FilterOption {
  id: string;
  name: string;
}
export interface FilterGroup {
  key: string;
  name: string;
  /** The first holds without a choice. */
  options: FilterOption[];
}
export interface FeedPage {
  items: MediaItem[];
  next_cursor: string | null;
  has_more: boolean;
}
export interface MediaDetail {
  item: MediaItem;
  description: string;
  publish_time: number | null;
  /** What only some platforms tell, by its name. */
  extra?: Record<string, string>;
}
export interface Episode {
  id: string;
  index: number;
  title: string;
  duration_secs: number;
  is_free: boolean;
}
export interface Comment {
  id: string;
  author: string;
  text: string;
  like_count: number;
  created_at: number;
  reply_count: number;
  /** The replies told along with it. */
  replies: Comment[];
  /** Asks for the others. */
  reply_cursor: string | null;
}
export interface CommentPage {
  items: Comment[];
  next_cursor: string | null;
  has_more: boolean;
}
export interface DanmakuItem {
  time_ms: number;
  text: string;
  color_rgb: number;
  mode: number;
}
export interface Quality {
  id: string;
  label: string;
  /** Asks for an account, or a paid one. */
  locked: boolean;
}
export interface Subtitle {
  lang: string;
  label: string;
  url: string | null;
}
export interface Cue {
  start_ms: number;
  end_ms: number;
  text: string;
}
export interface Playable {
  session_id: string;
  url: string;
  /** `url` is a web page with its own player. */
  page: boolean;
  quality_label: string;
  qualities: Quality[];
  subtitles: Subtitle[];
}
export interface LiveCategory {
  id: string;
  name: string;
}
export interface LiveRoom {
  room_id: string;
  sub_platform: string;
  title: string;
  streamer: string;
  cover_url: string;
  viewer_count: number;
  is_live: boolean;
  category: string;
}
export interface Book {
  id: string;
  title: string;
  author: string;
  cover_url: string;
  summary: string;
  category: string;
  word_count: number;
  status: string;
}
export interface Chapter {
  id: string;
  index: number;
  title: string;
  is_free: boolean;
}
export interface ChapterContent {
  title: string;
  paragraphs: string[];
  font_url: string | null;
  is_preview: boolean;
}
export interface Album {
  id: string;
  title: string;
  author: string;
  cover_url: string;
  summary: string;
  track_count: number;
  play_count: number;
  author_id: string;
  is_paid: boolean;
}
export interface Track {
  id: string;
  album_id: string;
  index: number;
  title: string;
  duration_secs: number;
  is_free: boolean;
}
export interface HistoryEntry {
  platform: string;
  item_id: string;
  title: string;
  cover_url: string;
  episode_id: string | null;
  position_ms: number;
  duration_ms: number;
  updated_at_secs: number;
}
export type FavoriteCategory = "video" | "drama" | "live" | "book" | "audio";
export interface FavoriteEntry {
  category: FavoriteCategory;
  platform: string;
  item_id: string;
  title: string;
  author: string;
  cover_url: string;
  added_at_secs: number;
}
export type DownloadStatus = "queued" | "downloading" | "paused" | "completed" | "failed" | "cancelled";
export interface DownloadTask {
  id: string;
  platform: string;
  item_id: string;
  episode_id: string;
  title: string;
  save_path: string;
  downloaded_bytes: number;
  total_bytes: number;
  status: DownloadStatus;
  error: string | null;
}
export interface TvSite {
  key: string;
  name: string;
}
/** A site the user added as a rule. */
export interface SourceRule {
  name: string;
  format: "kazumi" | "animeko" | "animekojson" | "stremio" | "maccms" | "custom" | "rss" | "js" | "alist";
  site: string;
  off: boolean;
}
/** How far a source comes with a well-known title. */
export interface RuleCheck {
  titles: number;
  episodes: number;
  plays: "stream" | "page" | "";
  why: string;
}
/** What an address or pasted text holds, to choose from. */
export interface RulesFound {
  entries: { name: string; format: SourceRule["format"]; site: string; had: boolean }[];
  /** How many there cannot be used. */
  skipped: number;
}
/** Where an anime may be watched. */
export interface Place {
  site: string;
  name: string;
  url: string;
  /** Countries; empty for no limit known. */
  regions: string[];
  /** Empty for a site that only its own page plays. */
  platform: string;
  item_id: string;
}
export interface TorrentStats {
  peers: number;
  /** In MB a second, as the next. */
  speed_mbps: number;
  upload_mbps: number;
  uploaded_bytes: number;
  /** What it takes on the disk. */
  disk_bytes: number;
  progress_bytes: number;
  total_bytes: number;
  state: string;
}
export interface LanWebStatus {
  running: boolean;
  port: number;
  url: string;
  has_pin: boolean;
  qr_svg: string;
}
export interface DlnaDevice {
  name: string;
  location: string;
  control_url: string;
}
/** What of these works on this system. */
export interface PrivacySupport {
  capture: boolean;
  click_through: boolean;
  opacity: boolean;
  dock: boolean;
  guards: boolean;
  camera: boolean;
  microphone: boolean;
}
/** How starting the camera or the microphone ended; `taken_back` when it was stopped before it began. */
export type DeviceState = "on" | "denied" | "missing" | "taken_back";
/** The cards and the log as the engine keeps them. */
export interface StudyState {
  /** Another one after every change, also one made on the phone. */
  version: number;
  cards: StudyCard[];
  /** When cards were deleted, by their id. */
  gone: Record<string, number>;
  log: Partial<StudyLog>;
}
export interface StudyCard {
  id: string;
  word: string;
  reading: string;
  meaning: string;
  level: string;
  sentence: string;
  translation: string;
  grammar: string;
  animeTitle: string;
  screenshotPath: string;
  audioPath: string;
  platform?: string;
  itemId?: string;
  episodeId?: string;
  atSeconds?: number;
  ankiSynced?: boolean;
  createdAt: number;
  updatedAt?: number;
  // How it is spaced (SM-2).
  reps: number;
  intervalDays: number;
  ease: number;
  dueAt: number;
}
export interface StudyLog {
  /** The user's day, `YYYY-MM-DD`. */
  lastDay: string;
  streak: number;
  todayCount: number;
}
export interface VisionEvent {
  kind: "gesture" | "peek" | "window" | "audio_route" | "remote";
  name: string;
  count: number;
}
export interface VisionPoll {
  running: boolean;
  events: VisionEvent[];
}
export interface SkipSegment {
  skip_type: string;
  start: number;
  end: number;
}
export interface OnlineSubtitle {
  title: string;
  lang: string;
  format: string;
  url: string;
  source: string;
}
export interface CacheCategory {
  name: string;
  path: string;
  bytes: number;
  files: number;
}
export interface CacheStats {
  total_bytes: number;
  total_files: number;
  categories: CacheCategory[];
}
export interface DiagnosticItem {
  name: string;
  ok: boolean;
  detail: string;
}
export interface ScrapedMeta {
  query: string;
  title: string;
  cover_url: string;
  summary: string;
  bangumi_id: string;
}
export interface RemoteCommand {
  action: string;
  value?: number;
}
export interface TunnelStatus {
  running: boolean;
  provider: string;
  url: string;
  qr_svg: string;
  has_cloudflared: boolean;
  has_tailscale: boolean;
  note: string;
}
export interface LocalAiInfo {
  has_whisper: boolean;
  has_ollama: boolean;
  has_tts: boolean;
  whisper_install: string;
  ollama_install: string;
}
export interface RuleHealth {
  name: string;
  ok: boolean;
  ms: number;
  why: string;
  disabled: boolean;
}
export interface GrowthReport {
  watch_hours: number;
  history_count: number;
  favorites_count: number;
  total_cards: number;
  mastered_cards: number;
  streak: number;
  today_count: number;
  top_platforms: { name: string; count: number }[];
  heatmap_28d: number[];
}
export interface UpdateInfo {
  has_update: boolean;
  current: string;
  latest: string;
  name: string;
  url: string;
  notes: string;
}
export interface WallpaperItem {
  id: string;
  url: string;
  thumb: string;
  resolution: string;
  category: string;
  views: number;
  colors: string[];
}
export interface RadioStation {
  id: string;
  name: string;
  url: string;
  country: string;
  tags: string;
  favicon: string;
  bitrate: number;
}
export interface HotTopic {
  id: string;
  title: string;
  url: string;
  source: string;
  hot: string;
  sub: string;
}
export interface LocalEbook {
  title: string;
  chapters: { id: string; title: string; paragraphs: string[] }[];
}
export interface SubsonicSong {
  id: string;
  title: string;
  artist: string;
  album: string;
  duration: number;
  stream_url: string;
}
export interface DavEntry {
  name: string;
  href: string;
  is_dir: boolean;
}

/** The engine's methods the app uses, so tests can stand in for it. */
export type EngineLike = { [K in keyof FluxEngine]: FluxEngine[K] };

let engine: EngineLike | null = null;

/** Puts `e` in the place of the native engine; before anything asks it. */
export function useEngine(e: EngineLike) {
  engine = e;
}

function native(): EngineLike {
  engine ??= new FluxEngine("") as EngineLike;
  return engine;
}

function open<T>(json: string): T {
  const answer = JSON.parse(json) as { ok: boolean; data: T; error: string | null };
  if (!answer.ok) throw new Error(answer.error || "出错了");
  return answer.data;
}

async function wait<T>(json: Promise<string>): Promise<T> {
  return open<T>(await json);
}

export function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export const api = {
  getSetting: (key: string) => open<string | null>(native().getSetting(key)) ?? "",
  setSetting: (key: string, value: string) => void open(native().setSetting(key, value)),
  setProxy: (url: string) => void open(native().setOverseasProxy(url)),
  hasLogin: (platform: string) => open<boolean>(native().hasLogin(platform)),
  setLogin: (platform: string, cookie: string) => void open(native().setLogin(platform, cookie)),
  /** Saves the account the user signed in to in a web view: whether there is one. */
  takeWebLogin: (platform: string) => wait<boolean>(native().takeWebLogin(platform)),
  signOut: (platform: string) => wait<unknown>(native().signOut(platform)),
  /** `null` once the login has expired. */
  account: (platform: string) => wait<{ name: string; avatar: string; note: string } | null>(native().account(platform)),
  bilibiliQr: () => wait<{ qrcode_key: string; rows: string[] }>(native().bilibiliQr()),
  bilibiliQrPoll: (key: string) =>
    wait<{ code: number; message: string; logged_in: boolean }>(native().bilibiliQrPoll(key)),

  recordHistory: (h: Omit<HistoryEntry, "updated_at_secs">) =>
    void open(
      native().recordHistory(
        h.platform,
        h.item_id,
        h.title,
        h.cover_url,
        h.episode_id ?? "",
        Math.max(0, Math.round(h.position_ms)),
        Number.isFinite(h.duration_ms) ? Math.max(0, Math.round(h.duration_ms)) : 0,
      ),
    ),
  history: () => open<HistoryEntry[]>(native().listHistory()),
  removeHistory: (platform: string, id: string) => void open(native().removeHistory(platform, id)),
  clearHistory: () => void open(native().clearHistory()),
  toggleFavorite: (f: Omit<FavoriteEntry, "added_at_secs">) =>
    open<boolean>(native().toggleFavorite(f.category, f.platform, f.item_id, f.title, f.author, f.cover_url)),
  favorites: () => open<FavoriteEntry[]>(native().listFavorites()),

  /** `scope` is a channel, or `search`. */
  filters: (platform: string, scope: string) => wait<FilterGroup[]>(native().listFilters(platform, scope)),
  /** Without a query, what others search now. */
  suggest: (platform: string, query: string) => wait<string[]>(native().suggest(platform, query)),
  /** `chosen`, here and below, is what `chosenIn` of `stores/filters` gives. */
  feed: (platform: string, channel: string, chosen: string, cursor: string) =>
    wait<FeedPage>(native().fetchFeed(platform, channel, chosen, cursor)),
  search: (platform: string, query: string, chosen: string, cursor: string) =>
    wait<FeedPage>(native().search(platform, query, chosen, cursor)),
  related: (platform: string, id: string, cursor: string) =>
    wait<FeedPage>(native().fetchRelated(platform, id, cursor)),
  author: (platform: string, author: string, cursor: string) =>
    wait<FeedPage>(native().fetchAuthor(platform, author, cursor)),
  detail: (platform: string, id: string) => wait<MediaDetail>(native().getDetail(platform, id)),
  episodes: (platform: string, id: string) => wait<Episode[]>(native().listEpisodes(platform, id)),
  comments: (platform: string, id: string, cursor: string) =>
    wait<CommentPage>(native().fetchComments(platform, id, cursor)),
  replies: (platform: string, id: string, comment: string, cursor: string) =>
    wait<CommentPage>(native().fetchReplies(platform, id, comment, cursor)),
  danmaku: (platform: string, id: string, episode: string) =>
    wait<DanmakuItem[]>(native().fetchDanmaku(platform, id, episode)),
  resolve: (platform: string, id: string, episode: string, quality: string) =>
    wait<Playable>(native().resolvePlayback(platform, id, episode, quality)),
  /** As `resolve`, for what may play next: fails for a torrent. */
  resolveAhead: (platform: string, id: string, episode: string, quality: string) =>
    wait<Playable>(native().resolveAhead(platform, id, episode, quality)),
  /** Waits until a torrent can be played from `seconds` on. */
  streamReady: (session: string, seconds: number) => wait<unknown>(native().streamReady(session, seconds)),
  /** Whether it plays, without opening it: there is nothing to release. */
  checkPlayback: (platform: string, id: string, episode: string) =>
    wait<{ page: boolean; torrent: boolean }>(native().checkPlayback(platform, id, episode)),
  /** Opens the stream a web page plays, as the page asks for it. */
  openFromPage: (s: { lists: string[]; file: string; page: string; secs: number }, agent: string) =>
    wait<Playable>(native().openFromPage(JSON.stringify(s.lists), s.file, s.page, agent, s.secs)),
  subtitle: (platform: string, url: string) => wait<Cue[]>(native().fetchSubtitle(platform, url)),
  /** Loads the start of a stream that will probably play next. */
  warm: (session: string) => {
    if (session) native().warmStream(session);
  },
  /** Why the site last gave nothing for a stream; empty when it always did. */
  refused: (session: string) => (session ? open<string>(native().streamRefused(session)) : ""),
  release: (session: string) => {
    if (session) native().releaseStream(session);
  },

  liveCategories: (live: string) => wait<LiveCategory[]>(native().liveCategories(live)),
  liveFilters: (live: string, category: string) => wait<FilterGroup[]>(native().liveFilters(live, category)),
  liveRooms: (live: string, category: string, chosen: string, page: number) =>
    wait<LiveRoom[]>(native().liveRooms(live, category, chosen, page)),
  liveSearch: (live: string, query: string, page: number) =>
    wait<LiveRoom[]>(native().liveSearch(live, query, page)),
  /** Listens to what people say in a room: a number for `chatNext`. */
  chatOpen: (live: string, room: string) => wait<number>(native().liveChatOpen(live, room)),
  /** What was said since; waits for it a while. */
  chatNext: (id: number) => wait<{ items: DanmakuItem[]; state: "connecting" | "on" }>(native().liveChatNext(id)),
  chatClose: (id: number) => native().liveChatClose(id),
  /** `skip`: how many of its lines were tried and did not play. The best quality for an empty one. */
  liveResolve: (live: string, room: string, skip = 0, quality = "") => wait<Playable>(native().liveResolve(live, room, skip, quality)),

  books: (category: string, chosen: string, page: number) =>
    wait<Book[]>(native().readerDiscover(category, chosen, page)),
  findBook: (query: string) => wait<Book[]>(native().readerSearch(query)),
  chapters: (book: string) => wait<Chapter[]>(native().readerChapters(book)),
  chapter: (book: string, chapter: string) => wait<ChapterContent>(native().readerChapter(book, chapter)),

  /** `platform`, here and below: `ximalaya` or `podcast`. */
  audioCategories: (platform: string) => wait<FilterOption[]>(native().audioCategories(platform)),
  albums: (platform: string, category: string, chosen: string, page: number) =>
    wait<Album[]>(native().audioDiscover(platform, category, chosen, page)),
  findAlbums: (platform: string, query: string, chosen: string, page: number) =>
    wait<Album[]>(native().audioSearch(platform, query, chosen, page)),
  albumsOf: (platform: string, author: string, page: number) => wait<Album[]>(native().audioAuthor(platform, author, page)),
  tracks: (platform: string, album: string, page: number) => wait<Track[]>(native().audioTracks(platform, album, page)),
  audio: (platform: string, track: string) => wait<Playable>(native().audioResolve(platform, track)),

  /** The folders whose videos are listed, and whether ffmpeg is there for what the system does not play. */
  localState: () => open<{ folders: string[]; ffmpeg: boolean }>(native().localState()),
  localAdd: (folder: string) => open<string[]>(native().localAddFolder(folder)),
  localRemove: (folder: string) => open<string[]>(native().localRemoveFolder(folder)),
  /** The item of a file or folder; `episode` is the file among the item's. */
  localOpen: (path: string) => wait<{ item: MediaItem; episode: string }>(native().localOpen(path)),

  /** Of an anime of Bangumi; `names` are its titles in several languages. */
  animePlaces: (id: string) => wait<{ names: string[]; places: Place[] }>(native().animePlaces(id)),

  /** `server` is the name of the Jellyfin or Emby server. */
  tvSources: () => wait<{ sites: TvSite[]; channel_count: number; server: string | null; rules: SourceRule[] }>(native().tvSources()),
  rulesFind: (what: string) => wait<RulesFound>(native().tvPreviewRules(what)),
  /** Adds those of the last `rulesFind` with these names. */
  rulesAdd: (names: string[]) => open<number>(native().tvAddRules(JSON.stringify(names))),
  rulesRefresh: () => wait<number>(native().tvRefreshRules()),
  /** The added ones as text that `rulesFind` reads again. */
  rulesExport: () => open<string>(native().tvExportRules()),
  ruleCheck: (name: string, words: string) => wait<RuleCheck>(native().tvCheckRule(name, words)),
  ruleSet: (name: string, off: boolean) => void open(native().tvSetRule(name, off)),
  /** All of them for an empty name. */
  ruleRemove: (name: string) => void open(native().tvRemoveRule(name)),
  tvAddServer: (url: string, user: string, password: string) => wait<string>(native().tvAddServer(url, user, password)),
  tvForgetServer: () => void open(native().tvForgetServer()),
  tvAdd: (kind: "m3u" | "tvbox", url: string) => wait<number>(native().tvAddSource(kind, url)),
  tvClear: (kind: "m3u" | "tvbox") => void open(native().tvClearSource(kind)),
  webdav: (url: string) => wait<DavEntry[]>(native().tvListWebdav(url)),

  download: (platform: string, id: string, episode: string, title: string) =>
    wait<unknown>(native().startDownload(platform, id, episode, title)),
  downloads: () => open<DownloadTask[]>(native().listDownloads()),
  /** What was loaded stays; `resumeDownload` goes on from there. */
  pauseDownload: (id: string) => open<boolean>(native().pauseDownload(id)),
  /** Goes on with a paused one, or a failed one. */
  resumeDownload: (id: string) => wait<boolean>(native().resumeDownload(id)),
  cancelDownload: (id: string) => void open(native().cancelDownload(id)),
  removeDownload: (id: string) => native().removeDownload(id),
  /** Empty for the usual one. */
  setDownloadDir: (dir: string) => void open(native().setDownloadDir(dir)),
  exportData: (file: string, withSecrets = false) => void open(native().exportData(file, withSecrets)),
  /** How many entries of the history and favorites are new. */
  importData: (file: string) => open<[number, number]>(native().importData(file)),
  /** The file the picture was saved to. */
  saveFrame: (url: string, seconds: number, name: string) => wait<string>(native().saveFrame(url, seconds, name)),
  clipAudio: (url: string, startSecs: number, durationSecs: number, name: string) =>
    wait<string>(native().clipAudio(url, startSecs, durationSecs, name)),
  readFileBase64: (path: string) => open<string>(native().readFileBase64(path)),
  transcribeAudio: (url: string, endpoint: string, apiKey: string, model: string, lang: string) =>
    wait<Cue[]>(native().transcribeAudio(url, endpoint, apiKey, model, lang)),
  /** Saves what a page drew, a `data:` URL, as `saveFrame` does. */
  savePicture: (data: string, name: string) => open<string>(native().savePicture(data, name)),
  /** Why what is saved now is lost at the end; `null` when all is well. */
  storageWarning: () => open<string | null>(native().storageWarning()),
  paths: () => open<{ data_path: string; download_dir: string }>(native().paths()),
  torrentStats: (sessionId: string) => open<TorrentStats | null>(native().torrentStats(sessionId)),
  lanWebStatus: () => open<LanWebStatus>(native().lanWebStatus()),
  lanWebStart: (port: number, pin: string) => wait<LanWebStatus>(native().lanWebStart(port, pin)),
  lanWebStop: () => open<LanWebStatus>(native().lanWebStop()),
  lanWebHandoff: (platform: string, itemId: string, episodeId: string, title: string, seconds: number) =>
    open<boolean>(native().lanWebHandoff(platform, itemId, episodeId, title, seconds)),
  dlnaDiscover: () => wait<DlnaDevice[]>(native().dlnaDiscover()),
  dlnaCast: (controlUrl: string, mediaUrl: string, title: string) =>
    wait<void>(native().dlnaCast(controlUrl, mediaUrl, title)),
  ruleDebug: (url: string, expr: string) => wait<string[]>(native().ruleDebug(url, expr)),
  privacySupport: () => open<PrivacySupport>(native().privacySupport()),
  setWindowAlpha: (alpha: number) => open<boolean>(native().setWindowAlpha(alpha)),
  setClickThrough: (enabled: boolean) => open<boolean>(native().setClickThrough(enabled)),
  setDockHidden: (hidden: boolean) => open<boolean>(native().setDockHidden(hidden)),
  installSystemGuards: () => open<boolean>(native().installSystemGuards()),
  meetingAppRunning: () => wait<boolean>(native().meetingAppRunning()),
  /** `turn` grows with every start and stop. */
  visionStart: (turn: number, gestures: boolean, faceGuard: boolean) => wait<DeviceState>(native().visionStart(turn, gestures, faceGuard)),
  visionStop: (turn: number) => wait<boolean>(native().visionStop(turn)),
  recordStart: (turn: number) => wait<{ state: DeviceState; file: string }>(native().recordStart(turn)),
  recordStop: (turn: number) => wait<boolean>(native().recordStop(turn)),
  recordForget: (file: string) => native().recordForget(file),
  visionPoll: () => open<VisionPoll>(native().visionPoll()),
  fetchSkipTimes: (title: string, episode: number) => wait<SkipSegment[]>(native().fetchSkipTimes(title, episode)),
  searchOnlineSubtitles: (query: string) => wait<OnlineSubtitle[]>(native().searchOnlineSubtitles(query)),
  downloadOnlineSubtitle: (url: string) => wait<Cue[]>(native().downloadOnlineSubtitle(url)),
  exportClip: (url: string, startSec: number, durationSec: number, format: "gif" | "mp4", name: string) =>
    wait<string>(native().exportClip(url, startSec, durationSec, format, name)),
  cacheStats: () => wait<CacheStats>(native().cacheStats()),
  clearCacheLru: (maxMb: number) =>
    open<{ freed_bytes: number; remaining_bytes: number; removed_files: number }>(native().clearCacheLru(maxMb)),
  runDiagnostics: () => wait<DiagnosticItem[]>(native().runDiagnostics()),
  httpPostJson: (url: string, body: string, headers: Record<string, string>) =>
    wait<string>(native().httpPostJson(url, body, JSON.stringify(headers))),
  scrapeLocalMetadata: (titles: string[]) =>
    wait<ScrapedMeta[]>(native().scrapeLocalMetadata(JSON.stringify(titles))),
  /** `null` once nothing plays. */
  remoteUpdateNowPlaying: (state: Record<string, unknown> | null) =>
    open<boolean>(native().remoteUpdateNowPlaying(JSON.stringify(state))),
  remotePollPlayerCommands: () => open<RemoteCommand[]>(native().remotePollPlayerCommands()),
  tunnelStatus: () => open<TunnelStatus>(native().tunnelStatus()),
  tunnelStart: (provider: "cloudflared" | "tailscale") => wait<TunnelStatus>(native().tunnelStart(provider)),
  tunnelStop: () => open<TunnelStatus>(native().tunnelStop()),
  /** Resolves at its end: `false` when it was stopped before. */
  nativeTtsSpeak: (text: string, lang = "") => wait<boolean>(native().nativeTtsSpeak(text, lang)),
  nativeTtsStop: () => native().nativeTtsStop(),
  detectLocalAi: () => open<LocalAiInfo>(native().detectLocalAi()),
  patrolRules: (disableDead: boolean) => wait<RuleHealth[]>(native().patrolRules(disableDead)),
  /** `today` as `YYYY-MM-DD`; `zone` by how many minutes the clock is ahead of UTC. */
  growthReport: (today: string, zone: number) => open<GrowthReport>(native().growthReport(today, zone)),
  studyState: () => open<StudyState>(native().studyState()),
  studyVersion: () => native().studyVersion(),
  studyAdd: (card: Partial<StudyCard>) => open<StudyCard>(native().studyAdd(JSON.stringify(card))),
  studyReview: (id: string, quality: number, today: string) => open<StudyCard>(native().studyReview(id, quality, today)),
  studyRemove: (id: string) => open<boolean>(native().studyRemove(id)),
  studyMarkSynced: (id: string) => open<boolean>(native().studyMarkSynced(id)),
  studyMerge: (theirs: Pick<StudyState, "cards" | "gone" | "log">) => void open(native().studyMerge(JSON.stringify(theirs))),
  /** Writes a file the user chose: the app's own `fs` may write nowhere. */
  writeText: (file: string, text: string) => void open(native().writeText(file, text)),
  exportObsidianNote: (vaultDir: string, title: string, markdown: string) =>
    open<string>(native().exportObsidianNote(vaultDir, title, markdown)),
  checkUpdate: (repo: string, currentVersion: string) =>
    wait<UpdateInfo>(native().checkUpdate(repo, currentVersion)),
  stitchSubtitleStrip: (url: string, timestamps: number[], name: string) =>
    wait<string>(native().stitchSubtitleStrip(url, JSON.stringify(timestamps), name)),
  /** The pages of a folder, a CBZ or a ZIP, in order. */
  openComic: (path: string) => wait<{ title: string; images: string[] }>(native().openComic(path)),
  listComicImages: (dir: string) => open<string[]>(native().listComicImages(dir)),
  searchWallpapers: (
    source: string,
    query: string,
    categories: string,
    sorting: string,
    color: string,
    atleast: string,
    ratios: string,
    page: number,
  ) => wait<WallpaperItem[]>(native().searchWallpapers(source, query, categories, sorting, color, atleast, ratios, page)),
  listDesktopMonitors: () => wait<{ index: number; name: string }[]>(native().listDesktopMonitors()),
  downloadWallpaper: (url: string, name: string) => wait<string>(native().downloadWallpaper(url, name)),
  setDesktopWallpaper: (urlOrPath: string, name: string, monitorIndex = -1) =>
    wait<string>(native().setDesktopWallpaper(urlOrPath, name, monitorIndex)),
  searchRadioStations: (query: string, tag: string, page: number) =>
    wait<RadioStation[]>(native().searchRadioStations(query, tag, page)),
  fetchHotBoard: (source: string) => wait<HotTopic[]>(native().fetchHotBoard(source)),
  parseLocalEbook: (path: string) => wait<LocalEbook>(native().parseLocalEbook(path)),
  subsonicListSongs: (server: string, user: string, password: string, query: string) =>
    wait<SubsonicSong[]>(native().subsonicListSongs(server, user, password, query)),
  fetchRssFeed: (url: string) => wait<HotTopic[]>(native().fetchRssFeed(url)),
};
