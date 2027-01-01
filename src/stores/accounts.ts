import { signal, untracked } from "nsh";
import { api, message } from "../bridge/engine";
import { PLATFORM_NAMES, say } from "./app";
import { pauseAll } from "./sound";

/** The user's own accounts on the platforms that let the app sign in. */

export interface SignIn {
  /** Where the platform signs people in. */
  page: string;
  /** What an account brings here. */
  gives: string;
  /** What to know while `page` shows. */
  tip: string;
  /** `page` asks only once its “登录” is pressed. */
  hidden?: boolean;
  /** A phone can scan a code instead. */
  scan?: boolean;
  /** The page keeps no cookie for who signed in, but this entry of its storage. */
  token?: string;
}
export const SIGN_INS: Record<string, SignIn> = {
  bilibili: {
    page: "https://passport.bilibili.com/login",
    gives: "关注动态、稍后再看、历史、收藏夹，1080P 以上清晰度和完整评论",
    tip: "登录成功后这里会自动关闭。",
    scan: true,
  },
  douyin: {
    page: "https://www.douyin.com/user/self",
    gives: "关注的人的新视频，直接搜索，看作者的全部作品",
    tip: "登录成功后这里会自动关闭。没有弹出登录框时，点页面右上角的“登录”。",
  },
  tiktok: {
    page: "https://www.tiktok.com/login",
    gives: "用 TikTok 自己的搜索找视频，不再只有同名话题",
    tip: "登录成功后这里会自动关闭。网页走系统代理，打不开时检查系统的代理设置。",
  },
  hongguo: {
    page: "https://hongguoduanju.com/",
    gives: "用你的账号打开红果网页，会员权益以红果网页为准",
    tip: "登录成功后这里会自动关闭。没有弹出登录框时，点上面的重新载入。",
    hidden: true,
  },
  fanqie: {
    page: "https://fanqienovel.com/",
    gives: "用你的账号打开章节，会员权益以番茄网页为准",
    tip: "登录成功后这里会自动关闭。没有弹出登录框时，点上面的重新载入。",
    hidden: true,
  },
  renren: {
    page: "https://mh.yichengwlkj.com/login",
    gives: "追剧和看过的，登录后才开放的剧集，会员权益以人人视频网页为准",
    tip: "这个网站打开较慢，常要等十几秒。登录成功后这里会自动关闭。",
    token: "token",
  },
  ximalaya: {
    page: "https://passport.ximalaya.com/page/web/login",
    gives: "订阅和已购的专辑，会员和买过的节目也会试着直接播放",
    tip: "登录成功后这里会自动关闭。",
  },
};

export interface Account {
  state: "checking" | "valid" | "expired" | "unknown";
  name: string;
  avatar: string;
  /** Its membership and level. */
  note: string;
  /** Why nothing is known about it. */
  why: string;
}
const accounts = signal<Record<string, Account>>({});

export const accountOf = (platform: string): Account | undefined => accounts()[platform];
/** An account is saved, and as far as is known it holds. */
export const signedIn = (platform: string) => (accountOf(platform)?.state ?? "expired") !== "expired";

/** The platform whose sign-in is open; empty for none. */
export const asking = signal("");

let heard: ((platform: string) => void) | null = null;
/** Hears of every sign-in and sign-out. */
export function onAccount(listener: (platform: string) => void) {
  heard = listener;
}

function put(platform: string, account: Account | null) {
  accounts.update(({ [platform]: _, ...others }) => (account ? { ...others, [platform]: account } : others));
}

/** Asks the platform whose account is saved. */
export async function checkAccount(platform: string): Promise<Account> {
  const before = untracked(() => accountOf(platform));
  const known = { name: before?.name ?? "", avatar: before?.avatar ?? "", note: before?.note ?? "", why: "" };
  put(platform, { ...known, state: "checking" });
  let now: Account;
  try {
    const profile = await api.account(platform);
    now = profile ? { ...profile, why: "", state: "valid" } : { ...known, state: "expired" };
  } catch (e) {
    now = { ...known, state: "unknown", why: message(e) };
  }
  // The user may have signed out meanwhile.
  if (untracked(accounts)[platform]) put(platform, now);
  return now;
}

export function restoreAccounts() {
  for (const platform of Object.keys(SIGN_INS)) {
    let saved = false;
    try {
      saved = api.hasLogin(platform);
    } catch {
      // As a visitor, then.
    }
    if (!saved) continue;
    void checkAccount(platform).then((a) => {
      if (a.state === "expired") say(`${PLATFORM_NAMES[platform]}的登录过期了，可以在设置里重新登录`);
    });
  }
}

/** Opens the platform's sign-in. */
export async function signIn(platform: string) {
  if (!SIGN_INS[platform]) return;
  // The web views would hand over the same expired login again.
  if (untracked(() => accountOf(platform))?.state === "expired") await api.signOut(platform).catch(() => undefined);
  pauseAll();
  asking.set(platform);
}

/** Saves the token that the platform's own page told: whether it was one. */
export function takeToken(platform: string, told: string): boolean {
  const key = SIGN_INS[platform]?.token;
  let token: unknown;
  try {
    token = (JSON.parse(told) as { token?: unknown } | null)?.token;
  } catch {
    return false;
  }
  if (!key || typeof token !== "string" || !/^[^;\s]+$/.test(token)) return false;
  api.setLogin(platform, `${key}=${token}`);
  return true;
}

/** A login was saved. */
export async function welcome(platform: string) {
  asking.set("");
  put(platform, { state: "checking", name: "", avatar: "", note: "", why: "" });
  heard?.(platform);
  const { state, name } = await checkAccount(platform);
  if (state === "expired") say(`${PLATFORM_NAMES[platform]}没有认可这次登录，请再试一次`);
  else say(`${PLATFORM_NAMES[platform]}已登录${name ? `：${name}` : ""}`);
}

export async function signOut(platform: string) {
  try {
    await api.signOut(platform);
  } catch (e) {
    return say(message(e));
  }
  put(platform, null);
  heard?.(platform);
  say(`已退出${PLATFORM_NAMES[platform]}`);
}

/** When each platform was asked because it called its login expired. */
const askedAt: Record<string, number> = {};
/** A platform calls a login expired that was good: once it is found to be, signing in is offered. */
function askAgain(platform: string) {
  const state = accountOf(platform)?.state;
  if ((state !== "valid" && state !== "unknown") || Date.now() - (askedAt[platform] ?? 0) < 60_000) return;
  askedAt[platform] = Date.now();
  // What shows the error asks this while it is drawn.
  setTimeout(() => void checkAccount(platform));
}

/** Whether signing in to `platform` answers this error of the engine. */
export function wantsSignIn(error: string, platform = ""): boolean {
  const expired = error.includes("登录过期");
  if (!(platform in SIGN_INS) || !(expired || error.startsWith("需要登录"))) return false;
  if (expired) askAgain(platform);
  return !signedIn(platform);
}
