import { Text, View } from "nsh";
import { togglePalette } from "../../components/CommandPalette";
import { KEYS } from "../../components/Shortcuts";
import { go } from "../../stores/app";
import { HOTKEYS, hotkeyName } from "../../stores/office";
import type { IconName } from "../../ui/icons";
import { Icon, TextButton } from "../../ui/kit";
import { getFfmpeg } from "../../ui/system";
import { show } from "./nav";
import { Group } from "./parts";

export function Keys() {
  return (
    <>
      {KEYS.map((g) => (
        <Group title={g.title}>
          {g.keys.map(([key, does], i) => (
            <View class={`flex-row items-center ${i === 0 ? "" : "border-t border-border"}`} style={{ minHeight: 40, gap: 16 }}>
              <Text class="flex-1 text-[13px] text-foreground">{does}</Text>
              <View class="rounded-lg bg-muted border border-border" style={{ paddingHorizontal: 12, paddingVertical: 4 }}>
                <Text class="text-[12px] font-semibold text-foreground">{key}</Text>
              </View>
            </View>
          ))}
        </Group>
      ))}
    </>
  );
}

const STEPS: { icon: IconName; title: string; desc: string; action: string; onAction: () => void }[] = [
  {
    icon: "search",
    title: "找东西",
    desc: `按 ${hotkeyName("mod+k")} 输入几个字，就能打开任何页面、设置和操作。首页的搜索框一次搜遍所有平台。侧栏的图标太多时，可以拿掉不用的。`,
    action: "打开命令面板",
    onAction: togglePalette,
  },
  {
    icon: "layers",
    title: "追番与片源",
    desc: "左侧「追番」看每日新番表；在「动漫片源」里粘贴你自己的片源地址即可添加，支持 Kazumi / Animeko / Stremio / MacCMS / RSS 磁力 / JS 脚本 / Alist 网盘，内置 BT 边下边播、AniSkip 自动跳片头、弹幕高能波形图、防剧透护盾、AI 陪看搭子与电影台词长图拼接。",
    action: "去管理片源",
    onAction: () => show("sources"),
  },
  {
    icon: "play",
    title: "看视频",
    desc: "鼠标不动时控制栏会自己收起，移到窗口左边缘侧栏就出来。截图、下载、小窗、投屏到电视和手机接力都在控制栏的「更多」里；控制栏放哪些按钮可以自己选。",
    action: "调播放器外观",
    onAction: () => show("player"),
  },
  {
    icon: "phone",
    title: "在手机、平板和电视上看",
    desc: "打开「局域网 Web 访问」，用手机浏览器打开显示的地址，就能接着看、当遥控器、一起看。出门在外可以再打开公网访问。",
    action: "去打开",
    onAction: () => show("network", "局域网 Web 访问"),
  },
  {
    icon: "cap",
    title: "看番学外语",
    desc: "先填一个 AI 模型的 Key。播放时点控制栏里的学士帽，逐句讲解台词，把生词连同画面和原声做成卡片，再到学习中心复习。没有字幕的视频可以听写出字幕。",
    action: "填 AI 模型",
    onAction: () => show("ai", "AI 模型"),
  },
  {
    icon: "lock",
    title: "办公时不被看到",
    desc: `${hotkeyName(HOTKEYS.disguise)} 换成工作界面，再按一次回来；${hotkeyName(HOTKEYS.office)} 打开办公隐私模式；${hotkeyName("mod+shift+h")} 静音并收起窗口。还可以在开会或切换窗口时自动隐藏。`,
    action: "看隐私设置",
    onAction: () => show("privacy"),
  },
  {
    icon: "image",
    title: "壁纸和娱乐广场",
    desc: "壁纸工坊能按颜色、比例和分辨率找图，直接设成桌面，也能定时轮换。娱乐广场有全球电台、热榜、AI 跑团、小游戏和电子书。",
    action: "去看壁纸",
    onAction: () => go("wallpaper"),
  },
  {
    icon: "info",
    title: "出了问题",
    desc: `MKV 放不了，或截图、导出失败，多半是没装 FFmpeg：${getFfmpeg()}，再重新打开应用。YouTube、TikTok 连不上，要在网络里填代理。环境体检会告诉你缺什么。`,
    action: "去体检",
    onAction: () => show("storage", "环境体检"),
  },
];

export function Guide() {
  return (
    <Group title="使用说明">
      {STEPS.map((s, i) => (
        <View class={`flex-row ${i === 0 ? "" : "border-t border-border"}`} style={{ paddingVertical: 16, gap: 16 }}>
          <View class="bg-muted items-center justify-center" style={{ width: 40, height: 40, borderRadius: 20, flexShrink: 0 }}>
            <Icon name={s.icon} size={20} />
          </View>
          <View class="flex-1" style={{ gap: 4, minWidth: 0 }}>
            <Text class="text-[14px] font-semibold text-foreground">{s.title}</Text>
            <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20, userSelect: "text" }}>{s.desc}</Text>
          </View>
          <View style={{ flexShrink: 0, justifyContent: "center" }}><TextButton label={s.action} onPress={s.onAction} /></View>
        </View>
      ))}
    </Group>
  );
}
