import { View, WebView, type WebViewRef } from "nsh";

const RECORDER_HTML = `<!doctype html>
<html>
<head><meta charset="utf-8"><style>
  body { margin:0; font-family:-apple-system,sans-serif; background:transparent; color:#e2e8f0; display:flex; align-items:center; gap:8px; padding:4px; }
  button { border:1px solid rgba(255,255,255,.18); background:rgba(255,255,255,.08); color:#fff; border-radius:10px; padding:5px 10px; font-size:12px; cursor:pointer; }
  button.rec { background:#ef4444; border-color:#ef4444; }
  span { font-size:11px; color:#94a3b8; }
</style></head>
<body>
  <button id="recBtn" onclick="toggleRec()">🎙 录音跟读</button>
  <button id="playBtn" onclick="playMine()" disabled>▶ 听我的录音</button>
  <span id="st">准备就绪</span>
  <audio id="au" style="display:none"></audio>
  <script>
    let mr = null, chunks = [], blobUrl = "";
    async function toggleRec() {
      const btn = document.getElementById("recBtn");
      const st = document.getElementById("st");
      if (mr && mr.state === "recording") {
        mr.stop();
        btn.className = "";
        btn.textContent = "🎙 录音跟读";
        return;
      }
      try {
        const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        chunks = [];
        mr = new MediaRecorder(stream);
        mr.ondataavailable = (e) => { if (e.data.size > 0) chunks.push(e.data); };
        mr.onstop = () => {
          stream.getTracks().forEach(t => t.stop());
          const blob = new Blob(chunks, { type: "audio/webm" });
          if (blobUrl) URL.revokeObjectURL(blobUrl);
          blobUrl = URL.createObjectURL(blob);
          document.getElementById("au").src = blobUrl;
          document.getElementById("playBtn").disabled = false;
          st.textContent = "已录好，可点回放对比原声";
        };
        mr.start();
        btn.className = "rec";
        btn.textContent = "⏹ 停止录音";
        st.textContent = "正在录音…";
      } catch (e) {
        st.textContent = "无法访问麦克风";
      }
    }
    function playMine() {
      const au = document.getElementById("au");
      if (au.src) { au.currentTime = 0; au.play(); }
    }
  </script>
</body>
</html>`;

/** Inline microphone recorder for Shadowing A/B comparison against the character's original voice. */
export function ShadowRecorder() {
  return (
    <View style={{ height: 42, borderRadius: 12, overflow: "hidden" }}>
      <WebView
        ref={(_v: WebViewRef) => undefined}
        src={`data:text/html;charset=utf-8,${encodeURIComponent(RECORDER_HTML)}`}
      />
    </View>
  );
}
