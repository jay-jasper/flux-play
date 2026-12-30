import { AudioPlayer, MediaSession } from "nsh";
import { bridge } from "../bridge/engine";

let nativeAudio: AudioPlayer | null = null;

export const backgroundAudio = {
  playTrack(title: string, author: string, url: string, rate = 1.0) {
    bridge.loadPlayer("audio-bg", url);
    bridge.setRate("audio-bg", rate);
    if (nativeAudio) {
      try {
        nativeAudio.dispose();
      } catch {}
      nativeAudio = null;
    }
    if (url.startsWith("http://") || url.startsWith("https://")) {
      try {
        nativeAudio = new AudioPlayer(url, { rate, volume: 1.0 });
        void nativeAudio.play();
      } catch {
        nativeAudio = null;
      }
    }
    try {
      MediaSession.metadata = { title, artist: author, album: "FluxPlay" };
      MediaSession.playbackState = "playing";
    } catch {}
  },

  pause() {
    bridge.pause("audio-bg");
    try {
      nativeAudio?.pause();
      MediaSession.playbackState = "paused";
    } catch {}
  },

  resume() {
    bridge.play("audio-bg");
    try {
      void nativeAudio?.play();
      MediaSession.playbackState = "playing";
    } catch {}
  },

  setRate(rate: number) {
    bridge.setRate("audio-bg", rate);
    try {
      if (nativeAudio) {
        nativeAudio.rate = Math.min(2.0, Math.max(0.5, rate));
      }
    } catch {}
  },

  stop() {
    bridge.pause("audio-bg");
    try {
      nativeAudio?.dispose();
      nativeAudio = null;
      MediaSession.playbackState = "none";
    } catch {}
  },
};
