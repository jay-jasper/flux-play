import { Image, List, Text, View, signal, untracked, windowSize } from "nsh";
import { Input } from "nsh/base";
import { api, message, type GrowthReport, type StudyCard } from "../bridge/engine";
import { computeAchievements } from "../stores/achievements";
import { roleplayDialogue } from "../stores/ai";
import { save, saved, say } from "../stores/app";
import { openVideo } from "../stores/player";
import * as study from "../stores/study";
import { playClip, speak, speaking, stopVoice } from "../stores/voice";
import { AiError, VoiceInput } from "../components/AiHelp";
import { glass } from "../ui/glass";
import { Column, FIELD, Header, Icon, Tabs, TextButton, roomLeft, roomRight } from "../ui/kit";
import { screenKeys } from "../ui/keys";
import { fileUrl } from "../utils/format";
import { Sure } from "./settings/parts";

type Mode = "review" | "deck" | "roleplay" | "report" | "quiz";

interface ChatTurn {
  role: "user" | "assistant";
  content: string;
  translation?: string;
  feedback?: string;
}

const PANEL = () => ({ ...glass("panel"), borderRadius: 24, padding: 24, gap: 14 });

function Empty(p: { title: string; detail: string }) {
  return (
    <View class="items-center" style={{ ...glass("panel"), borderRadius: 24, padding: 40, gap: 10 }}>
      <Text class="text-[17px] font-semibold text-foreground">{p.title}</Text>
      <Text class="text-[13px] text-muted-foreground text-center" style={{ lineHeight: 20 }}>{p.detail}</Text>
    </View>
  );
}

function Stat(p: { title: string; value: string; accent?: boolean }) {
  return (
    <View class="flex-1" style={{ ...glass("panel"), borderRadius: 20, padding: 16, gap: 4 }}>
      <Text class="text-[12px] text-muted-foreground">{p.title}</Text>
      <Text class={`text-[24px] font-bold tabular-nums ${p.accent ? "text-primary" : "text-foreground"}`}>{p.value}</Text>
    </View>
  );
}

/** Hears a card: its line as it was spoken in the video, and read by the system. */
export function CardSound(p: { card: StudyCard }) {
  return (
    <View class="flex-row" style={{ gap: 8 }}>
      {speaking() ? <TextButton label="停止声音" shown="停止" onPress={stopVoice} /> : null}
      {p.card.audioPath ? <TextButton label="听原声" onPress={() => playClip(p.card.audioPath)} /> : null}
      <TextButton label="系统朗读" onPress={() => void speak(p.card.sentence || p.card.word, study.languageOf(p.card))} />
    </View>
  );
}

const CHOICES: [study.Known, string][] = [[0, "重来"], [3, "困难"], [4, "良好"], [5, "简单"]];
function judge(card: StudyCard, known: study.Known) {
  stopVoice();
  study.reviewCard(card.id, known);
}

/** How well it was known, and when it comes again for each answer. */
export function Answers(p: { card: StudyCard; onDone: () => void }) {
  return (
    <View class="flex-row flex-wrap" style={{ gap: 8, marginTop: 10 }}>
      {CHOICES.map(([known, title]) => (
        <TextButton
          kind={known === 4 ? "primary" : undefined}
          label={title}
          shown={`${title}（${study.comesBack(p.card, known)}）`}
          onPress={() => {
            judge(p.card, known);
            p.onDone();
          }}
        />
      ))}
    </View>
  );
}

function shuffled<T>(all: T[]): T[] {
  const out = [...all];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [out[i], out[j]] = [out[j]!, out[i]!];
  }
  return out;
}

interface Question {
  card: StudyCard;
  options: string[];
}
/** A word and what it may mean, one of them right. */
function question(before?: string): Question | null {
  const all = shuffled(untracked(study.cards).filter((c) => c.meaning));
  const card = all.find((c) => c.id !== before) ?? all[0];
  const others = [...new Set(all.map((c) => c.meaning))].filter((m) => m !== card?.meaning).slice(0, 3);
  return card && others.length > 0 ? { card, options: shuffled([card.meaning, ...others]) } : null;
}

/** The cards that are due, a talk with the AI, a small game, what was learned, and all the cards. */
export function StudyScreen() {
  const mode = signal<Mode>("review");
  const flipped = signal(false);
  const filter = signal("");
  const rpMsgs = signal<ChatTurn[]>([]);
  const rpInput = signal("");
  const rpBusy = signal(false);
  const rpError = signal("");
  /** What was said and not typed is answered aloud. */
  let spoken = false;
  const report = signal<GrowthReport | null>(null);
  const vaultDir = signal(saved("obsidian_vault_dir") || "");
  const asked = signal<Question | null>(null);
  const score = signal(0);
  const combo = signal(0);
  const picked = signal("");

  function next() {
    stopVoice();
    asked.set(question(untracked(asked)?.card.id));
    picked.set("");
  }

  function answer(option: string) {
    const q = untracked(asked);
    if (!q || untracked(picked)) return;
    picked.set(option);
    if (option !== q.card.meaning) return combo.set(0);
    score.update((s) => s + 10 + untracked(combo) * 2);
    combo.update((c) => c + 1);
  }

  function refreshReport() {
    try {
      report.set(api.growthReport(study.today(), -new Date().getTimezoneOffset()));
    } catch (e) {
      say(message(e));
    }
  }

  function exportReport() {
    const r = untracked(report);
    const vault = untracked(vaultDir).trim();
    if (!r) return;
    if (!vault) return say("请先填写 Obsidian 笔记库的文件夹");
    const text = [
      "# FluxPlay 观影与外语学习报告",
      "",
      `- 看过的进度合计：**${r.watch_hours} 小时**（${r.history_count} 条记录，收藏 ${r.favorites_count} 部）`,
      `- 连续学习：**${r.streak} 天**（今天复习 ${r.today_count} 词）`,
      `- 已经记牢：**${r.mastered_cards} / ${r.total_cards}** 张`,
      "",
      "## 常看的平台",
      ...r.top_platforms.map((p) => `- ${p.name}：${p.count} 部`),
    ].join("\n");
    try {
      const file = api.exportObsidianNote(vault, "观影与学习成长报告", text);
      save("obsidian_vault_dir", vault);
      say(`已写入 ${file}`);
    } catch (e) {
      say(message(e));
    }
  }

  const rpWords = () => study.cards().slice(0, 5).map((c) => c.word);
  /** Without an answer all is as it was, the sentence too. */
  async function talk(history: ChatTurn[], text = "") {
    const before = untracked(rpMsgs);
    const aloud = spoken;
    spoken = false;
    rpMsgs.set(history);
    rpInput.set("");
    rpError.set("");
    rpBusy.set(true);
    try {
      const res = await roleplayDialogue(untracked(rpWords), history.map((m) => ({ role: m.role, content: m.content })));
      rpMsgs.set([...history, { role: "assistant", content: res.reply, translation: res.translation, feedback: res.feedback }]);
      if (aloud) void speak(res.reply);
    } catch (e) {
      rpMsgs.set(before);
      if (!untracked(rpInput)) rpInput.set(text);
      rpError.set(`AI 没有回答：${message(e)}`);
    } finally {
      rpBusy.set(false);
    }
  }
  function sendTalk() {
    const text = untracked(rpInput).trim();
    if (!text || untracked(rpBusy)) return;
    void talk([...untracked(rpMsgs), { role: "user", content: text }], text);
  }

  const width = () => Math.min(920, windowSize().width - roomLeft() - roomRight());
  const due = () => study.dueCards();
  screenKeys(() => {
    const card = due()[0];
    if (mode() !== "review" || !card) return {};
    const answers = CHOICES.map(([known], i) => [String(i + 1), () => (judge(card, known), flipped.set(false))]);
    return { space: () => flipped.set(true), ...(flipped() ? Object.fromEntries(answers) : {}) };
  });
  const filtered = () => {
    const q = filter().trim().toLowerCase();
    return q ? study.cards().filter((c) => [c.word, c.sentence, c.meaning, c.animeTitle].some((t) => t.toLowerCase().includes(q))) : study.cards();
  };

  function jumpToSource(card: StudyCard) {
    if (!card.platform || !card.itemId) return;
    openVideo(
      [{ id: card.itemId, platform: card.platform, title: card.animeTitle || card.word, author: "", author_id: "", cover_url: "", duration_secs: 0, like_count: 0, comment_count: 0, tags: [], episode_count: null }],
      0,
      { episode: card.episodeId, seconds: card.atSeconds ?? 0 },
    );
  }

  const review = () => {
    const card = due()[0];
    if (!card) return <Empty title="现在没有要复习的卡片" detail="看视频时点控制栏里的学士帽（AI 学习），点一句台词就能做成卡片。到了复习时间，卡片会自己出现在这里。" />;
    return (
      <View style={PANEL()}>
        <View class="flex-row items-center justify-between">
          <Text class="text-[12px] text-muted-foreground">{`${card.animeTitle || "生词卡片"}${card.level ? ` · ${card.level}` : ""}`}</Text>
          {card.platform && card.itemId ? <TextButton label="回看原片" onPress={() => jumpToSource(card)} /> : null}
        </View>
        {card.screenshotPath ? <Image src={fileUrl(card.screenshotPath)} style={{ width: "100%", height: 260, borderRadius: 16, objectFit: "cover" }} /> : null}
        <View class="flex-row items-center justify-between">
          <Text class="text-[26px] font-bold text-foreground">{card.word}</Text>
          <CardSound card={card} />
        </View>
        <Text class="text-[16px] text-foreground" style={{ lineHeight: 24 }}>{card.sentence}</Text>
        {flipped() ? (
          <View class="border-t border-border" style={{ paddingTop: 14, gap: 8 }}>
            {card.reading ? <Text class="text-[15px] text-primary font-semibold">{card.reading}</Text> : null}
            <Text class="text-[18px] font-semibold text-foreground">{card.meaning}</Text>
            <Text class="text-[14px] text-muted-foreground" style={{ lineHeight: 22 }}>{card.translation}</Text>
            {card.grammar ? <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>{`语法：${card.grammar}`}</Text> : null}
            <Answers card={card} onDone={() => flipped.set(false)} />
            <Text class="text-[12px] text-muted-foreground">也可以按 1 到 4</Text>
          </View>
        ) : (
          <View class="flex-row items-center" style={{ marginTop: 8, gap: 12 }}>
            <TextButton kind="primary" label="显示答案" onPress={() => flipped.set(true)} />
            <Text class="text-[12px] text-muted-foreground">也可以按空格</Text>
          </View>
        )}
      </View>
    );
  };

  const roleplay = () => (
    <View style={PANEL()}>
      <View class="flex-row items-center justify-between" style={{ gap: 12 }}>
        <View class="flex-1" style={{ gap: 2 }}>
          <Text class="text-[16px] font-semibold text-foreground">AI 情景对话</Text>
          <Text class="text-[12px] text-muted-foreground">{rpWords().length > 0 ? `会用到的生词：${rpWords().join(" · ")}` : "还没有生词卡，先聊日常话题"}</Text>
        </View>
        <TextButton kind="primary" label={rpBusy() ? "正在想" : rpMsgs().length > 0 ? "重新开始" : "开始对话"} disabled={rpBusy()} onPress={() => void talk([])} />
      </View>
      <View style={{ gap: 10 }}>
        {rpMsgs().map((m) => (
          <View class={m.role === "user" ? "bg-primary/15 rounded-2xl" : "bg-muted rounded-2xl"} style={{ padding: 12, gap: 4 }}>
            <View class="flex-row items-center justify-between">
              <Text class="text-[11px] font-semibold text-muted-foreground">{m.role === "user" ? "你" : "AI 伙伴"}</Text>
              {m.role === "assistant" ? <TextButton label={speaking() === m.content ? "停止朗读" : "朗读"} onPress={() => (untracked(speaking) === m.content ? stopVoice() : void speak(m.content))} /> : null}
            </View>
            <Text class="text-[14px] text-foreground" style={{ lineHeight: 22, userSelect: "text" }}>{m.content}</Text>
            {m.translation ? <Text class="text-[12px] text-muted-foreground">{`译：${m.translation}`}</Text> : null}
            {m.feedback ? <Text class="text-[12px] text-primary">{`点评：${m.feedback}`}</Text> : null}
          </View>
        ))}
      </View>
      {rpError() ? <AiError text={rpError()} /> : null}
      <View class="flex-row items-center" style={{ gap: 8 }}>
        <VoiceInput
          disabled={rpBusy()}
          onText={(text) => {
            spoken = true;
            rpInput.update((was) => [was.trim(), text].filter(Boolean).join(" "));
          }}
        />
        <Input class={FIELD} accessibilityLabel="输入外语回复" placeholder="用上面的生词回一句…" value={rpInput()} onChange={(e) => rpInput.set(e.value)} onSubmit={sendTalk} />
        <TextButton kind="primary" label="发送" disabled={rpBusy()} onPress={sendTalk} />
      </View>
    </View>
  );

  const quiz = () => {
    const q = asked();
    if (!q) return <Empty title="至少要有 2 张意思不同的生词卡" detail="看视频时点控制栏里的学士帽（AI 学习）多攒几张，再回来玩。" />;
    return (
      <View style={PANEL()}>
        <View class="flex-row items-center justify-between">
          <Text class="text-[15px] font-semibold text-foreground tabular-nums">{`得分 ${score()} · 连对 ${combo()}`}</Text>
          <TextButton kind="primary" label="下一题" onPress={next} />
        </View>
        {q.card.screenshotPath ? <Image src={fileUrl(q.card.screenshotPath)} style={{ width: "100%", height: 210, borderRadius: 16, objectFit: "cover" }} /> : null}
        <View class="flex-row items-center justify-between">
          <Text class="text-[22px] font-bold text-primary">{q.card.word}</Text>
          <CardSound card={q.card} />
        </View>
        <Text class="text-[15px] text-foreground" style={{ lineHeight: 22 }}>{q.card.sentence || `出自：${q.card.animeTitle}`}</Text>
        <View style={{ gap: 8 }}>
          {q.options.map((option) => (
            <TextButton
              icon={picked() && option === q.card.meaning ? "check" : undefined}
              kind={picked() ? (option === q.card.meaning ? "primary" : picked() === option ? "danger" : undefined) : undefined}
              label={option}
              onPress={() => answer(option)}
            />
          ))}
        </View>
      </View>
    );
  };

  const growth = () => {
    const r = report();
    if (!r) return <Empty title="报告没能生成" detail="切换到别的页再回来试一次。" />;
    const most = Math.max(1, ...r.heatmap_28d);
    const badges = computeAchievements(r);
    const tools = api.detectLocalAi();
    return (
      <View style={PANEL()}>
        <View class="flex-row" style={{ gap: 10 }}>
          {([["看过的进度合计", `${r.watch_hours} 小时`], ["已经记牢", `${r.mastered_cards} / ${r.total_cards}`], ["收藏 / 历史", `${r.favorites_count} / ${r.history_count}`]] as const).map(([title, value]) => (
            <View class="flex-1 bg-muted rounded-2xl" style={{ padding: 14, gap: 2 }}>
              <Text class="text-[11px] text-muted-foreground">{title}</Text>
              <Text class="text-[20px] font-bold text-foreground tabular-nums">{value}</Text>
            </View>
          ))}
        </View>
        <View style={{ gap: 8 }}>
          <Text class="text-[13px] font-semibold text-foreground">最近 28 天看过的和新做的卡片</Text>
          <View class="flex-row flex-wrap" style={{ gap: 6 }}>
            {r.heatmap_28d.map((n) => (
              <View style={{ width: 22, height: 22, borderRadius: 6, backgroundColor: `rgba(56, 189, 248, ${(n === 0 ? 0.1 : Math.min(1, 0.25 + (n / most) * 0.75)).toFixed(2)})` }} />
            ))}
          </View>
        </View>
        <View style={{ gap: 8 }}>
          <Text class="text-[13px] font-semibold text-foreground">{`徽章（${badges.filter((b) => b.unlocked).length} / ${badges.length}）`}</Text>
          <View class="flex-row flex-wrap" style={{ gap: 8 }}>
            {badges.map((b) => (
              <View class={b.unlocked ? "bg-primary/15 rounded-2xl" : "bg-muted rounded-2xl"} style={{ width: "31%", padding: 10, gap: 2, opacity: b.unlocked ? 1 : 0.48 }}>
                <View class="flex-row items-center" style={{ gap: 6 }}><Icon name={b.icon} size={16} tone={b.unlocked ? "accent" : "muted"} /><Text class="text-[14px] font-semibold text-foreground">{b.title}</Text></View>
                <Text class="text-[11px] text-muted-foreground">{b.desc}</Text>
              </View>
            ))}
          </View>
        </View>
        <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 8 }}>
          <Text class="text-[13px] font-semibold text-foreground">这台电脑上可以离线用的</Text>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18, userSelect: "text" }}>
            {`系统朗读：${tools.has_tts ? "可以用" : "没有找到"}\nOllama：${tools.has_ollama ? "已安装" : `没有安装（${tools.ollama_install}）`}\nwhisper.cpp：${tools.has_whisper ? "已安装，要自己先启动它的服务" : `没有安装（${tools.whisper_install}）`}`}
          </Text>
        </View>
        <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 8 }}>
          <Text class="text-[13px] font-semibold text-foreground">写入 Obsidian</Text>
          <View class="flex-row items-center" style={{ gap: 8 }}>
            <Input class={FIELD} accessibilityLabel="Obsidian 笔记库文件夹" placeholder="笔记库文件夹的完整路径" value={vaultDir()} onChange={(e) => vaultDir.set(e.value)} />
            <TextButton kind="primary" label="写入报告" onPress={exportReport} />
          </View>
        </View>
      </View>
    );
  };

  const deck = () => (
    <View style={PANEL()}>
      <View class="flex-row items-center" style={{ gap: 8 }}>
        <Input class={FIELD} accessibilityLabel="搜索生词" placeholder="搜单词、台词、意思或片名…" value={filter()} onChange={(e) => filter.set(e.value)} />
        <TextButton label={study.ankiBusy() ? "正在同步" : "同步到 Anki"} disabled={study.ankiBusy()} onPress={() => void study.syncAllToAnki()} />
        <TextButton label="导出 TSV" onPress={() => void study.exportCardsTsv()} />
      </View>
      <List style={{ height: Math.min(8, Math.max(1, filtered().length)) * 78 }} each={filtered()} keyExtractor={(c) => c.id} estimatedItemSize={76} contentStyle={{ gap: 8 }} empty={() => <Text class="text-[13px] text-muted-foreground text-center" style={{ paddingVertical: 28 }}>{filter().trim() ? "没有找到这样的生词" : "还没有生词卡。看视频时点控制栏里的学士帽（AI 学习）就能做"}</Text>}>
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
            <Sure label={`删除 ${c().word}`} shown="删除" confirm="确认删除" onPress={() => study.removeCard(untracked(c).id)} />
          </View>
        )}
      </List>
    </View>
  );

  return (
    <View class="flex-1 items-center" style={{ paddingLeft: roomLeft(), paddingRight: roomRight() }}>
      <Header title="AI 外语学习中心" />
      <Column width={width()}>
        <View class="flex-row" style={{ gap: 12 }}>
          <Stat accent title="连续学习" value={`${study.studyLog().streak} 天`} />
          <Stat title="今天复习" value={`${study.studyLog().todayCount} 词`} />
          <Stat title="待复习 / 全部" value={`${due().length} / ${study.cards().length}`} />
        </View>
        <Tabs<Mode>
          items={[
            { value: "review", title: due().length > 0 ? `复习 ${due().length}` : "复习", icon: "cap" },
            { value: "roleplay", title: "情景对话" },
            { value: "quiz", title: "选词义", icon: "gamepad" },
            { value: "report", title: "成长报告", icon: "chart" },
            { value: "deck", title: `全部生词 ${study.cards().length}`, icon: "book" },
          ]}
          value={mode()}
          onChange={(v) => {
            stopVoice();
            flipped.set(false);
            if (v === "report") refreshReport();
            if (v === "quiz") next();
            mode.set(v);
          }}
        />
        {() => ({ review, roleplay, quiz, report: growth, deck })[mode()]()}
      </Column>
    </View>
  );
}
