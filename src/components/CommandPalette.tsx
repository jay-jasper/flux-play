import { Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import {
  commandPaletteOpen,
  NAV_GROUPS,
  selectMode,
  shortcutsOpen,
  toggleStealthMode,
  toggleTheaterMode,
  toggleTheme,
} from "../stores/appStore";
import { glass } from "../styles/glass";

interface PaletteAction {
  id: string;
  title: string;
  hint: string;
  run: () => void;
}

export function CommandPalette() {
  if (!commandPaletteOpen()) {
    return <View />;
  }

  const query = signal<string>("");

  const allActions: PaletteAction[] = [
    ...NAV_GROUPS.flatMap((g) =>
      g.modes.map((m) => ({
        id: `mode:${m.key}`,
        title: `切换到 ${m.label}`,
        hint: `${g.label} · ${g.shortcut}`,
        run: () => {
          selectMode(m.key);
          commandPaletteOpen.set(false);
        },
      })),
    ),
    {
      id: "mode:library",
      title: "打开历史与收藏中心",
      hint: "本机持久化",
      run: () => {
        selectMode("library");
        commandPaletteOpen.set(false);
      },
    },
    {
      id: "mode:downloads",
      title: "打开下载管理中心",
      hint: "无水印并发下载",
      run: () => {
        selectMode("downloads");
        commandPaletteOpen.set(false);
      },
    },
    {
      id: "mode:plugins",
      title: "打开插件市场 (HostGuard)",
      hint: "懂片帝 / 小红书 / 知乎",
      run: () => {
        selectMode("plugins");
        commandPaletteOpen.set(false);
      },
    },
    {
      id: "mode:settings",
      title: "打开设置与系统诊断",
      hint: "代理 / Cookie / 诊断",
      run: () => {
        selectMode("settings");
        commandPaletteOpen.set(false);
      },
    },
    {
      id: "act:theme",
      title: "切换双主题（纯黑黑洞 / 极净瓷白）",
      hint: "外观",
      run: () => {
        toggleTheme();
        commandPaletteOpen.set(false);
      },
    },
    {
      id: "act:theater",
      title: "切换影院沉浸模式",
      hint: "T",
      run: () => {
        toggleTheaterMode();
        commandPaletteOpen.set(false);
      },
    },
    {
      id: "act:stealth",
      title: "开启隐身模式（暂停并遮罩）",
      hint: "老板键",
      run: () => {
        toggleStealthMode();
        commandPaletteOpen.set(false);
      },
    },
    {
      id: "act:shortcuts",
      title: "查看全部全局快捷键",
      hint: "⌘/",
      run: () => {
        commandPaletteOpen.set(false);
        shortcutsOpen.set(true);
      },
    },
  ];

  const matched = () => {
    const q = query().trim().toLowerCase();
    if (!q) return allActions;
    return allActions.filter(
      (a) => a.title.toLowerCase().includes(q) || a.hint.toLowerCase().includes(q),
    );
  };

  const g = glass();

  return (
    <View
      style={{
        position: "absolute",
        top: 0,
        left: 0,
        right: 0,
        bottom: 0,
        alignItems: "center",
        justifyContent: "center",
        padding: 20,
        ...g.modalBackdrop,
      }}
    >
      <View
        macos={{ backdrop: { material: "hudWindow", blending: "withinWindow", state: "active" } }}
        style={{
          width: 500,
          maxWidth: "100%",
          maxHeight: 460,
          padding: 18,
          borderRadius: 24,
          gap: 12,
          ...g.modalSheet,
        }}
      >
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <Text class="text-foreground" style={{ fontSize: 16, fontWeight: "700" }}>
            快捷命令面板 (⌘K)
          </Text>
          <Button
            onPress={() => commandPaletteOpen.set(false)}
            style={{ paddingVertical: 5, paddingHorizontal: 11, borderRadius: 10, ...g.glassPill }}
          >
            <Text class="text-foreground" style={{ fontSize: 11, fontWeight: "600" }}>
              关闭
            </Text>
          </Button>
        </View>

        <Input
          value={query()}
          placeholder="输入平台名或命令（如 红果 / 直播 / 主题 / 历史）..."
          autoFocus={true}
          onChange={(e) => query.set(e.value)}
          onSubmit={() => {
            const first = matched()[0];
            if (first) first.run();
          }}
          style={{
            paddingVertical: 10,
            paddingHorizontal: 14,
            borderRadius: 13,
            fontSize: 13,
            ...g.glassPill,
          }}
          class="text-foreground"
        />

        <Scroll style={{ flex: 1 }}>
          <View style={{ gap: 7 }}>
            {matched().map((item) => (
              <Button
                onPress={item.run}
                style={{
                  paddingVertical: 9,
                  paddingHorizontal: 12,
                  borderRadius: 12,
                  flexDirection: "row",
                  justifyContent: "space-between",
                  alignItems: "center",
                  ...g.glassPill,
                }}
              >
                <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "500" }}>
                  {item.title}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                  {item.hint}
                </Text>
              </Button>
            ))}
          </View>
        </Scroll>
      </View>
    </View>
  );
}
