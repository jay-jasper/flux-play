import { Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { bridge, type DownloadTask } from "../bridge/engine";
import { showToast } from "../stores/appStore";

function fmtBytes(b: number): string {
  if (b >= 1024 * 1024) return `${(b / (1024 * 1024)).toFixed(2)} MB`;
  if (b >= 1024) return `${(b / 1024).toFixed(1)} KB`;
  return `${b} B`;
}

export function DownloadsMode() {
  const tasks = signal<DownloadTask[]>(bridge.listDownloads());

  const refresh = () => {
    tasks.set(bridge.listDownloads());
    showToast("已刷新下载任务状态");
  };

  return (
    <View style={{ flex: 1, padding: 16, gap: 12 }}>
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <View style={{ gap: 2 }}>
          <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
            下载管理中心
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            无水印视频 / 分集异步并发下载 · 默认保存至 ~/Downloads/FluxPlay
          </Text>
        </View>
        <Button
          onPress={refresh}
          style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            刷新列表
          </Text>
        </Button>
      </View>

      <Scroll style={{ flex: 1 }}>
        <View style={{ gap: 8 }}>
          {tasks().length === 0 ? (
            <View style={{ padding: 18, borderRadius: 12, borderWidth: 1 }} class="bg-card border-border">
              <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                暂无下载任务；在任意视频沉浸播放栏点击「下载」即可将无水印视频保存到本地。
              </Text>
            </View>
          ) : (
            tasks().map((t) => (
              <View
                style={{
                  padding: 12,
                  borderRadius: 10,
                  borderWidth: 1,
                  flexDirection: "row",
                  justifyContent: "space-between",
                  alignItems: "center",
                  gap: 10,
                }}
                class="bg-card border-border"
              >
                <View style={{ flex: 1, gap: 2 }}>
                  <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
                    {`${t.title} (${t.platform})`}
                  </Text>
                  <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                    {`状态：${t.status} · 已下载 ${fmtBytes(t.downloaded_bytes)}${t.error ? ` · ${t.error}` : ""}`}
                  </Text>
                  <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                    {t.save_path}
                  </Text>
                </View>
                {t.status === "queued" || t.status === "downloading" ? (
                  <Button
                    onPress={() => {
                      bridge.cancelDownload(t.id);
                      refresh();
                    }}
                    style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                    class="bg-secondary"
                  >
                    <Text class="text-foreground" style={{ fontSize: 11 }}>
                      取消
                    </Text>
                  </Button>
                ) : null}
              </View>
            ))
          )}
        </View>
      </Scroll>
    </View>
  );
}
