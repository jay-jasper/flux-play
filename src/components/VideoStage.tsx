import { signal, Text, Video, View, type VideoRef } from "nsh";
import { Button } from "nsh/base";
import { NativeVideoView } from "fluxplay-native";
import {
  cycleRateGlobal,
  cycleScaleGlobal,
  danmakuEnabled,
  drawerOpen,
  globalRate,
  globalScaleMode,
  globalVolume,
  isMuted,
  isPlaying,
  openPipWindow,
  showToast,
  theaterMode,
  toggleMuteGlobal,
  togglePlayGlobal,
  toggleTheaterMode,
} from "../stores/appStore";
import { findActiveCue, type SubtitleCue } from "../utils/vtt";
import { glass } from "../styles/glass";

function fmtTime(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

export function VideoStage(props: {
  playerId: string;
  platformLabel: string;
  title: string;
  author?: string;
  streamUrl: string;
  danmaku?: string[];
  subtitles?: SubtitleCue[];
  compact?: boolean;
  onPrev?: () => void;
  onNext?: () => void;
  onFavorite?: () => void;
  onDownload?: () => void;
}) {
  const currentTime = signal<number>(0);
  const duration = signal<number>(0);
  const buffering = signal<boolean>(false);
  let videoRef: VideoRef | null = null;

  const seekBy = (deltaSecs: number) => {
    const next = Math.max(0, currentTime() + deltaSecs);
    currentTime.set(next);
    try {
      videoRef?.seek(next);
    } catch {}
  };

  const activeSubtitle = () => {
    if (!props.subtitles || props.subtitles.length === 0) return null;
    return findActiveCue(props.subtitles, Math.floor(currentTime() * 1000));
  };

  const isHttpStream = () =>
    props.streamUrl.startsWith("http://") || props.streamUrl.startsWith("https://");

  const statusText = () => {
    if (buffering()) return "缓冲中...";
    if (!isPlaying()) return "已暂停";
    return isHttpStream() ? "AVFoundation 原生硬解 · 零写盘" : "硬解播放就绪 · 零写盘";
  };

  const g = glass();

  return (
    <View style={{ flex: 1, gap: 8 }}>
      <View
        style={{
          flex: 1,
          minHeight: props.compact ? 64 : 130,
          borderRadius: 18,
          overflow: "hidden",
          ...g.glassCard,
        }}
      >
        {() =>
          isHttpStream() ? (
            <Video
              ref={(r) => {
                videoRef = r;
              }}
              src={props.streamUrl}
              paused={!isPlaying()}
              muted={isMuted()}
              volume={globalVolume()}
              rate={globalRate()}
              controls={false}
              style={{ flex: 1 }}
              onProgress={(e) => {
                currentTime.set(e.currentTime);
                duration.set(e.duration);
              }}
              onBuffer={(e) => buffering.set(e.isBuffering)}
              onEnd={() => {
                if (props.onNext) {
                  showToast("播放结束，自动连播下一条");
                  props.onNext();
                }
              }}
              onError={(e) => showToast(`播放提示：${e.message}`)}
            />
          ) : (
            <NativeVideoView
              playerId={props.playerId}
              platformLabel={props.platformLabel}
              title={props.title}
              streamUrl={props.streamUrl}
              statusLabel={statusText()}
              onTogglePlay={togglePlayGlobal}
            />
          )
        }

        {danmakuEnabled() && props.danmaku && props.danmaku.length > 0 ? (
          <View
            style={{
              position: "absolute",
              top: 12,
              left: 14,
              right: 14,
              gap: 6,
            }}
          >
            {props.danmaku.slice(0, 3).map((dm) => (
              <View
                style={{
                  alignSelf: "flex-start",
                  paddingVertical: 3,
                  paddingHorizontal: 10,
                  borderRadius: 999,
                }}
                class="bg-popover"
              >
                <Text class="text-foreground" style={{ fontSize: 11 }}>
                  {dm}
                </Text>
              </View>
            ))}
          </View>
        ) : null}

        {activeSubtitle() ? (
          <View
            style={{
              position: "absolute",
              bottom: 14,
              left: 16,
              right: 16,
              alignItems: "center",
            }}
          >
            <View style={{ paddingVertical: 4, paddingHorizontal: 12, borderRadius: 8 }} class="bg-popover">
              <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "600" }}>
                {activeSubtitle()?.text ?? ""}
              </Text>
            </View>
          </View>
        ) : null}
      </View>

      {/* visionOS-style floating Liquid Glass player control island */}
      <View
        style={{
          paddingVertical: 9,
          paddingHorizontal: 14,
          borderRadius: 20,
          gap: 7,
          ...g.floatingDock,
        }}
      >
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "600", flex: 1 }}>
            {props.title}
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
            {`${fmtTime(currentTime())} / ${fmtTime(duration())}`}
          </Text>
        </View>

        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
          {props.onPrev ? (
            <Button
              onPress={props.onPrev}
              style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 11 }}>
                上一条
              </Text>
            </Button>
          ) : null}

          <Button
            onPress={() => seekBy(-10)}
            style={{ paddingVertical: 4, paddingHorizontal: 7, borderRadius: 7 }}
            class="bg-secondary"
          >
            <Text class="text-foreground" style={{ fontSize: 11 }}>
              -10s
            </Text>
          </Button>

          <Button
            onPress={togglePlayGlobal}
            style={{ paddingVertical: 4, paddingHorizontal: 10, borderRadius: 7 }}
            class="bg-primary"
          >
            <Text class="text-primary-foreground" style={{ fontSize: 11, fontWeight: "600" }}>
              {isPlaying() ? "暂停" : "播放"}
            </Text>
          </Button>

          <Button
            onPress={() => seekBy(10)}
            style={{ paddingVertical: 4, paddingHorizontal: 7, borderRadius: 7 }}
            class="bg-secondary"
          >
            <Text class="text-foreground" style={{ fontSize: 11 }}>
              +10s
            </Text>
          </Button>

          {props.onNext ? (
            <Button
              onPress={props.onNext}
              style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 11 }}>
                下一条
              </Text>
            </Button>
          ) : null}

          <Button
            onPress={toggleMuteGlobal}
            style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
            class="bg-secondary"
          >
            <Text class="text-foreground" style={{ fontSize: 11 }}>
              {isMuted() ? "取消静音" : "静音"}
            </Text>
          </Button>

          <Button
            onPress={cycleRateGlobal}
            style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
            class="bg-secondary"
          >
            <Text class="text-foreground" style={{ fontSize: 11 }}>
              {`${globalRate()}x`}
            </Text>
          </Button>
        </View>

        {!props.compact ? (
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
            <Button
              onPress={cycleScaleGlobal}
              style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 11 }}>
                {`画幅 ${globalScaleMode()}`}
              </Text>
            </Button>

            <Button
              selected={danmakuEnabled()}
              onPress={() => {
                const next = !danmakuEnabled();
                danmakuEnabled.set(next);
                showToast(next ? "弹幕已开启" : "弹幕已关闭");
              }}
              style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
              class="bg-secondary selected:bg-primary"
            >
              <Text class="text-foreground" style={{ fontSize: 11 }}>
                {danmakuEnabled() ? "弹幕开" : "弹幕关"}
              </Text>
            </Button>

            <Button
              selected={theaterMode()}
              onPress={toggleTheaterMode}
              style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
              class="bg-secondary selected:bg-primary"
            >
              <Text class="text-foreground" style={{ fontSize: 11 }}>
                {theaterMode() ? "退出影院" : "影院模式"}
              </Text>
            </Button>

            <Button
              selected={drawerOpen()}
              onPress={() => drawerOpen.update((v) => !v)}
              style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
              class="bg-secondary selected:bg-primary"
            >
              <Text class="text-foreground" style={{ fontSize: 11 }}>
                {drawerOpen() ? "收起抽屉" : "展开抽屉"}
              </Text>
            </Button>

            {props.onFavorite ? (
              <Button
                onPress={props.onFavorite}
                style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
                class="bg-secondary"
              >
                <Text class="text-foreground" style={{ fontSize: 11 }}>
                  收藏
                </Text>
              </Button>
            ) : null}

            {props.onDownload ? (
              <Button
                onPress={props.onDownload}
                style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
                class="bg-secondary"
              >
                <Text class="text-foreground" style={{ fontSize: 11 }}>
                  下载
                </Text>
              </Button>
            ) : null}

            <Button
              onPress={() =>
                openPipWindow({
                  title: props.title,
                  platformLabel: props.platformLabel,
                  streamUrl: props.streamUrl,
                })
              }
              style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 7 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 11 }}>
                独立副窗
              </Text>
            </Button>
          </View>
        ) : null}
      </View>
    </View>
  );
}
