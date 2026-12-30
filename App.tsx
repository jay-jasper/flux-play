import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { MiniAudioBar } from "./src/components/MiniAudioBar";
import { SettingsView } from "./src/components/SettingsView";
import { Sidebar } from "./src/components/Sidebar";
import { AudioMode } from "./src/modes/AudioMode";
import { LiveGridMode } from "./src/modes/LiveGridMode";
import { PluginMarketMode } from "./src/modes/PluginMarketMode";
import { ReaderMode } from "./src/modes/ReaderMode";
import { VideoFeedMode } from "./src/modes/VideoFeedMode";
import { activeMode } from "./src/stores/appStore";

function ActiveScreen() {
  const mode = activeMode();
  switch (mode) {
    case "mylive":
      return <LiveGridMode />;
    case "fanqie":
      return <ReaderMode />;
    case "ximalaya":
      return <AudioMode />;
    case "plugins":
      return <PluginMarketMode />;
    case "settings":
      return <SettingsView />;
    default:
      return <VideoFeedMode platform={mode} />;
  }
}

function App() {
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
      <Sidebar />
      <View style={{ flex: 1, flexDirection: "column" }}>
        <View style={{ flex: 1 }}>
          {ActiveScreen()}
        </View>
        {MiniAudioBar()}
      </View>
    </View>
  );
}

mount(() => <Window id="main" title="FluxPlay — NSH + Rust 十合一媒体客户端">{App}</Window>);
