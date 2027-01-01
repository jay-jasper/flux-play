import { signal } from "nsh";
import { go } from "../../stores/app";
import type { IconName } from "../../ui/icons";

/** The pages of the settings, and where each setting is: the search there and the command palette both look here. */

export const PAGES = [
  { id: "accounts", title: "账号", icon: "user" },
  { id: "general", title: "通用", icon: "settings" },
  { id: "playing", title: "播放", icon: "play" },
  { id: "player", title: "播放器外观", icon: "panel" },
  { id: "sources", title: "动漫片源", icon: "layers" },
  { id: "ai", title: "AI 与学习", icon: "cap" },
  { id: "privacy", title: "办公隐私", icon: "lock" },
  { id: "network", title: "网络", icon: "globe" },
  { id: "sync", title: "同步和备份", icon: "cloud" },
  { id: "storage", title: "存储", icon: "folder" },
  { id: "keys", title: "快捷键", icon: "keyboard" },
  { id: "guide", title: "使用说明", icon: "help" },
  { id: "about", title: "关于", icon: "info" },
] as const satisfies readonly { id: string; title: string; icon: IconName }[];
export type Page = (typeof PAGES)[number]["id"];

export const page = signal<Page>("accounts");
export const titleOf = (id: Page) => PAGES.find((p) => p.id === id)!.title;

/** The row or group that was looked for: it comes into view and is lit for a moment. */
export const target = signal("");
let forget: ReturnType<typeof setTimeout> | undefined;

/** Turns to a page, and to one setting on it. */
export function show(to: Page, row = "") {
  page.set(to);
  clearTimeout(forget);
  target.set(row);
  if (row) forget = setTimeout(() => target.set(""), 2400);
}

/** Opens the settings from anywhere. */
export function openSettings(to: Page, row = "") {
  show(to, row);
  go("settings");
}
export const openUserGuide = () => openSettings("guide");

export interface Entry {
  page: Page;
  /** The title of its row or group, as it stands on the page. */
  title: string;
  /** What else people call it. */
  words?: string;
}

const of = (page: Page, ...all: (string | [string, string])[]): Entry[] => all.map((e) => (typeof e === "string" ? { page, title: e } : { page, title: e[0], words: e[1] }));

export const INDEX: Entry[] = [
  ...of("accounts", ["账号", "登录 退出 cookie 会员 哔哩哔哩 抖音 tiktok 红果 番茄"], "不能登录的平台"),
  ...of("general", ["外观", "深色 浅色 主题 夜间 dark light"], ["侧栏位置", "左边 右边"], ["收到边缘", "隐藏侧栏"], ["侧栏里显示哪些", "模块 图标 平台 隐藏 精简"], ["打开应用时显示", "启动 首页"], ["小说字号", "字体大小 阅读"]),
  ...of(
    "playing",
    ["自动播放下一集", "连播"],
    ["从上次的位置继续", "续播 进度"],
    ["提前加载下一个", "预加载 流量"],
    ["抖音和 TikTok 打开就播放", "短视频"],
    ["循环播放短视频", "重复"],
    ["短视频和短剧清屏观看", "沉浸 隐藏控件"],
    "每个平台分别记住",
    ["忘掉各平台的选择", "重置 倍速 清晰度"],
    ["音量", "声音"],
    ["播放速度", "倍速"],
    ["默认清晰度", "画质 1080p 4k"],
    ["画面比例", "裁切 拉伸"],
    ["字幕语言", "字幕"],
    ["← 和 → 跳过的时间", "快进 后退"],
    ["按住短视频时的速度", "长按 倍速"],
  ),
  ...of("player", ["播放器外观", "按钮 控制栏 颜色 字幕样式 透明度 宽度"]),
  ...of("sources", ["正版网站", "crunchyroll netflix 腾讯 爱奇艺"], ["自己添加", "规则 订阅 导入"], ["弹幕和追番进度", "弹弹play dandanplay bangumi token 同步 点格子"], ["Debrid 云端加速", "real-debrid torbox"], ["规则调试器", "xpath css 正则 json playground"]),
  ...of("ai", ["AI 模型", "deepseek openai gemini ollama api key 密钥 翻译 总结"], ["语音识别", "whisper 字幕 生肉 groq"], ["Anki", "生词 卡片 牌组"]),
  ...of(
    "privacy",
    ["办公隐私模式", "老板键 隐身"],
    ["伪装成工作界面", "老板键 笔记 终端 报表"],
    ["隐藏 Dock 栏与调度中心", "任务栏"],
    ["防共享屏幕隐形", "录屏 会议 投屏"],
    ["在别的软件里也能用快捷键", "全局 热键"],
    ["会议软件自动隐形", "zoom 腾讯会议 飞书 teams"],
    ["窗口失焦自动伪装", "切换窗口"],
    ["耳机断开自动静音暂停", "蓝牙 外放"],
    ["无痕办公", "历史 记录"],
    ["窗口鼠标穿透", "点击"],
    ["鼠标移出自动半透明", "透明"],
    ["窗口透明度", "半透明"],
    ["纯听剧字幕条", "隐藏画面 字幕"],
    ["摄像头隔空手势", "手势"],
    ["背后多人防窥守护", "人脸 偷看"],
  ),
  ...of("network", ["局域网 Web 访问", "手机 平板 电视 pin 端口 pwa 遥控"], ["公网访问", "cloudflare tailscale 隧道 穿透 外网 pin"], ["海外代理", "youtube tiktok proxy vpn"], ["连接测试", "网速 连不上"]),
  ...of("sync", ["云同步", "webdav gist 坚果云 多端"], ["追番列表同步", "anilist simkl"], ["导出备份", "导出 迁移"], ["导入备份", "恢复 迁移"]),
  ...of("storage", ["已下载的视频", "下载"], ["下载文件夹", "目录 位置"], ["记录观看历史", "隐私"], ["观看历史", "清空"], ["搜索记录", "清除"], "收藏", ["缓存与媒体总占用", "清理 空间 磁盘"], ["环境体检", "诊断 ffmpeg 检测"]),
  ...of("keys", ["快捷键", "键盘 热键"]),
  ...of("guide", ["使用说明", "帮助 教程 新手 怎么用"]),
  ...of("about", ["版本和更新", "升级 github"], ["数据文件", "位置"], ["动漫数据", "bangumi-data"], ["恢复默认设置", "重置"], ["隐私、免责和开源协议", "许可 license"]),
];

/** The settings that have every one of the words. */
export function findSettings(text: string): Entry[] {
  const words = text.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const all = INDEX.filter((e) => {
    const said = `${e.title} ${e.words ?? ""} ${titleOf(e.page)}`.toLowerCase();
    return words.every((w) => said.includes(w));
  });
  // Those named so come before those only called so.
  const named = (e: Entry) => (words.every((w) => e.title.toLowerCase().includes(w)) ? 0 : 1);
  return all.sort((a, b) => named(a) - named(b));
}
