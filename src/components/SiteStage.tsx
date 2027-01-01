import { Text, View, WebView, effect, openUrl, signal, untracked, type WebViewRef } from "nsh";
import { closeSite, links, openSite, site } from "../stores/anime";
import { disguised } from "../stores/office";
import { isSearch } from "../stores/sites";
import { pauseAll } from "../stores/sound";
import { aurora, glass } from "../ui/glass";
import { EDGE, IconButton, LIGHTS, Picker, Spinner, roomLeft, roomRight } from "../ui/kit";
import { SAFARI } from "../web/video";

/** Episodes often open in a new tab, which there is none of here: they open in the same view. */
const ONE_TAB = `(() => {
  if (window.__fluxTab) return;
  window.__fluxTab = true;
  window.open = (url) => { if (url) location.href = url; return window; };
  document.addEventListener("click", (e) => {
    const a = e.target.closest && e.target.closest("a[target]");
    if (a && a.target !== "_self") a.target = "_self";
  }, true);
})();`;

/** An official site's own page over the window: its player, its login, its rules. */
export function SiteStage() {
  pauseAll();
  const view = signal<WebViewRef | null>(null);
  const back = signal(false);
  const loading = signal(true);
  const problem = signal("");
  const at = signal("");
  const all = untracked(site)?.hint ? [] : untracked(links);
  // Another site's page cannot be told to be quiet for sure: under the disguise it goes, and comes
  // back where it was.
  const goOn = signal("");
  effect(() => {
    site();
    queueMicrotask(() => goOn.set(""));
  });
  effect(() => {
    if (disguised()) queueMicrotask(() => goOn.set(untracked(at)));
  });
  return (
    <View style={{ ...aurora(), position: "absolute", top: 0, left: 0, right: 0, bottom: 0 }}>
      <View desktop={{ windowDrag: true }} style={{ height: 72, paddingTop: 12, paddingLeft: LIGHTS, paddingRight: EDGE }}>
        <View class="flex-row items-center" desktop={{ windowDrag: true }} style={{ ...glass("bar"), height: 48, borderRadius: 24, paddingHorizontal: 8, gap: 4 }}>
          <IconButton icon="close" label="关闭网页" onPress={closeSite} />
          <View class="flex-1" style={{ minWidth: 0, paddingHorizontal: 8 }}>
            <Text class="text-[14px] font-semibold text-foreground line-clamp-1">{site()?.title ?? ""}</Text>
            <Text class="text-[12px] text-muted-foreground line-clamp-1">{problem() || site()?.hint || (site() && isSearch(site()!.place) ? `点开搜到的这一部，再选第 ${site()!.n} 话` : `在页面里选第 ${site()?.n ?? 1} 话`)}</Text>
          </View>
          {loading() ? <Spinner /> : null}
          {all.length > 1 ? (
            <Picker
              label="换网站"
              placement="bottom"
              chevron
              items={all.map((l) => ({ value: l.site, title: l.name }))}
              value={site()?.place.site ?? ""}
              onChange={(to) => {
                const next = all.find((l) => l.site === to);
                if (!next) return;
                problem.set("");
                loading.set(true);
                openSite(next, untracked(site)?.n ?? 1);
              }}
            />
          ) : null}
          <IconButton icon="back" label="网页后退" disabled={!back()} onPress={() => view()?.goBack()} />
          <IconButton icon="refresh" label="重新载入网页" onPress={() => view()?.reload()} />
          <IconButton icon="globe" label="在浏览器里打开" onPress={() => void openUrl(at() || site()!.place.url)} />
        </View>
      </View>
      <View class="flex-1 border border-border" style={{ minHeight: 0, marginLeft: roomLeft(), marginRight: roomRight(), marginBottom: EDGE, borderRadius: 24, overflow: "hidden", backgroundColor: "#fff" }}>
        {disguised() ? null : <WebView
          ref={(v: WebViewRef) => view.set(v)}
          src={goOn() || (site()?.place.url ?? "")}
          userAgent={SAFARI}
          injectedJavaScript={ONE_TAB}
          onLoad={() => loading.set(false)}
          onError={(e) => {
            loading.set(false);
            problem.set(`网页没能打开：${e.message}`);
          }}
          onNavigationStateChange={(e) => {
            at.set(e.url);
            back.set(e.canGoBack);
            loading.set(e.loading);
            if (e.loading) problem.set("");
          }}
          style={{ flex: 1 }}
        />}
      </View>
    </View>
  );
}
