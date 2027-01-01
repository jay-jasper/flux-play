import { fake } from "./fakeEngine";

/** What goes wrong or is slow in `ui.test.tsx`, and the services the other tests do without. */

const ok = (data: unknown) => JSON.stringify({ ok: true, data, error: null });
const bad = (error: string) => JSON.stringify({ ok: false, data: null, error });
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const { liveCategories, searchWallpapers, searchRadioStations, startDownload, privacySupport } = fake;

fake.liveCategories = async (live: string) => (live === "douyu" ? bad("分类没有给出来") : liveCategories!(live));
let second = 0;
fake.searchWallpapers = async (...a) => (a[7] === 2 && second++ === 0 ? bad("这一页没有给出来") : searchWallpapers!(...a));
fake.searchRadioStations = async (...a) => (a[1] === "jazz" ? bad("目录没有回答") : searchRadioStations!(...a));
fake.openComic = async () => (await wait(400), bad("这不是能打开的漫画"));

fake.startDownload = async (...a) => {
  await startDownload!(...a);
  const [task] = JSON.parse(fake.listDownloads!() as string).data;
  Object.assign(task, { status: "downloading", total_bytes: 4194304 });
  let status = "downloading";
  fake.listDownloads = () => ok([{ ...task, status }]);
  fake.pauseDownload = () => ((status = "paused"), ok(true));
  fake.resumeDownload = async () => ((status = status === "paused" ? "failed" : "downloading"), ok(true));
  return ok("d1");
};

let lan = { running: false, port: 18999, url: "", has_pin: false, qr_svg: "" };
let tunnel = { running: false, provider: "", url: "", qr_svg: "", has_cloudflared: true, has_tailscale: false, note: "" };
const QR = '<svg viewBox="0 0 8 8"><rect width="8" height="8" fill="#fff"/><path fill="#000" d="M1 1h2v2H1V1"/></svg>';
fake.lanWebStatus = () => ok(lan);
let runs = "";
fake.lanWebStart = async (port: number, pin: string) => ((runs = pin), ok((lan = { running: true, port, url: `http://192.168.1.9:${port}`, has_pin: pin !== "", qr_svg: QR })));
fake.lanWebStop = () => ok((lan = { ...lan, running: false }));
fake.lanWebHandoff = () => ok(null);
fake.tunnelStatus = () => ok(tunnel);
// It refuses by the PIN the service runs with, as the engine does.
fake.tunnelStart = async () => (!lan.running || runs.length < 6 ? bad("PIN 码至少要 6 位") : ok((tunnel = { ...tunnel, running: true, url: "https://a.trycloudflare.example", qr_svg: QR })));

fake.privacySupport = () => ok({ ...JSON.parse(privacySupport!() as string).data, microphone: true });
fake.recordStart = async () => ok({ state: "on", file: "/tmp/fluxplay-voice-1.m4a" });
fake.recordStop = async () => ok(true);
fake.recordForget = () => undefined;
// Only a `file:` address is taken, as the engine does.
fake.transcribeAudio = async (url: string) => (url.startsWith("file:///") ? ok([{ start_ms: 0, end_ms: 900, text: "こんにちは" }]) : bad("这个视频暂不支持提取语音"));
fake.nativeTtsSpeak = async () => (await wait(600), ok(true));
