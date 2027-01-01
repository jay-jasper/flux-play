import { Scroll, Text, View, platform, windowSize } from "nsh";
import { Button } from "nsh/base";
import { shortcutsOpen } from "../stores/app";
import { HOTKEYS, hotkeyName as key } from "../stores/office";
import { glass } from "../ui/glass";
import { IconButton } from "../ui/kit";

/** Every key the app hears, with what it does. The settings show the same. */
export const KEYS: { title: string; keys: [string, string][] }[] = [
  {
    title: "到处都能用",
    keys: [
      [key("mod+k"), "命令面板：打开任何页面、设置和操作"],
      [key("mod+0"), "首页"],
      [`${key("mod+1")} – ${key("mod+9")}`, "抖音、哔哩哔哩、YouTube、TikTok、人人、红果、直播、小说、喜马拉雅"],
      [key("mod+o"), "打开本地视频"],
      [key("mod+,"), "设置"],
      [key("mod+/"), "这张表"],
      ["Esc", "关掉最上面的一层：面板、全屏或横屏，再到播放器"],
    ],
  },
  {
    title: "播放",
    keys: [
      ["空格", "播放或暂停"],
      ["← / →", "后退或前进（几秒可在设置里改）"],
      [`${key("shift+←")} / ${key("shift+→")}`, "后退或前进 30 秒"],
      ["↑ / ↓", "短视频上一个、下一个；其他视频音量加减"],
      ["Page Up / Down", "短视频上一个、下一个"],
      [`${key("shift+↑")} / ${key("shift+↓")}`, "音量加减"],
      ["[ / ]", "上一个、下一个"],
      ["M", "静音"],
      ["F", "全屏，普通视频双击画面也可以；短视频和短剧是横屏"],
    ],
  },
  {
    title: "看视频时",
    keys: [
      [", / .", "减速或加速"],
      [`${key("shift+,")} / ${key("shift+.")}`, "上一帧、下一帧"],
      [`${key("shift+[")} / ${key("shift+]")}`, "字幕提前或推后半秒"],
      ["A", "循环一段：起点、终点、取消"],
      ["S", "截图"],
      ["C", "播放设置：倍速、画面、外观"],
      ["D", "弹幕开关"],
      ["H", "短视频和短剧清屏，再按一次恢复"],
      ["X", "打开或收起评论"],
      ["Z", "收藏"],
    ],
  },
  {
    title: "办公时",
    keys: [
      [key("mod+shift+h"), "老板键：静音并收起窗口"],
      [key(HOTKEYS.disguise), "换成工作界面，再按一次回来"],
      [key(HOTKEYS.office), "办公隐私模式"],
      [key(HOTKEYS.through), "鼠标穿透窗口"],
    ],
  },
];

function Part(p: { of: (typeof KEYS)[number] }) {
  return (
    <View style={{ gap: 2 }}>
      <Text class="text-[12px] font-semibold text-primary" style={{ paddingBottom: 4 }}>{p.of.title}</Text>
      {p.of.keys.map(([name, does]) => (
        <View class="flex-row" style={{ minHeight: 26, paddingVertical: 4, gap: 12 }}>
          <Text class="text-[13px] font-medium text-foreground" style={{ width: platform.os === "macos" ? 108 : 148, lineHeight: 18 }}>{name}</Text>
          <Text class="flex-1 text-[13px] text-muted-foreground" style={{ lineHeight: 18 }}>{does}</Text>
        </View>
      ))}
    </View>
  );
}

export function Shortcuts() {
  const close = () => shortcutsOpen.set(false);
  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center", padding: 24, zIndex: 94 }}>
      <Button
        accessibilityLabel="关闭快捷键列表"
        onPress={close}
        style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, backgroundColor: "rgba(0,0,0,0.45)" }}
      />
      <View testID="keys" style={{ ...glass("sheet"), borderRadius: 24, width: "100%", maxWidth: 780, overflow: "hidden" }}>
        <View class="flex-row items-center" style={{ paddingLeft: 24, paddingRight: 16, paddingTop: 16, paddingBottom: 8 }}>
          <Text class="flex-1 text-[16px] font-semibold text-popover-foreground">快捷键</Text>
          <IconButton icon="close" label="关闭" onPress={close} />
        </View>
        <Scroll style={{ maxHeight: windowSize().height - 48 - 64 }} contentStyle={{ paddingHorizontal: 24, paddingBottom: 24 }}>
          <View class="flex-row" style={{ gap: 32 }}>
            <View class="flex-1" style={{ gap: 16 }}>{[0, 3].map((i) => <Part of={KEYS[i]!} />)}</View>
            <View class="flex-1" style={{ gap: 16 }}>{[1, 2].map((i) => <Part of={KEYS[i]!} />)}</View>
          </View>
        </Scroll>
      </View>
    </View>
  );
}
