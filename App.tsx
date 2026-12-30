import { mount, Text, View } from "nsh";
import { Button } from "nsh/base";
import { Window } from "nsh/desktop";
import { CommandPalette } from "./src/components/CommandPalette";
import { LoginModal } from "./src/components/LoginModal";
import { MiniAudioBar } from "./src/components/MiniAudioBar";
import { PlatformSwitcher } from "./src/components/PlatformSwitcher";
import { SettingsView } from "./src/components/SettingsView";
import { ShortcutModal } from "./src/components/ShortcutModal";
import { ToastBanner } from "./src/components/ToastBanner";
import { TopIsland } from "./src/components/TopIsland";
import { VideoStage } from "./src/components/VideoStage";
import { WebViewSignerHost } from "./src/components/WebViewSignerHost";
import { AudioMode } from "./src/modes/AudioMode";
import { DownloadsMode } from "./src/modes/DownloadsMode";
import { LibraryMode } from "./src/modes/LibraryMode";
import { LiveGridMode } from "./src/modes/LiveGridMode";
import { PluginMarketMode } from "./src/modes/PluginMarketMode";
import { ReaderMode } from "./src/modes/ReaderMode";
import { VideoFeedMode } from "./src/modes/VideoFeedMode";
import {
  activeMode,
  closePipWindow,
  pipWindow,
  stealthMode,
  themeMode,
  toggleStealthMode,
} from "./src/stores/appStore";
import { applyTheme } from "./src/stores/theme";
import { glass } from "./src/styles/glass";
import { registerNativeMenus } from "./src/utils/appMenu";
import { registerGlobalShortcuts } from "./src/utils/shortcuts";

applyTheme(themeMode());
registerGlobalShortcuts();
registerNativeMenus();

function renderActiveScreen() {
  const mode = activeMode();
  switch (mode) {
    case "douyin":
      return <VideoFeedMode platform="douyin" />;
    case "tiktok":
      return <VideoFeedMode platform="tiktok" />;
    case "hongguo":
      return <VideoFeedMode platform="hongguo" />;
    case "bilibili":
      return <VideoFeedMode platform="bilibili" />;
    case "youtube":
      return <VideoFeedMode platform="youtube" />;
    case "renren":
      return <VideoFeedMode platform="renren" />;
    case "mytv":
      return <VideoFeedMode platform="mytv" />;
    case "mylive":
      return <LiveGridMode />;
    case "fanqie":
      return <ReaderMode />;
    case "ximalaya":
      return <AudioMode />;
    case "library":
      return <LibraryMode />;
    case "downloads":
      return <DownloadsMode />;
    case "plugins":
      return <PluginMarketMode />;
    case "settings":
      return <SettingsView />;
  }
}

function App() {
  return (
    <View style={{ flex: 1 }} class="bg-background">
      {() => {
        const g = glass();
        return stealthMode() ? (
          <View
            macos={{ backdrop: { material: "hudWindow", blending: "behindWindow", state: "active" } }}
            style={{
              flex: 1,
              alignItems: "center",
              justifyContent: "center",
              gap: 14,
              padding: 24,
              ...g.canvasBg,
            }}
          >
            <View
              style={{
                paddingVertical: 22,
                paddingHorizontal: 28,
                borderRadius: 22,
                alignItems: "center",
                gap: 12,
                ...g.modalSheet,
              }}
            >
              <Text class="text-foreground" style={{ fontSize: 16, fontWeight: "700" }}>
                隐身模式已开启 · 播放已自动暂停
              </Text>
              <Button
                onPress={toggleStealthMode}
                style={{ paddingVertical: 8, paddingHorizontal: 18, borderRadius: 12, ...g.prismActive }}
              >
                <Text class="text-primary-foreground" style={{ fontSize: 12, fontWeight: "600" }}>
                  恢复画面
                </Text>
              </Button>
            </View>
          </View>
        ) : (
          <View
            macos={{ backdrop: { material: "underWindowBackground", blending: "behindWindow", state: "active" } }}
            style={{
              flex: 1,
              flexDirection: "column",
              paddingTop: "env(safe-area-inset-top)",
              paddingRight: "env(safe-area-inset-right)",
              paddingBottom: "env(safe-area-inset-bottom)",
              paddingLeft: "env(safe-area-inset-left)",
              ...g.canvasBg,
            }}
          >
            {() => TopIsland()}
            <View
              style={{
                flex: 1,
                minWidth: 0,
                minHeight: 0,
                paddingHorizontal: 14,
                paddingBottom: 12,
                flexDirection: "column",
              }}
            >
              <View
                style={{
                  flex: 1,
                  minWidth: 0,
                  minHeight: 0,
                  overflow: "hidden",
                  borderRadius: 24,
                  ...g.glassCard,
                }}
              >
                {() => renderActiveScreen()}
              </View>
              {() => MiniAudioBar()}
            </View>
            {() => PlatformSwitcher()}
            {() => CommandPalette()}
            {() => LoginModal()}
            {() => ShortcutModal()}
            {() => WebViewSignerHost()}
            {() => ToastBanner()}
          </View>
        );
      }}
    </View>
  );
}

function PipStageWindow() {
  return (
    <View style={{ flex: 1, padding: 12, gap: 8 }} class="bg-background">
      {() => {
        const pip = pipWindow();
        if (!pip) return <View />;
        return (
          <View style={{ flex: 1, gap: 8 }}>
            <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
              <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "700" }}>
                {`独立副窗口 · ${pip.platformLabel}`}
              </Text>
              <Button
                onPress={closePipWindow}
                style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                class="bg-primary"
              >
                <Text class="text-primary-foreground" style={{ fontSize: 11 }}>
                  收回主窗口
                </Text>
              </Button>
            </View>
            <VideoStage
              playerId="pip"
              platformLabel={pip.platformLabel}
              title={pip.title}
              streamUrl={pip.streamUrl}
              compact={true}
            />
          </View>
        );
      }}
    </View>
  );
}

mount(() => (
  <View style={{ flex: 1 }}>
    <Window
      id="main"
      title="FluxPlay"
      titleBar={{ style: "hidden", controls: "app" }}
      defaultSize={{ width: 1220, height: 780 }}
      minSize={{ width: 760, height: 520 }}
    >
      {App}
    </Window>
    {() =>
      pipWindow() ? (
        <Window
          id="pip-stage"
          title={`FluxPlay 副屏 — ${pipWindow()!.title}`}
          titleBar={{ style: "hidden", controls: "system" }}
          defaultSize={{ width: 560, height: 360 }}
        >
          {PipStageWindow}
        </Window>
      ) : null
    }
  </View>
));
