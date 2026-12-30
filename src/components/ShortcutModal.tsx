import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { shortcutsOpen } from "../stores/appStore";
import { glass } from "../styles/glass";

const SHORTCUT_ROWS = [
  { key: "⌘P", desc: "呼出 / 关闭十平台悬浮启动器" },
  { key: "⌘K", desc: "打开全局快捷命令面板" },
  { key: "⌘1 – ⌘6", desc: "切换六大分组（同组再按切换子模式）" },
  { key: "Space", desc: "播放 / 暂停" },
  { key: "↑ / ↓", desc: "上一条 / 下一条视频" },
  { key: "T", desc: "影院沉浸模式（收起 / 展开侧栏）" },
  { key: "S", desc: "循环切换 7 档画幅缩放裁切" },
  { key: "D", desc: "开启 / 关闭弹幕叠层" },
  { key: "C", desc: "展开 / 收起评论与选集抽屉" },
  { key: "M", desc: "静音 / 恢复声音" },
  { key: "⌘/", desc: "打开 / 关闭快捷键速查表" },
];

export function ShortcutModal() {
  if (!shortcutsOpen()) {
    return <View />;
  }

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
        padding: 24,
        ...g.modalBackdrop,
      }}
    >
      <View
        macos={{ backdrop: { material: "hudWindow", blending: "withinWindow", state: "active" } }}
        style={{
          width: 480,
          maxWidth: "100%",
          padding: 22,
          borderRadius: 24,
          gap: 14,
          ...g.modalSheet,
        }}
      >
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <Text class="text-foreground" style={{ fontSize: 17, fontWeight: "700" }}>
            全局快捷键速查
          </Text>
          <Button
            onPress={() => shortcutsOpen.set(false)}
            style={{ paddingVertical: 5, paddingHorizontal: 11, borderRadius: 10, ...g.glassPill }}
          >
            <Text class="text-foreground" style={{ fontSize: 12, fontWeight: "600" }}>
              关闭
            </Text>
          </Button>
        </View>

        <View style={{ gap: 8 }}>
          {SHORTCUT_ROWS.map((row) => (
            <View
              style={{
                flexDirection: "row",
                justifyContent: "space-between",
                alignItems: "center",
                paddingVertical: 8,
                paddingHorizontal: 12,
                borderRadius: 11,
                ...g.glassPill,
              }}
            >
              <Text class="text-primary" style={{ fontSize: 12, fontWeight: "700" }}>
                {row.key}
              </Text>
              <Text class="text-foreground" style={{ fontSize: 12 }}>
                {row.desc}
              </Text>
            </View>
          ))}
        </View>
      </View>
    </View>
  );
}
