import { signal } from "nsh";
import { bridge, type ModeKey, type PlatformDescriptor, type PlatformKey, type PluginState } from "../bridge/engine";

export interface NavGroup {
  shortcut: string;
  label: string;
  modes: { key: PlatformKey; label: string }[];
}

export const NAV_GROUPS: NavGroup[] = [
  {
    shortcut: "⌘1",
    label: "短视频",
    modes: [
      { key: "douyin", label: "抖音" },
      { key: "tiktok", label: "TikTok" },
    ],
  },
  {
    shortcut: "⌘2",
    label: "短剧",
    modes: [{ key: "hongguo", label: "红果短剧" }],
  },
  {
    shortcut: "⌘3",
    label: "长视频",
    modes: [
      { key: "bilibili", label: "哔哩哔哩" },
      { key: "youtube", label: "YouTube" },
    ],
  },
  {
    shortcut: "⌘4",
    label: "影视",
    modes: [
      { key: "renren", label: "人人视频" },
      { key: "mytv", label: "TVBox 影视" },
    ],
  },
  {
    shortcut: "⌘5",
    label: "直播",
    modes: [{ key: "mylive", label: "聚合直播" }],
  },
  {
    shortcut: "⌘6",
    label: "阅读听书",
    modes: [
      { key: "fanqie", label: "番茄小说" },
      { key: "ximalaya", label: "喜马拉雅" },
    ],
  },
];

export interface MiniAudioTrack {
  title: string;
  author: string;
  playing: boolean;
  url: string;
}

export const activeMode = signal<ModeKey>("douyin");
export const platforms = signal<PlatformDescriptor[]>(bridge.listPlatforms());
export const plugins = signal<PluginState[]>(bridge.listPlugins());
export const overseasProxy = signal<string>("");
export const miniAudio = signal<MiniAudioTrack | null>(null);
export const liveGridLayout = signal<"1x1" | "1x2" | "2x2">("1x1");
export const globalRate = signal<number>(1.0);
export const globalScaleMode = signal<string>("fit");

export function selectMode(mode: ModeKey) {
  activeMode.set(mode);
}

export function togglePlugin(id: string, enabled: boolean) {
  const res = bridge.setPluginEnabled(id, enabled);
  if (res.ok) {
    plugins.set(bridge.listPlugins());
  }
}

export function updateOverseasProxy(url: string) {
  const res = bridge.setOverseasProxy(url);
  if (res.ok) {
    overseasProxy.set(url);
  }
}
