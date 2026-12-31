import { Image, List, Scroll, Text, View, signal, untracked, windowSize } from "nsh";
import { Button, Input } from "nsh/base";
import { message } from "../bridge/engine";
import { roleplayDialogue } from "../stores/ai";
import { say } from "../stores/app";
import { openVideo } from "../stores/player";
import * as study from "../stores/study";
import { glass } from "../ui/glass";
import { BOTTOM, FIELD, Header, Tabs, TextButton, roomLeft, roomRight, underHeader } from "../ui/kit";

type Mode = "review" | "deck" | "roleplay";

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
              { value: "roleplay", title: "AI 口语情景陪练" },
              { value: "deck", title: `全部生词 (${study.cards().length})` },
            ]}
            value={mode()}
            onChange={(v) => {
              mode.set(v as Mode);
              flipped.set(false);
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
                  <Text class="text-[26px] font-bold text-foreground">{card.word}</Text>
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
