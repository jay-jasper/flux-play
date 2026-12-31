import { Text, View, effect, signal } from "nsh";
import { api, type Book } from "../bridge/engine";
import { anyPicked, askFilters, chosenIn, groupsIn } from "../stores/filters";
import { createPager, numbered, pagers } from "../stores/pager";
import { loadFont, openBook, readerFont } from "../stores/reader";
import { FilterButton } from "../ui/filters";
import { CardGrid, Header, IconButton, SearchBox } from "../ui/kit";
import { count } from "../utils/format";

const CATEGORIES = [
  { value: "", title: "推荐" },
  { value: "rank1", title: "男频榜" },
  { value: "rank0", title: "女频榜" },
  { value: "1", title: "男频书库" },
  { value: "0", title: "女频书库" },
];

const category = signal("");
const query = signal("");
// `find`, the words; or `feed`, the category and the chosen filters.
const lists = pagers<Book>((key) => {
  const [kind, what, chosen] = key.split("\n") as [string, string, string];
  return kind === "find"
    ? createPager<Book>(async () => ({ items: await api.findBook(what), next: null }), (b) => b.id)
    : numbered((page) => api.books(what, chosen, page), (b) => b.id);
});

export function NovelScreen() {
  loadFont().catch(() => undefined);
  const at = () => `fanqie\n${category()}`;
  const list = () => lists(query() ? `find\n${query()}` : `feed\n${category()}\n${chosenIn(at())}`);
  const filtered = () => !query() && anyPicked(at());
  effect(() => {
    const of = category();
    void askFilters(at(), () => api.filters("fanqie", of));
  });
  effect(() => list().start());
  return (
    <View class="flex-1">
      <Header
        title="番茄小说"
        channels={CATEGORIES}
        channel={category()}
        onChannel={(c) => category.set(c)}
        note={query() ? <Text class="text-[13px] text-foreground">按链接或书号打开</Text> : null}
        filters={!query() && groupsIn(at()).length > 0 ? <FilterButton at={at()} /> : null}
      >
        <SearchBox placeholder="粘贴番茄小说链接或书号" value={query()} memory="fanqie" onSubmit={(q) => query.set(q)} width={300} />
        <IconButton icon="refresh" label="刷新" onPress={() => list().reload()} />
      </Header>
      <CardGrid
        pager={list()}
        face={(b) => ({
          title: b.title,
          line: [b.author, b.word_count > 0 ? `${count(b.word_count)}字` : "", b.status].filter(Boolean).join(" · "),
          cover: b.cover_url,
          font: readerFont(),
        })}
        keyOf={(b) => b.id}
        stage={query() || filtered() ? undefined : "开始阅读"}
        ratio={3 / 4}
        min={170}
        empty={query() ? "没有找到这本书" : filtered() ? "没有符合这些筛选的书" : "这里暂时没有内容"}
        emptyDetail={query() ? "番茄网页不开放书名搜索，请粘贴书籍页的链接或书号。" : undefined}
        onOpen={(b) => void openBook(b)}
      />
    </View>
  );
}
