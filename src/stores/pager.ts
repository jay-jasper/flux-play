import { signal, untracked } from "nsh";
import { message } from "../bridge/engine";

export interface Page<T> {
  items: T[];
  /** The next page's cursor; `null` at the end. */
  next: string | null;
}

/** A list loaded page by page. Answers that come after a reload are dropped. */
export interface Pager<T> {
  items: () => T[];
  /** The first page is loading. */
  loading: () => boolean;
  loadingMore: () => boolean;
  error: () => string;
  hasMore: () => boolean;
  /** Loads the first page unless it was. */
  start: () => void;
  reload: () => void;
  more: () => void;
}

export function createPager<T>(load: (cursor: string) => Promise<Page<T>>, key: (item: T) => string): Pager<T> {
  const items = signal<T[]>([]);
  // A list that waits for its start shows as loading, not as empty.
  const loading = signal(true);
  const loadingMore = signal(false);
  const error = signal("");
  const next = signal<string | null>(null);
  let run = 0;
  let started = false;

  async function fetch(cursor: string, first: boolean) {
    const mine = first ? ++run : run;
    (first ? loading : loadingMore).set(true);
    error.set("");
    try {
      const page = await load(cursor);
      if (mine !== run) return;
      const old = first ? [] : untracked(items);
      const seen = new Set(old.map(key));
      const fresh = page.items.filter((i) => !seen.has(key(i)) && seen.add(key(i)));
      items.set([...old, ...fresh]);
      // A page with nothing new would be asked for again and again.
      next.set(fresh.length > 0 ? page.next : null);
    } catch (e) {
      if (mine === run) error.set(message(e));
    } finally {
      if (mine === run) (first ? loading : loadingMore).set(false);
    }
  }

  const reload = () =>
    untracked(() => {
      started = true;
      loadingMore.set(false);
      items.set([]);
      next.set(null);
      void fetch("", true);
    });

  return {
    items,
    loading,
    loadingMore,
    error,
    hasMore: () => next() !== null,
    start: () => {
      if (!started) reload();
    },
    reload,
    more: () =>
      untracked(() => {
        const cursor = next();
        if (cursor !== null && !loading() && !loadingMore()) void fetch(cursor, false);
      }),
  };
}

/** A pager of a source paged by number, which ends with an empty page. */
export function numbered<T>(load: (page: number) => Promise<T[]>, key: (item: T) => string): Pager<T> {
  return createPager<T>(async (cursor) => {
    const page = cursor ? Number(cursor) : 1;
    const items = await load(page);
    return { items, next: items.length > 0 ? String(page + 1) : null };
  }, key);
}

/** Keeps a pager per key, so coming back to a list finds it as it was. */
export function pagers<T>(make: (key: string) => Pager<T>): (key: string) => Pager<T> {
  const kept = new Map<string, Pager<T>>();
  return (key) => {
    let p = kept.get(key);
    if (!p) {
      p = make(key);
      kept.set(key, p);
    }
    return p;
  };
}
