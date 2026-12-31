import { View, WebView, type WebViewRef } from "nsh";
import { cameraGestures, faceGuard, handleVisionEvent, webVisionActive } from "../stores/office";

const VISION_HTML = `<!doctype html>
<html><body style="margin:0;background:#000">
<video id="v" autoplay playsinline muted style="width:160px;height:120px"></video>
<script type="module">
const emit = (kind, name, count = 1) => {
  try { window.nsh?.postMessage?.(JSON.stringify({ kind, name, count })); } catch {}
  try { window.webkit?.messageHandlers?.nsh?.postMessage?.(JSON.stringify({ kind, name, count })); } catch {}
};
async function run() {
  const { FilesetResolver, HandLandmarker, FaceDetector } = await import("https://cdn.jsdelivr.net/npm/@mediapipe/tasks-vision@0.10.18");
  const vision = await FilesetResolver.forVisionTasks("https://cdn.jsdelivr.net/npm/@mediapipe/tasks-vision@0.10.18/wasm");
  const wantG = window.__FLUX_G__, wantF = window.__FLUX_F__;
  const hand = wantG ? await HandLandmarker.createFromOptions(vision, {
    baseOptions: { modelAssetPath: "https://storage.googleapis.com/mediapipe-models/hand_landmarker/hand_landmarker/float16/1/hand_landmarker.task" },
    runningMode: "VIDEO", numHands: 1
  }) : null;
  const face = wantF ? await FaceDetector.createFromOptions(vision, {
    baseOptions: { modelAssetPath: "https://storage.googleapis.com/mediapipe-models/face_detector/blaze_face_short_range/float16/1/blaze_face_short_range.tflite" },
    runningMode: "VIDEO"
  }) : null;
  const stream = await navigator.mediaDevices.getUserMedia({ video: { width: 320, height: 240, frameRate: 10 } });
  const v = document.getElementById("v");
  v.srcObject = stream;
  await v.play();
  let lastG = 0, lastP = 0, peekStreak = 0, pending = "", streak = 0, anchorY = null, anchorAt = 0;
  const dist = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
  setInterval(() => {
    const now = performance.now();
    if (face) {
      const f = face.detectForVideo(v, now);
      if ((f.detections?.length || 0) >= 2) {
        if (++peekStreak >= 2 && now - lastP > 4000) { lastP = now; peekStreak = 0; emit("peek", "multi_face", f.detections.length); }
      } else peekStreak = 0;
    }
    if (hand) {
      const h = hand.detectForVideo(v, now);
      const lm = h.landmarks?.[0];
      if (!lm) { streak = 0; pending = ""; anchorY = null; return; }
      const w = lm[0];
      if (anchorY === null || now - anchorAt > 500) { anchorY = w.y; anchorAt = now; }
      else if (now - lastG > 1100 && Math.abs(w.y - anchorY) > 0.22) {
        const dy = w.y - anchorY; lastG = now; anchorY = null; streak = 0;
        emit("gesture", dy < 0 ? "swipe_up" : "swipe_down", 1); return;
      }
      const ext = (tip, pip) => dist(lm[tip], w) > dist(lm[pip], w) * 1.15;
      const i = ext(8, 6), m = ext(12, 10), r = ext(16, 14), l = ext(20, 18);
      const thumbUp = (w.y - lm[4].y) > 0.14 && lm[4].y < lm[3].y;
      const cur = (i && m && r && l) ? "palm" : (i && m && !r && !l) ? "peace" : (!i && !m && !r && !l && thumbUp) ? "thumb_up" : (!i && !m && !r && !l) ? "fist" : "";
      if (cur && cur === pending) {
        if (++streak >= 3 && now - lastG > 1200) { lastG = now; streak = 0; pending = ""; emit("gesture", cur, 1); }
      } else { pending = cur; streak = cur ? 1 : 0; }
    }
  }, 130);
}
run().catch(() => {});
</script></body></html>`;

/** Cross-platform (Windows / Linux) hidden WebView MediaPipe fallback when native Apple Vision is unavailable. */
export function WebVisionHost() {
  if (!webVisionActive()) return null;
  const html = VISION_HTML
    .replace("window.__FLUX_G__", String(cameraGestures()))
    .replace("window.__FLUX_F__", String(faceGuard()));
  return (
    <View style={{ position: "absolute", width: 1, height: 1, opacity: 0.01, overflow: "hidden", pointerEvents: "none" }}>
      <WebView
        ref={(_v: WebViewRef) => undefined}
        src={`data:text/html;charset=utf-8,${encodeURIComponent(html)}`}
        onMessage={(e) => {
          try {
            const ev = JSON.parse(e.data) as { kind: "gesture" | "peek"; name: string; count: number };
            if (ev?.kind && ev?.name) handleVisionEvent(ev);
          } catch {}
        }}
      />
    </View>
  );
}
