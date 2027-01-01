import { Text, Video, View } from "nsh";
import * as live from "../stores/live";
import { LIVE_NAMES, MAX_CELLS, cells, roomKey, type Cell } from "../stores/live";
import { isFavorite, toggleFavorite } from "../stores/library";
import { aurora, glass } from "../ui/glass";
import { Ambient, EDGE, GUTTER, LIGHTS, IconButton, Picker, Spinner, TextButton } from "../ui/kit";
import { Scrubber } from "../ui/Scrubber";
import { danmakuOn } from "../stores/player";
import { LiveDanmaku } from "./Danmaku";
import { DanmakuPanel } from "./Tuning";
import { isFullScreen, toggleFullScreen } from "./VideoPlayer";

function Room(p: { at: number }) {
  const cell = (): Cell | undefined => cells()[p.at];
  const url = () => cell()?.url ?? "";
  const key = () => cell()?.key ?? "";
  const heard = () => live.heard() === key();
  const saved = () => isFavorite("mylive", key());
  return (
    <View
      style={{
        flex: 1,
        minWidth: 0,
        backgroundColor: "#000",
        borderRadius: isFullScreen() ? 0 : 20,
        overflow: "hidden",
        borderWidth: 1.5,
        borderColor: heard() && cells().length > 1 ? "#6be4ff" : "rgba(255,255,255,0.14)",
        boxShadow: heard() && cells().length > 1 ? "0 0 28px rgba(80,210,255,0.35)" : "0 10px 30px rgba(0,0,0,0.35)",
      }}
    >
      <View class="flex-1">
        {url() ? (
          <Video
            src={url()}
            paused={live.livePaused() || !live.stageOpen()}
            muted={!heard()}
            volume={live.liveVolume()}
            onError={(e) => live.failRoom(key(), e.message)}
            style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, objectFit: "contain" }}
          />
        ) : (
          <View class="flex-1 items-center justify-center" style={{ gap: 12, padding: 20 }}>
            {cell()?.error ? (
              <>
                <Text style={{ color: "#d6d6db", fontSize: 13, textAlign: "center" }}>{cell()!.error}</Text>
                <TextButton label="重新连接" onPress={() => live.retryRoom(key())} />
              </>
            ) : (
              <Spinner white />
            )}
          </View>
        )}
        {url() && heard() && live.canTalk() ? <LiveDanmaku /> : null}
      </View>
      <View style={{ ...glass("video"), position: "absolute", left: 10, right: 10, bottom: 10, height: 40, borderRadius: 20, flexDirection: "row", alignItems: "center", paddingLeft: 16, paddingRight: 6, gap: 4 }}>
        <Text style={{ flex: 1, color: "#f1f1f3", fontSize: 13 }} class="line-clamp-1">
          {cell() ? [cell()!.room.streamer, cell()!.room.title].filter(Boolean).join("：") : ""}
        </Text>
        <Text style={{ color: "#c6d3e2", fontSize: 12 }}>
          {cell() ? `${LIVE_NAMES[cell()!.room.sub_platform] ?? ""} ${cell()!.quality}` : ""}
        </Text>
        <IconButton
          icon={heard() ? "volume" : "muted"}
          label={heard() ? "正在听这一路" : "听这一路"}
          tone="white"
          box={30}
          size={18}
          onPress={() => live.heard.set(key())}
        />
        <IconButton
          icon={saved() ? "heart-filled" : "heart"}
          label={saved() ? "取消收藏直播间" : "收藏直播间"}
          tone="white"
          box={30}
          size={18}
          onPress={() => {
            const r = cell()?.room;
            if (r)
              toggleFavorite({
                category: "live",
                platform: "mylive",
                item_id: roomKey(r),
                title: r.title,
                author: r.streamer,
                cover_url: r.cover_url,
              });
          }}
        />
        <IconButton icon="close" label="关闭这一路" tone="white" box={30} size={18} onPress={() => live.closeRoom(key())} />
      </View>
    </View>
  );
}

/** One to four rooms on one screen, one of them heard. */
export function LiveStage() {
  const n = () => cells().length;
  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, ...aurora() }}>
      <Ambient url={cells().find((c) => c.key === live.heard())?.room.cover_url ?? ""} />
      <View desktop={{ windowDrag: true }} class="flex-row items-center gap-2" style={{ height: 72, paddingLeft: isFullScreen() ? EDGE : LIGHTS, paddingRight: EDGE }}>
        <IconButton icon="back" label="关闭直播" onPress={closeLive} />
        <Text class="flex-1 text-[14px] font-medium text-foreground">{`直播 · ${n()} 路`}</Text>
        {live.liveQualities().length > 1 ? (
          <Picker
            label="直播清晰度"
            items={[{ value: "", title: "最高清晰度" }, ...live.liveQualities().map((q) => ({ value: q.id, title: q.locked ? `${q.label}（需登录）` : q.label }))]}
            value={live.liveQuality()}
            onChange={live.setLiveQuality}
            placement="bottom"
            chevron
          />
        ) : null}
        {n() < MAX_CELLS ? <TextButton icon="plus" label="再加一路" onPress={live.pickMore} /> : null}
        <View style={{ width: 100, flexDirection: "row" }}>
          <Scrubber label="直播音量" value={live.liveVolume()} max={1} step={0.05} live onSeek={live.setLiveVolume} />
        </View>
        {live.canTalk() ? (
          <IconButton icon="danmaku" label="弹幕设置" tone={danmakuOn() ? "accent" : "muted"} onPress={() => live.talkOpen.update((o) => !o)} />
        ) : null}
        <IconButton icon={live.livePaused() ? "play" : "pause"} label={live.livePaused() ? "继续直播" : "暂停直播"} onPress={live.toggleLive} />
        <IconButton
          icon={isFullScreen() ? "shrink" : "fullscreen"}
          label={isFullScreen() ? "退出全屏" : "全屏"}
          onPress={toggleFullScreen}
        />
      </View>
      {live.talkOpen() && live.canTalk() ? (
        <View style={{ ...glass("sheet"), position: "absolute", top: 76, right: EDGE, bottom: EDGE, width: 356, borderRadius: 24, overflow: "hidden" }}>
          <View class="flex-row items-center" style={{ paddingLeft: 20, paddingRight: 12, paddingVertical: 12 }}>
            <Text class="flex-1 text-[16px] font-semibold text-foreground">弹幕</Text>
            <IconButton icon="close" label="收起" onPress={() => live.talkOpen.set(false)} />
          </View>
          <DanmakuPanel live />
        </View>
      ) : null}
      <View class="flex-1" style={{ gap: GUTTER, paddingLeft: EDGE, paddingRight: live.talkOpen() && live.canTalk() ? EDGE + 372 : EDGE, paddingBottom: EDGE, minHeight: 0 }}>
      <View class="flex-1 flex-row" style={{ gap: GUTTER }}>
        <Room at={0} />
        {n() === 2 || n() === 4 ? <Room at={1} /> : null}
        {n() === 3 ? (
          <View class="flex-1" style={{ gap: GUTTER }}>
            <Room at={1} />
            <Room at={2} />
          </View>
        ) : null}
      </View>
      {n() === 4 ? (
        <View class="flex-1 flex-row" style={{ gap: GUTTER }}>
          <Room at={2} />
          <Room at={3} />
        </View>
      ) : null}
      </View>
    </View>
  );
}

export function closeLive() {
  if (isFullScreen()) toggleFullScreen();
  live.closeStage();
}
