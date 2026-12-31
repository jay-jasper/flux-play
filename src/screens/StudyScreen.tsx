import { Image, List, Scroll, Text, View, signal, untracked, windowSize } from "nsh";
import { Button, Input } from "nsh/base";
import { api, message, type GrowthReport } from "../bridge/engine";
import { computeAchievements } from "../stores/achievements";
import { roleplayDialogue } from "../stores/ai";
import { save, saved, say } from "../stores/app";
import { openVideo } from "../stores/player";
import * as study from "../stores/study";
import { glass } from "../ui/glass";
import { BOTTOM, FIELD, Header, Tabs, TextButton, roomLeft, roomRight, underHeader } from "../ui/kit";

type Mode = "review" | "deck" | "roleplay" | "report" | "quiz";

interface ChatTurn {
  role: "user" | "assistant";
  content: string;
  translation?: string;
  feedback?: string;
}

/** Dedicated Language Learning Center: daily streak dashboard, full-screen SM-2 multimedia review, AI roleplay coach, and vocabulary deck. */
export function StudyScreen() {
  const mode = signal<Mode>("review");
  const flipped = signal(false);
  const filter = signal("");
  const rpMsgs = signal<ChatTurn[]>([]);
  const rpInput = signal("");
  const rpBusy = signal(false);
  const report = signal<GrowthReport | null>(null);
  const vaultDir = signal(saved("obsidian_vault_dir") || "");
  const localAi = signal(api.detectLocalAi());
  const quizIdx = signal(0);
  const quizScore = signal(0);
  const quizCombo = signal(0);
  const quizPicked = signal("");

  function quizQuestion() {
    const all = study.cards();
    if (all.length < 2) return null;
    const target = all[quizIdx() % all.length]!;
    const distractors = all
      .filter((c) => c.id !== target.id)
      .slice(0, 3)
      .map((c) => c.meaning || c.animeTitle || c.word);
    const correct = target.meaning || target.animeTitle || target.word;
    const options = [correct, ...distractors].sort((a, b) => a.localeCompare(b));
    return { target, correct, options };
  }

  function answerQuiz(opt: string, correct: string) {
    if (untracked(quizPicked)) return;
    quizPicked.set(opt);
    if (opt === correct) {
      quizScore.update((s) => s + 10 + untracked(quizCombo) * 2);
      quizCombo.update((c) => c + 1);
      say("回答正确！连击 +1");
    } else {
      quizCombo.set(0);
      say(`正确答案：${correct}`);
    }
  }

  function refreshReport() {
    try {
      report.set(api.growthReport());
    } catch {
      report.set(null);
    }
  }

  function exportReportToObsidian() {
    const r = untracked(report) ?? api.growthReport();
    const v = untracked(vaultDir).trim();
    if (!v) return say("请先填写 Obsidian Vault 目录路径");
    save("obsidian_vault_dir", v);
    const md = [
      "# FluxPlay 观影与外语学习成长报告",
      "",
      `- 累计观影时长：**${r.watch_hours} 小时**（共 ${r.history_count} 条记录，收藏 ${r.favorites_count} 部）`,
      `- 连续学习打卡：**${r.streak} 天**（今日复习 ${r.today_count} 词）`,
      `- 生词掌握进度：**${r.mastered_cards} / ${r.total_cards}** 张已稳固掌握`,
      "",
      "## 常看平台分布",
      ...r.top_platforms.map((p) => `- ${p.name}：${p.count} 次`),
    ].join("\n");
    try {
      const p = api.exportObsidianNote(v, "观影与学习成长报告", md);
      say(`已导出到 Obsidian：${p}`);
    } catch (e) {
      say(message(e));
    }
  }

  const rpWords = () => study.cards().slice(0, 5).map((c) => c.word);

  async function startRoleplay() {
    rpMsgs.set([]);
    rpBusy.set(true);
    try {
      const res = await roleplayDialogue(rpWords(), []);
      rpMsgs.set([{ role: "assistant", content: res.reply, translation: res.translation, feedback: res.feedback }]);
    } catch (e) {
      say(`AI 陪练启动失败：${message(e)}`);
    } finally {
      rpBusy.set(false);
    }
  }

  async function sendRoleplay() {
    const text = untracked(rpInput).trim();
    if (!text || untracked(rpBusy)) return;
    rpInput.set("");
    const nextHist: ChatTurn[] = [...untracked(rpMsgs), { role: "user", content: text }];
    rpMsgs.set(nextHist);
    rpBusy.set(true);
    try {
      const res = await roleplayDialogue(
        rpWords(),
        nextHist.map((m) => ({ role: m.role, content: m.content })),
      );
      rpMsgs.update((list) => [
        ...list,
        { role: "assistant", content: res.reply, translation: res.translation, feedback: res.feedback },
      ]);
    } catch (e) {
      say(`回复失败：${message(e)}`);
    } finally {
      rpBusy.set(false);
    }
  }

  const width = () => Math.min(920, windowSize().width - roomLeft() - roomRight());
  const due = () => study.dueCards();
  const top = () => due()[0] ?? null;
  const filtered = () => {
    const q = filter().trim().toLowerCase();
    const all = study.cards();
    if (!q) return all;
    return all.filter(
      (c) =>
        c.word.toLowerCase().includes(q) ||
        c.sentence.toLowerCase().includes(q) ||
        c.meaning.toLowerCase().includes(q) ||
        c.animeTitle.toLowerCase().includes(q),
    );
  };

  function jumpToSource(card: study.StudyCard) {
    if (!card.platform || !card.itemId) return;
    openVideo(
      [
        {
          id: card.itemId,
          platform: card.platform,
          title: card.animeTitle || card.word,
          author: "",
          author_id: "",
          cover_url: card.screenshotPath ? `file://${card.screenshotPath}` : "",
          duration_secs: 0,
          like_count: 0,
          comment_count: 0,
          tags: [],
          episode_count: null,
        },
      ],
      0,
      { episode: card.episodeId, seconds: card.atSeconds ?? 0 },
    );
  }

  return (
    <View class="flex-1 items-center" style={{ paddingLeft: roomLeft(), paddingRight: roomRight() }}>
      <Header title="AI 外语学习中心" />
      <Scroll class="flex-1" style={{ width: width() }} contentStyle={{ paddingTop: underHeader(), paddingBottom: BOTTOM, gap: 16 }}>
        <View class="flex-row" style={{ gap: 12 }}>
          <View class="flex-1" style={{ ...glass("panel"), borderRadius: 20, padding: 16, gap: 4 }}>
            <Text class="text-[12px] text-muted-foreground">连续学习</Text>
            <Text class="text-[24px] font-bold text-primary tabular-nums">{`${study.studyLog().streak} 天`}</Text>
          </View>
          <View class="flex-1" style={{ ...glass("panel"), borderRadius: 20, padding: 16, gap: 4 }}>
            <Text class="text-[12px] text-muted-foreground">今日已复习</Text>
            <Text class="text-[24px] font-bold text-foreground tabular-nums">{`${study.studyLog().todayCount} 词`}</Text>
          </View>
          <View class="flex-1" style={{ ...glass("panel"), borderRadius: 20, padding: 16, gap: 4 }}>
            <Text class="text-[12px] text-muted-foreground">待复习 / 总词汇</Text>
            <Text class="text-[24px] font-bold text-foreground tabular-nums">{`${due().length} / ${study.cards().length}`}</Text>
          </View>
        </View>

        <View class="flex-row items-center justify-between" style={{ gap: 8 }}>
          <Tabs
            items={[
              { value: "review", title: due().length > 0 ? `开始复习 (${due().length})` : "开始复习" },
              { value: "roleplay", title: "AI 口语陪练" },
              { value: "quiz", title: "🎮 猜番挑战" },
              { value: "report", title: "成长报告" },
              { value: "deck", title: `全部生词 (${study.cards().length})` },
            ]}
            value={mode()}
            onChange={(v) => {
              mode.set(v as Mode);
              flipped.set(false);
              if (v === "report") refreshReport();
            }}
          />
          <View class="flex-row" style={{ gap: 8 }}>
            <TextButton label="同步到 Anki" onPress={() => void study.syncAllToAnki()} />
            <TextButton label="导出 Anki TSV" onPress={() => void study.exportCardsTsv()} />
          </View>
        </View>

        {() =>
          mode() === "review" ? (
            (() => {
              const card = top();
              if (!card) {
                return (
                  <View class="items-center" style={{ ...glass("panel"), borderRadius: 24, padding: 40, gap: 10 }}>
                    <Text class="text-[18px] font-semibold text-foreground">今日待复习卡片已全部完成</Text>
                    <Text class="text-[13px] text-muted-foreground text-center">
                      看番或看 YouTube 时打开播放器「AI 学」抽屉，点击任意台词即可一键截取画面与原声制作闪卡。
                    </Text>
                  </View>
                );
              }
              return (
                <View style={{ ...glass("panel"), borderRadius: 24, padding: 24, gap: 14 }}>
                  <View class="flex-row items-center justify-between">
                    <Text class="text-[12px] text-muted-foreground">{`${card.animeTitle || "生词卡片"}${card.level ? ` · ${card.level}` : ""}`}</Text>
                    {card.platform && card.itemId ? (
                      <TextButton label="回看原片" onPress={() => jumpToSource(card)} />
                    ) : null}
                  </View>
                  {card.screenshotPath ? (
                    <Image src={`file://${card.screenshotPath}`} style={{ width: "100%", height: 260, borderRadius: 16, objectFit: "cover" }} />
                  ) : null}
                  <View class="flex-row items-center justify-between">
                    <Text class="text-[26px] font-bold text-foreground">{card.word}</Text>
                    <TextButton label="🔊 离线朗读" onPress={() => api.nativeTtsSpeak(card.sentence || card.word)} />
                  </View>
                  <Text class="text-[16px] text-foreground" style={{ lineHeight: 24 }}>{card.sentence}</Text>
                  {flipped() ? (
                    <View class="border-t border-border" style={{ paddingTop: 14, gap: 8 }}>
                      {card.reading ? <Text class="text-[15px] text-primary font-semibold">{card.reading}</Text> : null}
                      <Text class="text-[18px] font-semibold text-foreground">{card.meaning}</Text>
                      <Text class="text-[14px] text-muted-foreground" style={{ lineHeight: 22 }}>{card.translation}</Text>
                      {card.grammar ? <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>{`语法解析：${card.grammar}`}</Text> : null}
                      <View class="flex-row" style={{ gap: 10, marginTop: 10 }}>
                        <TextButton label="重来（10分钟）" onPress={() => (study.reviewCard(card.id, 0), flipped.set(false))} />
                        <TextButton label="困难（1天）" onPress={() => (study.reviewCard(card.id, 3), flipped.set(false))} />
                        <TextButton kind="primary" label="良好" onPress={() => (study.reviewCard(card.id, 4), flipped.set(false))} />
                        <TextButton label="简单" onPress={() => (study.reviewCard(card.id, 5), flipped.set(false))} />
                      </View>
                    </View>
                  ) : mode() === "quiz" ? (
            (() => {
              const q = quizQuestion();
              if (!q) {
                return (
                  <View class="items-center" style={{ ...glass("panel"), borderRadius: 24, padding: 36, gap: 8 }}>
                    <Text class="text-[16px] font-semibold text-foreground">至少需要 2 张生词卡片即可开启猜番/猜台词挑战</Text>
                    <Text class="text-[12px] text-muted-foreground">看番时在播放器「AI 学」点「挖卡」即可积累题库！</Text>
                  </View>
                );
              }
              return (
                <View style={{ ...glass("panel"), borderRadius: 24, padding: 24, gap: 14 }}>
                  <View class="flex-row items-center justify-between">
                    <Text class="text-[15px] font-semibold text-foreground">{`🎮 听声/看图猜台词 · 得分 ${quizScore()} · 连击 ${quizCombo()}x`}</Text>
                    <View class="flex-row" style={{ gap: 8 }}>
                      <TextButton label="🔊 听原声提示" onPress={() => api.nativeTtsSpeak(q.target.sentence || q.target.word)} />
                      <TextButton kind="primary" label="下一题 →" onPress={() => (quizIdx.update((i) => i + 1), quizPicked.set(""))} />
                    </View>
                  </View>
                  {q.target.screenshotPath ? (
                    <Image src={`file://${q.target.screenshotPath}`} style={{ width: "100%", height: 210, borderRadius: 16, objectFit: "cover" }} />
                  ) : null}
                  <Text class="text-[22px] font-bold text-primary">{q.target.word}</Text>
                  <Text class="text-[15px] text-foreground" style={{ lineHeight: 22 }}>{q.target.sentence || `出自：${q.target.animeTitle}`}</Text>
                  <View style={{ gap: 8 }}>
                    {q.options.map((opt) => (
                      <TextButton
                        kind={quizPicked() ? (opt === q.correct ? "primary" : quizPicked() === opt ? "danger" : undefined) : undefined}
                        label={opt}
                        onPress={() => answerQuiz(opt, q.correct)}
                      />
                    ))}
                  </View>
                </View>
              );
            })()
          ) : mode() === "report" ? (
            (() => {
              const r = report() ?? api.growthReport();
              const maxHeat = Math.max(1, ...r.heatmap_28d);
              return (
                <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 16 }}>
                  <View class="flex-row items-center justify-between">
                    <Text class="text-[16px] font-semibold text-foreground">观影与外语成长报告</Text>
                    <TextButton label="刷新统计" onPress={refreshReport} />
                  </View>
                  <View class="flex-row" style={{ gap: 10 }}>
                    <View class="flex-1 bg-muted rounded-2xl" style={{ padding: 14, gap: 2 }}>
                      <Text class="text-[11px] text-muted-foreground">累计观影</Text>
                      <Text class="text-[20px] font-bold text-primary tabular-nums">{`${r.watch_hours}h`}</Text>
                    </View>
                    <View class="flex-1 bg-muted rounded-2xl" style={{ padding: 14, gap: 2 }}>
                      <Text class="text-[11px] text-muted-foreground">已稳固掌握</Text>
                      <Text class="text-[20px] font-bold text-foreground tabular-nums">{`${r.mastered_cards} / ${r.total_cards}`}</Text>
                    </View>
                    <View class="flex-1 bg-muted rounded-2xl" style={{ padding: 14, gap: 2 }}>
                      <Text class="text-[11px] text-muted-foreground">收藏 / 历史</Text>
                      <Text class="text-[20px] font-bold text-foreground tabular-nums">{`${r.favorites_count} / ${r.history_count}`}</Text>
                    </View>
                  </View>
                  <View style={{ gap: 8 }}>
                    <Text class="text-[13px] font-semibold text-foreground">近 28 天观影与学习热力图</Text>
                    <View class="flex-row flex-wrap" style={{ gap: 6 }}>
                      {r.heatmap_28d.map((cnt) => {
                        const alpha = cnt === 0 ? 0.1 : Math.min(1, 0.25 + (cnt / maxHeat) * 0.75);
                        return (
                          <View
                            style={{
                              width: 22,
                              height: 22,
                              borderRadius: 6,
                              backgroundColor: `rgba(56, 189, 248, ${alpha.toFixed(2)})`,
                            }}
                          />
                        );
                      })}
                    </View>
                  </View>
                  <View style={{ gap: 8 }}>
                    <Text class="text-[13px] font-semibold text-foreground">
                      {`🏅 观影与学习成就徽章墙（已解锁 ${computeAchievements(r).filter((b) => b.unlocked).length} / 12）`}
                    </Text>
                    <View class="flex-row flex-wrap" style={{ gap: 8 }}>
                      {computeAchievements(r).map((b) => (
                        <View
                          class={b.unlocked ? "bg-primary/15 rounded-2xl" : "bg-muted rounded-2xl"}
                          style={{ width: "31%", padding: 10, gap: 2, opacity: b.unlocked ? 1 : 0.48 }}
                        >
                          <Text class="text-[14px] font-semibold text-foreground">{`${b.icon} ${b.title}`}</Text>
                          <Text class="text-[11px] text-muted-foreground">{b.desc}</Text>
                        </View>
                      ))}
                    </View>
                  </View>
                  <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 8 }}>
                    <Text class="text-[13px] font-semibold text-foreground">离线零费用 AI 环境状态</Text>
                    <Text class="text-[12px] text-muted-foreground">
                      {`原生离线朗读(TTS)：${localAi().has_tts ? "✓ 已就绪" : "未检测到"}  ·  本地 Ollama：${localAi().has_ollama ? "✓ 已安装" : localAi().ollama_install}  ·  本地 Whisper：${localAi().has_whisper ? "✓ 已安装" : localAi().whisper_install}`}
                    </Text>
                  </View>
                  <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 8 }}>
                    <Text class="text-[13px] font-semibold text-foreground">一键导出到 Obsidian 知识库</Text>
                    <View class="flex-row items-center" style={{ gap: 8 }}>
                      <Input class={FIELD} accessibilityLabel="Obsidian Vault 目录" placeholder="填写本地 Obsidian Vault 文件夹路径" value={vaultDir()} onChange={(e) => vaultDir.set(e.value)} />
                      <TextButton kind="primary" label="导出报告" onPress={exportReportToObsidian} />
                    </View>
                  </View>
                </View>
              );
            })()
          ) : (
                    <View class="flex-row" style={{ marginTop: 8 }}>
                      <TextButton kind="primary" label="显示答案" onPress={() => flipped.set(true)} />
                    </View>
                  )}
                </View>
              );
            })()
          ) : mode() === "roleplay" ? (
            <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 12 }}>
              <View class="flex-row items-center justify-between">
                <View style={{ gap: 2 }}>
                  <Text class="text-[16px] font-semibold text-foreground">AI 每日情景口语陪练</Text>
                  <Text class="text-[12px] text-muted-foreground">
                    {rpWords().length > 0 ? `本次激活生词：${rpWords().join(" · ")}` : "自动使用日常情景对话，添加生词卡后将定向强化输出"}
                  </Text>
                </View>
                <TextButton kind="primary" label={rpBusy() ? "思考中…" : rpMsgs().length > 0 ? "重新开局" : "开始 3 分钟对话"} disabled={rpBusy()} onPress={() => void startRoleplay()} />
              </View>
              <View style={{ gap: 10 }}>
                {rpMsgs().map((m, i) => (
                  <View
                    class={m.role === "user" ? "bg-primary/15 rounded-2xl" : "bg-muted rounded-2xl"}
                    style={{ padding: 12, gap: 4 }}
                  >
                    <Text class="text-[11px] font-semibold text-muted-foreground">{m.role === "user" ? "你" : "AI 伙伴"}</Text>
                    <Text class="text-[14px] text-foreground" style={{ lineHeight: 22, userSelect: "text" }}>{m.content}</Text>
                    {m.translation ? <Text class="text-[12px] text-muted-foreground">{`译：${m.translation}`}</Text> : null}
                    {m.feedback ? <Text class="text-[12px] text-primary">{`点评：${m.feedback}`}</Text> : null}
                  </View>
                ))}
              </View>
              <View class="flex-row items-center" style={{ gap: 8 }}>
                <Input
                  class={FIELD}
                  accessibilityLabel="输入外语回复"
                  placeholder="试着用上面的生词回复一句外语…"
                  value={rpInput()}
                  onChange={(e) => rpInput.set(e.value)}
                  onSubmit={() => void sendRoleplay()}
                />
                <TextButton kind="primary" label="发送" disabled={rpBusy()} onPress={() => void sendRoleplay()} />
              </View>
            </View>
          ) : mode() === "quiz" ? (
            (() => {
              const q = quizQuestion();
              if (!q) {
                return (
                  <View class="items-center" style={{ ...glass("panel"), borderRadius: 24, padding: 36, gap: 8 }}>
                    <Text class="text-[16px] font-semibold text-foreground">至少需要 2 张生词卡片即可开启猜番/猜台词挑战</Text>
                    <Text class="text-[12px] text-muted-foreground">看番时在播放器「AI 学」点「挖卡」即可积累题库！</Text>
                  </View>
                );
              }
              return (
                <View style={{ ...glass("panel"), borderRadius: 24, padding: 24, gap: 14 }}>
                  <View class="flex-row items-center justify-between">
                    <Text class="text-[15px] font-semibold text-foreground">{`🎮 听声/看图猜台词 · 得分 ${quizScore()} · 连击 ${quizCombo()}x`}</Text>
                    <View class="flex-row" style={{ gap: 8 }}>
                      <TextButton label="🔊 听原声提示" onPress={() => api.nativeTtsSpeak(q.target.sentence || q.target.word)} />
                      <TextButton kind="primary" label="下一题 →" onPress={() => (quizIdx.update((i) => i + 1), quizPicked.set(""))} />
                    </View>
                  </View>
                  {q.target.screenshotPath ? (
                    <Image src={`file://${q.target.screenshotPath}`} style={{ width: "100%", height: 210, borderRadius: 16, objectFit: "cover" }} />
                  ) : null}
                  <Text class="text-[22px] font-bold text-primary">{q.target.word}</Text>
                  <Text class="text-[15px] text-foreground" style={{ lineHeight: 22 }}>{q.target.sentence || `出自：${q.target.animeTitle}`}</Text>
                  <View style={{ gap: 8 }}>
                    {q.options.map((opt) => (
                      <TextButton
                        kind={quizPicked() ? (opt === q.correct ? "primary" : quizPicked() === opt ? "danger" : undefined) : undefined}
                        label={opt}
                        onPress={() => answerQuiz(opt, q.correct)}
                      />
                    ))}
                  </View>
                </View>
              );
            })()
          ) : mode() === "report" ? (
            (() => {
              const r = report() ?? api.growthReport();
              const maxHeat = Math.max(1, ...r.heatmap_28d);
              return (
                <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 16 }}>
                  <View class="flex-row items-center justify-between">
                    <Text class="text-[16px] font-semibold text-foreground">观影与外语成长报告</Text>
                    <TextButton label="刷新统计" onPress={refreshReport} />
                  </View>
                  <View class="flex-row" style={{ gap: 10 }}>
                    <View class="flex-1 bg-muted rounded-2xl" style={{ padding: 14, gap: 2 }}>
                      <Text class="text-[11px] text-muted-foreground">累计观影</Text>
                      <Text class="text-[20px] font-bold text-primary tabular-nums">{`${r.watch_hours}h`}</Text>
                    </View>
                    <View class="flex-1 bg-muted rounded-2xl" style={{ padding: 14, gap: 2 }}>
                      <Text class="text-[11px] text-muted-foreground">已稳固掌握</Text>
                      <Text class="text-[20px] font-bold text-foreground tabular-nums">{`${r.mastered_cards} / ${r.total_cards}`}</Text>
                    </View>
                    <View class="flex-1 bg-muted rounded-2xl" style={{ padding: 14, gap: 2 }}>
                      <Text class="text-[11px] text-muted-foreground">收藏 / 历史</Text>
                      <Text class="text-[20px] font-bold text-foreground tabular-nums">{`${r.favorites_count} / ${r.history_count}`}</Text>
                    </View>
                  </View>
                  <View style={{ gap: 8 }}>
                    <Text class="text-[13px] font-semibold text-foreground">近 28 天观影与学习热力图</Text>
                    <View class="flex-row flex-wrap" style={{ gap: 6 }}>
                      {r.heatmap_28d.map((cnt) => {
                        const alpha = cnt === 0 ? 0.1 : Math.min(1, 0.25 + (cnt / maxHeat) * 0.75);
                        return (
                          <View
                            style={{
                              width: 22,
                              height: 22,
                              borderRadius: 6,
                              backgroundColor: `rgba(56, 189, 248, ${alpha.toFixed(2)})`,
                            }}
                          />
                        );
                      })}
                    </View>
                  </View>
                  <View style={{ gap: 8 }}>
                    <Text class="text-[13px] font-semibold text-foreground">
                      {`🏅 观影与学习成就徽章墙（已解锁 ${computeAchievements(r).filter((b) => b.unlocked).length} / 12）`}
                    </Text>
                    <View class="flex-row flex-wrap" style={{ gap: 8 }}>
                      {computeAchievements(r).map((b) => (
                        <View
                          class={b.unlocked ? "bg-primary/15 rounded-2xl" : "bg-muted rounded-2xl"}
                          style={{ width: "31%", padding: 10, gap: 2, opacity: b.unlocked ? 1 : 0.48 }}
                        >
                          <Text class="text-[14px] font-semibold text-foreground">{`${b.icon} ${b.title}`}</Text>
                          <Text class="text-[11px] text-muted-foreground">{b.desc}</Text>
                        </View>
                      ))}
                    </View>
                  </View>
                  <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 8 }}>
                    <Text class="text-[13px] font-semibold text-foreground">离线零费用 AI 环境状态</Text>
                    <Text class="text-[12px] text-muted-foreground">
                      {`原生离线朗读(TTS)：${localAi().has_tts ? "✓ 已就绪" : "未检测到"}  ·  本地 Ollama：${localAi().has_ollama ? "✓ 已安装" : localAi().ollama_install}  ·  本地 Whisper：${localAi().has_whisper ? "✓ 已安装" : localAi().whisper_install}`}
                    </Text>
                  </View>
                  <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 8 }}>
                    <Text class="text-[13px] font-semibold text-foreground">一键导出到 Obsidian 知识库</Text>
                    <View class="flex-row items-center" style={{ gap: 8 }}>
                      <Input class={FIELD} accessibilityLabel="Obsidian Vault 目录" placeholder="填写本地 Obsidian Vault 文件夹路径" value={vaultDir()} onChange={(e) => vaultDir.set(e.value)} />
                      <TextButton kind="primary" label="导出报告" onPress={exportReportToObsidian} />
                    </View>
                  </View>
                </View>
              );
            })()
          ) : (
            <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 12 }}>
              <Input class={FIELD} accessibilityLabel="搜索生词" placeholder="按词汇、台词、释义或番剧名筛选…" value={filter()} onChange={(e) => filter.set(e.value)} />
              <List style={{ height: Math.min(8, Math.max(1, filtered().length)) * 78 }} each={filtered()} keyExtractor={(c) => c.id} estimatedItemSize={76} contentStyle={{ gap: 8 }}>
                {(c) => (
                  <View class="flex-row items-center bg-muted rounded-2xl" style={{ padding: 12, gap: 12 }}>
                    <View class="flex-1" style={{ minWidth: 0, gap: 2 }}>
                      <View class="flex-row items-center" style={{ gap: 8 }}>
                        <Text class="text-[15px] font-semibold text-foreground">{c().word}</Text>
                        {c().reading ? <Text class="text-[12px] text-primary">{c().reading}</Text> : null}
                        {c().level ? <Text class="text-[11px] text-muted-foreground">{c().level}</Text> : null}
                      </View>
                      <Text class="text-[13px] text-foreground line-clamp-1">{c().meaning}</Text>
                      <Text class="text-[12px] text-muted-foreground line-clamp-1">{c().sentence}</Text>
                    </View>
                    {c().platform && c().itemId ? <TextButton label="原片" onPress={() => jumpToSource(untracked(c))} /> : null}
                    <TextButton label="删除" onPress={() => study.removeCard(c().id)} />
                  </View>
                )}
              </List>
            </View>
          )
        }
      </Scroll>
    </View>
  );
}
