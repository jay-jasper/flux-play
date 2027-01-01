import { Text, View, mount, untracked } from "nsh";
import { Application, Window } from "nsh/desktop";
import { api } from "./src/bridge/engine";
import { AudioBar, RadioBar, RadioSound } from "./src/components/AudioBar";
import { ComicReader } from "./src/components/ComicReader";
import { Welcome } from "./src/components/Welcome";
import { comicImages } from "./src/stores/comic";
import { welcoming } from "./src/stores/welcome";
import { CommandPalette, paletteOpen } from "./src/components/CommandPalette";
import { DisguiseOverlay } from "./src/components/DisguiseOverlay";
import { BtHost } from "./src/components/BtHost";
import { LiveStage } from "./src/components/LiveStage";
import { Shortcuts } from "./src/components/Shortcuts";
import { SiteStage } from "./src/components/SiteStage";
import { SignInSheet } from "./src/components/SignInSheet";
import { Rail } from "./src/components/Rail";
import { TrafficLights } from "./src/components/TrafficLights";
import { Toasts } from "./src/components/Toasts";
import { ShortPlayer } from "./src/components/ShortPlayer";
import { Surface, VideoPlayer, closePlayer } from "./src/components/VideoPlayer";
import { AnimeScreen } from "./src/screens/AnimeScreen";
import { AudioScreen, audioAccountChanged } from "./src/screens/AudioScreen";
import { HomeScreen } from "./src/screens/HomeScreen";
import { DownloadsScreen, FavoritesScreen, HistoryScreen } from "./src/screens/LibraryScreens";
import { LiveScreen } from "./src/screens/LiveScreen";
import { LocalScreen } from "./src/screens/LocalScreen";
import { NovelScreen } from "./src/screens/NovelScreen";
import { Reader } from "./src/screens/Reader";
import { SettingsScreen } from "./src/screens/SettingsScreen";
import { SourcesScreen, openRules } from "./src/screens/SourcesScreen";
import { StudyScreen } from "./src/screens/StudyScreen";
import { WallpaperScreen } from "./src/screens/WallpaperScreen";
import { PlazaScreen } from "./src/screens/PlazaScreen";
import { VideoScreen } from "./src/screens/VideoScreen";
import { MIN_SIZE, onGo, phone, restoreApp, say, screen, shortcutsOpen, type Screen } from "./src/stores/app";
import { asking, onAccount, restoreAccounts } from "./src/stores/accounts";
import { closeSite, site, startAnimeNewsWatcher } from "./src/stores/anime";
import { playing as hearing, track } from "./src/stores/audio";
import { station } from "./src/stores/radio";
import { loadDownloads, loadFavorites, loadHistory } from "./src/stores/library";
import { stageOpen } from "./src/stores/live";
import { dragging, drop, openPaths } from "./src/stores/local";
import { accountChanged, enterIfWanted } from "./src/stores/feeds";
import * as player from "./src/stores/player";
import { item, pip, playing, tall } from "./src/stores/player";
import { book, reopenChapter } from "./src/stores/reader";
import { captureHidden, disguised, onWindowHover, restoreOffice, windowTitle } from "./src/stores/office";
import { keepHeard } from "./src/stores/asr";
import { restoreWallpapers } from "./src/stores/wallpaper";
import { restoreAi } from "./src/stores/ai";
import { restoreStudy } from "./src/stores/study";
import { restoreSync } from "./src/stores/sync";
import { restoreTracker } from "./src/stores/tracker";
import { restorePlaylists } from "./src/stores/playlists";
import { takeRules } from "./src/stores/rules";
import { restoreSettings } from "./src/stores/settings";
import { aurora, glass } from "./src/ui/glass";
import { glow } from "./src/ui/hover";
import { Ambient } from "./src/ui/kit";
import { applyTheme } from "./src/ui/theme";
import { bindKeys } from "./src/utils/keys";
import { installMenus } from "./src/utils/menus";

applyTheme();
restoreApp();
restoreSettings();
restoreOffice();
restoreAi();
restoreStudy();
restoreSync();
restoreTracker();
restorePlaylists();
restoreWallpapers();
keepHeard();
startAnimeNewsWatcher();
restoreAccounts();
loadHistory();
loadFavorites();
loadDownloads();
bindKeys();
onGo((to) => {
  // What plays in its small window goes on.
  if (untracked(item) && !untracked(pip)) closePlayer();
  closeSite();
  enterIfWanted(to);
});
onAccount((platform) => {
  accountChanged(platform);
  player.accountChanged(platform);
  if (platform === "fanqie") reopenChapter();
  if (platform === "ximalaya") audioAccountChanged();
});
installMenus();
try {
  // Nothing of this session would be there the next time.
  const lost = api.storageWarning();
  if (lost) say(lost);
} catch {
  // Then there is nothing to warn of.
}
Application.on("openFiles", (e) => void openPaths(e.paths));

// Not a component: under `nsh run` one's body runs once, and the content would never change.
function contentOf(at: Screen) {
  switch (at) {
    case "home":
      return <HomeScreen />;
    case "live":
      return <LiveScreen />;
    case "sources":
      return <SourcesScreen />;
    case "study":
      return <StudyScreen />;
    case "wallpaper":
      return <WallpaperScreen />;
    case "plaza":
      return <PlazaScreen />;
    case "novel":
      return <NovelScreen />;
    case "audio":
      return <AudioScreen platform="ximalaya" />;
    case "podcast":
      return <AudioScreen platform="podcast" />;
    case "anime":
      return <AnimeScreen />;
    case "local":
      return <LocalScreen />;
    case "history":
      return <HistoryScreen />;
    case "favorites":
      return <FavoritesScreen />;
    case "downloads":
      return <DownloadsScreen />;
    case "settings":
      return <SettingsScreen />;
    default:
      return <VideoScreen platform={at} />;
  }
}

/** Files are held over the window: where they go. */
function DropHere() {
  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center", pointerEvents: "none", backgroundColor: "rgba(3,8,18,0.45)" }}>
      <View style={{ ...glass("sheet"), borderRadius: 24, paddingHorizontal: 32, paddingVertical: 24, gap: 4, alignItems: "center" }}>
        <Text class="text-[16px] font-semibold text-foreground">松手就打开</Text>
        <Text class="text-[13px] text-muted-foreground">视频、漫画和 EPUB 直接打开，字幕加到正在放的视频上，文件夹收进本地视频</Text>
      </View>
    </View>
  );
}

/** Screens of words rather than pictures: the light behind them is weaker, so they read well. */
const QUIET = new Set<string>(["history", "favorites", "downloads", "settings", "sources"]);
/** A player or novel is over the lists, which wait under it as they were. */
const covered = () => book() !== null || stageOpen() || item() !== null || site() !== null;

const isRulesFile = (name: string) => /\.json$/i.test(name);
/** A link or list was dropped: shown where sources are added. */
function dropRules(text: string) {
  dragging.set(false);
  openRules();
  void takeRules(text);
}

function App() {
  return (
    <View
      testID="window"
      class="flex-1"
      style={aurora()}
      onMouseEnter={() => onWindowHover(true)}
      onMouseLeave={() => onWindowHover(false)}
      onFileDragEnter={(e) => dragging.set(e.uris.some((u) => !isRulesFile(u)))}
      onFileDragLeave={() => dragging.set(false)}
      onFileDrop={(e) => {
        if (e.links[0]) return dropRules(e.links.join("\n"));
        const list = e.files.find((f) => f.file && isRulesFile(f.name));
        if (list) return void list.file!.text().then(dropRules);
        drop(e.uris);
      }}
    >
      <Ambient url={glow()} strength={QUIET.has(screen()) ? 0.18 : undefined} />
      <View class="flex-1" style={{ minHeight: 0, pointerEvents: covered() ? "none" : "auto" }} accessibilityElementsHidden={covered()}>
        {() => contentOf(screen())}
      </View>
      {station() ? <RadioSound /> : null}
      {station() && !hearing() ? <RadioBar /> : track() ? <AudioBar /> : null}
      {book() ? <Reader /> : null}
      {comicImages().length > 0 ? <ComicReader /> : null}
      {stageOpen() ? <LiveStage /> : null}
      {!playing() ? null : tall() ? <ShortPlayer /> : <VideoPlayer />}
      {site() ? <SiteStage /> : null}
      {/* A phone has no rail: the picture has all of it. */}
      {phone() ? null : <Rail />}
      {welcoming() ? <Welcome /> : null}
      {shortcutsOpen() ? <Shortcuts /> : null}
      {paletteOpen() ? <CommandPalette /> : null}
      {asking() ? <SignInSheet /> : null}
      {dragging() ? <DropHere /> : null}
      {disguised() ? <DisguiseOverlay /> : null}
      <BtHost />
      <TrafficLights />
      <Toasts />
    </View>
  );
}

mount(() => (
  <View class="flex-1">
    <Window
      id="main"
      title={windowTitle()}
      capture={!captureHidden()}
      titleBar={{ style: "hidden", controls: "app" }}
      defaultSize={{ width: 1240, height: 800 }}
      minSize={MIN_SIZE}
      restoreBounds
    >
      {App}
    </Window>
    {pip() && item() ? (
      <Window
        id="pip"
        title={item()!.title}
        capture={!captureHidden()}
        level="floating"
        defaultSize={{ width: 480, height: 270 }}
        minSize={{ width: 280, height: 160 }}
        titleBar={{ style: "hidden", controls: "system" }}
        onClosePress={() => pip.set(false)}
      >
        {Surface}
      </Window>
    ) : null}
  </View>
));
