import { Text, View, signal, untracked } from "nsh";
import { Input } from "nsh/base";
import { api, message } from "../bridge/engine";
import { glass } from "../ui/glass";
import { FIELD, Tabs, TextButton, type Choice } from "../ui/kit";

type Way = "css" | "xpath" | "json" | "regex";
const WAYS: Choice<Way>[] = [
  { value: "css", title: "CSS" },
  { value: "xpath", title: "XPath" },
  { value: "json", title: "JSON" },
  { value: "regex", title: "正则" },
];
const LIKE: Record<Way, string> = {
  css: "例：.video-list a@href",
  xpath: "例：//div[@class='list']//a",
  json: "例：$.list[*].vod_name",
  regex: "例：\"url\":\"([^\"]+)\"",
};

/** What an expression of a source rule finds on a page, asked of the engine that runs the rules. */
export function RuleDebugger() {
  const url = signal("");
  const way = signal<Way>("css");
  const expr = signal("");
  const busy = signal(false);
  const found = signal<string[] | null>(null);
  const error = signal("");

  async function run() {
    const to = untracked(url).trim();
    if (!to || untracked(busy)) return;
    busy.set(true);
    error.set("");
    found.set(null);
    try {
      const said = untracked(expr).trim();
      found.set(await api.ruleDebug(to, said ? `${untracked(way)}:${said}` : ""));
    } catch (e) {
      error.set(message(e));
    } finally {
      busy.set(false);
    }
  }

  return (
    <View style={{ ...glass("panel"), borderRadius: 20, padding: 16, gap: 10 }}>
      <Text class="text-[14px] font-semibold text-foreground">规则调试器</Text>
      <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>填网页或接口的地址和一条提取表达式，看它取到什么。</Text>
      <Input class={FIELD} style={{ flex: undefined }} accessibilityLabel="测试网址" placeholder="https://example.com/search?wd=海贼王" value={url()} onChange={(e) => url.set(e.value)} onSubmit={() => void run()} />
      <Tabs items={WAYS} value={way()} onChange={(v) => way.set(v)} />
      <View class="flex-row items-center gap-2">
        <Input class={FIELD} accessibilityLabel="提取表达式" placeholder={LIKE[way()]} value={expr()} onChange={(e) => expr.set(e.value)} onSubmit={() => void run()} />
        <TextButton kind="primary" label={busy() ? "正在测试" : "测试提取"} disabled={busy() || url().trim() === ""} onPress={() => void run()} />
      </View>
      {error() ? <Text class="text-[12px] text-destructive" style={{ lineHeight: 18 }}>{error()}</Text> : null}
      {found() ? (
        <View class="bg-muted" style={{ borderRadius: 12, padding: 12, gap: 6 }}>
          {found()!.length === 0 ? <Text class="text-[12px] text-muted-foreground">没有取到内容，换个表达式再试。</Text> : null}
          {() => (found() ?? []).slice(0, 12).map((line) => <Text class="text-[12px] text-foreground line-clamp-2" style={{ userSelect: "text" }}>{line}</Text>)}
        </View>
      ) : null}
    </View>
  );
}
