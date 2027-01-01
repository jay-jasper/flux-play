import { Text, View, signal } from "nsh";
import { FileDialog, openPath } from "nsh/desktop";
import { api, message, type CacheStats } from "../../bridge/engine";
import { go, say } from "../../stores/app";
import { clearHistory, downloads, favorites, history, loadDownloads } from "../../stores/library";
import * as prefs from "../../stores/prefs";
import { forgetAllSearches } from "../../stores/searches";
import { Icon, Spinner, TextButton } from "../../ui/kit";
import { bytes } from "../../utils/format";
import { Group, NOWHERE, PrefRow, Row, Sure, told } from "./parts";

export function Storage() {
  loadDownloads();
  const where = signal(told(() => api.paths(), NOWHERE));
  const kept = () => downloads().filter((d) => d.status === "completed");
  const size = () => kept().reduce((sum, d) => sum + d.downloaded_bytes, 0);
  const cache = signal<CacheStats | null>(null);
  const checks = signal<{ name: string; ok: boolean; detail: string }[]>([]);
  const checking = signal(false);

  async function look() {
    try {
      cache.set(await api.cacheStats());
    } catch (e) {
      say(message(e));
      cache.set({ total_bytes: 0, total_files: 0, categories: [] });
    }
  }
  void look();

  function clean(most: number) {
    try {
      const r = api.clearCacheLru(most);
      void look();
      say(`已释放 ${bytes(r.freed_bytes)}，清理了 ${r.removed_files} 个临时文件`);
    } catch (e) {
      say(message(e));
    }
  }

  async function check() {
    checking.set(true);
    try {
      checks.set(await api.runDiagnostics());
    } catch (e) {
      say(message(e));
    } finally {
      checking.set(false);
    }
  }

  async function move() {
    try {
      const dir = await FileDialog.openFolder({ title: "选择下载文件夹", directory: where().download_dir });
      if (!dir) return;
      api.setDownloadDir(dir);
      where.set(api.paths());
      say("以后的下载会存到这里");
    } catch (e) {
      say(message(e));
    }
  }

  return (
    <>
      <Group title="下载">
        <Row first title="已下载的视频" hint={kept().length > 0 ? `${kept().length} 个，共 ${bytes(size())}` : "还没有下载"}>
          <TextButton label="管理" onPress={() => go("downloads")} />
        </Row>
        <Row title="下载文件夹" hint={where().download_dir}>
          <View class="flex-row" style={{ gap: 8 }}>
            <TextButton label="更改" onPress={() => void move()} />
            <TextButton icon="folder" label="打开" onPress={() => openPath(where().download_dir).catch((e) => say(message(e)))} />
          </View>
        </Row>
      </Group>
      <Group title="记录">
        <PrefRow first title="记录观看历史" hint="关掉后不再记新的，也不会记住新看的内容看到哪里" of={prefs.keepHistory} />
        <Row title="观看历史" hint={`${history().length} 条。清空后，上次看到的位置也会丢失`}>
          <Sure icon="trash" label="清空历史" confirm="确认清空" disabled={history().length === 0} onPress={clearHistory} />
        </Row>
        <Row title="搜索记录" hint="每个平台最近搜过的词">
          <Sure icon="trash" label="清除搜索记录" confirm="确认清除" onPress={() => (forgetAllSearches(), say("搜索记录已清除"))} />
        </Row>
        <Row title="收藏" hint={`${favorites().length} 个`}>
          <TextButton label="查看" onPress={() => go("favorites")} />
        </Row>
      </Group>
      <Group title="缓存">
        <Row first title="缓存与媒体总占用" hint={cache() ? `${cache()!.total_files} 个文件，共 ${bytes(cache()!.total_bytes)}。清理只删临时缓存，不动截图和下载` : "正在统计"}>
          {cache() ? (
            <View class="flex-row" style={{ gap: 8 }}>
              <TextButton label="保留最近 2 GB" onPress={() => clean(2048)} />
              <Sure label="清空临时缓存" confirm="确认清空" onPress={() => clean(0)} />
            </View>
          ) : <Spinner />}
        </Row>
        {() => (cache()?.categories ?? []).map((c) => (
          <Row title={c.name} hint={`${c.files} 个文件 · ${bytes(c.bytes)}`}>
            <TextButton label={`打开${c.name}的文件夹`} shown="打开" disabled={c.files === 0} onPress={() => openPath(c.path).catch((e) => say(message(e)))} />
          </Row>
        ))}
      </Group>
      <Group title="诊断">
        <Row first title="环境体检" hint="看看 FFmpeg、手机访问、AI Key、存储权限和片源规则是否正常">
          <TextButton kind="primary" label={checking() ? "正在检测" : "开始体检"} disabled={checking()} onPress={() => void check()} />
        </Row>
        {() => checks().map((d) => (
          <View class="flex-row items-center border-t border-border" style={{ minHeight: 48, paddingVertical: 10, gap: 12 }}>
            <Icon name={d.ok ? "check" : "info"} size={18} tone={d.ok ? "accent" : "muted"} />
            <View class="flex-1" style={{ gap: 2, minWidth: 0 }}>
              <Text class={`text-[14px] ${d.ok ? "text-foreground" : "text-destructive"}`}>{d.name}</Text>
              <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{d.detail}</Text>
            </View>
          </View>
        ))}
      </Group>
    </>
  );
}
