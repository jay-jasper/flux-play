import { signal } from "nsh";
import { signedIn } from "./accounts";
import { go, type Screen } from "./app";

/** Whose videos a platform's screen shows in place of its channels. */
export interface Author {
  id: string;
  name: string;
}
export const authors = signal<Record<string, Author | null>>({});

const LISTED = new Set(["bilibili", "youtube", "tiktok"]);

/** Whether a platform lists an author's videos; 抖音 only for an account. */
export function listsAuthors(platform: string): boolean {
  return LISTED.has(platform) || (platform === "douyin" && signedIn("douyin"));
}

export function showAuthor(platform: string, author: Author | null) {
  authors.update((all) => ({ ...all, [platform]: author }));
  if (author) go(platform as Screen);
}
