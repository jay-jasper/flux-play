import { List, Scroll, Text, View, cleanup, signal, untracked } from "nsh";
import { Button } from "nsh/base";
import { api } from "../bridge/engine";
import { say } from "../stores/app";
import { isFavorite, toggleFavorite } from "../stores/library";
import { signIn, signedIn } from "../stores/accounts";
import * as reader from "../stores/reader";
import { aurora, glass, lit, unlit } from "../ui/glass";
import { EDGE, GUTTER, LIGHTS, IconButton, Loading, Notice, TextButton } from "../ui/kit";

function Chapters() {
  return (
    <View style={{ ...glass("panel"), width: 270, borderRadius: 24, overflow: "hidden" }}>
      <Text class="text-[12px] text-muted-foreground" style={{ paddingHorizontal: 16, paddingVertical: 12 }}>
        {`共 ${reader.chapters().length} 章`}
      </Text>
      <List
        class="flex-1"
        each={reader.chapters()}
        keyExtractor={(c) => c.id}
        estimatedItemSize={36}
        initialScrollIndex={Math.max(0, reader.chapters().findIndex((c) => c.id === reader.chapterId()) - 3)}
        contentStyle={{ paddingHorizontal: 8, paddingBottom: 16 }}
      >
        {(c) => (
          <Button
            accessibilityLabel={c().title}
            selected={c().id === reader.chapterId()}
            onPress={() => void reader.openChapter(c().id)}
            class={`flex-row items-center gap-2 rounded-xl px-3 ${c().id === reader.chapterId() ? "" : "hover:bg-muted"}`}
            style={{ height: 36, ...(c().id === reader.chapterId() ? lit() : unlit) }}
          >
            <Text
              class={`flex-1 text-[13px] line-clamp-1 ${
                c().id === reader.chapterId() ? "text-primary font-semibold" : c().is_free ? "text-foreground" : "text-muted-foreground"
              }`}
              style={{ fontFamily: reader.readerFont() }}
            >
              {c().title}
            </Text>
            {c().is_free ? null : <Text class="text-[11px] text-muted-foreground">试读</Text>}
          </Button>
        )}
      </List>
    </View>
  );
}

const dramaOn = signal(false);
const speakingIdx = signal(-1);
let dramaTimer: ReturnType<typeof setTimeout> | undefined;

function stopDrama() {
  dramaOn.set(false);
  speakingIdx.set(-1);
  if (dramaTimer) {
    clearTimeout(dramaTimer);
    dramaTimer = undefined;
  }
}

function speakNextParagraph(idx: number) {
  if (!untracked(dramaOn)) return;
  const c = untracked(reader.content);
  if (!c || idx >= c.paragraphs.length) {
    reader.stepChapter(1);
    dramaTimer = setTimeout(() => speakNextParagraph(0), 2200);
    return;
  }
  const line = c.paragraphs[idx]!.trim();
  if (!line) return speakNextParagraph(idx + 1);
  speakingIdx.set(idx);
  const isDialogue = /^[“「『"]/.test(line) || line.includes("说道") || line.includes("问道");
  api.nativeTtsSpeak(line, isDialogue ? "zh" : "");
  const estMs = Math.max(1800, Math.min(12000, line.length * 220));
  dramaTimer = setTimeout(() => speakNextParagraph(idx + 1), estMs);
}

function toggleDrama() {
  if (untracked(dramaOn)) {
    stopDrama();
    say("已停止有声广播剧朗读");
  } else {
    dramaOn.set(true);
    say("🎭 已开启有声广播剧模式（自动区分旁白与对话朗读并翻页）");
    speakNextParagraph(Math.max(0, untracked(speakingIdx)));
  }
}

function Page() {
  const c = () => reader.content()!;
  return (
    <Scroll class="flex-1" style={{ ...glass("sheet"), borderRadius: 24 }} contentStyle={{ alignItems: "center", paddingHorizontal: 32, paddingTop: 32, paddingBottom: 64 }}>
      <View style={{ width: "100%", maxWidth: 680, gap: reader.fontSize() * 0.9 }}>
        <Text
          class="text-foreground font-semibold"
          style={{ fontSize: reader.fontSize() + 7, lineHeight: (reader.fontSize() + 7) * 1.4, fontFamily: reader.readerFont(), marginBottom: 8 }}
        >
          {c().title}
        </Text>
        {c().paragraphs.map((line, i) => (
          <Text
            class={speakingIdx() === i ? "text-primary font-medium" : "text-foreground"}
            style={{ fontSize: reader.fontSize(), lineHeight: Math.round(reader.fontSize() * 1.85), fontFamily: reader.readerFont(), userSelect: "text" }}
          >
            {`　　${line}`}
          </Text>
        ))}
        {c().is_preview ? (
          <View class="bg-muted rounded-md" style={{ padding: 16 }}>
            <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>
              {signedIn("fanqie") ? "这一章网页上只开放开头，完整内容要在番茄小说 App 里读。" : "这一章网页上只开放开头。会员登录后可能看到全文，否则要在番茄小说 App 里读。"}
            </Text>
            {signedIn("fanqie") ? null : <View class="flex-row" style={{ marginTop: 12 }}><TextButton label="登录番茄小说" onPress={() => void signIn("fanqie")} /></View>}
          </View>
        ) : null}
        <View class="flex-row justify-between" style={{ marginTop: 20 }}>
          <TextButton label="上一章" onPress={() => reader.stepChapter(-1)} />
          <TextButton kind="primary" label="下一章" onPress={() => reader.stepChapter(1)} />
        </View>
      </View>
    </Scroll>
  );
}

/** Covers the window while a novel is open. */
export function Reader() {
  cleanup(stopDrama);
  const saved = () => isFavorite("fanqie", reader.book()?.id ?? "");
  return (
    <View style={{ ...aurora(), position: "absolute", top: 0, left: 0, right: 0, bottom: 0 }}>
      <View desktop={{ windowDrag: true }} class="flex-row items-center gap-1" style={{ height: 72, paddingLeft: LIGHTS, paddingRight: EDGE }}>
        <IconButton icon="back" label="返回书架" onPress={() => { stopDrama(); reader.closeBook(); }} />
        <IconButton
          icon="list"
          label={reader.chaptersOpen() ? "收起目录" : "展开目录"}
          tone={reader.chaptersOpen() ? "accent" : "text"}
          onPress={() => reader.chaptersOpen.update((o) => !o)}
        />
        <Text
          class="flex-1 text-[14px] font-medium text-foreground line-clamp-1"
          style={{ marginLeft: 8, fontFamily: reader.readerFont() }}
        >
          {reader.book()?.title ?? ""}
        </Text>
        <TextButton kind={dramaOn() ? "primary" : undefined} label={dramaOn() ? "⏹ 停止广播剧" : "🎭 有声广播剧"} onPress={toggleDrama} />
        <TextButton label="A−" onPress={() => reader.resizeText(-1)} />
        <Text class="text-[13px] text-muted-foreground text-center" style={{ width: 28 }}>
          {String(reader.fontSize())}
        </Text>
        <TextButton label="A+" onPress={() => reader.resizeText(1)} />
        <IconButton
          icon={saved() ? "heart-filled" : "heart"}
          label={saved() ? "取消收藏" : "收藏"}
          tone={saved() ? "accent" : "text"}
          onPress={() => {
            const b = reader.book();
            if (b)
              toggleFavorite({ category: "book", platform: "fanqie", item_id: b.id, title: b.title, author: b.author, cover_url: b.cover_url });
          }}
        />
      </View>
      <View class="flex-1 flex-row" style={{ minHeight: 0, gap: GUTTER, paddingHorizontal: EDGE, paddingBottom: EDGE }}>
        {reader.chaptersOpen() && reader.chapters().length > 0 ? <Chapters /> : null}
        {reader.reading() ? (
          <View class="flex-1">
            <Loading />
          </View>
        ) : reader.readerError() ? (
          <View class="flex-1">
            <Notice
              title="这一章没能打开"
              detail={reader.readerError()}
              action="重试"
              onAction={() => {
                const id = reader.chapterId();
                const b = reader.book();
                if (id) void reader.openChapter(id);
                else if (b) void reader.openBook(b);
              }}
            />
          </View>
        ) : reader.content() ? (
          <Page />
        ) : null}
      </View>
    </View>
  );
}
