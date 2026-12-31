import { signal, untracked } from "nsh";
import { api, message } from "../bridge/engine";
import { save, saved, say } from "./app";
import { loadRules } from "./rules";
import { cards, restoreStudy, studyLog, type StudyCard, type StudyLog } from "./study";

export type SyncKind = "webdav" | "gist";

export const syncKind = signal<SyncKind>("webdav");
export const syncUrl = signal("");
export const syncUser = signal("");
export const syncSecret = signal("");
export const syncBusy = signal(false);
export const lastSyncAt = signal("");

interface CloudBundle {
  fluxplay: "cloud-sync-v1";
  updatedAt: number;
  rulesJson: string;
  studyCards: StudyCard[];
  studyLog: StudyLog;
  prefs: Record<string, string>;
}

const SYNCED_KEYS = [
  "danmaku_api",
  "bangumi_token",
  "ai_base_url",
  "ai_model",
  "whisper_url",
  "whisper_model",
  "whisper_lang",
  "study_anki_url",
  "study_anki_deck",
  "anime_seen",
  "anime_sources",
  "office_skin",
];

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

function buildBundle(): CloudBundle {
  const prefs: Record<string, string> = {};
  for (const k of SYNCED_KEYS) {
    const v = saved(k);
    if (v) prefs[k] = v;
  }
  return {
    fluxplay: "cloud-sync-v1",
    updatedAt: Date.now(),
    rulesJson: api.rulesExport(),
    studyCards: untracked(cards),
    studyLog: untracked(studyLog),
    prefs,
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
  return clean.endsWith(".json") ? clean : `${clean}/fluxplay-sync.json`;
}

export async function pushCloudSync() {
  const kind = untracked(syncKind);
  const url = untracked(syncUrl).trim();
  const user = untracked(syncUser).trim();
  const secret = untracked(syncSecret).trim();
  if (!url) return say(kind === "webdav" ? "请先填写 WebDAV 地址" : "请先填写 Gist ID");

  syncBusy.set(true);
  try {
    const payload = JSON.stringify(buildBundle(), null, 2);
    if (kind === "webdav") {
      const headers: Record<string, string> = { "Content-Type": "application/json; charset=utf-8" };
      if (user || secret) headers.Authorization = basicAuth(user, secret);
      const res = await fetch(targetWebdavUrl(url), { method: "PUT", headers, body: payload });
      if (!res.ok) throw new Error(`WebDAV 上传失败（HTTP ${res.status}）`);
    } else {
      if (!secret) throw new Error("请先填写 GitHub Personal Access Token");
      const gistId = url.split("/").pop() || url;
      const res = await fetch(`https://api.github.com/gists/${encodeURIComponent(gistId)}`, {
        method: "PATCH",
        headers: {
          Authorization: `Bearer ${secret}`,
          Accept: "application/vnd.github+json",
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ files: { "fluxplay-sync.json": { content: payload } } }),
      });
      if (!res.ok) throw new Error(`GitHub Gist 上传失败（HTTP ${res.status}）`);
    }
    const stamp = new Date().toLocaleString();
    lastSyncAt.set(stamp);
    save("cloud_sync_last", stamp);
    say("已上传规则、生词本与进度到云端");
  } catch (e) {
    say(message(e));
  } finally {
    syncBusy.set(false);
  }
}

export async function pullCloudSync() {
  const kind = untracked(syncKind);
  const url = untracked(syncUrl).trim();
  const user = untracked(syncUser).trim();
  const secret = untracked(syncSecret).trim();
  if (!url) return say(kind === "webdav" ? "请先填写 WebDAV 地址" : "请先填写 Gist ID");

  syncBusy.set(true);
  try {
    let rawText = "";
    if (kind === "webdav") {
      const headers: Record<string, string> = {};
      if (user || secret) headers.Authorization = basicAuth(user, secret);
      const res = await fetch(targetWebdavUrl(url), { method: "GET", headers });
      if (!res.ok) throw new Error(`WebDAV 拉取失败（HTTP ${res.status}）`);
      rawText = await res.text();
    } else {
      const gistId = url.split("/").pop() || url;
      const headers: Record<string, string> = { Accept: "application/vnd.github+json" };
      if (secret) headers.Authorization = `Bearer ${secret}`;
      const res = await fetch(`https://api.github.com/gists/${encodeURIComponent(gistId)}`, { headers });
      if (!res.ok) throw new Error(`GitHub Gist 拉取失败（HTTP ${res.status}）`);
      const json = (await res.json()) as { files?: Record<string, { content?: string }> };
      rawText = json.files?.["fluxplay-sync.json"]?.content ?? "";
    }
    const bundle = JSON.parse(rawText) as Partial<CloudBundle>;
    if (bundle.fluxplay !== "cloud-sync-v1") throw new Error("云端文件不是有效的 FluxPlay 同步包");

    if (bundle.rulesJson) {
      const found = await api.rulesFind(bundle.rulesJson).catch(() => null);
      if (found && found.entries.length > 0) {
        await api.rulesAdd(found.entries.map((e) => e.name));
        await loadRules();
      }
    }
    if (Array.isArray(bundle.studyCards) && bundle.studyCards.length > 0) {
      const existing = untracked(cards);
      const merged = new Map<string, StudyCard>();
      for (const c of [...bundle.studyCards, ...existing]) {
        const prev = merged.get(c.id);
        if (!prev || c.reps >= prev.reps) merged.set(c.id, c);
      }
      const nextCards = [...merged.values()].sort((a, b) => b.createdAt - a.createdAt);
      const rawCards = JSON.stringify(nextCards);
      save("study_cards_v1", rawCards);
      try {
        api.setSetting("study_cards_v1", rawCards);
      } catch {}
      restoreStudy();
    }
    if (bundle.prefs) {
      for (const [k, v] of Object.entries(bundle.prefs)) {
        if (SYNCED_KEYS.includes(k) && typeof v === "string") save(k, v);
      }
    }
    const stamp = new Date().toLocaleString();
    lastSyncAt.set(stamp);
    save("cloud_sync_last", stamp);
    say("已从云端合并恢复片源、生词本与进度");
  } catch (e) {
    say(message(e));
  } finally {
    syncBusy.set(false);
  }
}
