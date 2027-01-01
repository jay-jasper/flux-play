import { Image, List, Scroll, Text, View, cleanup, effect, signal, untracked } from "nsh";
import { Button, Input } from "nsh/base";
import { api, message, type Cue } from "../bridge/engine";
import { askLineQuestion, evaluateShadowing, explainSubtitle, summarizeVideoSubtitles, translateSubtitleBatch, type LineExplanation, type VideoSummary, type WordBreakdown } from "../stores/ai";
import { save, saved, say } from "../stores/app";
import * as player from "../stores/player";
import * as study from "../stores/study";
import { AiError } from "./AiHelp";
import { ShadowRecorder } from "./ShadowRecorder";
import { FIELD, Spinner, Tabs, TextButton } from "../ui/kit";
import { transcribe, transcribing } from "../stores/asr";
import { speak, speaking, stopVoice } from "../stores/voice";
import { Answers, CardSound } from "../screens/StudyScreen";
import { clock, fileUrl, likeness } from "../utils/format";

type Tab = "lines" | "dictation" | "review" | "summary";

/** Right-side AI language learning panel: interactive subtitle breakdown, listening/dictation/shadowing drills, Whisper ASR, AI summary/chapters, and SM-2 review. */
export function StudyPanel() {
  const tab = signal<Tab>("lines");
  const selected = signal<Cue | null>(null);
  const exp = signal<LineExplanation | null>(null);
  const busy = signal(false);
  const err = signal("");
  const followQ = signal("");
  const followA = signal("");
  const translating = signal("");
  const flipped = signal(false);
  const dictInput = signal("");
  const dictChecked = signal<{ ok: boolean; score: number; expected: string; coach?: string } | null>(null);
  const vidSummary = signal<VideoSummary | null>(null);
  const sumBusy = signal(false);
  const sumErr = signal("");
  const obsidianVault = signal(saved("obsidian_vault_dir") || "");

  function exportSummaryToObsidian() {
    const s = untracked(vidSummary);
    const v = untracked(obsidianVault).trim();
    if (!s) return;
    if (!v) return say("请先在下方填写 Obsidian Vault 目录路径");
    save("obsidian_vault_dir", v);
    const title = untracked(player.item)?.title || "视频笔记";
    const md = [
      `# ${title}`,
      "",
      "## 核心摘要",
      s.summary,
      "",
      "## 关键要点",
      ...s.keypoints.map((k) => `- ${k}`),
      "",
      "## 章节时间轴",
      ...s.chapters.map((c) => `- **${clock(c.time_sec)}** ${c.title}：${c.desc}`),
    ].join("\n");
    try {
      const path = api.exportObsidianNote(v, title, md);
      say(`已写入 Obsidian：${path}`);
    } catch (e) {
      say(message(e));
    }
  }

  async function generateSummary() {
    const all = untracked(player.cues);
    if (all.length === 0) return say("当前视频没有字幕，请先载入字幕，或用 Whisper 听写");
    sumBusy.set(true);
    sumErr.set("");
    try {
      const res = await summarizeVideoSubtitles(untracked(player.item)?.title ?? "", all);
      vidSummary.set(res);
    } catch (e) {
      sumErr.set(`没有总结成功：${message(e)}`);
    } finally {
      sumBusy.set(false);
    }
  }

  const currentIdx = () => {
    const at = (player.position() - player.subtitleShift()) * 1000;
    return player.cues().findIndex((c) => c.start_ms <= at && at < c.end_ms);
  };

  // One line again and again, or a stop at the end of each. The line that was chosen is the one
  // to repeat; once it is over, the stops go on with the lines that follow.
  let stoppedAt = -1;
  effect(() => {
    const at = (player.position() - player.subtitleShift()) * 1000;
    if (player.paused()) return;
    if (study.loopCue()) {
      const line = selected() ?? player.cues().find((c) => c.start_ms <= at && at < c.end_ms + 250);
      if (line && at >= line.end_ms - 80) player.seek(line.start_ms / 1000 + player.subtitleShift());
      return;
    }
    if (!study.autoPause()) return;
    const line = player.cues().find((c) => at >= c.end_ms - 80 && at < c.end_ms + 250);
    if (!line || stoppedAt === line.start_ms) return;
    stoppedAt = line.start_ms;
    player.togglePlay();
  });

  /** The speed before the slow one of repeating after the line, which is no setting. */
  let usual = 0;
  function usualRate() {
    if (usual) player.rate.set(usual);
    usual = 0;
  }
  effect(() => {
    if (!study.autoPause()) untracked(usualRate);
  });
  cleanup(() => {
    usualRate();
    stopVoice();
  });

  function jumpCue(delta: -1 | 1) {
    const all = player.cues();
    if (all.length === 0) return;
    const idx = currentIdx();
    const nextIdx = Math.max(0, Math.min(all.length - 1, (idx < 0 ? 0 : idx) + delta));
    const cue = all[nextIdx]!;
    selected.set(cue);
    stoppedAt = -1;
    player.seek(cue.start_ms / 1000 + player.subtitleShift());
  }

  async function inspectCue(cue: Cue, index: number) {
    selected.set(cue);
    err.set("");
    followA.set("");
    if (!untracked(player.paused)) player.togglePlay();
    busy.set(true);
    try {
      const all = untracked(player.cues);
      const prev = index > 0 ? all[index - 1]!.text : "";
      const next = index + 1 < all.length ? all[index + 1]!.text : "";
      const title = untracked(player.item)?.title ?? "";
      const result = await explainSubtitle({ title, prev, line: cue.text, next });
      if (untracked(selected) === cue) exp.set(result);
    } catch (e) {
      if (untracked(selected) === cue) err.set(message(e));
    } finally {
      if (untracked(selected) === cue) busy.set(false);
    }
  }

  /** Makes a card of the line that is explained, or of one word in it. */
  function mine(word?: WordBreakdown) {
    const of = untracked(exp);
    if (!of) return;
    const at = untracked(player.position) * 1000;
    const line = untracked(selected) ?? { start_ms: at, end_ms: at + 3000 };
    const plays = untracked(player.playable);
    // Subtitles that were moved stand elsewhere in the video.
    const shift = untracked(player.subtitleShift);
    void study.mineCard({
      word,
      exp: of,
      animeTitle: untracked(player.item)?.title ?? "",
      mediaUrl: plays && !plays.page ? plays.url : "",
      startSec: Math.max(0, line.start_ms / 1000 + shift),
      endSec: Math.max(0, line.end_ms / 1000 + shift),
      platform: untracked(player.item)?.platform,
      itemId: untracked(player.item)?.id,
      episodeId: untracked(player.episodeId),
    });
  }

  async function askMore() {
    const e = untracked(exp);
    const q = untracked(followQ).trim();
    if (!e || !q) return;
    followQ.set("");
    followA.set("AI 思考中…");
    try {
      followA.set(await askLineQuestion(e.sentence, e.translation, q));
    } catch (er) {
      followA.set(`出错：${message(er)}`);
    }
  }

  async function buildBilingual() {
    const all = untracked(player.cues);
    if (all.length === 0) return say("当前视频没有字幕轨，请先载入字幕，或用 Whisper 听写");
    const map: Record<string, string> = { ...untracked(study.bilingual) };
    const todo = all.filter((c) => !map[c.text]);
    if (todo.length === 0) return say("全集双语字幕已生成完毕");
    let done = 0;
    try {
      for (let i = 0; i < todo.length; i += 30) {
        translating.set(`${done}/${todo.length}`);
        const batch = todo.slice(i, i + 30);
        const translated = await translateSubtitleBatch(batch.map((c) => c.text));
        batch.forEach((c, idx) => {
          if (translated[idx]) map[c.text] = translated[idx]!;
        });
        study.bilingual.set({ ...map });
        done += batch.length;
      }
      say(`全集双语字幕已完成（共 ${all.length} 句）`);
    } catch (e) {
      say(message(e));
    } finally {
      translating.set("");
    }
  }

  function startShadowing() {
    const all = untracked(player.cues);
    const idx = currentIdx();
    const cue = untracked(selected) ?? (idx >= 0 ? all[idx] : all[0]);
    if (!cue) return say("请先加载字幕");
    selected.set(cue);
    study.loopCue.set(false);
    study.autoPause.set(true);
    if (!usual) usual = untracked(player.rate);
    player.rate.set(0.8);
    stoppedAt = -1;
    player.seek(cue.start_ms / 1000 + player.subtitleShift());
    if (untracked(player.paused)) player.togglePlay();
    say("放慢到 0.8 倍，每句放完会停下，跟着读");
  }

  function checkDictation() {
    const all = untracked(player.cues);
    const idx = currentIdx();
    const cue = untracked(selected) ?? (idx >= 0 ? all[idx] : all[0]);
    if (!cue) return;
    const norm = (s: string) => s.toLowerCase().replace(/[\s.,!?;:'"「」『』、。！？，]/g, "");
    const a = norm(untracked(dictInput));
    const b = norm(cue.text);
    if (!b) return;
    const score = Math.round(likeness(a, b) * 100);
    dictChecked.set({ ok: a === b || score >= 85, score, expected: cue.text });
    void evaluateShadowing(cue.text, untracked(dictInput)).then(
      (coach) => dictChecked.update((d) => (d?.expected === cue.text ? { ...d, coach } : d)),
      (e) => dictChecked.update((d) => (d?.expected === cue.text ? { ...d, coach: `没有点评：${message(e)}` } : d)),
    );
  }

  const due = () => study.dueCards();
  const topCard = () => due()[0] ?? null;

  return (
    <View class="flex-1" style={{ minHeight: 0, paddingHorizontal: 14, paddingBottom: 14, gap: 10 }}>
      <Tabs
        items={[
          { value: "lines", title: "AI 精讲" },
          { value: "summary", title: "总结/章节" },
          { value: "dictation", title: "听写/跟读" },
          { value: "review", title: due().length > 0 ? `复习 (${due().length})` : `生词 (${study.cards().length})` },
        ]}
        value={tab()}
        onChange={(v) => {
          tab.set(v as Tab);
          flipped.set(false);
          dictChecked.set(null);
        }}
      />

      {() =>
        tab() === "summary" ? (
          <Scroll class="flex-1" contentStyle={{ gap: 12, paddingBottom: 16 }}>
            <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 10 }}>
              <Text class="text-[14px] font-semibold text-foreground">AI 视频内容总结 & 空降时间轴</Text>
              <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
                自动提炼当前视频字幕的核心要点，并生成可点击空降的章节目录，适合 B 站课程、YouTube 教程与长播客。
              </Text>
              <TextButton kind="primary" label={sumBusy() ? "AI 正在提炼…" : "一键生成总结与章节"} disabled={sumBusy()} onPress={() => void generateSummary()} />
              {sumErr() ? <AiError text={sumErr()} /> : null}
            </View>
            {vidSummary() ? (
              <View style={{ gap: 10 }}>
                <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 6 }}>
                  <View class="flex-row items-center justify-between">
                    <Text class="text-[13px] font-semibold text-foreground">核心摘要</Text>
                    <TextButton label={speaking() ? "停止" : "朗读"} onPress={() => (speaking() ? stopVoice() : void speak(vidSummary()!.summary, "zh"))} />
                  </View>
                  <Text class="text-[13px] text-foreground" style={{ lineHeight: 20, userSelect: "text" }}>{vidSummary()!.summary}</Text>
                </View>
                <View class="bg-muted rounded-2xl" style={{ padding: 12, gap: 8 }}>
                  <Text class="text-[12px] font-semibold text-foreground">沉淀到 Obsidian 知识库</Text>
                  <View class="flex-row items-center" style={{ gap: 6 }}>
                    <Input class={FIELD} accessibilityLabel="Obsidian Vault 路径" placeholder="填写本地 Obsidian Vault 路径" value={obsidianVault()} onChange={(e) => obsidianVault.set(e.value)} />
                    <TextButton kind="primary" label="写入笔记" onPress={exportSummaryToObsidian} />
                  </View>
                </View>
                {vidSummary()!.keypoints.length > 0 ? (
                  <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 6 }}>
                    <Text class="text-[13px] font-semibold text-foreground">关键要点</Text>
                    {vidSummary()!.keypoints.map((k, i) => (
                      <Text class="text-[12px] text-foreground" style={{ lineHeight: 18, userSelect: "text" }}>{`• ${k}`}</Text>
                    ))}
                  </View>
                ) : null}
                {vidSummary()!.chapters.length > 0 ? (
                  <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 8 }}>
                    <Text class="text-[13px] font-semibold text-foreground">空降章节（点击跳转）</Text>
                    {vidSummary()!.chapters.map((ch, i) => (
                      <Button
                        accessibilityLabel={`跳到 ${clock(ch.time_sec)} ${ch.title}`}
                        onPress={() => player.seek(ch.time_sec)}
                        class="rounded-xl hover:bg-accent"
                        style={{ padding: 8, alignItems: "flex-start", gap: 2 }}
                      >
                        <Text class="text-[12px] font-semibold text-primary tabular-nums">{`${clock(ch.time_sec)} · ${ch.title}`}</Text>
                        <Text class="text-[11px] text-muted-foreground">{ch.desc}</Text>
                      </Button>
                    ))}
                  </View>
                ) : null}
              </View>
            ) : null}
          </Scroll>
        ) : tab() === "dictation" ? (
          <Scroll class="flex-1" contentStyle={{ gap: 12, paddingBottom: 16 }}>
            <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 10 }}>
              <Text class="text-[14px] font-semibold text-foreground">影子跟读 & 盲听听写</Text>
              <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
                开启盲听并反复听当前句，在下方默写原语台词立即批改，或点击「影子跟读」0.8× 句尾自停跟读。
              </Text>
              <View class="flex-row flex-wrap" style={{ gap: 6 }}>
                <TextButton label="上一句" onPress={() => (jumpCue(-1), dictInput.set(""), dictChecked.set(null))} />
                <TextButton label="重听本句" onPress={() => { const c = selected() ?? player.cues()[currentIdx()]; if (c) { player.seek(c.start_ms / 1000 + player.subtitleShift()); if (untracked(player.paused)) player.togglePlay(); } }} />
                <TextButton label="下一句" onPress={() => (jumpCue(1), dictInput.set(""), dictChecked.set(null))} />
                <TextButton kind="primary" label="影子跟读 0.8×" onPress={startShadowing} />
              </View>
              <ShadowRecorder />
              <Input
                class={FIELD}
                accessibilityLabel="听写默写输入框"
                placeholder="盲听后输入你听到的原语台词，回车校对…"
                value={dictInput()}
                onChange={(e) => dictInput.set(e.value)}
                onSubmit={checkDictation}
              />
              <View class="flex-row" style={{ gap: 8 }}>
                <TextButton kind="primary" label="提交校对" onPress={checkDictation} />
                <TextButton label="清空" onPress={() => (dictInput.set(""), dictChecked.set(null))} />
              </View>
              {() =>
                dictChecked() ? (
                  <View class="border-t border-border" style={{ paddingTop: 10, gap: 6 }}>
                    <Text class={`text-[14px] font-semibold ${dictChecked()!.ok ? "text-primary" : "text-destructive"}`}>
                      {dictChecked()!.ok ? `匹配度 ${dictChecked()!.score}% · 很棒！` : `匹配度 ${dictChecked()!.score}% · 再听一遍`}
                    </Text>
                    <Text class="text-[13px] text-foreground">{`原句：${dictChecked()!.expected}`}</Text>
                    {study.bilingual()[dictChecked()!.expected] ? (
                      <Text class="text-[12px] text-muted-foreground">{`译文：${study.bilingual()[dictChecked()!.expected]}`}</Text>
                    ) : null}
                    {dictChecked()!.coach ? (
                      <Text class="text-[12px] text-foreground" style={{ lineHeight: 18 }}>{`AI 点评：${dictChecked()!.coach}`}</Text>
                    ) : null}
                  </View>
                ) : null
              }
            </View>
          </Scroll>
        ) : tab() === "review" ? (
          <Scroll class="flex-1" contentStyle={{ gap: 12, paddingBottom: 16 }}>
            <View class="flex-row items-center justify-between">
              <Text class="text-[12px] text-muted-foreground">{`待复习 ${due().length} · 总生词 ${study.cards().length}`}</Text>
              <TextButton label="导出 Anki TSV" onPress={() => void study.exportCardsTsv()} />
            </View>
            {() => {
              const card = topCard();
              if (!card) {
                return (
                  <View class="bg-muted rounded-2xl items-center" style={{ padding: 24, gap: 8 }}>
                    <Text class="text-[14px] font-medium text-foreground">今日复习已清空</Text>
                    <Text class="text-[12px] text-muted-foreground text-center">看番时在「AI 字幕精讲」点任意台词即可一键制作多媒体闪卡。</Text>
                  </View>
                );
              }
              return (
                <View class="bg-muted rounded-2xl" style={{ padding: 16, gap: 10 }}>
                  {card.screenshotPath ? (
                    <Image src={fileUrl(card.screenshotPath)} style={{ width: "100%", height: 150, borderRadius: 12, objectFit: "cover" }} />
                  ) : null}
                  <Text class="text-[18px] font-bold text-foreground">{card.word}</Text>
                  <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>{card.sentence}</Text>
                  <Text class="text-[11px] text-muted-foreground">{card.animeTitle}</Text>
                  <CardSound card={card} />
                  {flipped() ? (
                    <View class="border-t border-border" style={{ paddingTop: 10, gap: 6 }}>
                      {card.reading ? <Text class="text-[13px] text-primary font-medium">{card.reading}</Text> : null}
                      <Text class="text-[14px] text-foreground font-semibold">{card.meaning}</Text>
                      <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{card.translation}</Text>
                      {card.grammar ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{`语法：${card.grammar}`}</Text> : null}
                      <Answers card={card} onDone={() => flipped.set(false)} />
                    </View>
                  ) : (
                    <TextButton kind="primary" label="显示答案" onPress={() => flipped.set(true)} />
                  )}
                </View>
              );
            }}
          </Scroll>
        ) : (
          <View class="flex-1" style={{ minHeight: 0, gap: 8 }}>
            <View class="flex-row flex-wrap" style={{ gap: 6 }}>
              <TextButton label="上一句" onPress={() => jumpCue(-1)} />
              <TextButton label="下一句" onPress={() => jumpCue(1)} />
              <TextButton kind={study.loopCue() ? "primary" : undefined} label="单句循环" onPress={() => study.loopCue.update((v) => !v)} />
              <TextButton kind={study.autoPause() ? "primary" : undefined} label="句尾自停" onPress={() => study.autoPause.update((v) => !v)} />
              <TextButton kind={study.blindMode() ? "primary" : undefined} label="盲听" onPress={() => study.blindMode.update((v) => !v)} />
              {study.blindMode() ? <TextButton label={study.peeking() ? "隐藏" : "偷看"} onPress={() => study.peeking.update((v) => !v)} /> : null}
              <TextButton label={translating() ? `翻译 ${translating()}` : "全集双语"} disabled={translating() !== ""} onPress={() => void buildBilingual()} />
              {player.cues().length > 0 ? (
                <TextButton label="导出 SRT" onPress={() => void study.exportBilingualSrt(untracked(player.cues), untracked(player.item)?.title ?? "")} />
              ) : null}
            </View>

            {() =>
              busy() ? (
                <View class="bg-muted rounded-2xl flex-row items-center" style={{ padding: 12, gap: 8 }}>
                  <Spinner />
                  <Text class="text-[12px] text-muted-foreground">AI 正在结合剧情拆解台词…</Text>
                </View>
              ) : err() ? (
                <AiError text={err()} />
              ) : exp() ? (
                <Scroll style={{ maxHeight: 250 }} contentStyle={{ gap: 8 }}>
                  <View class="bg-muted rounded-2xl" style={{ padding: 12, gap: 6 }}>
                    <Text class="text-[14px] font-semibold text-foreground">{exp()!.sentence}</Text>
                    {exp()!.reading ? <Text class="text-[12px] text-primary">{exp()!.reading}</Text> : null}
                    <Text class="text-[13px] text-foreground">{exp()!.translation}</Text>
                    {exp()!.grammar ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{`语法：${exp()!.grammar}`}</Text> : null}
                    {exp()!.note ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{exp()!.note}</Text> : null}
                    <View class="flex-row flex-wrap" style={{ gap: 6, marginTop: 4 }}>
                      {exp()!.words.map((w) => <TextButton label={`+ ${w.word}${w.level ? ` (${w.level})` : ""}`} onPress={() => mine(w)} />)}
                      <TextButton kind="primary" label="整句制卡" onPress={() => mine()} />
                    </View>
                    <View class="flex-row items-center gap-2" style={{ marginTop: 6 }}>
                      <Input class={FIELD} accessibilityLabel="追问 AI" placeholder="追问这句的用法或语气…" value={followQ()} onChange={(e) => followQ.set(e.value)} onSubmit={() => void askMore()} />
                      <TextButton label="问" onPress={() => void askMore()} />
                    </View>
                    {followA() ? <Text class="text-[12px] text-foreground" style={{ lineHeight: 18 }}>{followA()}</Text> : null}
                  </View>
                </Scroll>
              ) : null
            }

            {() =>
              player.cues().length === 0 ? (
                <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 10 }}>
                  <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
                    当前视频还没有字幕。你可以加载本地 .srt/.ass 字幕，或把声音发给你在设置里选的 Whisper 服务，听写出字幕：
                  </Text>
                  <TextButton
                    kind="primary"
                    label={transcribing() ? "正在听写，长视频要等几分钟" : "听写出字幕（Whisper）"}
                    disabled={transcribing()}
                    onPress={() => void transcribe()}
                  />
                </View>
              ) : (
                <List class="flex-1" each={player.cues()} keyExtractor={(c) => `${c.start_ms}:${c.text.slice(0, 12)}`} estimatedItemSize={54} contentStyle={{ gap: 4 }}>
                  {(c, idx) => {
                    const active = () => idx() === currentIdx();
                    const zh = () => study.bilingual()[c().text] ?? "";
                    const savedHits = () => study.matchedSavedWords(c().text);
                    return (
                      <Button
                        accessibilityLabel={`精讲台词 ${c().text}`}
                        onPress={() => void inspectCue(c(), idx())}
                        class={`rounded-xl px-2.5 py-2 ${active() ? "bg-accent" : "hover:bg-accent/50"}`}
                        style={{ gap: 2 }}
                      >
                        <View class="flex-row items-center" style={{ gap: 6 }}>
                          <Text class="text-[11px] text-muted-foreground tabular-nums">{clock(c().start_ms / 1000)}</Text>
                          {savedHits().length > 0 ? <Text class="text-[11px] text-primary">{`已收藏：${savedHits().join(" · ")}`}</Text> : null}
                        </View>
                        <Text class="text-[12px] text-foreground line-clamp-2">{c().text}</Text>
                        {zh() ? <Text class="text-[11px] text-muted-foreground line-clamp-1">{zh()}</Text> : null}
                      </Button>
                    );
                  }}
                </List>
              )
            }
          </View>
        )
      }
    </View>
  );
}
