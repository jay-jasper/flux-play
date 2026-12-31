import { Image, List, Scroll, Text, View, effect, signal, untracked } from "nsh";
import { Button, Input } from "nsh/base";
import { message, type Cue } from "../bridge/engine";
import { askLineQuestion, explainSubtitle, translateSubtitleBatch, type LineExplanation } from "../stores/ai";
import { say } from "../stores/app";
import * as player from "../stores/player";
import * as study from "../stores/study";
import { FIELD, Spinner, Tabs, TextButton } from "../ui/kit";
import { clock } from "../utils/format";

type Tab = "lines" | "review";

/** Right-side AI language learning panel: interactive subtitle breakdown, listening drills, and built-in SM-2 flashcard review. */
export function StudyPanel() {
  const tab = signal<Tab>("lines");
  const selected = signal<Cue | null>(null);
  const exp = signal<LineExplanation | null>(null);
  const busy = signal(false);
  const err = signal("");
  const followQ = signal("");
  const followA = signal("");
  const translating = signal(false);
  const flipped = signal(false);

  const currentIdx = () => {
    const at = (player.position() - player.subtitleShift()) * 1000;
    return player.cues().findIndex((c) => c.start_ms <= at && at < c.end_ms);
  };

  // Single-sentence A-B loop & Auto-Pause at end of current cue
  let lastPausedCueStart = -1;
  effect(() => {
    const posMs = (player.position() - player.subtitleShift()) * 1000;
    if (player.paused()) return;
    const all = player.cues();
    if (all.length === 0) return;
    const target = selected() ?? all.find((c) => c.start_ms <= posMs && posMs < c.end_ms + 250);
    if (!target) return;
    if (study.loopCue() && posMs >= target.end_ms - 80) {
      player.seek(target.start_ms / 1000 + player.subtitleShift());
    } else if (study.autoPause() && posMs >= target.end_ms - 80 && lastPausedCueStart !== target.start_ms) {
      lastPausedCueStart = target.start_ms;
      player.togglePlay();
    }
  });

  function jumpCue(delta: -1 | 1) {
    const all = player.cues();
    if (all.length === 0) return;
    const idx = currentIdx();
    const nextIdx = Math.max(0, Math.min(all.length - 1, (idx < 0 ? 0 : idx) + delta));
    const cue = all[nextIdx]!;
    selected.set(cue);
    lastPausedCueStart = -1;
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
      exp.set(result);
    } catch (e) {
      err.set(message(e));
    } finally {
      busy.set(false);
    }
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
    if (all.length === 0) return say("当前视频没有字幕轨，请先在底部加载字幕");
    translating.set(true);
    try {
      const slice = all.slice(0, 40);
      const translated = await translateSubtitleBatch(slice.map((c) => c.text));
      const map: Record<string, string> = { ...untracked(study.bilingual) };
      slice.forEach((c, i) => {
        if (translated[i]) map[c.text] = translated[i]!;
      });
      study.bilingual.set(map);
      say(`已生成 ${translated.length} 句双语字幕`);
    } catch (e) {
      say(message(e));
    } finally {
      translating.set(false);
    }
  }

  const due = () => study.dueCards();
  const topCard = () => due()[0] ?? null;

  return (
    <View class="flex-1" style={{ minHeight: 0, paddingHorizontal: 14, paddingBottom: 14, gap: 10 }}>
      <Tabs
        items={[
          { value: "lines", title: "AI 字幕精讲" },
          { value: "review", title: due().length > 0 ? `复习 (${due().length})` : `生词本 (${study.cards().length})` },
        ]}
        value={tab()}
        onChange={(v) => {
          tab.set(v as Tab);
          flipped.set(false);
        }}
      />

      {() =>
        tab() === "review" ? (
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
                    <Image src={`file://${card.screenshotPath}`} style={{ width: "100%", height: 150, borderRadius: 12, objectFit: "cover" }} />
                  ) : null}
                  <Text class="text-[18px] font-bold text-foreground">{card.word}</Text>
                  <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>{card.sentence}</Text>
                  <Text class="text-[11px] text-muted-foreground">{card.animeTitle}</Text>
                  {flipped() ? (
                    <View class="border-t border-border" style={{ paddingTop: 10, gap: 6 }}>
                      {card.reading ? <Text class="text-[13px] text-primary font-medium">{card.reading}</Text> : null}
                      <Text class="text-[14px] text-foreground font-semibold">{card.meaning}</Text>
                      <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{card.translation}</Text>
                      {card.grammar ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{`语法：${card.grammar}`}</Text> : null}
                      <View class="flex-row" style={{ gap: 6, marginTop: 8 }}>
                        <TextButton label="重来" onPress={() => (study.reviewCard(card.id, 0), flipped.set(false))} />
                        <TextButton label="困难" onPress={() => (study.reviewCard(card.id, 3), flipped.set(false))} />
                        <TextButton kind="primary" label="良好" onPress={() => (study.reviewCard(card.id, 4), flipped.set(false))} />
                        <TextButton label="简单" onPress={() => (study.reviewCard(card.id, 5), flipped.set(false))} />
                      </View>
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
              <TextButton label={translating() ? "翻译中…" : "AI 双语"} disabled={translating()} onPress={() => void buildBilingual()} />
            </View>

            {() =>
              busy() ? (
                <View class="bg-muted rounded-2xl flex-row items-center" style={{ padding: 12, gap: 8 }}>
                  <Spinner />
                  <Text class="text-[12px] text-muted-foreground">AI 正在结合剧情拆解台词…</Text>
                </View>
              ) : err() ? (
                <Text class="text-[12px] text-destructive">{err()}</Text>
              ) : exp() ? (
                <Scroll style={{ maxHeight: 250 }} contentStyle={{ gap: 8 }}>
                  <View class="bg-muted rounded-2xl" style={{ padding: 12, gap: 6 }}>
                    <Text class="text-[14px] font-semibold text-foreground">{exp()!.sentence}</Text>
                    {exp()!.reading ? <Text class="text-[12px] text-primary">{exp()!.reading}</Text> : null}
                    <Text class="text-[13px] text-foreground">{exp()!.translation}</Text>
                    {exp()!.grammar ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{`语法：${exp()!.grammar}`}</Text> : null}
                    {exp()!.note ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{exp()!.note}</Text> : null}
                    <View class="flex-row flex-wrap" style={{ gap: 6, marginTop: 4 }}>
                      {exp()!.words.map((w) => (
                        <TextButton
                          label={`+ ${w.word}${w.level ? ` (${w.level})` : ""}`}
                          onPress={() => {
                            const c = untracked(selected);
                            void study.mineCard({
                              word: w,
                              exp: untracked(exp)!,
                              animeTitle: untracked(player.item)?.title ?? "",
                              mediaUrl: untracked(player.playable)?.url ?? "",
                              startSec: (c?.start_ms ?? untracked(player.position) * 1000) / 1000,
                              endSec: (c?.end_ms ?? (untracked(player.position) + 3) * 1000) / 1000,
                            });
                          }}
                        />
                      ))}
                      <TextButton
                        kind="primary"
                        label="整句制卡"
                        onPress={() => {
                          const c = untracked(selected);
                          void study.mineCard({
                            exp: untracked(exp)!,
                            animeTitle: untracked(player.item)?.title ?? "",
                            mediaUrl: untracked(player.playable)?.url ?? "",
                            startSec: (c?.start_ms ?? untracked(player.position) * 1000) / 1000,
                            endSec: (c?.end_ms ?? (untracked(player.position) + 3) * 1000) / 1000,
                          });
                        }}
                      />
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
                <Text class="text-[12px] text-muted-foreground" style={{ paddingTop: 12, lineHeight: 18 }}>
                  当前视频还没有字幕。点击底部「字幕」选择字幕轨或载入本地 .srt/.ass 文件，即可逐句 AI 精讲与一键制卡。
                </Text>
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
                          <Text class="text-[10px] text-muted-foreground tabular-nums">{clock(c().start_ms / 1000)}</Text>
                          {savedHits().length > 0 ? <Text class="text-[10px] text-primary">{`★ ${savedHits().join(" · ")}`}</Text> : null}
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
