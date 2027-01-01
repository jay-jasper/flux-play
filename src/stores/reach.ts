import { api } from "../bridge/engine";
import { openSettings } from "../screens/settings/nav";

/** The places that networks in mainland China mostly do not let through, by what the app calls them. */
const ABROAD: Record<string, string> = {
  youtube: "YouTube",
  tiktok: "TikTok",
  wallhaven: "Wallhaven",
  konachan: "Konachan",
  hn: "Hacker News",
  github: "GitHub",
  v2ex: "V2EX",
};

/** No answer at all came, in the engine's words or the system's. One that says no is an answer. */
const SILENT = /^网络(超时|错误)：(?!HTTP )|timed? ?out|could not connect|connection|network|offline|hostname|secure|超时|无法连接|未能连接|网络连接|断开|主机名|安全连接/i;

export interface Unreached {
  title: string;
  /** All of it, and in a few words where there is one line. */
  detail: string;
  short: string;
}

/** What to say where one of these could not be reached; `null` for any other failure or platform.
 * `page`: a web page shows it, which goes by the system's proxy and not by the app's. */
export function unreached(error: string, platform = "", page = false): Unreached | null {
  const name = ABROAD[platform];
  if (!name || !error || /HTTP \d/.test(error) || !SILENT.test(error)) return null;
  const title = `连不上 ${name}`;
  let proxied = false;
  try {
    proxied = api.getSetting("overseas_proxy").trim() !== "";
  } catch {
    // As without one.
  }
  if (page) {
    return { title, short: `${title}，要用系统代理`, detail: `中国大陆的网络一般不能直接访问 ${name}，不是应用坏了。这里显示的是它的网页，走的是系统代理；代理可用的话，在系统里打开后再重试。其他平台不受影响。` };
  }
  if (proxied) return { title, short: `${title}，看看代理是否开着`, detail: `设置里填的代理没有连通。看看代理软件是否开着、地址和端口对不对，再重试。其他平台不受影响。` };
  return { title, short: `${title}，国内网络一般不能直接访问`, detail: `中国大陆的网络一般不能直接访问 ${name}，不是应用坏了。有可用的代理，可以填到设置里再试；没有也没关系，其他平台不受影响。` };
}

export const openProxy = () => openSettings("network", "海外代理");
