import { Image, Text, View, appInfo, openUrl, signal } from "nsh";
import { openPath } from "nsh/desktop";
import appIcon from "../../../assets/icons/fluxplay-app.svg";
import { api, message } from "../../bridge/engine";
import { say } from "../../stores/app";
import { resetSettings } from "../../stores/settings";
import { glass } from "../../ui/glass";
import type { IconName } from "../../ui/icons";
import { Icon, TextButton } from "../../ui/kit";
import { Group, NOWHERE, Row, Sure, told } from "./parts";

/** Where new versions are published. */
const REPO = "jay-jasper/fluxplay";
const VERSION = () => appInfo().version ?? "0.2.0";

const LEGAL: { icon: IconName; title: string; text: string }[] = [
  {
    icon: "lock",
    title: "隐私",
    text: "FluxPlay 没有后台遥测和广告追踪。账号 Cookie、AI Key、同步 Token、观看历史和生词卡只存在这台电脑上，除非你自己打开同步或导出。摄像头手势和防窥只在本机识别，不录制、不缓存、不上传画面。打开局域网或公网访问时，拿到地址的人就能访问，设了 PIN 码才需要先输入。",
  },
  {
    icon: "info",
    title: "免责声明",
    text: "本软件为中立的本地媒体播放与外语学习工具，本身不提供、不存储任何受版权保护的影视或磁力内容。所有第三方规则、脚本与网盘源均由用户自行配置，请严格遵守当地版权法律法规并支持正版。",
  },
  {
    icon: "file",
    title: "开源协议",
    text: "本项目基于 MIT License 开源。核心依赖及协议：nsh / Tokio / Axum / Serde / QuickJS / Capacitor (MIT/Apache-2.0)、librqbit / hls.js / MediaPipe (Apache-2.0)、bangumi-data (CC BY 4.0)；外部可选调用 FFmpeg (LGPL/GPL)、cloudflared、Tailscale。详情见仓库根目录 LICENSE、SECURITY.md、DISCLAIMER.md 与 THIRD_PARTY_NOTICES.md。",
  },
];

export function About() {
  const where = told(() => api.paths(), NOWHERE);
  const checking = signal(false);
  const said = signal("");
  const found = signal<{ url: string; notes: string } | null>(null);

  async function check() {
    checking.set(true);
    try {
      const r = await api.checkUpdate(REPO, VERSION());
      said.set(r.has_update ? `有新版本 ${r.latest}` : "已经是最新版本");
      found.set(r.has_update ? { url: r.url, notes: r.notes } : null);
    } catch (e) {
      said.set(`没能检查：${message(e)}`);
      found.set(null);
    } finally {
      checking.set(false);
    }
  }

  return (
    <>
      <View class="items-center" style={{ ...glass("panel"), borderRadius: 24, padding: 32, gap: 8 }}>
        <Image src={appIcon} style={{ width: 72, height: 72, marginBottom: 8 }} />
        <Text class="text-[20px] font-bold text-foreground">FluxPlay</Text>
      </View>
      <Group>
        <Row first title="版本和更新" hint={`现在是 ${VERSION()}${said() ? ` · ${said()}` : ""}`}>
          <View class="flex-row" style={{ gap: 8 }}>
            {found()?.url ? <TextButton kind="primary" label="去下载" onPress={() => void openUrl(found()!.url)} /> : null}
            <TextButton label={checking() ? "正在检查" : "检查更新"} disabled={checking()} onPress={() => void check()} />
          </View>
        </Row>
        {found()?.notes ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18, paddingBottom: 12, userSelect: "text" }}>{found()!.notes}</Text> : null}
        <Row title="数据文件" hint={where.data_path}>
          <TextButton icon="folder" label="打开所在文件夹" onPress={() => openPath(where.data_path.replace(/[\\/][^\\/]*$/, "")).catch((e) => say(message(e)))} />
        </Row>
        <Row title="动漫数据" hint="番剧资料来自番组计划。各番在哪些网站有正版，来自 bangumi-data（CC BY 4.0）">
          <TextButton icon="globe" label="bangumi-data" onPress={() => void openUrl("https://github.com/bangumi-data/bangumi-data")} />
        </Row>
        <Row title="恢复默认设置" hint="外观、侧栏、播放、弹幕和字号回到最初的样子。账号、代理、片源、下载文件夹和记录都不变">
          <Sure
            label="恢复默认"
            confirm="确认恢复"
            onPress={() => {
              resetSettings();
              say("已恢复默认设置");
            }}
          />
        </Row>
      </Group>
      <Group title="隐私、免责和开源协议">
        <View style={{ paddingTop: 8, paddingBottom: 16, gap: 16 }}>
          {LEGAL.map((l) => (
            <View class="flex-row" style={{ gap: 12 }}>
              <Icon name={l.icon} size={18} tone="muted" />
              <View class="flex-1" style={{ gap: 4 }}>
                <Text class="text-[13px] font-semibold text-foreground">{l.title}</Text>
                <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18, userSelect: "text" }}>{l.text}</Text>
              </View>
            </View>
          ))}
        </View>
      </Group>
    </>
  );
}
