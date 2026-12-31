import { List, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import type { SourceRule } from "../bridge/engine";
import * as store from "../stores/rules";
import { SITES, chosenSites, toggleSite } from "../stores/sites";
import { FIELD, Icon, IconButton, Spinner, TextButton } from "../ui/kit";

// The parts in which the sources of anime are chosen: the settings and 我的片源 both show them.

const LINE = { minHeight: 56, paddingVertical: 8, gap: 8 };

/** The licensed sites, each added to every anime or taken away. */
export function SiteChoices() {
  return (
    <View>
      {SITES.map((s, i) => {
        const on = () => chosenSites().includes(s.id);
        return (
          <View class={`flex-row items-center ${i > 0 ? "border-t border-border" : ""}`} style={LINE}>
            <View class="flex-1" style={{ minWidth: 0, gap: 2 }}>
              <Text class="text-[14px] text-foreground line-clamp-1">{s.name}</Text>
              <Text class="text-[12px] text-muted-foreground line-clamp-1">{s.note}</Text>
            </View>
            {on() ? <Text class="text-[12px] text-primary">已添加</Text> : null}
            <TextButton label={`${on() ? "移除" : "添加"}${s.name}`} shown={on() ? "移除" : "添加"} onPress={() => toggleSite(s.id)} />
          </View>
        );
      })}
    </View>
  );
}

const ROW = 44;

/** What was found at the address, to choose from. */
function Found(p: { onAdded?: () => void }) {
  const all = () => store.found()?.entries ?? [];
  const count = () => store.chosen().length;
  return (
    <View style={{ gap: 8 }}>
      <View class="flex-row items-center" style={{ gap: 8 }}>
        <Text class="flex-1 text-[13px] text-foreground">
          {`${all().length > 0 ? `找到 ${all().length} 个${[...new Set(all().map((e) => store.FORMATS[e.format]))].join("、")} ` : ""}${store.foundSites().length > 0 ? `${store.foundSites().length} 个正版网站会一起添加` : ""}${store.found()?.skipped ? `，另有 ${store.found()!.skipped} 个用不了` : ""}`}
        </Text>
        <TextButton label="全选" disabled={count() === all().length} onPress={store.chooseAll} />
        <TextButton label="全不选" disabled={count() === 0} onPress={store.chooseNone} />
      </View>
      <View class="bg-muted" style={{ height: Math.min(6.5, all().length) * ROW + 8, borderRadius: 16, overflow: "hidden" }}>
        <List testID="found-rules" class="flex-1" each={all()} keyExtractor={(e) => e.name} estimatedItemSize={ROW} contentStyle={{ padding: 4 }}>
          {(e) => {
            const on = () => store.chosen().includes(e().name);
            return (
              <Button
                accessibilityLabel={`${on() ? "不选" : "选择"}${e().name}`}
                selected={on()}
                onPress={() => store.choose(e().name)}
                class="flex-row items-center rounded-xl hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
                style={{ height: ROW, paddingHorizontal: 12, gap: 12 }}
              >
                <View class={`items-center justify-center rounded-md border ${on() ? "bg-primary border-primary" : "border-muted-foreground"}`} style={{ width: 18, height: 18 }}>
                  {on() ? <Text class="text-[12px] font-bold text-primary-foreground">✓</Text> : null}
                </View>
                <Text class="text-[13px] text-foreground line-clamp-1" style={{ flexShrink: 1 }}>{e().name}</Text>
                <Text class="flex-1 text-[12px] text-muted-foreground line-clamp-1">{host(e().site)}</Text>
                {e().had ? <Text class="text-[12px] text-muted-foreground">已有，会更新</Text> : null}
              </Button>
            );
          }}
        </List>
      </View>
      <View class="flex-row justify-end" style={{ gap: 8 }}>
        <TextButton label="取消" onPress={store.dropFound} />
        <TextButton kind="primary" label={count() > 0 ? `添加选中的 ${count()} 个` : "添加选中的"} disabled={count() + store.foundSites().length === 0} onPress={() => void store.addChosen().then((done) => done && p.onAdded?.())} />
      </View>
    </View>
  );
}

const host = (site: string) => site.replace(/^https?:\/\/|\/$/g, "");

/** Takes an address or pasted rules, shows what is there and adds what the user chooses. */
export function RuleAdder(p: { onAdded?: () => void }) {
  const kind = () => store.looksLike(store.typed());
  return (
    <View style={{ gap: 12 }}>
      <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>
        支持 Kazumi、Animeko、Stremio、苹果CMS、RSS/磁力、Miru/Sora JS 扩展和自定义规则，格式会自动识别。
      </Text>
      <View style={{ gap: 6 }}>
        <Text class="text-[12px] text-muted-foreground">社区在线番剧规则库（点击拉取后可一键全选或自由挑选）</Text>
        <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
          {store.BUILTIN_REPOS.map((repo) => (
            <TextButton
              label={`加载 ${repo.name}`}
              shown={`+ ${repo.name}`}
              disabled={store.finding()}
              onPress={() => void store.takeRules(repo.url)}
            />
          ))}
        </View>
      </View>
      <View style={{ gap: 6 }}>
        <Text class="text-[12px] text-muted-foreground">常用公开番剧 RSS 源（内置 BT 边下边播，一键添加）</Text>
        <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
          {store.BUILTIN_SOURCES.map((preset) => {
            const added = () => store.rules().some((r) => r.name === preset.name);
            return (
              <TextButton
                label={`${added() ? "已添加 " : "一键添加 "}${preset.name}`}
                shown={added() ? `${preset.name} ✓` : `+ ${preset.name}`}
                disabled={added()}
                onPress={() => void store.addBuiltinSource(preset).then(() => p.onAdded?.())}
              />
            );
          })}
        </View>
      </View>
      <View class="flex-row items-center gap-2">
        <Input class={FIELD} accessibilityLabel="片源地址" placeholder="规则、订阅或插件的地址，也可以粘贴规则内容" value={store.typed()} onChange={(e) => store.type(e.value)} onSubmit={() => void store.findRules()} />
        <TextButton kind="primary" label={store.finding() ? "正在读取" : "查找"} disabled={store.finding() || store.typed().trim() === ""} onPress={() => void store.findRules()} />
      </View>
      {store.findError() ? (
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <Icon name="info" size={16} tone="muted" />
          <Text class="flex-1 text-[13px] text-destructive" style={{ lineHeight: 20 }}>{store.findError()}</Text>
        </View>
      ) : kind() && !store.found() ? <Text class="text-[12px] text-muted-foreground">{`看起来是 ${kind()}`}</Text> : null}
      {store.found() ? null : (
        <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
          <TextButton label="粘贴" onPress={() => void store.pasteRules()} />
          <TextButton icon="file" label="从文件导入" onPress={() => void store.openRulesFile()} />
          <TextButton icon="download" label="导出我的片源" disabled={store.rules().length + chosenSites().length === 0} onPress={() => void store.saveRulesFile()} />
          <Text class="flex-1 text-[12px] text-muted-foreground">链接和规则文件也可以直接拖进窗口</Text>
        </View>
      )}
      {store.found() ? <Found onAdded={p.onAdded} /> : null}
    </View>
  );
}

/** What can be done with all of them. */
export function RuleActions(p: { note: string }) {
  return (
    <View class="flex-row items-center" style={{ gap: 8 }}>
      <Text class="flex-1 text-[13px] text-muted-foreground">{p.note}</Text>
      {store.anyBadRule() ? <TextButton label="停用不能用的" onPress={() => void store.dropBadRules()} /> : null}
      <TextButton label={store.rulesBusy() ? "请稍等" : "全部检查"} disabled={store.rulesBusy()} onPress={() => void store.checkAllRules()} />
      <TextButton label="更新规则" disabled={store.rulesBusy()} onPress={() => void store.refreshRules()} />
    </View>
  );
}

/** An added source, to be left out, checked or removed. */
export function RuleRow(p: { of: SourceRule }) {
  const check = () => store.checks()[p.of.name];
  return (
    <View class="flex-row items-center" style={LINE}>
      <View class="flex-1" style={{ minWidth: 0, gap: 2 }}>
        <Text class={`text-[14px] line-clamp-1 ${p.of.off ? "text-muted-foreground" : "text-foreground font-medium"}`}>{p.of.name}</Text>
        <Text class="text-[12px] text-muted-foreground line-clamp-1">{[store.FORMATS[p.of.format], host(p.of.site)].filter(Boolean).join(" · ")}</Text>
      </View>
      {check() === null ? <Spinner /> : <Text class={`text-[12px] line-clamp-1 ${check()?.good ? "text-primary" : "text-muted-foreground"}`} style={{ maxWidth: 220 }}>{check()?.said ?? ""}</Text>}
      <TextButton label={`${p.of.off ? "启用" : "停用"}${p.of.name}`} shown={p.of.off ? "启用" : "停用"} onPress={() => void store.switchRule(p.of)} />
      <IconButton icon="refresh" label={`检查${p.of.name}`} onPress={() => void store.checkRule(p.of.name)} />
      <IconButton icon="close" label={`移除${p.of.name}`} onPress={() => void store.removeRule(p.of.name)} />
    </View>
  );
}
