import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { shortcutsOpen } from "../stores/app";
import { skipStep } from "../stores/prefs";
import { glass } from "../ui/glass";
import { IconButton } from "../ui/kit";

export const keyList = (): [string, string][] => [
  ["空格", "播放或暂停"],
  ["← / →", `后退或前进 ${skipStep()} 秒`],
  ["⇧← / ⇧→", "视频后退或前进 30 秒"],
  [", / .", "视频减速或加速"],
  ["⇧, / ⇧.", "上一帧、下一帧"],
  ["A", "循环一段：起点、终点、取消"],
  ["S", "截图"],
  ["C", "播放设置：倍速、画面、外观"],
  ["↑ / ↓", "短视频上一个、下一个；其他视频音量加减"],
  ["⇧↑ / ⇧↓", "音量加减"],
  ["[ / ]", "上一个、下一个"],
  ["X", "打开或收起评论"],
  ["Z", "收藏"],
  ["M", "静音"],
  ["D", "弹幕开关"],
  ["F", "全屏；普通视频双击画面也可以"],
  ["Esc", "退出全屏，收起面板，再按关闭播放器"],
  ["⌘0", "首页"],
  ["⌘1 – ⌘9", "切换平台"],
  ["⌘O", "打开本地视频"],
  ["⌘,", "设置"],
  ["⌘⇧H", "老板键：静音并收起窗口"],
  ["⌘/", "这张表"],
];

export function Shortcuts() {
  const close = () => shortcutsOpen.set(false);
  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center" }}>
      <Button
        accessibilityLabel="关闭快捷键列表"
        onPress={close}
        style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, backgroundColor: "rgba(0,0,0,0.45)" }}
      />
      <View style={{ ...glass("sheet"), borderRadius: 24, width: 420, padding: 24, gap: 12 }}>
        <View class="flex-row items-center">
          <Text class="flex-1 text-[16px] font-semibold text-popover-foreground">快捷键</Text>
          <IconButton icon="close" label="关闭" onPress={close} />
        </View>
        {keyList().map(([key, does]) => (
          <View class="flex-row items-center" style={{ minHeight: 26 }}>
            <Text class="text-[13px] font-medium text-foreground" style={{ width: 110 }}>
              {key}
            </Text>
            <Text class="flex-1 text-[13px] text-muted-foreground">{does}</Text>
          </View>
        ))}
      </View>
    </View>
  );
}
