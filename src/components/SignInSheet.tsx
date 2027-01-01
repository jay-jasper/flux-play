import { Text, View, WebView, cleanup, signal, untracked, windowSize, type WebViewRef } from "nsh";
import { Button, Input } from "nsh/base";
import { api, message } from "../bridge/engine";
import { SIGN_INS, asking, takeToken, welcome } from "../stores/accounts";
import { PLATFORM_NAMES } from "../stores/app";
import { unreached } from "../stores/reach";
import { glass } from "../ui/glass";
import { FIELD, IconButton, Logo, Spinner, Tabs, TextButton, type Choice } from "../ui/kit";
import { tokenScript } from "../web/token";
import { SAFARI } from "../web/video";

type Way = "scan" | "page" | "paste";
const WAYS: Record<Way, string> = { scan: "扫码", page: "网页登录", paste: "粘贴 Cookie" };

/** The pages' own videos would talk over the sign-in. */
const QUIET = `document.addEventListener("play", (e) => e.target.pause && e.target.pause(), true);`;
/** Presses the page's own “登录”, which a narrow page hides or puts out of view, until something to fill in shows. */
const ASK = `(() => {
  let left = 12;
  const timer = setInterval(() => {
    const field = [...document.querySelectorAll("input[type=tel],input[type=password],input[placeholder*=手机]")].some((e) => e.offsetWidth > 0);
    if (field || left-- <= 0) return clearInterval(timer);
    if (left % 3 !== 2) return;
    const own = [...document.querySelectorAll("button,div,a,span")].find((e) => e.children.length === 0 && e.textContent.trim() === "登录");
    if (own) own.click();
  }, 700);
})();`;

const sleep = (ms: number) => new Promise<void>((done) => setTimeout(() => done(), ms));

const hostOf = (url: string) => /^https?:\/\/([^/?#]+)/.exec(url)?.[1] ?? "";

/** The QR code's squares, runs of dark ones drawn as one. */
function QrCode(p: { rows: string[] }) {
  const cell = 5;
  return (
    <View style={{ backgroundColor: "#fff", padding: 16, borderRadius: 16 }} accessibilityLabel="登录二维码">
      {p.rows.map((row) => (
        <View style={{ flexDirection: "row", height: cell }}>
          {(row.match(/0+|1+/g) ?? []).map((run) => (
            <View style={{ width: run.length * cell, height: cell, backgroundColor: run[0] === "1" ? "#000" : "#fff" }} />
          ))}
        </View>
      ))}
    </View>
  );
}

/** 哔哩哔哩: a code for its phone app. */
function Scan(p: { platform: string }) {
  const rows = signal<string[]>([]);
  const note = signal("正在取二维码");
  const over = signal(false);
  let run = 0;
  cleanup(() => run++);

  async function start() {
    const mine = ++run;
    rows.set([]);
    over.set(false);
    note.set("正在取二维码");
    try {
      const qr = await api.bilibiliQr();
      if (mine !== run) return;
      rows.set(qr.rows);
      note.set("用哔哩哔哩手机 App 扫码，并在手机上确认。");
      while (mine === run) {
        await sleep(2000);
        if (mine !== run) return;
        const state = await api.bilibiliQrPoll(qr.qrcode_key);
        if (mine !== run) return;
        if (state.logged_in) return void welcome(p.platform);
        if (state.code === 86090) note.set("已扫码，请在手机上确认。");
        if (state.code === 86038) throw new Error("二维码过期了。");
      }
    } catch (e) {
      if (mine !== run) return;
      rows.set([]);
      note.set(message(e));
      over.set(true);
    }
  }
  void start();

  return (
    <View class="flex-1 items-center justify-center" style={{ gap: 16, padding: 24 }}>
      {rows().length > 0 ? <QrCode rows={rows()} /> : over() ? null : <Spinner />}
      <Text class="text-[13px] text-popover-foreground text-center">{note()}</Text>
      {over() ? <TextButton kind="primary" label="重新获取" onPress={() => void start()} /> : null}
    </View>
  );
}

/** The platform's own sign-in; the app looks whether it succeeded. */
function Page(p: { platform: string }) {
  const { page, tip, hidden, token } = SIGN_INS[p.platform]!;
  const host = hostOf(page);
  const view = signal<WebViewRef | null>(null);
  const at = signal(page);
  const back = signal(false);
  const loading = signal(true);
  const problem = signal("");
  let alive = true;
  cleanup(() => (alive = false));

  async function watch() {
    try {
      while (alive) {
        await sleep(1500);
        if (!alive) return;
        if (!(await api.takeWebLogin(p.platform))) continue;
        // The page sets the last of its cookies a moment later.
        await sleep(800);
        if (!alive) return;
        await api.takeWebLogin(p.platform);
        return void welcome(p.platform);
      }
    } catch (e) {
      if (alive) problem.set(message(e));
    }
  }
  if (!token) void watch();

  function hear(data: string) {
    if (!alive || hostOf(untracked(at)) !== host) return;
    try {
      if (!takeToken(p.platform, data)) return;
    } catch (e) {
      return problem.set(message(e));
    }
    alive = false;
    void welcome(p.platform);
  }

  return (
    <View class="flex-1" style={{ minHeight: 0 }}>
      <View class="flex-row items-center" style={{ height: 40, paddingHorizontal: 16, gap: 4 }}>
        <IconButton icon="back" label="网页后退" size={18} disabled={!back()} onPress={() => view()?.goBack()} />
        <IconButton icon="refresh" label="重新载入网页" size={18} onPress={() => view()?.reload()} />
        <Text class="text-[12px] text-popover-foreground" style={{ marginLeft: 8, flexShrink: 0 }}>{hostOf(at())}</Text>
        <Text class="flex-1 text-[12px] text-muted-foreground text-right line-clamp-1">{problem() || tip}</Text>
      </View>
      <View class="flex-1 border-t border-border" style={{ minHeight: 0, backgroundColor: "#fff" }}>
        <WebView
          ref={(v: WebViewRef) => view.set(v)}
          src={page}
          userAgent={SAFARI}
          injectedJavaScript={QUIET + (hidden ? ASK : "") + (token ? tokenScript(token, host, String(Date.now())) : "")}
          onMessage={(e) => hear(e.data)}
          onLoad={() => loading.set(false)}
          onError={(e) => {
            loading.set(false);
            problem.set(unreached(e.message, untracked(asking), true)?.short ?? `网页没能打开：${e.message}`);
          }}
          onNavigationStateChange={(e) => {
            at.set(e.url);
            back.set(e.canGoBack);
            if (e.loading) problem.set("");
          }}
          style={{ flex: 1 }}
        />
        {loading() ? (
          <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center", pointerEvents: "none" }}>
            <Spinner />
          </View>
        ) : null}
      </View>
    </View>
  );
}

/** For who is signed in in a browser already. */
function Paste(p: { platform: string }) {
  const cookie = signal("");
  const problem = signal("");
  const host = hostOf(SIGN_INS[p.platform]!.page).replace("passport.", "www.");
  function keep() {
    try {
      api.setLogin(p.platform, cookie().trim());
      void welcome(p.platform);
    } catch (e) {
      problem.set(message(e));
    }
  }
  return (
    <View class="flex-1 items-center justify-center" style={{ padding: 24 }}>
      <View style={{ width: "100%", maxWidth: 480, gap: 12 }}>
        <Text class="text-[13px] text-popover-foreground" style={{ lineHeight: 22 }}>
          {`在浏览器里登录 ${host}，打开开发者工具的“网络”，刷新页面，点第一个请求，把“请求标头”里 Cookie 的内容复制到这里。`}
        </Text>
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <Input class={FIELD} accessibilityLabel="Cookie" placeholder="粘贴 Cookie" masked value={cookie()} onChange={(e) => cookie.set(e.value)} onSubmit={keep} />
          <TextButton kind="primary" label="保存" disabled={cookie().trim() === ""} onPress={keep} />
        </View>
        {problem() ? <Text class="text-[12px] text-destructive">{problem()}</Text> : null}
      </View>
    </View>
  );
}

// Not a component: under `nsh run` one's body runs once.
function wayOf(way: Way, platform: string) {
  return way === "scan" ? <Scan platform={platform} /> : way === "page" ? <Page platform={platform} /> : <Paste platform={platform} />;
}

/** Signing in to the platform that `asking` names, over everything. */
export function SignInSheet() {
  const platform = untracked(asking);
  const { scan, token } = SIGN_INS[platform]!;
  const way = signal<Way>(scan ? "scan" : "page");
  const offered: Way[] = scan ? ["scan", "page", "paste"] : token ? ["page"] : ["page", "paste"];
  const ways: Choice<Way>[] = offered.map((w) => ({ value: w, title: WAYS[w] }));
  const close = () => asking.set("");
  const size = () => ({
    width: Math.min(way() === "page" ? 1000 : 560, windowSize().width - 48),
    height: Math.min(way() === "page" ? 760 : 420, windowSize().height - 48),
  });
  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center" }}>
      <Button
        accessibilityLabel="取消登录"
        focusable={false}
        onPress={close}
        style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, backgroundColor: "rgba(0,0,0,0.45)" }}
      />
      <View testID="sign-in" style={{ ...glass("sheet"), ...size(), borderRadius: 24, overflow: "hidden" }}>
        <View class="flex-row items-center" style={{ height: 56, paddingLeft: 20, paddingRight: 12, gap: 12 }}>
          <Logo platform={platform} size={24} />
          <Text class="text-[16px] font-semibold text-popover-foreground" style={{ flexShrink: 0 }}>{`登录${PLATFORM_NAMES[platform] ?? ""}`}</Text>
          <View class="flex-1" />
          {ways.length > 1 ? <Tabs items={ways} value={way()} onChange={(w) => way.set(w)} /> : null}
          <IconButton icon="close" label="关闭登录" onPress={close} />
        </View>
        <View class="flex-1" style={{ minHeight: 0 }}>{() => wayOf(way(), platform)}</View>
      </View>
    </View>
  );
}
