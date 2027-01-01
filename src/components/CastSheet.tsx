import { Text, View, cleanup, signal, untracked, windowSize, Scroll } from "nsh";
import { Button } from "nsh/base";
import { api, message, type DlnaDevice } from "../bridge/engine";
import { say } from "../stores/app";
import { item, paused, playable, togglePlay } from "../stores/player";
import { glass } from "../ui/glass";
import { Icon, IconButton, Spinner, TextButton } from "../ui/kit";

/** The devices that a video can be sent to are listed. */
export const castOpen = signal(false);

const devices = signal<DlnaDevice[]>([]);
const looking = signal(false);
const problem = signal("");
/** The device that is being asked to play. */
const asked = signal("");

async function look() {
  if (untracked(looking)) return;
  looking.set(true);
  problem.set("");
  try {
    const found = await api.dlnaDiscover();
    devices.set(found.filter((d, i) => found.findIndex((o) => o.control_url === d.control_url) === i));
  } catch (e) {
    problem.set(message(e));
  } finally {
    looking.set(false);
  }
}

export function openCast() {
  if (!untracked(playable)?.url || untracked(playable)?.page) return say("这个视频在网页里播放，不能投屏");
  castOpen.set(true);
  void look();
}

async function send(to: DlnaDevice) {
  const it = untracked(item);
  const url = untracked(playable)?.url;
  if (!it || !url || untracked(asked)) return;
  asked.set(to.control_url);
  try {
    await api.dlnaCast(to.control_url, url, it.title);
    castOpen.set(false);
    // The television has the sound now.
    if (!untracked(paused)) togglePlay();
    say(`正在 ${to.name} 上播放`);
  } catch (e) {
    problem.set(`${to.name} 没有接受：${message(e)}`);
  } finally {
    asked.set("");
  }
}

const addressOf = (d: DlnaDevice) => /^https?:\/\/([^/:]+)/.exec(d.location)?.[1] ?? "";

/** The televisions and projectors in the home network, of which the user chooses one: nothing plays anywhere before that. */
export function CastSheet() {
  const close = () => castOpen.set(false);
  // The player was left with it open: the next one starts without.
  cleanup(close);
  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center", padding: 24, zIndex: 60 }}>
      <Button accessibilityLabel="关闭投屏" focusable={false} onPress={close} style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, backgroundColor: "rgba(3,6,12,0.5)" }} />
      <View testID="cast" style={{ ...glass("sheet"), width: 420, borderRadius: 24, overflow: "hidden" }}>
        <View class="flex-row items-center" style={{ paddingLeft: 24, paddingRight: 12, paddingTop: 16, paddingBottom: 4, gap: 8 }}>
          <Text class="flex-1 text-[16px] font-semibold text-popover-foreground">投屏到电视</Text>
          {looking() ? <Spinner /> : <IconButton icon="refresh" label="重新查找设备" onPress={() => void look()} />}
          <IconButton icon="close" label="关闭" onPress={close} />
        </View>
        <Text class="text-[12px] text-muted-foreground" style={{ paddingHorizontal: 24, paddingBottom: 8, lineHeight: 18 }}>选一台设备。要和这台电脑在同一个网络里，并支持 DLNA。</Text>
        {problem() ? <Text class="text-[13px] text-destructive" style={{ paddingHorizontal: 24, paddingBottom: 8, lineHeight: 20 }}>{problem()}</Text> : null}
        {devices().length > 0 ? (
          <Scroll style={{ maxHeight: Math.min(320, windowSize().height - 220) }} contentStyle={{ paddingHorizontal: 12, paddingBottom: 16, gap: 2 }}>
            {() =>
              devices().map((d) => (
                <Button
                  accessibilityLabel={`投到 ${d.name}`}
                  disabled={asked() !== ""}
                  onPress={() => void send(d)}
                  class="flex-row items-center hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
                  style={{ minHeight: 52, borderRadius: 16, paddingHorizontal: 12, gap: 12 }}
                >
                  <Icon name="cast" size={22} />
                  <View class="flex-1" style={{ minWidth: 0 }}>
                    <Text class="text-[14px] font-medium text-foreground line-clamp-1">{d.name}</Text>
                    <Text class="text-[12px] text-muted-foreground line-clamp-1">{addressOf(d)}</Text>
                  </View>
                  {asked() === d.control_url ? <Spinner /> : null}
                </Button>
              ))
            }
          </Scroll>
        ) : (
          <View class="items-center justify-center" style={{ height: 132, gap: 12, paddingHorizontal: 24, paddingBottom: 16 }}>
            <Text class="text-[13px] text-foreground text-center" style={{ lineHeight: 20 }}>{looking() ? "正在找附近的设备" : "没有找到设备。确认电视已经打开，再找一次。"}</Text>
            {looking() ? null : <TextButton label="再找一次" onPress={() => void look()} />}
          </View>
        )}
      </View>
    </View>
  );
}
