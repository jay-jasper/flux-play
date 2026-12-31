/** Finds an anime among what a platform's search answers, whose titles are written in many ways. */

const DIGITS = "零一二三四五六七八九十";
const SEASONS = [/第\s*([一二三四五六七八九十]|\d{1,2})\s*[季期部]/, /season\s*(\d{1,2})/i, /(\d)(?:st|nd|rd|th)\s+season/i, /(\d)\s*期/];

/** Letters and digits alone, the same however they are written. */
export const plainName = (s: string) => s.normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");

/** A title without its season, and which it is. */
export function seasonOf(title: string): { base: string; season: number } {
  for (const by of SEASONS) {
    const found = by.exec(title);
    if (!found) continue;
    const n = DIGITS.indexOf(found[1]!);
    return { base: title.replace(by, " ").trim(), season: n > 0 ? n : Number(found[1]) };
  }
  return { base: title.trim(), season: 1 };
}

/** `【EN Dub ver】Mobile Suit Gundam SEED` without what stands in brackets, unless that is all of it. */
function bare(title: string): string {
  const left = title.replace(/【[^】]*】|\[[^\]]*\]|（[^）]*）|\([^)]*\)/g, " ").trim();
  return plainName(left).length < 2 ? title : left;
}

/** Bandai's own English and Chinese names, which the catalogue leaves out. */
const SAME: [RegExp, string[]][] = [[/機動戦士ガンダム|机动战士高达/, ["Mobile Suit Gundam ", "機動戰士鋼彈", "機動戰士高達", "机动战士高达"]]];
export const alsoNamed = (names: string[]) => [...new Set([...names, ...names.flatMap((n) => SAME.flatMap(([by, to]) => (by.test(n) ? to.map((t) => n.replace(by, t)) : [])))])];

/** How well `title` names the anime of `names`: 0 is best, `null` not at all. */
export function matches(title: string, names: string[]): number | null {
  const told = plainName(title);
  const it = seasonOf(bare(title));
  const base = plainName(it.base);
  let best: number | null = null;
  for (const name of names) {
    const own = seasonOf(name);
    const wanted = plainName(own.base);
    // One letter is in every title.
    if (wanted.length < 2 || (wanted.length < 4 && /^[a-z0-9]+$/.test(wanted) && base !== wanted)) continue;
    const same = it.season === own.season;
    const rank = told === plainName(name) || plainName(bare(title)) === plainName(name) ? 0 : base === wanted ? (same ? 0 : 3) : told.includes(wanted) ? (same ? 1 : 4) : null;
    if (rank !== null && (best === null || rank < best)) best = rank;
  }
  return best;
}

/** Episode `n` among `all` of a platform. Bangumi goes on counting through the seasons, from
 * `first` for this one; platforms start each at 1, or go on too. */
export function partOf<T extends { index: number }>(all: T[], n: number, first: number): T | undefined {
  if (first <= 1) return all.find((e) => e.index === n);
  const least = Math.min(...all.map((e) => e.index));
  return all.find((e) => e.index === (least > 1 ? n : n - first + 1));
}
