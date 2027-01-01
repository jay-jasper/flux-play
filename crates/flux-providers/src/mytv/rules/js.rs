//! Built-in QuickJS sandbox for Miru & Sora third-party anime JS extensions.
//!
//! Each call runs in a runtime of its own, without files or processes. It is stopped once its time is
//! over, may ask for so many pages of so many bytes, and reaches public addresses alone: never this
//! computer nor the network it is in.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use base64::Engine;
use flux_core::{FluxError, FluxResult, RoutePolicy};
use flux_net::NetworkRouter;
use rquickjs::{Context, Function, Runtime};
use scraper::Html;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use url::Url;

use crate::json::{first_text, list, text};

use super::read::{css, follow, said, text_of};
use super::{Format, Line, Rule, Rules, header_list, nothing, options, read_page};

/// Prefix for episode URLs that must be resolved through the JS extension's watch/extractStreamUrl hook.
pub(super) const JS_PLAY: &str = "jsplay:";

/// How long a call may take, waiting for its turn included.
const JS_TIMEOUT: Duration = Duration::from_secs(16);
/// How long it may run.
const RUNS: Duration = Duration::from_secs(14);
/// And for a search, where others wait behind it.
const SEARCHES: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 5 });
/// So many run at once.
const AT_ONCE: usize = 6;
/// The most requests a call may make, and bytes each may bring.
const REQUESTS: usize = 40;
pub(super) const PAGE: usize = 4 << 20;
/// The most a selection may bring, in bytes and elements.
const SELECTED: usize = 4 << 20;
const ELEMENTS: usize = 3000;

const PRELUDE: &str = r#"
var console = { log: function(){}, warn: function(){}, error: function(){}, info: function(){} };
function btoa(s) { return __flux_b64_encode(String(s)); }
function atob(s) { return __flux_b64_decode(String(s)); }

function __flux_make_resp(raw) {
  var r = JSON.parse(raw);
  return {
    ok: r.status >= 200 && r.status < 300,
    status: r.status,
    url: r.url,
    _data: r.body,
    text: async function() { return r.body; },
    json: async function() { return JSON.parse(r.body); }
  };
}

async function fetchv2(url, headers, method, body) {
  var raw = __flux_http(
    String(url || ""),
    String(method || "GET"),
    JSON.stringify(headers || {}),
    body == null ? "" : (typeof body === "string" ? body : JSON.stringify(body))
  );
  return __flux_make_resp(raw);
}

async function fetch(url, opts) {
  opts = opts || {};
  var raw = __flux_http(
    String(url || ""),
    String(opts.method || "GET"),
    JSON.stringify(opts.headers || {}),
    opts.body == null ? "" : (typeof opts.body === "string" ? opts.body : JSON.stringify(opts.body))
  );
  return __flux_make_resp(raw);
}

function __flux_wrap_node(n) {
  if (!n) return null;
  return {
    text: n.text || "",
    content: n.html || "",
    innerHTML: n.html || "",
    attrs: n.attrs || {},
    getAttributeText: function(k) { return (n.attrs && n.attrs[k]) || ""; },
    getAttribute: function(k) { return (n.attrs && n.attrs[k]) || ""; }
  };
}

class Extension {
  constructor() {
    this.webSite = globalThis.__flux_website || "";
  }
  async request(path, options) {
    options = options || {};
    var target = String(path || "");
    if (!/^https?:\/\//i.test(target) && this.webSite) {
      var base = this.webSite.replace(/\/+$/, "");
      target = target.startsWith("/") ? base + target : base + "/" + target;
    }
    var raw = __flux_http(
      target,
      String(options.method || "GET"),
      JSON.stringify(options.headers || {}),
      options.data == null ? (options.body == null ? "" : String(options.body)) : (typeof options.data === "string" ? options.data : JSON.stringify(options.data))
    );
    var r = JSON.parse(raw);
    try { return JSON.parse(r.body); } catch (_) { return r.body; }
  }
  querySelector(html, selector) {
    var arr = JSON.parse(__flux_select(String(html || ""), String(selector || ""), false));
    return arr.length > 0 ? __flux_wrap_node(arr[0]) : null;
  }
  querySelectorAll(html, selector) {
    var arr = JSON.parse(__flux_select(String(html || ""), String(selector || ""), true));
    return arr.map(__flux_wrap_node);
  }
  getAttributeText(html, selector, attr) {
    var node = this.querySelector(html, selector);
    return node ? node.getAttributeText(attr) : "";
  }
}
"#;

/// Parses a raw Miru or Sora JS script into a `Format::Js` rule.
pub(super) fn from_script(script: &str, from: &str, fallback_name: &str, fallback_site: &str) -> Option<Rule> {
    let trimmed = script.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Miru Extension metadata block: // ==MiruExtension== ... // ==/MiruExtension==
    if let Some(meta) = parse_miru_meta(trimmed) {
        let kind_type = meta.get("type").map(String::as_str).unwrap_or("bangumi").to_ascii_lowercase();
        if matches!(kind_type.as_str(), "fikushon" | "manga" | "novel") {
            return None;
        }
        let name = meta
            .get("name")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_name(fallback_name, from));
        let website = meta
            .get("website")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_site.to_string());
        return Some(Rule {
            name,
            format: Format::Js,
            rule: json!({ "kind": "miru", "website": website, "script": trimmed, "scriptUrl": from }),
            from: from.to_string(),
            off: false,
        });
    }

    // 2. Sora JS module (exposes searchResults / extractEpisodes / extractStreamUrl)
    if trimmed.contains("searchResults") && (trimmed.contains("extractEpisodes") || trimmed.contains("extractStreamUrl")) {
        let name = default_name(fallback_name, from);
        return Some(Rule {
            name,
            format: Format::Js,
            rule: json!({ "kind": "sora", "website": fallback_site, "script": trimmed, "scriptUrl": from }),
            from: from.to_string(),
            off: false,
        });
    }

    None
}

/// Recognizes inline JS rule JSON (`{ "format": "js", "name": "...", "script": "..." }`).
pub(super) fn from_value(v: &Value, from: &str) -> Option<(Vec<Rule>, usize)> {
    if !text(v, "/format").eq_ignore_ascii_case("js") {
        return None;
    }
    let script = text(v, "/script");
    if script.is_empty() {
        return Some((vec![], 1));
    }
    let name = text(v, "/name");
    let site = first_text(v, &["/website", "/baseUrl", "/site"]);
    let kind = text(v, "/kind");
    if let Some(mut rule) = from_script(&script, from, &name, &site) {
        if !kind.is_empty() {
            rule.rule["kind"] = Value::String(kind);
        }
        return Some((vec![rule], 0));
    }
    if name.is_empty() {
        return Some((vec![], 1));
    }
    let kind = if kind.is_empty() { "sora" } else { &kind };
    Some((
        vec![Rule {
            name,
            format: Format::Js,
            rule: json!({ "kind": kind, "website": site, "script": script, "scriptUrl": text(v, "/scriptUrl") }),
            from: from.to_string(),
            off: false,
        }],
        0,
    ))
}

/// Resolves a Sora module manifest JSON (with `scriptUrl`) by fetching its remote `.js` script.
pub(super) async fn from_manifest(rules: &Rules, v: &Value, from: &str) -> Option<Rule> {
    let script_url = text(v, "/scriptUrl");
    if !script_url.starts_with("http://") && !script_url.starts_with("https://") {
        return None;
    }
    let page = rules.page(&script_url, HashMap::new()).await.ok()?;
    let name = first_text(v, &["/sourceName", "/name"]);
    let site = first_text(v, &["/baseUrl", "/website"]);
    let mut rule = from_script(&page.body, &script_url, &name, &site)?;
    rule.from = from.to_string();
    Some(rule)
}

/// Probes a bare `.js` URL as a Miru or Sora extension script.
pub(super) async fn probe(rules: &Rules, address: &str) -> Option<Rule> {
    let trimmed = address.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return None;
    }
    let page = rules.page(trimmed, HashMap::new()).await.ok()?;
    from_script(&page.body, trimmed, "", "")
}

pub(super) async fn search(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String, String)>> {
    let kind = rule.get_or("/kind", "sora");
    let invoke = if kind == "miru" {
        format!("__miru.search({}, 1)", json!(words))
    } else {
        format!("searchResults({})", json!(words))
    };
    let val = run_for(rules.scripts.clone(), rule, &invoke, SEARCHES).await?;
    let val = unwrap_json_string(val);
    let items = val.as_array().cloned().unwrap_or_default();
    let base = rule.get("/website");

    let mut out = vec![];
    for item in items {
        let title = first_text(&item, &["/title", "/name"]);
        let raw_url = first_text(&item, &["/url", "/href", "/id"]);
        let url = if raw_url.starts_with("http") || base.is_empty() {
            raw_url
        } else {
            follow(&base, &raw_url).unwrap_or(raw_url)
        };
        let cover = first_text(&item, &["/cover", "/image", "/poster"]);
        let cover = if cover.is_empty() || base.is_empty() {
            cover
        } else {
            follow(&base, &cover).unwrap_or(cover)
        };
        if !title.is_empty() && !url.is_empty() {
            out.push((title, url, cover));
        }
    }
    Ok(out)
}

pub(super) async fn episodes(rules: &Rules, rule: &Rule, at: &str) -> FluxResult<Vec<Line>> {
    let kind = rule.get_or("/kind", "sora");
    let invoke = if kind == "miru" {
        format!("__miru.detail({})", json!(at))
    } else {
        format!("extractEpisodes({})", json!(at))
    };
    let val = run_js(rules.scripts.clone(), rule, &invoke).await?;
    let val = unwrap_json_string(val);

    let mut lines = vec![];
    if kind == "miru" {
        for group in list(&val, "/episodes") {
            let mut line = vec![];
            for ep in list(group, "/urls") {
                let name = first_text(ep, &["/name", "/title"]);
                let url = first_text(ep, &["/url", "/href"]);
                if !url.is_empty() {
                    line.push((if name.is_empty() { "正片".to_string() } else { name }, format!("{JS_PLAY}{url}")));
                }
            }
            if !line.is_empty() {
                lines.push(line);
            }
        }
    } else {
        let mut line = vec![];
        for (idx, ep) in val.as_array().into_iter().flatten().enumerate() {
            let url = first_text(ep, &["/href", "/url", "/id"]);
            if url.is_empty() {
                continue;
            }
            let num = ep.get("number").map(said).unwrap_or_default();
            let title = first_text(ep, &["/title", "/name"]);
            let label = if !title.is_empty() {
                title
            } else if !num.is_empty() {
                format!("第{num}话")
            } else {
                format!("第{}话", idx + 1)
            };
            line.push((label, format!("{JS_PLAY}{url}")));
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    Ok(lines)
}

pub(super) async fn play_stream(rules: &Rules, rule: &Rule, ep_url: &str) -> FluxResult<(String, HashMap<String, String>)> {
    let kind = rule.get_or("/kind", "sora");
    let invoke = if kind == "miru" {
        format!("__miru.watch({})", json!(ep_url))
    } else {
        format!("extractStreamUrl({})", json!(ep_url))
    };
    let val = run_js(rules.scripts.clone(), rule, &invoke).await?;
    let val = unwrap_json_string(val);

    let mut headers = rule.video_headers();
    let url = match &val {
        Value::String(s) => s.trim().to_string(),
        Value::Object(_) => {
            for (k, v) in header_list(val.get("headers")) {
                headers.insert(k, v);
            }
            let direct = first_text(&val, &["/url", "/stream", "/src"]);
            if !direct.is_empty() {
                direct
            } else {
                list(&val, "/streams")
                    .first()
                    .map(|s| match s {
                        Value::String(u) => u.clone(),
                        _ => first_text(s, &["/streamUrl", "/url", "/stream"]),
                    })
                    .unwrap_or_default()
            }
        }
        _ => String::new(),
    };

    if url.is_empty() {
        return Err(nothing("JS 扩展没有返回播放地址"));
    }
    Ok((url, headers))
}

/// Tells a call that it is over.
#[derive(Clone)]
struct Clock {
    until: Instant,
    over: Arc<AtomicBool>,
}

impl Clock {
    fn left(&self) -> Option<Duration> {
        if self.over.load(Ordering::Relaxed) { None } else { self.until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) }
    }
}

/// Ends the call when who asked is gone.
struct Ender(Arc<AtomicBool>);

impl Drop for Ender {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

async fn run_js(router: Arc<NetworkRouter>, rule: &Rule, invoke_expr: &str) -> FluxResult<Value> {
    run_for(router, rule, invoke_expr, RUNS).await
}

pub(super) async fn run_for(router: Arc<NetworkRouter>, rule: &Rule, invoke_expr: &str, runs: Duration) -> FluxResult<Value> {
    static TURNS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(AT_ONCE)));
    let kind = rule.get_or("/kind", "sora");
    let website = rule.get("/website");
    let script = prepare_script(&rule.get("/script"), &kind);
    let invoke = invoke_expr.to_string();
    let handle = tokio::runtime::Handle::current();
    let late = || FluxError::NetworkTimeout("JS 扩展执行超时".to_string());

    let work = async move {
        let turn = TURNS.clone().acquire_owned().await.map_err(|e| FluxError::Internal(e.to_string()))?;
        let clock = Clock { until: Instant::now() + runs, over: Arc::default() };
        let _ender = Ender(clock.over.clone());
        let task = tokio::task::spawn_blocking(move || {
            // The place is taken until the thread is truly free.
            let _turn = turn;
            let done = eval_in_sandbox(router, handle, &website, &script, &invoke, &clock);
            if clock.left().is_none() { Err(FluxError::NetworkTimeout("JS 扩展执行超时".to_string())) } else { done }
        });
        task.await.map_err(|e| FluxError::Internal(format!("JS 沙箱线程错误：{e}")))?
    };
    tokio::time::timeout(JS_TIMEOUT, work).await.map_err(|_| late())?
}

fn eval_in_sandbox(
    router: Arc<NetworkRouter>,
    handle: tokio::runtime::Handle,
    website: &str,
    script: &str,
    invoke: &str,
    clock: &Clock,
) -> FluxResult<Value> {
    let rt = Runtime::new().map_err(|e| FluxError::Internal(format!("初始化 JS 引擎失败：{e}")))?;
    rt.set_memory_limit(32 * 1024 * 1024);
    rt.set_max_stack_size(1024 * 1024);
    let ticking = clock.clone();
    rt.set_interrupt_handler(Some(Box::new(move || ticking.left().is_none())));
    let ctx = Context::full(&rt).map_err(|e| FluxError::Internal(format!("创建 JS 上下文失败：{e}")))?;

    let http_router = router.clone();
    let http_handle = handle.clone();
    let website_owned = website.to_string();
    let http_clock = clock.clone();
    let asked = AtomicUsize::new(0);

    ctx.with(|ctx| -> FluxResult<()> {
        let globals = ctx.globals();
        globals
            .set("__flux_website", website_owned)
            .map_err(|e| FluxError::Internal(e.to_string()))?;

        let http_fn = Function::new(ctx.clone(), move |url: String, method: String, headers_json: String, body: String| -> String {
            let mut headers = HashMap::new();
            if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&headers_json) {
                for (k, v) in map {
                    headers.insert(k, said(&v));
                }
            }
            let refused = |why: &str| json!({ "status": 0, "url": url, "body": "", "error": why }).to_string();
            let Some(left) = http_clock.left() else { return refused("超时") };
            if asked.fetch_add(1, Ordering::Relaxed) >= REQUESTS {
                return refused("请求太多");
            }
            let opts = options(headers);
            let work = async {
                let resp = if method.eq_ignore_ascii_case("post") {
                    if let Ok(json_body) = serde_json::from_str::<Value>(&body) {
                        http_router.post_json(RoutePolicy::Direct, &url, &json_body, &opts).await
                    } else {
                        let pairs: Vec<(String, String)> = url::form_urlencoded::parse(body.as_bytes())
                            .map(|(k, v)| (k.into_owned(), v.into_owned()))
                            .collect();
                        let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                        http_router.post_form(RoutePolicy::Direct, &url, &refs, &opts).await
                    }
                } else {
                    http_router.get_response(RoutePolicy::Direct, &url, &opts).await
                };
                match resp {
                    Ok(got) => {
                        let status = got.status;
                        let final_url = got.final_url.clone();
                        let text = read_page(got).map(|p| p.body).unwrap_or_default();
                        json!({ "status": status, "url": final_url, "body": text }).to_string()
                    }
                    Err(e) => refused(&e.to_string()),
                }
            };
            http_handle.block_on(async { tokio::time::timeout(left, work).await }).unwrap_or_else(|_| refused("超时"))
        })
        .map_err(|e| FluxError::Internal(e.to_string()))?;

        let select_clock = clock.clone();
        let select_fn = Function::new(ctx.clone(), move |html: String, selector: String, all: bool| -> String {
            let Ok(sel) = css(&selector) else { return "[]".to_string() };
            let doc = Html::parse_document(&html);
            let mut nodes = vec![];
            let mut size = 0;
            for elem in doc.select(&sel).take(ELEMENTS) {
                let mut attrs = serde_json::Map::new();
                for (k, v) in elem.value().attrs() {
                    attrs.insert(k.to_string(), Value::String(v.to_string()));
                }
                let (text, inner) = (text_of(elem), elem.inner_html());
                // What stands within others is told again with each of them.
                size += text.len() + inner.len();
                if size > SELECTED || select_clock.left().is_none() {
                    break;
                }
                nodes.push(json!({
                    "text": text,
                    "html": inner,
                    "attrs": attrs,
                }));
                if !all {
                    break;
                }
            }
            Value::Array(nodes).to_string()
        })
        .map_err(|e| FluxError::Internal(e.to_string()))?;

        let b64_enc = Function::new(ctx.clone(), |s: String| -> String {
            base64::engine::general_purpose::STANDARD.encode(s.as_bytes())
        })
        .map_err(|e| FluxError::Internal(e.to_string()))?;

        let b64_dec = Function::new(ctx.clone(), |s: String| -> String {
            base64::engine::general_purpose::STANDARD
                .decode(s.trim().as_bytes())
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .unwrap_or_default()
        })
        .map_err(|e| FluxError::Internal(e.to_string()))?;

        globals.set("__flux_http", http_fn).map_err(|e| FluxError::Internal(e.to_string()))?;
        globals.set("__flux_select", select_fn).map_err(|e| FluxError::Internal(e.to_string()))?;
        globals.set("__flux_b64_encode", b64_enc).map_err(|e| FluxError::Internal(e.to_string()))?;
        globals.set("__flux_b64_decode", b64_dec).map_err(|e| FluxError::Internal(e.to_string()))?;

        let program = format!(
            "{PRELUDE}\n{script}\nPromise.resolve().then(function(){{ return {invoke}; }}).then(function(r){{ globalThis.__flux_result = JSON.stringify(r === undefined ? null : r); }}).catch(function(e){{ globalThis.__flux_error = String(e && e.message ? e.message : e); }});"
        );
        ctx.eval::<(), _>(program)
            .map_err(|e| FluxError::ParseError(format!("JS 扩展语法或运行错误：{e}")))?;
        // A job that fails does not stop those after it, so the clock must.
        while clock.left().is_some() && ctx.execute_pending_job() {}
        Ok(())
    })?;

    ctx.with(|ctx| -> FluxResult<Value> {
        let globals = ctx.globals();
        if let Ok(err) = globals.get::<_, String>("__flux_error") {
            if !err.is_empty() {
                // Out of memory, the engine has no room left for an error of its own.
                let why = if err == "null" { "内存用完了" } else { &err };
                return Err(FluxError::ParseError(format!("JS 扩展运行报错：{why}")));
            }
        }
        let raw: String = globals
            .get("__flux_result")
            .unwrap_or_else(|_| "null".to_string());
        serde_json::from_str(&raw).map_err(|_| FluxError::ParseError("JS 扩展返回值无法解析".to_string()))
    })
}

fn prepare_script(script: &str, kind: &str) -> String {
    if kind != "miru" {
        return script.to_string();
    }
    let rewritten = script
        .replacen("export default class extends", "const __MiruExt = class extends", 1)
        .replacen("export default class ", "const __MiruExt = class ", 1);
    format!("{rewritten}\nvar __miru = new __MiruExt();")
}

fn parse_miru_meta(script: &str) -> Option<HashMap<String, String>> {
    let start = script.find("==MiruExtension==")?;
    let rest = &script[start..];
    let end = rest.find("==/MiruExtension==")?;
    let mut map = HashMap::new();
    for line in rest[..end].lines().skip(1) {
        let clean = line.trim().trim_start_matches("//").trim();
        if let Some(after_at) = clean.strip_prefix('@') {
            if let Some((k, v)) = after_at.split_once(char::is_whitespace) {
                map.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
    }
    (!map.is_empty()).then_some(map)
}

fn default_name(fallback: &str, from: &str) -> String {
    if !fallback.trim().is_empty() {
        return fallback.trim().to_string();
    }
    Url::parse(from)
        .ok()
        .and_then(|u| {
            u.path_segments()
                .and_then(|s| s.last())
                .map(|f| f.trim_end_matches(".js").to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| u.host_str().map(str::to_string))
        })
        .unwrap_or_else(|| "JS 扩展".to_string())
}

fn unwrap_json_string(v: Value) -> Value {
    match v {
        Value::String(s) => serde_json::from_str::<Value>(&s).unwrap_or(Value::String(s)),
        other => other,
    }
}
