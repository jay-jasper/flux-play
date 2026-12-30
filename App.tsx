import { mount, Text, View } from "nsh";
import { Button } from "nsh/base";
import { Window } from "nsh/desktop";
import { CommandPalette } from "./src/components/CommandPalette";
import { MiniAudioBar } from "./src/components/MiniAudioBar";
import { SettingsView } from "./src/components/SettingsView";
import { ShortcutModal } from "./src/components/ShortcutModal";
import { Sidebar } from "./src/components/Sidebar";
import { ToastBanner } from "./src/components/ToastBanner";
import { WebViewSignerHost } from "./src/components/WebViewSignerHost";
import { AudioMode } from "./src/modes/AudioMode";
import { DownloadsMode } from "./src/modes/DownloadsMode";
import { LibraryMode } from "./src/modes/LibraryMode";
import { LiveGridMode } from "./src/modes/LiveGridMode";
import { PluginMarketMode } from "./src/modes/PluginMarketMode";
import { ReaderMode } from "./src/modes/ReaderMode";
import { VideoFeedMode } from "./src/modes/VideoFeedMode";
import { activeMode, stealthMode, themeMode, toggleStealthMode } from "./src/stores/appStore";
import { applyTheme } from "./src/stores/theme";
import { registerGlobalShortcuts } from "./src/utils/shortcuts";

applyTheme(themeMode());
registerGlobalShortcuts();

function ActiveScreen() {
  const mode = activeMode();
  switch (mode) {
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
    default:
      return <VideoFeedMode platform={mode} />;
  }
}

function App() {
  if (stealthMode()) {
    return (
      <View
        style={{
          flex: 1,
          alignItems: "center",
          justifyContent: "center",
          gap: 12,
          padding: 24,
        }}
        class="bg-background"
      >
        <Text class="text-muted-foreground" style={{ fontSize: 16, fontWeight: "600" }}>
          隐身模式已开启 · 播放已自动暂停
        </Text>
        <Button
          onPress={toggleStealthMode}
          style={{ paddingVertical: 8, paddingHorizontal: 16, borderRadius: 9 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            恢复画面
          </Text>
        </Button>
      </View>
    );
  }

  return (
    <View
      style={{
        flex: 1,
        flexDirection: "row",
        paddingTop: "env(safe-area-inset-top)",
        paddingRight: "env(safe-area-inset-right)",
        paddingBottom: "env(safe-area-inset-bottom)",
        paddingLeft: "env(safe-area-inset-left)",
      }}
      class="bg-background"
    >
      {Sidebar()}
      <View style={{ flex: 1, minWidth: 0, flexDirection: "column" }}>
        <View style={{ flex: 1, minWidth: 0 }}>{ActiveScreen()}</View>
        {MiniAudioBar()}
      </View>
      {CommandPalette()}
      {ShortcutModal()}
      {WebViewSignerHost()}
      {ToastBanner()}
    </View>
  );
}

mount(() => <Window id="main" title="FluxPlay — NSH + Rust 十合一原生媒体客户端">{App}</Window>);
