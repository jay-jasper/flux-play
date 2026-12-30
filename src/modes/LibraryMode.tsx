import { Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import {
  clearWatchHistory,
  favoritesList,
  historyList,
  refreshLibrary,
  selectMode,
  showToast,
  toggleFavoriteItem,
} from "../stores/appStore";

type LibraryTab = "history" | "video" | "drama" | "live" | "book" | "audio";

export function LibraryMode() {
  const tab = signal<LibraryTab>("history");

  const filteredFavorites = () => {
    const t = tab();
    if (t === "history") return [];
    return favoritesList().filter((f) => f.category === t);
  };

  return (
    <View style={{ flex: 1, padding: 16, gap: 12 }}>
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8 }}>
        <View style={{ gap: 2 }}>
          <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
            历史与收藏中心
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            所有观看进度、追剧、直播关注与书架均持久化存储于本机，零遥测
          </Text>
        </View>
        <View style={{ flexDirection: "row", gap: 6 }}>
          <Button
            onPress={() => {
              refreshLibrary();
              showToast("已刷新本地记录");
            }}
            style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
            class="bg-secondary"
          >
            <Text class="text-foreground" style={{ fontSize: 12 }}>
              刷新
            </Text>
          </Button>
          {tab() === "history" ? (
            <Button
              onPress={clearWatchHistory}
              style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 12 }}>
                清空历史
              </Text>
            </Button>
          ) : null}
        </View>
      </View>

      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        {(
          [
            { id: "history", label: `观看历史 (${historyList().length})` },
            { id: "video", label: "视频收藏" },
            { id: "drama", label: "追剧收藏" },
            { id: "live", label: "直播关注" },
            { id: "book", label: "小说书架" },
            { id: "audio", label: "有声专辑" },
          ] as { id: LibraryTab; label: string }[]
        ).map((t) => (
          <Button
            selected={tab() === t.id}
            onPress={() => tab.set(t.id)}
            style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
            class="bg-secondary selected:bg-primary"
          >
            <Text class="text-foreground" style={{ fontSize: 12 }}>
              {t.label}
            </Text>
          </Button>
        ))}
      </View>

      <Scroll style={{ flex: 1 }}>
        {tab() === "history" ? (
          <View style={{ gap: 8 }}>
            {historyList().length === 0 ? (
              <View style={{ padding: 18, borderRadius: 12, borderWidth: 1 }} class="bg-card border-border">
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  暂无观看历史；在任意平台播放视频或阅读章节后将自动记录续播位置。
                </Text>
              </View>
            ) : (
              historyList().map((h) => (
                <Button
                  onPress={() => {
                    selectMode(h.platform);
                    showToast(`已跳转至 ${h.platform} · ${h.title}`);
                  }}
                  style={{ padding: 12, borderRadius: 10, borderWidth: 1, alignItems: "flex-start" }}
                  class="bg-card border-border"
                >
                  <View style={{ gap: 2 }}>
                    <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
                      {h.title}
                    </Text>
                    <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                      {`平台：${h.platform}${h.episode_id ? ` · 集数 ${h.episode_id}` : ""}`}
                    </Text>
                  </View>
                </Button>
              ))
            )}
          </View>
        ) : (
          <View style={{ gap: 8 }}>
            {filteredFavorites().length === 0 ? (
              <View style={{ padding: 18, borderRadius: 12, borderWidth: 1 }} class="bg-card border-border">
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  当前分类暂无收藏，可在任意平台点击「收藏」加入本机书架。
                </Text>
              </View>
            ) : (
              filteredFavorites().map((f) => (
                <View
                  style={{
                    padding: 12,
                    borderRadius: 10,
                    borderWidth: 1,
                    flexDirection: "row",
                    justifyContent: "space-between",
                    alignItems: "center",
                  }}
                  class="bg-card border-border"
                >
                  <View style={{ flex: 1, gap: 2 }}>
                    <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
                      {f.title}
                    </Text>
                    <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                      {`${f.platform} · ${f.author}`}
                    </Text>
                  </View>
                  <View style={{ flexDirection: "row", gap: 6 }}>
                    <Button
                      onPress={() => selectMode(f.platform)}
                      style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                      class="bg-primary"
                    >
                      <Text class="text-primary-foreground" style={{ fontSize: 11 }}>
                        前往
                      </Text>
                    </Button>
                    <Button
                      onPress={() => toggleFavoriteItem(f.category, f.platform, f.item_id, f.title, f.author)}
                      style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                      class="bg-secondary"
                    >
                      <Text class="text-foreground" style={{ fontSize: 11 }}>
                        移除
                      </Text>
                    </Button>
                  </View>
                </View>
              ))
            )}
          </View>
        )}
      </Scroll>
    </View>
  );
}
