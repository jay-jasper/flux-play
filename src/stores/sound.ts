/** Who can make sound: the video, the audio bar and the live rooms, one at a time. */
type Owner = "video" | "audio" | "live";

const pausers = new Map<Owner, () => void>();

export function onSilence(owner: Owner, pause: () => void) {
  pausers.set(owner, pause);
}

/** `owner` starts to play: the others pause. */
export function takeSound(owner: Owner) {
  for (const [name, pause] of pausers) if (name !== owner) pause();
}

export function pauseAll() {
  for (const pause of pausers.values()) pause();
}
