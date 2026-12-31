import { signal, untracked } from "nsh";
import { save, saved, say } from "./app";

export interface AiPreset {
  id: string;
  name: string;
  baseUrl: string;
  model: string;
}

export const AI_PRESETS: AiPreset[] = [
  { id: "deepseek", name: "DeepSeek", baseUrl: "https://api.deepseek.com/v1", model: "deepseek-chat" },
  { id: "gemini", name: "Gemini (OpenAI兼容)", baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai", model: "gemini-2.5-flash" },
  { id: "openai", name: "OpenAI", baseUrl: "https://api.openai.com/v1", model: "gpt-4o-mini" },
  { id: "ollama", name: "本地 Ollama", baseUrl: "http://127.0.0.1:11434/v1", model: "qwen2.5:7b" },
];

export const aiBaseUrl = signal("");
export const aiApiKey = signal("");
export const aiModel = signal("");

export const WHISPER_PRESETS: AiPreset[] = [
  { id: "groq", name: "Groq Whisper (极速)", baseUrl: "https://api.groq.com/openai/v1/audio/transcriptions", model: "whisper-large-v3-turbo" },
  { id: "openai-w", name: "OpenAI Whisper", baseUrl: "https://api.openai.com/v1/audio/transcriptions", model: "whisper-1" },
  { id: "local-w", name: "本地 whisper.cpp", baseUrl: "http://127.0.0.1:8080/inference", model: "ggml-medium" },
];
export const whisperUrl = signal("");
export const whisperKey = signal("");
export const whisperModel = signal("");
export const whisperLang = signal("");

const EXPLAIN_CACHE_KEY = "ai_explain_cache_v1";
let explainCache: Record<string, LineExplanation> | null = null;
function readExplainCache(): Record<string, LineExplanation> {
  if (explainCache) return explainCache;
  try {
    explainCache = JSON.parse(saved(EXPLAIN_CACHE_KEY) || "{}") as Record<string, LineExplanation>;
  } catch {
    explainCache = {};
  }
  return explainCache;
}

export function restoreAi() {
  aiBaseUrl.set(saved("ai_base_url") || AI_PRESETS[0]!.baseUrl);
  aiApiKey.set(saved("ai_api_key") || "");
  aiModel.set(saved("ai_model") || AI_PRESETS[0]!.model);
  whisperUrl.set(saved("whisper_url") || WHISPER_PRESETS[0]!.baseUrl);
  whisperKey.set(saved("whisper_key") || "");
  whisperModel.set(saved("whisper_model") || WHISPER_PRESETS[0]!.model);
  whisperLang.set(saved("whisper_lang") || "");
}

export function saveWhisperConfig(url: string, key: string, model: string, lang: string) {
  whisperUrl.set(url.trim());
  whisperKey.set(key.trim());
  whisperModel.set(model.trim());
  whisperLang.set(lang.trim());
  save("whisper_url", url.trim());
  save("whisper_key", key.trim());
  save("whisper_model", model.trim());
  save("whisper_lang", lang.trim());
  say("Whisper 语音识别配置已保存");
}

export function applyWhisperPreset(preset: AiPreset) {
  whisperUrl.set(preset.baseUrl);
  whisperModel.set(preset.model);
  save("whisper_url", preset.baseUrl);
  save("whisper_model", preset.model);
  say(`已套用 ${preset.name} 预设`);
}

export function saveAiConfig(baseUrl: string, apiKey: string, model: string) {
  aiBaseUrl.set(baseUrl.trim());
  aiApiKey.set(apiKey.trim());
  aiModel.set(model.trim());
  save("ai_base_url", baseUrl.trim());
  save("ai_api_key", apiKey.trim());
  save("ai_model", model.trim());
  say("AI 学习模型配置已保存");
}

export function applyAiPreset(preset: AiPreset) {
  aiBaseUrl.set(preset.baseUrl);
  aiModel.set(preset.model);
  save("ai_base_url", preset.baseUrl);
  save("ai_model", preset.model);
  say(`已套用 ${preset.name} 预设`);
}

export interface WordBreakdown {
  word: string;
  reading: string;
  pos: string;
  meaning: string;
  level: string;
}

export interface LineExplanation {
  sentence: string;
  reading: string;
  translation: string;
  words: WordBreakdown[];
  grammar: string;
  note: string;
}

async function chat(messages: { role: "system" | "user" | "assistant"; content: string }[], jsonMode = false): Promise<string> {
  const base = untracked(aiBaseUrl).trim().replace(/\/+$/, "");
  const model = untracked(aiModel).trim();
  const key = untracked(aiApiKey).trim();
  if (!base || !model) throw new Error("请先在设置 → 通用 → AI 外语学习中配置模型");
  const isLocal = base.includes("127.0.0.1") || base.includes("localhost");
  if (!key && !isLocal) throw new Error("请先填写 AI API Key（本地 Ollama 可留空）");

  const headers: Record<string, string> = { "Content-Type": "application/json" };
  if (key) headers.Authorization = `Bearer ${key}`;
  const body: Record<string, unknown> = { model, messages, temperature: 0.3 };
  if (jsonMode) body.response_format = { type: "json_object" };

  const res = await fetch(`${base}/chat/completions`, {
    method: "POST",
    headers,
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const errText = await res.text().catch(() => "");
    throw new Error(`AI 请求失败（HTTP ${res.status}）${errText.slice(0, 80)}`);
  }
  const data = (await res.json()) as { choices?: { message?: { content?: string } }[] };
  return data.choices?.[0]?.message?.content?.trim() ?? "";
}

/** Context-aware breakdown of a single subtitle line (with 500-entry local cache for instant zero-token reopen). */
export async function explainSubtitle(input: { title: string; prev: string; line: string; next: string }): Promise<LineExplanation> {
  const cacheKey = input.line.trim();
  const cached = readExplainCache()[cacheKey];
  if (cached) return cached;

  const system = `你是精通日语、英语、韩语的动漫与影视语言教练。请严格输出纯 JSON，不要输出多余 Markdown 围栏，格式为：
{"reading":"整句假名注音或重点音标","translation":"贴合当前剧情的自然中文意译","words":[{"word":"原词","reading":"读音/假名","pos":"词性","meaning":"本句含义","level":"N5~N1或A1~C2"}],"grammar":"1~2条核心语法/口语表达拆解","note":"结合剧情语境/角色口癖的补充说明（可为空）"}`;
  const user = `作品：${input.title || "未知"}\n上一句：${input.prev || "无"}\n当前台词：${input.line}\n下一句：${input.next || "无"}`;
  const raw = await chat([{ role: "system", content: system }, { role: "user", content: user }], true);
  const cleaned = raw.replace(/^```json\s*/i, "").replace(/```$/, "").trim();
  const parsed = JSON.parse(cleaned) as Partial<LineExplanation>;
  const result: LineExplanation = {
    sentence: input.line,
    reading: parsed.reading ?? "",
    translation: parsed.translation ?? "",
    words: Array.isArray(parsed.words) ? parsed.words.slice(0, 8) : [],
    grammar: parsed.grammar ?? "",
    note: parsed.note ?? "",
  };
  const cache = readExplainCache();
  cache[cacheKey] = result;
  const entries = Object.entries(cache);
  if (entries.length > 500) {
    explainCache = Object.fromEntries(entries.slice(-450));
  }
  save(EXPLAIN_CACHE_KEY, JSON.stringify(explainCache));
  return result;
}

/** Interactive follow-up question about the currently paused subtitle line. */
export async function askLineQuestion(line: string, translation: string, question: string): Promise<string> {
  return chat([
    { role: "system", content: "你是简洁专业的外语学习私教，结合用户提供的影视台词直接用中文回答问题，控制在 120 字以内。" },
    { role: "user", content: `台词：${line}\n参考译文：${translation}\n问题：${question}` },
  ]);
}

/** Evaluates a learner's shadowing/dictation attempt against the target line with concise coaching tips. */
export async function evaluateShadowing(target: string, attempt: string): Promise<string> {
  return chat([
    { role: "system", content: "你是外语口语与听写教练。对比目标台词与学习者输出，给出 0~100 评分、漏词/错词指出及 1 条语调/连读改进建议，控制在 100 字内。" },
    { role: "user", content: `目标台词：${target}\n学习者输出：${attempt}` },
  ]);
}

/** Batch-translates up to 40 subtitle cues into Chinese for bilingual viewing. */
export async function translateSubtitleBatch(lines: string[]): Promise<string[]> {
  if (lines.length === 0) return [];
  const numbered = lines.map((l, i) => `${i + 1}. ${l}`).join("\n");
  const raw = await chat(
    [
      { role: "system", content: '将以下带编号的影视台词翻译为自然中文，严格输出 JSON：{"items":["译文1","译文2",...]}，数组长度必须与输入完全一致。' },
      { role: "user", content: numbered },
    ],
    true,
  );
  const cleaned = raw.replace(/^```json\s*/i, "").replace(/```$/, "").trim();
  const parsed = JSON.parse(cleaned) as { items?: string[] };
  return Array.isArray(parsed.items) ? parsed.items : [];
}
