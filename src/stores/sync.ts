import { signal, untracked } from "nsh";
import { api, message } from "../bridge/engine";
import { save, saved, say } from "./app";
import { loadRules } from "./rules";
import { restoreAi } from "./ai";
import { setDisguiseSkin, type DisguiseSkin } from "./office";
import { restoreSettings } from "./settings";
import { cards, gone, keptLog, restoreStudy, type StudyCard, type StudyLog } from "./study";

export type SyncKind = "webdav" | "gist";

export const syncKind = signal<SyncKind>("webdav");
export const syncUrl = signal("");
export const syncUser = signal("");
export const syncSecret = signal("");
export const syncBusy = signal(false);
export const lastSyncAt = signal("");

const FILE = "fluxplay-sync.json";

interface CloudBundle {
  fluxplay: "cloud-sync-v1";
  updatedAt: number;
  rulesJson: string;
  studyCards: StudyCard[];
  /** When cards were deleted, so that no other device brings them back. */
  studyGone: Record<string, number>;
  studyLog: Partial<StudyLog>;
  prefs: Record<string, string>;
}

/**
 * What goes along besides cards and rules. The copy is plain text that others may read (a Gist is
 * open to who has its link): no key, token or password is among them, nor may one hide in an address.
 */
const SYNCED_KEYS = [
  "danmaku_api",
  "ai_base_url",
  "ai_model",
  "whisper_url",
  "whisper_model",
  "whisper_lang",
  "study_anki_deck",
  "anime_seen",
  "anime_sources",
  "office_skin",
];
/** Who runs a comment server of their own may have its token as a short part of the address, which nothing tells from a name. */
const PUBLIC_DANMAKU = /^https:\/\/api\.dandanplay\.net\/?$/;
const mayGo = (k: string, v: string) => !textTells(v) && (k !== "danmaku_api" || PUBLIC_DANMAKU.test(v));
/** The address of a service, and the key that is sent there. */
const SENT_TO: Record<string, string> = { ai_base_url: "ai_api_key", ai_model: "ai_api_key", whisper_url: "whisper_key", whisper_model: "whisper_key" };

export function restoreSync() {
  const k = saved("cloud_sync_kind");
  syncKind.set(k === "gist" ? "gist" : "webdav");
  syncUrl.set(saved("cloud_sync_url") || "");
  syncUser.set(saved("cloud_sync_user") || "");
  syncSecret.set(saved("cloud_sync_secret") || "");
  lastSyncAt.set(saved("cloud_sync_last") || "");
}

export function saveSyncConfig(kind: SyncKind, url: string, user: string, secret: string) {
  syncKind.set(kind);
  syncUrl.set(url.trim());
  syncUser.set(user.trim());
  syncSecret.set(secret.trim());
  save("cloud_sync_kind", kind);
  save("cloud_sync_url", url.trim());
  save("cloud_sync_user", user.trim());
  save("cloud_sync_secret", secret.trim());
  say("云同步配置已保存");
}

const SECRET_NAME = /token|passw|secret|api_?-?key|authori[sz]ation|credential|passkey/i;
/** Sites also take the words of a search as `key`: those are written as a place to fill in. */
const isSecretPair = (pair: string) => {
  const [name = "", value = ""] = pair.split("=");
  return value !== "" && !/^[@{<$%]/.test(value) && (SECRET_NAME.test(name) || name.toLowerCase() === "key");
};

/** Whether a text is or holds a way in: a login in an address, a key among its parameters, a long part that reads like one. */
function textTells(text: string): boolean {
  for (const [, address = ""] of text.matchAll(/((?:https?|wss?|stremio):\/\/[^\s"'<>]+)/gi)) {
    if (/^[a-z]+:\/\/[^/?#]*@/i.test(address)) return true;
    const [path = "", query = ""] = address.replace(/^[a-z]+:\/\//i, "").split("?");
    if (query.split("&").some(isSecretPair)) return true;
    // Addons are set up in their address, with the keys of paid services.
    if (path.split("/").slice(1).some((part) => (/debrid|torbox|premiumize|apikey/i.test(part) && part.includes("=")) || /^[A-Za-z0-9_=%+-]{40,}$/.test(part))) return true;
  }
  return false;
}

/** Whether anything in `value` is a secret, by its name or by itself. */
export function carriesSecret(value: unknown): boolean {
  if (typeof value === "string") return textTells(value);
  if (Array.isArray(value)) return value.some(carriesSecret);
  if (value === null || typeof value !== "object") return false;
  // `quality=1080` is a cookie too, a login is not.
  const names = (name: string, v: string) => (/cookie/i.test(name) ? /sess|token|auth|uid|sid|pass/i.test(v) : SECRET_NAME.test(name)) && v !== "" && !/^[@{<$]/.test(v);
  return Object.entries(value).some(([name, v]) => (typeof v === "string" && names(name, v)) || carriesSecret(v));
}

type RuleList = { fluxplay: string; rules: { name?: string }[] };
const rulesOf = (json: string | undefined): { name?: string }[] => {
  if (!json) return [];
  const rules = (JSON.parse(json) as Partial<RuleList>).rules;
  return Array.isArray(rules) ? rules : [];
};

type Seen = Record<string, { n: number; done: boolean }>;
/** Of two devices, the one that is further. */
function further(a: string | undefined, b: string | undefined): string {
  const read = (s: string | undefined): Seen => {
    try {
      return JSON.parse(s || "{}") as Seen;
    } catch {
      return {};
    }
  };
  const out = read(a);
  for (const [id, seen] of Object.entries(read(b))) {
    const now = out[id];
    if (!now || seen.n > now.n || (seen.n === now.n && seen.done)) out[id] = seen;
  }
  return JSON.stringify(out);
}

/** What is here, over what the cloud has: nothing there is lost that is not here. */
export function buildBundle(cloud: Partial<CloudBundle> | null): { bundle: CloudBundle; left: number } {
  const prefs: Record<string, string> = {};
  for (const k of SYNCED_KEYS) {
    const v = k === "anime_seen" ? further(cloud?.prefs?.[k], saved(k)) : saved(k) || cloud?.prefs?.[k];
    if (v && v !== "{}" && mayGo(k, v)) prefs[k] = v;
  }
  const mine = rulesOf(api.rulesExport());
  const others = rulesOf(cloud?.rulesJson).filter((r) => !mine.some((m) => m.name === r.name));
  const open = [...mine, ...others].filter((r) => !carriesSecret(r));
  return {
    bundle: {
      fluxplay: "cloud-sync-v1",
      updatedAt: Date.now(),
      rulesJson: JSON.stringify({ fluxplay: "sources", rules: open } satisfies RuleList),
      // Pictures and sounds stay on the computer that made them.
      studyCards: untracked(cards).map((c) => ({ ...c, screenshotPath: "", audioPath: "", ankiSynced: false })),
      studyGone: untracked(gone),
      studyLog: keptLog(),
      prefs,
    },
    left: mine.filter(carriesSecret).length,
  };
}

function basicAuth(user: string, pass: string): string {
  const bytes = new TextEncoder().encode(`${user}:${pass}`);
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return `Basic ${btoa(bin)}`;
}

function targetWebdavUrl(raw: string): string {
  const clean = raw.trim().replace(/\/+$/, "");
  return clean.endsWith(".json") ? clean : `${clean}/${FILE}`;
}

/** Another device wrote between our reading and writing. */
class Overtaken extends Error {}

interface Cloud {
  /** What it holds, and by which mark a later change is noticed; `null` where there is nothing yet. */
  read: () => Promise<{ text: string; tag: string } | null>;
  write: (text: string, over: { tag: string } | null) => Promise<void>;
}

function cloudOf(): Cloud {
  const url = untracked(syncUrl).trim();
  const secret = untracked(syncSecret).trim();
  if (untracked(syncKind) === "webdav") {
    if (!url) throw new Error("请先填写 WebDAV 地址");
    const user = untracked(syncUser).trim();
    const auth: Record<string, string> = user || secret ? { Authorization: basicAuth(user, secret) } : {};
    const file = targetWebdavUrl(url);
    return {
      async read() {
        const res = await fetch(file, { headers: { ...auth, "Cache-Control": "no-cache" } });
        if (res.status === 404) return null;
        if (!res.ok) throw new Error(`云端没有读到（HTTP ${res.status}）`);
        return { text: await res.text(), tag: res.headers.get("etag") ?? "" };
      },
      async write(text, over) {
        // Weak marks do not hold for writing.
        const only: Record<string, string> = !over ? { "If-None-Match": "*" } : over.tag && !over.tag.startsWith("W/") ? { "If-Match": over.tag } : {};
        const res = await fetch(file, { method: "PUT", headers: { ...auth, ...only, "Content-Type": "application/json; charset=utf-8" }, body: text });
        if (res.status === 412) throw new Overtaken("另一台设备正在同步，请过一会儿再试");
        if (res.status === 409) throw new Error("云端没有这个文件夹，请先建好");
        if (!res.ok) throw new Error(`没有上传成功（HTTP ${res.status}）`);
      },
    };
  }
  if (!url) throw new Error("请先填写 Gist ID");
  const at = `https://api.github.com/gists/${encodeURIComponent(url.split("/").pop() || url)}`;
  const headers: Record<string, string> = { Accept: "application/vnd.github+json", ...(secret ? { Authorization: `Bearer ${secret}` } : {}) };
  return {
    async read() {
      const res = await fetch(at, { headers });
      if (!res.ok) throw new Error(`Gist 没有读到（HTTP ${res.status}）`);
      const file = ((await res.json()) as { files?: Record<string, { content?: string; truncated?: boolean; raw_url?: string }> }).files?.[FILE];
      if (!file) return null;
      if (!file.truncated) return { text: file.content ?? "", tag: "" };
      // GitHub gives long ones only in part.
      const whole = await fetch(file.raw_url!);
      if (!whole.ok) throw new Error(`Gist 没有读到（HTTP ${whole.status}）`);
      return { text: await whole.text(), tag: "" };
    },
    async write(text) {
      if (!secret) throw new Error("请先填写 GitHub Token");
      const res = await fetch(at, { method: "PATCH", headers: { ...headers, "Content-Type": "application/json" }, body: JSON.stringify({ files: { [FILE]: { content: text } } }) });
      if (!res.ok) throw new Error(`没有上传成功（HTTP ${res.status}）`);
    },
  };
}

/** What the cloud holds. A file that cannot be read is an error: it must not be written over. */
function parse(text: string): Partial<CloudBundle> | null {
  if (!text.trim()) return null;
  let bundle: Partial<CloudBundle>;
  try {
    bundle = JSON.parse(text) as Partial<CloudBundle>;
  } catch {
    throw new Error("云端的文件读不懂，没有改动它");
  }
  if (bundle.fluxplay !== "cloud-sync-v1") throw new Error("云端的文件不是 FluxPlay 的，没有改动它");
  return bundle;
}

/** Cards and days of the cloud beside the ones here, each as it was changed last. */
function takeStudy(bundle: Partial<CloudBundle>) {
  api.studyMerge({ cards: Array.isArray(bundle.studyCards) ? bundle.studyCards : [], gone: bundle.studyGone ?? {}, log: bundle.studyLog ?? {} });
  restoreStudy();
}

async function busy(work: () => Promise<string>) {
  if (untracked(syncBusy)) return;
  syncBusy.set(true);
  try {
    const done = await work();
    const stamp = new Date().toLocaleString();
    lastSyncAt.set(stamp);
    save("cloud_sync_last", stamp);
    say(done);
  } catch (e) {
    say(message(e));
  } finally {
    syncBusy.set(false);
  }
}

/** Puts what is here into the cloud, together with what is there. */
export const pushCloudSync = () =>
  busy(async () => {
    const cloud = cloudOf();
    for (let tries = 3; ; tries--) {
      const there = await cloud.read();
      const bundle = there && parse(there.text);
      if (bundle) takeStudy(bundle);
      const { bundle: next, left } = buildBundle(bundle);
      try {
        await cloud.write(JSON.stringify(next, null, 2), there);
      } catch (e) {
        if (e instanceof Overtaken && tries > 1) continue;
        throw e;
      }
      return `已和云端合并并上传${left > 0 ? `；${left} 个带密钥的片源没有上传` : ""}`;
    }
  });

/** Brings what the cloud has beside what is here. */
export const pullCloudSync = () =>
  busy(async () => {
    const there = await cloudOf().read();
    const bundle = there && parse(there.text);
    if (!bundle) throw new Error("云端还没有同步过的内容");
    takeStudy(bundle);
    for (const [k, v] of Object.entries(bundle.prefs ?? {})) {
      if (!SYNCED_KEYS.includes(k) || typeof v !== "string") continue;
      // This computer's key would go to the other's service.
      if (SENT_TO[k] && saved(SENT_TO[k])) continue;
      save(k, k === "anime_seen" ? further(saved(k), v) : v);
    }
    restoreSettings();
    restoreAi();
    const skin = saved("office_skin");
    if (skin) setDisguiseSkin(skin as DisguiseSkin);
    // Rules that are here already stay as they are: they may hold a key that the cloud's do not.
    const mine = rulesOf(api.rulesExport()).map((r) => r.name);
    const fresh = rulesOf(bundle.rulesJson).filter((r) => !mine.includes(r.name));
    if (fresh.length > 0) {
      const found = await api.rulesFind(JSON.stringify({ fluxplay: "sources", rules: fresh }));
      await api.rulesAdd(found.entries.map((e) => e.name));
      await loadRules();
    }
    return "已把云端的片源、生词本和进度合并进来";
  });
