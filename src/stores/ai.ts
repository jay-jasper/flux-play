import { effect, signal, untracked } from "nsh";
import { message } from "../bridge/engine";
import { save, saveSoon, saved, say } from "./app";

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

/** Each with the name it is saved by and what it is at first. */
const FIELDS = [
  [aiBaseUrl, "ai_base_url", AI_PRESETS[0]!.baseUrl],
  [aiApiKey, "ai_api_key", ""],
  [aiModel, "ai_model", AI_PRESETS[0]!.model],
  [whisperUrl, "whisper_url", WHISPER_PRESETS[0]!.baseUrl],
  [whisperKey, "whisper_key", ""],
  [whisperModel, "whisper_model", WHISPER_PRESETS[0]!.model],
  [whisperLang, "whisper_lang", ""],
] as const;
/** What is saved of each, or stands for it: only what the user changed is written. */
const kept: Record<string, string> = {};
let following = false;

export function restoreAi() {
  for (const [field, name, first] of FIELDS) {
    kept[name] = saved(name) || first;
    field.set(kept[name]);
  }
  if (following) return;
  following = true;
  // What is typed is kept without a press.
  for (const [field, name] of FIELDS) {
    effect(() => {
      const now = field().trim();
      if (now === kept[name]) return;
      kept[name] = now;
      saveSoon(name, now);
    });
  }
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

async function chat(messages: { role: "system" | "user" | "assistant"; content: string }[], jsonMode = false, patience = 120_000): Promise<string> {
  const base = untracked(aiBaseUrl).trim().replace(/\/+$/, "");
  const model = untracked(aiModel).trim();
  const key = untracked(aiApiKey).trim();
  if (!base || !model) throw new Error("请先到设置 → AI 与学习里填好接口地址和模型名");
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
    signal: AbortSignal.timeout(patience),
  });
  if (!res.ok) {
    const errText = await res.text().catch(() => "");
    throw new Error(`AI 请求失败（HTTP ${res.status}）${errText.slice(0, 80)}`);
  }
  const data = (await res.json()) as { choices?: { message?: { content?: string } }[] };
  return data.choices?.[0]?.message?.content?.trim() ?? "";
}

/** Whether the model answers as it is set up now, and why not. */
export async function testAi(): Promise<{ ok: boolean; why: string }> {
  try {
    await chat([{ role: "user", content: "只回复 ok" }], false, 20_000);
    return { ok: true, why: "" };
  } catch (e) {
    return { ok: false, why: e instanceof Error && e.name === "TimeoutError" ? "等了 20 秒没有回答，检查接口地址和网络" : message(e) };
  }
}

/** Context-aware breakdown of a single subtitle line (with 500-entry local cache for instant zero-token reopen). */
export async function explainSubtitle(input: { title: string; prev: string; line: string; next: string }): Promise<LineExplanation> {
  // The same words mean something else in another story.
  const cacheKey = `${input.title}\n${input.line.trim()}`;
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

export interface VideoChapter {
  time_sec: number;
  title: string;
  desc: string;
}

export interface VideoSummary {
  summary: string;
  keypoints: string[];
  chapters: VideoChapter[];
}

/** Summarizes a video's subtitles into an overview, key points, and clickable timestamp chapters. */
export async function summarizeVideoSubtitles(
  title: string,
  cues: { start_ms: number; text: string }[],
): Promise<VideoSummary> {
  if (cues.length === 0) throw new Error("当前视频没有字幕，请先加载字幕或点击 Whisper 转录");
  // Sample up to ~120 evenly-spaced cues so long 1h videos stay well within token budget
  const step = Math.max(1, Math.floor(cues.length / 120));
  const transcript = cues
    .filter((_, i) => i % step === 0)
    .map((c) => `[${Math.floor(c.start_ms / 1000)}s] ${c.text.replace(/\n/g, " ")}`)
    .join("\n")
    .slice(0, 14000);
  const raw = await chat(
    [
      {
        role: "system",
        content:
          '你是专业视频内容分析师。根据带秒数时间戳的字幕，严格输出纯 JSON：{"summary":"100字内核心总结","keypoints":["要点1","要点2","要点3"],"chapters":[{"time_sec":12,"title":"章节短标题","desc":"一句话简介"}]}。chapters 给 3~8 个按时间递增的空降节点。',
      },
      { role: "user", content: `视频标题：${title || "未知"}\n字幕：\n${transcript}` },
    ],
    true,
  );
  const cleaned = raw.replace(/^```json\s*/i, "").replace(/```$/, "").trim();
  const parsed = JSON.parse(cleaned) as Partial<VideoSummary>;
  return {
    summary: parsed.summary ?? "",
    keypoints: Array.isArray(parsed.keypoints) ? parsed.keypoints : [],
    chapters: Array.isArray(parsed.chapters) ? parsed.chapters : [],
  };
}

export interface RoleplayReply {
  reply: string;
  translation: string;
  feedback: string;
}

/** Runs an interactive foreign-language roleplay turn weaving in the learner's target vocab words. */
export async function roleplayDialogue(
  targetWords: string[],
  history: { role: "user" | "assistant"; content: string }[],
): Promise<RoleplayReply> {
  const wordsStr = targetWords.length > 0 ? targetWords.join("、") : "日常问候";
  const system = `你是轻松有趣的动漫/影视外语口语陪练伙伴。请用目标外语（根据用户词汇判断日语/英语/韩语）自然对话，并引导学习者在对话中运用这些生词：${wordsStr}。
严格返回纯 JSON：{"reply":"你的外语回复（1~2句自然口语）","translation":"中文翻译","feedback":"对学习者上一句的简短表扬或地道表达建议（首轮可为空）"}`;
  const msgs: { role: "system" | "user" | "assistant"; content: string }[] = [
    { role: "system", content: system },
    ...(history.length === 0
      ? [{ role: "user" as const, content: "请开始一个简短有趣的日常情景对话，先向我打招呼并抛出一个问题。" }]
      : history),
  ];
  const raw = await chat(msgs, true);
  const cleaned = raw.replace(/^```json\s*/i, "").replace(/```$/, "").trim();
  const parsed = JSON.parse(cleaned) as Partial<RoleplayReply>;
  return {
    reply: parsed.reply ?? cleaned,
    translation: parsed.translation ?? "",
    feedback: parsed.feedback ?? "",
  };
}

/** Generates a single witty live danmaku comment for AI Watch Buddy mode. */
export async function generateWatchBuddyComment(
  personaPrompt: string,
  title: string,
  subtitleLine: string,
): Promise<string> {
  const ctx = subtitleLine ? `当前台词：${subtitleLine}` : `正在观看：${title}`;
  const raw = await chat([
    { role: "system", content: personaPrompt },
    { role: "user", content: `作品：${title || "未知"}\n${ctx}` },
  ]);
  return raw.replace(/^["'「『]|["'」』]$/g, "").trim().slice(0, 32);
}

/** Goes on with a story after what the player did: what the game master says. `before` is what was said so far, the oldest first. */
export async function continueStory(
  scene: { title: string; intro: string },
  state: { hp: number; san: number },
  before: { role: string; text: string }[],
  did: { act: string; roll: number; verdict: string },
): Promise<string> {
  return chat([
    {
      role: "system",
      content: `你是生动的跑团主持人。剧本：${scene.title}。开场：${scene.intro}\n接着已经发生的事往下讲，前后一致。根据骰子结果决定成败，80 到 150 字推进剧情，最后另起两行给出 2 个行动选项。`,
    },
    ...before.slice(-16).map((m) => ({ role: m.role === "GM" ? ("assistant" as const) : ("user" as const), content: m.text })),
    { role: "user", content: `我的行动：${did.act}\nD20=${did.roll}（${did.verdict}）。当前 HP=${state.hp}，SAN=${state.san}。` },
  ]);
}
