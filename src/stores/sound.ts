/** Who can make sound, one at a time: the video, the audio bar, the live rooms, the radio, the four rooms side by side, and what is read aloud or played back to learn from. */
type Owner = "video" | "audio" | "live" | "radio" | "wall" | "voice";

const pausers = new Map<Owner, () => void>();

/** `pause` stops `owner`'s sound, and does nothing when it is silent already. */
export function onSilence(owner: Owner, pause: () => void) {
  pausers.set(owner, pause);
}

/** `owner` starts to play: the others pause. */
export function takeSound(owner: Owner) {
  for (const [name, pause] of pausers) if (name !== owner) pause();
}

/** Everything falls silent. It never starts anything. */
export function pauseAll() {
  for (const pause of pausers.values()) pause();
}
