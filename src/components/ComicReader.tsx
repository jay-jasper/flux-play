import { Image, Scroll, Text, View, signal, untracked } from "nsh";
import { FileDialog } from "nsh/desktop";
import { api, message } from "../bridge/engine";
import { say } from "../stores/app";
import { aurora, glass } from "../ui/glass";
import { EDGE, LIGHTS, IconButton, Tabs, TextButton } from "../ui/kit";

export const comicTitle = signal("");
export const comicImages = signal<string[]>([]);
const comicMode = signal<"strip" | "manga">("strip");
const comicPage = signal(0);

export async function openComicFolder() {
  try {
    const dir = await FileDialog.openFolder({ title: "选择漫画 / 图集文件夹", buttonLabel: "打开阅读" });
    if (!dir) return;
    const imgs = api.listComicImages(dir);
    if (!imgs.length) return say("该文件夹内没有找到图片文件（jpg/png/webp/avif）");
    comicTitle.set(dir.slice(dir.lastIndexOf("/") + 1) || "本地漫画");
    comicImages.set(imgs);
    comicPage.set(0);
  } catch (e) {
    say(message(e));
  }
}

export function closeComic() {
  comicImages.set([]);
  comicTitle.set("");
  comicPage.set(0);
}

/** Local Comic & Manga Reader: supports Webtoon vertical strip mode & Japanese RTL page-flip mode. */
export function ComicReader() {
  const imgs = () => comicImages();
  const total = () => imgs().length;
  const stepPage = (delta: number) => {
    const next = Math.max(0, Math.min(total() - 1, untracked(comicPage) + delta));
    comicPage.set(next);
  };

  return (
    <View style={{ ...aurora(), position: "absolute", top: 0, left: 0, right: 0, bottom: 0, zIndex: 85 }}>
      <View desktop={{ windowDrag: true }} class="flex-row items-center gap-2" style={{ height: 64, paddingLeft: LIGHTS, paddingRight: EDGE }}>
        <IconButton icon="back" label="退出漫画" onPress={closeComic} />
        <Text class="flex-1 text-[14px] font-semibold text-foreground line-clamp-1">{`${comicTitle()}（共 ${total()} 页）`}</Text>
        <Tabs
          items={[
            { value: "strip", title: "韩漫条漫竖滑" },
            { value: "manga", title: "日漫单页翻页" },
          ]}
          value={comicMode()}
          onChange={(v) => comicMode.set(v as "strip" | "manga")}
        />
      </View>

      {() =>
        comicMode() === "strip" ? (
          <Scroll class="flex-1" contentStyle={{ alignItems: "center", paddingHorizontal: 16, paddingBottom: 48, gap: 4 }}>
            {imgs().map((path) => (
              <Image
                src={`file://${path}`}
                style={{ width: 820, maxWidth: "100%", height: 1120, objectFit: "contain", borderRadius: 4 }}
              />
            ))}
          </Scroll>
        ) : (
          <View class="flex-1 items-center justify-center" style={{ paddingHorizontal: 24, paddingBottom: 24, gap: 12 }}>
            <View style={{ ...glass("sheet"), flex: 1, width: "100%", maxWidth: 920, borderRadius: 20, overflow: "hidden", alignItems: "center", justifyContent: "center" }}>
              {imgs()[comicPage()] ? (
                <Image
                  src={`file://${imgs()[comicPage()]!}`}
                  style={{ width: "100%", height: "100%", objectFit: "contain" }}
                />
              ) : null}
            </View>
            <View class="flex-row items-center" style={{ gap: 12 }}>
              <TextButton label="← 下一页 (日漫左翻)" disabled={comicPage() >= total() - 1} onPress={() => stepPage(1)} />
              <Text class="text-[13px] text-muted-foreground tabular-nums">{`第 ${comicPage() + 1} / ${total()} 页`}</Text>
              <TextButton label="上一页 (日漫右翻) →" disabled={comicPage() <= 0} onPress={() => stepPage(-1)} />
            </View>
          </View>
        )
      }
    </View>
  );
}
