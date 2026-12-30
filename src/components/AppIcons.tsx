import { Image, type ImageAsset } from "nsh";
import type { ModeKey, PlatformKey } from "../bridge/engine";

import bilibiliIcon from "../../assets/icons/bilibili.svg";
import dongpianIcon from "../../assets/icons/dongpian.svg";
import douyinIcon from "../../assets/icons/douyin.svg";
import downloadsIcon from "../../assets/icons/downloads.svg";
import fanqieIcon from "../../assets/icons/fanqie.svg";
import fluxplayIcon from "../../assets/icons/fluxplay.svg";
import hongguoIcon from "../../assets/icons/hongguo.svg";
import libraryIcon from "../../assets/icons/library.svg";
import myliveIcon from "../../assets/icons/mylive.svg";
import mytvIcon from "../../assets/icons/mytv.svg";
import pluginsIcon from "../../assets/icons/plugins.svg";
import renrenIcon from "../../assets/icons/renren.svg";
import searchIcon from "../../assets/icons/search.svg";
import settingsIcon from "../../assets/icons/settings.svg";
import shortcutsIcon from "../../assets/icons/shortcuts.svg";
import stealthIcon from "../../assets/icons/stealth.svg";
import themeDarkIcon from "../../assets/icons/theme-dark.svg";
import themeLightIcon from "../../assets/icons/theme-light.svg";
import tiktokIcon from "../../assets/icons/tiktok.svg";
import trayIcon from "../../assets/icons/tray.svg";
import xhsIcon from "../../assets/icons/xhs.svg";
import ximalayaIcon from "../../assets/icons/ximalaya.svg";
import youtubeIcon from "../../assets/icons/youtube.svg";
import zhihuIcon from "../../assets/icons/zhihu.svg";

export const PLATFORM_ICONS: Record<PlatformKey, ImageAsset> = {
  douyin: douyinIcon,
  tiktok: tiktokIcon,
  hongguo: hongguoIcon,
  bilibili: bilibiliIcon,
  youtube: youtubeIcon,
  renren: renrenIcon,
  mytv: mytvIcon,
  mylive: myliveIcon,
  fanqie: fanqieIcon,
  ximalaya: ximalayaIcon,
};

export const MODE_ICONS: Record<ModeKey, ImageAsset> = {
  ...PLATFORM_ICONS,
  library: libraryIcon,
  downloads: downloadsIcon,
  plugins: pluginsIcon,
  settings: settingsIcon,
};

export const PLUGIN_ICONS: Record<string, ImageAsset> = {
  dongpian: dongpianIcon,
  xhs: xhsIcon,
  zhihu: zhihuIcon,
};

export const UI_ICONS = {
  brand: fluxplayIcon,
  tray: trayIcon,
  library: libraryIcon,
  downloads: downloadsIcon,
  plugins: pluginsIcon,
  settings: settingsIcon,
  search: searchIcon,
  shortcuts: shortcutsIcon,
  stealth: stealthIcon,
  themeDark: themeDarkIcon,
  themeLight: themeLightIcon,
};

export function AppIcon(props: { src: ImageAsset; size?: number }) {
  const s = props.size ?? 18;
  return <Image src={props.src} style={{ width: s, height: s }} />;
}
