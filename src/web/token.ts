/** Tells the app the token that the page keeps once somebody signed in. The one an earlier sign-in
 *  left there, here or signed out of since, goes first: `opening` tells this time from those, in the window's name, as the page empties its storage. */
export const tokenScript = (key: string, host: string, opening: string) => `(() => {
  if (location.hostname !== ${JSON.stringify(host)}) return;
  const key = ${JSON.stringify(key)}, both = [localStorage, sessionStorage];
  const page = location.href, path = location.pathname;
  let left = false;
  if (window.name !== ${JSON.stringify(opening)}) {
    left = both.some((s) => s.getItem(key));
    both.forEach((s) => s.removeItem(key));
    window.name = ${JSON.stringify(opening)};
  }
  const read = (raw) => {
    try {
      const kept = JSON.parse(raw);
      return kept && typeof kept === "object" ? kept.value || "" : raw;
    } catch { return raw; }
  };
  const timer = setInterval(() => {
    const token = both.map((s) => s.getItem(key)).filter(Boolean).map(read).find((t) => typeof t === "string" && t);
    if (!token) {
      // It went on as that earlier account before it was gone.
      if (left && location.pathname !== path) { left = false; location.replace(page); }
      return;
    }
    clearInterval(timer);
    window.nsh.postMessage(JSON.stringify({ token }));
  }, 700);
})();`;
