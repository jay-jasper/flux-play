mod guard;

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use flux_core::{FluxError, FluxResult, RoutePolicy};
pub use reqwest::Response;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, LOCATION, RANGE, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;

pub const DEFAULT_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub url: String,
}

#[derive(Debug, Clone)]
pub struct RequestOptions {
    pub headers: HashMap<String, String>,
    pub timeout: Duration,
    pub max_retries: u32,
}

impl Default for RequestOptions {
    fn default() -> Self {
        Self {
            headers: HashMap::new(),
            timeout: Duration::from_secs(10),
            max_retries: 2,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Bytes,
    pub final_url: String,
}

/// The most a body held in memory may have, so that no answer fills it all.
const MOST: usize = 96 << 20;

/// Headers every server may see, for they say nothing of an account.
fn is_ordinary(name: &str) -> bool {
    const ORDINARY: &[&str] = &["user-agent", "referer", "origin", "range", "if-range", "content-type", "cache-control", "pragma", "dnt", "x-requested-with"];
    let name = name.to_ascii_lowercase();
    ORDINARY.contains(&name.as_str()) || name.starts_with("accept") || name.starts_with("sec-")
}

/// `headers`, which are for the server of `own`, as they may be sent to `to`: another server hears nothing of an account.
pub fn headers_for(headers: &HashMap<String, String>, own: &str, to: &str) -> HashMap<String, String> {
    let of = |url: &str| url::Url::parse(url).ok().map(|u| u.origin());
    let same = of(own).is_some_and(|o| Some(o) == of(to));
    headers.iter().filter(|(name, _)| same || is_ordinary(name)).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// The same connection settings twice.
#[derive(Clone)]
struct Clients {
    follows: reqwest::Client,
    /// Gives redirects back instead of following them.
    stays: reqwest::Client,
}

pub struct NetworkRouter {
    direct_client: Clients,
    /// Hands bodies over as sent, for servers that mislabel their compression.
    undecoded_client: reqwest::Client,
    /// Speaks HTTP/1.1 alone, from which a connection can go on as a socket.
    socket_client: reqwest::Client,
    proxy_state: Arc<RwLock<(Option<ProxyConfig>, Clients)>>,
    /// The most a body may have.
    most: usize,
    /// Refuses the addresses of this computer and its network.
    guard: Option<guard::Guard>,
}

impl NetworkRouter {
    pub fn new(overseas_proxy: Option<ProxyConfig>) -> FluxResult<Self> {
        let direct_client = build_client(None, None)?;
        let proxy_client = build_client(overseas_proxy.as_ref(), None)?;
        Ok(Self {
            direct_client,
            socket_client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(8))
                .http1_only()
                .no_proxy()
                .build()
                .map_err(|e| FluxError::Internal(format!("failed to build http client: {e}")))?,
            undecoded_client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .no_proxy()
                .no_gzip()
                .no_brotli()
                .no_deflate()
                .build()
                .map_err(map_reqwest_error)?,
            proxy_state: Arc::new(RwLock::new((overseas_proxy, proxy_client))),
            most: MOST,
            guard: None,
        })
    }

    /// The same connections, for answers of at most `most` bytes.
    pub fn at_most(&self, most: usize) -> Self {
        Self {
            direct_client: self.direct_client.clone(),
            undecoded_client: self.undecoded_client.clone(),
            socket_client: self.socket_client.clone(),
            proxy_state: self.proxy_state.clone(),
            most,
            guard: self.guard.clone(),
        }
    }

    /// For code that is not the app's own: it reaches public addresses alone, also where a name or a
    /// redirect leads, and always directly.
    pub fn public_only(&self, most: usize) -> FluxResult<Self> {
        Self::guarded(guard::Guard::default(), None, most)
    }

    /// For addresses that someone else's list names: as `public_only`, but by the user's proxy where a request asks for it.
    pub fn outward(&self) -> FluxResult<Self> {
        Self::guarded(guard::Guard::outward(), self.overseas_proxy(), self.most)
    }

    /// Whether an address leads out of this computer and its network.
    pub async fn leads_out(url: &str) -> bool {
        guard::Guard::outward().leads_out(url).await
    }

    fn guarded(guard: guard::Guard, proxy: Option<ProxyConfig>, most: usize) -> FluxResult<Self> {
        let build = |b: reqwest::ClientBuilder| {
            b.connect_timeout(Duration::from_secs(5))
                .no_proxy()
                .dns_resolver(Arc::new(guard.clone()))
                .redirect(guard.redirects())
                .build()
                .map_err(|e| FluxError::Internal(format!("failed to build http client: {e}")))
        };
        Ok(Self {
            undecoded_client: build(reqwest::Client::builder().no_gzip().no_brotli().no_deflate())?,
            socket_client: build(reqwest::Client::builder().http1_only())?,
            direct_client: build_client(None, Some(&guard))?,
            proxy_state: Arc::new(RwLock::new((proxy.clone(), build_client(proxy.as_ref(), Some(&guard))?))),
            most,
            guard: Some(guard),
        })
    }

    /// Lets tests reach the server they started themselves. Not in the app: only the tests of other
    /// crates ask for the feature.
    #[cfg(any(test, feature = "test-allowance"))]
    pub fn allow_for_test(&self, at: std::net::SocketAddr) {
        if let Some(guard) = &self.guard {
            guard.allow(at);
        }
    }

    fn may(&self, url: &str) -> FluxResult<()> {
        match &self.guard {
            Some(guard) => guard.check(url),
            None => Ok(()),
        }
    }

    pub fn set_overseas_proxy(&self, proxy: Option<ProxyConfig>) -> FluxResult<()> {
        let client = build_client(proxy.as_ref(), self.guard.as_ref())?;
        let mut guard = self
            .proxy_state
            .write()
            .map_err(|e| FluxError::Internal(format!("proxy lock poisoned: {e}")))?;
        *guard = (proxy, client);
        Ok(())
    }

    pub fn overseas_proxy(&self) -> Option<ProxyConfig> {
        self.proxy_state
            .read()
            .ok()
            .and_then(|g| g.0.clone())
    }

    fn client_for(&self, policy: RoutePolicy) -> reqwest::Client {
        self.clients_for(policy).follows
    }

    /// Asks for `url`. The client follows redirects itself and keeps logins from other servers, as far as it knows
    /// them; with headers it does not know each redirect is followed here. The second part of an error tells
    /// whether there was no connection.
    async fn ask(&self, policy: RoutePolicy, url: &str, mut headers: HeaderMap, timeout: Option<Duration>) -> Result<reqwest::Response, (FluxError, bool)> {
        let plain = |e: FluxError| (e, false);
        let failed = |e: reqwest::Error| {
            let connecting = e.is_connect();
            (map_reqwest_error(e), connecting)
        };
        self.may(url).map_err(plain)?;
        let clients = self.clients_for(policy);
        let known = ["authorization", "cookie", "cookie2", "proxy-authorization", "www-authenticate"];
        if headers.keys().all(|k| is_ordinary(k.as_str()) || known.contains(&k.as_str())) {
            let ask = clients.follows.get(url).headers(headers);
            return timeout.into_iter().fold(ask, |a, t| a.timeout(t)).send().await.map_err(failed);
        }
        let start = Instant::now();
        let mut at = url::Url::parse(url).map_err(|_| plain(FluxError::InvalidArgument("地址不对".to_string())))?;
        for _ in 0..10 {
            let ask = clients.stays.get(at.clone()).headers(headers.clone());
            let got = timeout.into_iter().fold(ask, |a, t| a.timeout(t.saturating_sub(start.elapsed()))).send().await.map_err(failed)?;
            let to = got.headers().get(LOCATION).filter(|_| got.status().is_redirection()).and_then(|l| std::str::from_utf8(l.as_bytes()).ok());
            let Some(next) = to.and_then(|l| at.join(l).ok()) else { return Ok(got) };
            self.may(next.as_str()).map_err(plain)?;
            if next.origin() != at.origin() {
                let secret: Vec<HeaderName> = headers.keys().filter(|k| !is_ordinary(k.as_str())).cloned().collect();
                secret.iter().for_each(|k| { headers.remove(k); });
            }
            at = next;
        }
        Err(plain(FluxError::Network("too many redirects".to_string())))
    }

    fn clients_for(&self, policy: RoutePolicy) -> Clients {
        match policy {
            RoutePolicy::Direct => self.direct_client.clone(),
            RoutePolicy::Proxy => self
                .proxy_state
                .read()
                .map(|g| g.1.clone())
                .unwrap_or_else(|_| self.direct_client.clone()),
        }
    }

    pub async fn get_response(
        &self,
        policy: RoutePolicy,
        url: &str,
        opts: &RequestOptions,
    ) -> FluxResult<HttpResponse> {
        let header_map = build_headers(&opts.headers)?;

        let mut last_err = None;
        let attempts = opts.max_retries.saturating_add(1);
        for attempt in 0..attempts {
            match self.ask(policy, url, header_map.clone(), Some(opts.timeout)).await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    if (status == 502 || status == 503 || status == 504 || status == 429)
                        && attempt + 1 < attempts
                    {
                        tokio::time::sleep(Duration::from_millis(120 * (1 << attempt))).await;
                        continue;
                    }
                    // A body that breaks off is asked for again too.
                    match collect_response(resp, self.most).await {
                        Err(err) if attempt + 1 < attempts && !matches!(err, FluxError::ParseError(_)) => {
                            last_err = Some(err);
                            tokio::time::sleep(Duration::from_millis(120 * (1 << attempt))).await;
                        }
                        done => return done,
                    }
                }
                Err((mapped, connecting)) => {
                    // Where a network lets nothing through, asking on and on only keeps the user waiting.
                    let shut = policy == RoutePolicy::Proxy && connecting && attempt > 0;
                    let refused = matches!(mapped, FluxError::InvalidArgument(_));
                    if attempt + 1 < attempts && !shut && !refused {
                        last_err = Some(mapped);
                        tokio::time::sleep(Duration::from_millis(120 * (1 << attempt))).await;
                        continue;
                    }
                    return Err(mapped);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| FluxError::Network("request failed".to_string())))
    }

    pub async fn get_text(
        &self,
        policy: RoutePolicy,
        url: &str,
        opts: &RequestOptions,
    ) -> FluxResult<String> {
        let resp = self.get_response(policy, url, opts).await?;
        if resp.status == 403 || resp.status == 410 {
            return Err(FluxError::CdnExpired(format!("HTTP {} for {}", resp.status, url)));
        }
        if resp.status >= 400 {
            return Err(FluxError::Network(format!("HTTP {} for {}", resp.status, url)));
        }
        String::from_utf8(resp.body.to_vec())
            .map_err(|e| FluxError::ParseError(format!("invalid utf-8 response: {e}")))
    }

    pub async fn get_json<T: DeserializeOwned>(
        &self,
        policy: RoutePolicy,
        url: &str,
        opts: &RequestOptions,
    ) -> FluxResult<T> {
        let text = self.get_text(policy, url, opts).await?;
        serde_json::from_str(&text)
            .map_err(|e| FluxError::ParseError(format!("json parse failed: {e}")))
    }

    pub async fn get_bytes_range(
        &self,
        policy: RoutePolicy,
        url: &str,
        start: u64,
        end: Option<u64>,
        headers: &HashMap<String, String>,
        timeout: Duration,
    ) -> FluxResult<HttpResponse> {
        let mut header_map = build_headers(headers)?;
        let range_val = match end {
            Some(e) => format!("bytes={start}-{e}"),
            None => format!("bytes={start}-"),
        };
        header_map.insert(
            RANGE,
            HeaderValue::from_str(&range_val)
                .map_err(|e| FluxError::InvalidArgument(format!("bad range header: {e}")))?,
        );

        let resp = self.ask(policy, url, header_map, Some(timeout)).await.map_err(|(e, _)| e)?;
        collect_response(resp, self.most).await
    }

    /// Opens a response without reading its body, for bodies too large to hold in memory.
    /// Only connecting is bounded in time; the caller reads chunks with `Response::chunk`.
    pub async fn open_stream(
        &self,
        policy: RoutePolicy,
        url: &str,
        headers: &HashMap<String, String>,
    ) -> FluxResult<reqwest::Response> {
        self.ask(policy, url, build_headers(headers)?, None).await.map_err(|(e, _)| e)
    }

    /// Opens a WebSocket at `url` (`https`), directly: the connection after its handshake.
    pub async fn open_socket(&self, url: &str, headers: &HashMap<String, String>) -> FluxResult<reqwest::Upgraded> {
        self.may(url)?;
        let answer = self
            .socket_client
            .get(url)
            .headers(build_headers(headers)?)
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            // Any 16 bytes in base64: it only keeps caches from answering.
            .header("Sec-WebSocket-Key", "Zmx1eHBsYXktc29ja2V0IQ==")
            .send()
            .await
            .map_err(map_reqwest_error)?;
        if answer.status().as_u16() != 101 {
            return Err(FluxError::Network(format!("HTTP {}", answer.status().as_u16())));
        }
        answer.upgrade().await.map_err(map_reqwest_error)
    }

    /// The text of a body sent as raw DEFLATE (HTTP's `deflate` means zlib, which `get_text` reads).
    pub async fn get_raw_deflate_text(&self, url: &str) -> FluxResult<String> {
        self.may(url)?;
        let resp = self
            .undecoded_client
            .get(url)
            .headers(build_headers(&HashMap::new())?)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let resp = collect_response(resp, self.most).await?;
        if resp.status >= 400 {
            return Err(FluxError::Network(format!("HTTP {} for {url}", resp.status)));
        }
        let mut text = String::new();
        // A plain body stays as it is. A small one may unpack to more than there is memory.
        match flate2::read::DeflateDecoder::new(&resp.body[..]).take(self.most as u64 + 1).read_to_string(&mut text) {
            Ok(n) if n > self.most => Err(too_long(self.most)),
            Ok(_) => Ok(text),
            Err(_) => String::from_utf8(resp.body.to_vec())
                .map_err(|e| FluxError::ParseError(e.to_string())),
        }
    }

    /// Lists a WebDAV collection one level deep.
    pub async fn propfind(&self, policy: RoutePolicy, url: &str) -> FluxResult<HttpResponse> {
        self.may(url)?;
        let method = reqwest::Method::from_bytes(b"PROPFIND")
            .map_err(|e| FluxError::Internal(e.to_string()))?;
        let resp = self
            .client_for(policy)
            .request(method, url)
            .headers(build_headers(&HashMap::new())?)
            .header("Depth", "1")
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(map_reqwest_error)?;
        collect_response(resp, self.most).await
    }

    /// Posts `form` as a web form.
    pub async fn post_form(
        &self,
        policy: RoutePolicy,
        url: &str,
        form: &[(&str, &str)],
        opts: &RequestOptions,
    ) -> FluxResult<HttpResponse> {
        self.may(url)?;
        let resp = self
            .client_for(policy)
            .post(url)
            .headers(build_headers(&opts.headers)?)
            .form(form)
            .timeout(opts.timeout)
            .send()
            .await
            .map_err(map_reqwest_error)?;
        collect_response(resp, self.most).await
    }

    pub async fn delete(&self, policy: RoutePolicy, url: &str, opts: &RequestOptions) -> FluxResult<HttpResponse> {
        self.may(url)?;
        let ask = self.client_for(policy).delete(url).headers(build_headers(&opts.headers)?).timeout(opts.timeout);
        collect_response(ask.send().await.map_err(map_reqwest_error)?, self.most).await
    }

    pub async fn post_json(
        &self,
        policy: RoutePolicy,
        url: &str,
        body: &serde_json::Value,
        opts: &RequestOptions,
    ) -> FluxResult<HttpResponse> {
        self.may(url)?;
        let client = self.client_for(policy);
        let header_map = build_headers(&opts.headers)?;
        let resp = client
            .post(url)
            .headers(header_map)
            .json(body)
            .timeout(opts.timeout)
            .send()
            .await
            .map_err(map_reqwest_error)?;
        collect_response(resp, self.most).await
    }

    pub async fn post_bytes(
        &self,
        policy: RoutePolicy,
        url: &str,
        content_type: &str,
        body: Vec<u8>,
        opts: &RequestOptions,
    ) -> FluxResult<HttpResponse> {
        self.may(url)?;
        let client = self.client_for(policy);
        let mut header_map = build_headers(&opts.headers)?;
        if let Ok(val) = HeaderValue::from_str(content_type) {
            header_map.insert(reqwest::header::CONTENT_TYPE, val);
        }
        let resp = client
            .post(url)
            .headers(header_map)
            .body(body)
            .timeout(opts.timeout)
            .send()
            .await
            .map_err(map_reqwest_error)?;
        collect_response(resp, self.most).await
    }
}

fn build_client(proxy: Option<&ProxyConfig>, guard: Option<&guard::Guard>) -> FluxResult<Clients> {
    let built = |b: reqwest::ClientBuilder| b.build().map_err(|e| FluxError::Internal(format!("failed to build http client: {e}")));
    let plain = || client_builder(proxy, guard);
    Ok(Clients { follows: built(plain()?)?, stays: built(plain()?.redirect(reqwest::redirect::Policy::none()))? })
}

fn client_builder(proxy: Option<&ProxyConfig>, guard: Option<&guard::Guard>) -> FluxResult<reqwest::ClientBuilder> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .pool_idle_timeout(Duration::from_secs(45))
        .pool_max_idle_per_host(12);

    match proxy {
        Some(cfg) if !cfg.url.trim().is_empty() => {
            let p = reqwest::Proxy::all(cfg.url.trim())
                .map_err(|e| FluxError::InvalidArgument(format!("invalid proxy url: {e}")))?;
            // The names are the proxy's to look up, and its own may be of this computer.
            builder = builder.proxy(p);
        }
        _ => {
            // Direct domestic pool explicitly bypasses OS proxy to avoid domestic slowdown.
            builder = builder.no_proxy();
            if let Some(guard) = guard {
                builder = builder.dns_resolver(Arc::new(guard.clone()));
            }
        }
    }
    Ok(match guard {
        Some(guard) => builder.redirect(guard.redirects()),
        None => builder,
    })
}

fn too_long(most: usize) -> FluxError {
    FluxError::ParseError(format!("对方的回答太大（超过 {} MB）", most >> 20))
}

fn build_headers(extra: &HashMap<String, String>) -> FluxResult<HeaderMap> {
    let mut map = HeaderMap::new();
    map.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_UA));
    for (k, v) in extra {
        let name = HeaderName::from_bytes(k.as_bytes())
            .map_err(|e| FluxError::InvalidArgument(format!("invalid header name {k}: {e}")))?;
        let val = HeaderValue::from_str(v)
            .map_err(|e| FluxError::InvalidArgument(format!("invalid header value for {k}: {e}")))?;
        map.insert(name, val);
    }
    Ok(map)
}

async fn collect_response(mut resp: reqwest::Response, most: usize) -> FluxResult<HttpResponse> {
    let status = resp.status().as_u16();
    let final_url = resp.url().to_string();
    let mut headers = HashMap::new();
    for (k, v) in resp.headers() {
        if let Ok(s) = v.to_str() {
            let name = k.as_str().to_ascii_lowercase();
            // A response sets several cookies in separate headers: keep them all.
            if name == "set-cookie" {
                headers
                    .entry(name)
                    .and_modify(|all: &mut String| {
                        all.push_str("; ");
                        all.push_str(s);
                    })
                    .or_insert_with(|| s.to_string());
            } else {
                headers.insert(name, s.to_string());
            }
        }
    }
    if resp.content_length().is_some_and(|n| n > most as u64) {
        return Err(too_long(most));
    }
    let mut body = bytes::BytesMut::new();
    while let Some(part) = resp.chunk().await.map_err(map_reqwest_error)? {
        if body.len() + part.len() > most {
            return Err(too_long(most));
        }
        body.extend_from_slice(&part);
    }
    Ok(HttpResponse {
        status,
        headers,
        body: body.freeze(),
        final_url,
    })
}

fn map_reqwest_error(err: reqwest::Error) -> FluxError {
    if err.is_timeout() {
        FluxError::NetworkTimeout(err.to_string())
    } else {
        FluxError::Network(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn direct_and_proxy_config_are_isolated() {
        let router = NetworkRouter::new(Some(ProxyConfig {
            url: "http://127.0.0.1:7890".to_string(),
        }))
        .expect("router");

        assert_eq!(
            router.overseas_proxy().map(|p| p.url),
            Some("http://127.0.0.1:7890".to_string())
        );

        router.set_overseas_proxy(None).expect("clear proxy");
        assert!(router.overseas_proxy().is_none());
    }

    #[tokio::test]
    async fn get_text_retries_transient_503_and_succeeds() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = hits.clone();

        tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                let n = hits_srv.fetch_add(1, Ordering::SeqCst);
                let resp = if n == 0 {
                    "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 5\r\n\r\nretry"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"
                };
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let router = NetworkRouter::new(None).expect("router");
        let body = router
            .get_text(
                RoutePolicy::Direct,
                &format!("http://{addr}/ping"),
                &RequestOptions::default(),
            )
            .await
            .expect("should succeed on retry");

        assert_eq!(body, "ok");
        assert_eq!(hits.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_body_that_breaks_off_is_asked_for_again() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            for body in ["o", "ok"] {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{body}");
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });
        let router = NetworkRouter::new(None).expect("router");
        let body = router
            .get_text(RoutePolicy::Direct, &format!("http://{addr}/"), &RequestOptions::default())
            .await
            .expect("whole on the second try");
        assert_eq!(body, "ok");
    }

    /// Answers every request with `answer`.
    async fn serve(answer: String) -> std::net::SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let _ = socket.read(&mut [0u8; 1024]).await;
                let _ = socket.write_all(answer.as_bytes()).await;
            }
        });
        addr
    }

    #[tokio::test]
    async fn a_body_without_end_is_given_up() {
        // Its length is not told: only reading shows it.
        let addr = serve(format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{}", "x".repeat(5000))).await;
        let router = NetworkRouter::new(None).expect("router");
        let url = format!("http://{addr}/");
        let ask = |r: NetworkRouter| { let url = url.clone(); async move { r.get_text(RoutePolicy::Direct, &url, &RequestOptions::default()).await } };
        assert!(ask(router.at_most(4096)).await.unwrap_err().to_string().contains("太大"));
        assert_eq!(ask(router.at_most(8192)).await.expect("fits").len(), 5000);
    }

    #[tokio::test]
    async fn what_is_not_ours_reaches_public_addresses_alone() {
        let secret = serve("HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsecret".to_string()).await;
        let router = NetworkRouter::new(None).expect("router").public_only(1 << 20).expect("guarded");
        let once = RequestOptions { max_retries: 0, ..Default::default() };
        let port = secret.port();
        for host in ["127.0.0.1", "localhost", "[::1]", "[::ffff:127.0.0.1]", "2130706433", "0.0.0.0", "192.168.1.1", "10.0.0.1", "169.254.169.254", "[fd00::1]"] {
            let url = format!("http://{host}:{port}/");
            assert!(router.get_text(RoutePolicy::Direct, &url, &once).await.is_err(), "{host}");
            assert!(router.get_text(RoutePolicy::Proxy, &url, &once).await.is_err(), "{host}");
            assert!(router.post_form(RoutePolicy::Direct, &url, &[], &once).await.is_err(), "{host}");
            assert!(router.open_stream(RoutePolicy::Direct, &url, &HashMap::new()).await.is_err(), "{host}");
        }
        // A server that may be asked leads to one that may not.
        let leads = serve(format!("HTTP/1.1 302 Found\r\nLocation: http://{secret}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")).await;
        router.allow_for_test(leads);
        let url = format!("http://{leads}/");
        assert!(router.get_text(RoutePolicy::Direct, &url, &once).await.is_err());
        router.allow_for_test(secret);
        assert_eq!(router.get_text(RoutePolicy::Direct, &url, &once).await.expect("allowed"), "secret");
    }

    /// Answers the request for each path, and tells what was asked.
    async fn answers(pages: Vec<(&'static str, String)>) -> (std::net::SocketAddr, Arc<RwLock<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let asked = Arc::new(RwLock::new(String::new()));
        let heard = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                let answer = pages.iter().find(|(path, _)| head.starts_with(&format!("get {path} "))).map_or("HTTP/1.1 404 No\r\nContent-Length: 0\r\n", |(_, a)| a.as_str());
                heard.write().unwrap().push_str(&head);
                let _ = socket.write_all(format!("{answer}Connection: close\r\n\r\n").as_bytes()).await;
            }
        });
        (addr, asked)
    }

    #[tokio::test]
    async fn a_redirect_takes_no_login_to_another_server() {
        let fine = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n".to_string();
        let (other, heard) = answers(vec![("/film", fine)]).await;
        let to = |at: &str| format!("HTTP/1.1 302 Found\r\nLocation: {at}\r\nContent-Length: 0\r\n");
        let (own, told) = answers(vec![("/a", to("/b")), ("/b", to(&format!("http://{other}/film")))]).await;
        let headers = HashMap::from([("X-Emby-Token", "tok"), ("Authorization", "auth"), ("Referer", "https://page.example/"), ("User-Agent", "me")].map(|(k, v)| (k.to_string(), v.to_string())));
        let router = NetworkRouter::new(None).expect("router");
        let got = router.open_stream(RoutePolicy::Direct, &format!("http://{own}/a"), &headers).await.expect("answer");
        assert_eq!((got.status().as_u16(), got.url().as_str()), (200, format!("http://{other}/film").as_str()));
        let (own, other) = (told.read().unwrap().clone(), heard.read().unwrap().clone());
        // Its own server hears it on every page.
        assert_eq!(own.matches("x-emby-token: tok").count(), 2);
        assert!(!other.contains("tok") && !other.contains("auth"), "{other}");
        assert!(other.contains("referer: https://page.example/") && other.contains("user-agent: me"), "{other}");

        let same = headers_for(&headers, "https://a.example/x", "https://a.example/y");
        assert_eq!(same.len(), 4);
        for to in ["https://b.example/y", "http://a.example/y", "https://a.example:8443/y", "nonsense"] {
            assert_eq!(headers_for(&headers, "https://a.example/x", to).len(), 2, "{to}");
        }
    }

    #[tokio::test]
    async fn a_small_body_that_unpacks_to_too_much_is_given_up() {
        use std::io::Write;
        let mut packed = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
        packed.write_all(&vec![b'a'; 3 << 20]).unwrap();
        let packed = packed.finish().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}/", listener.local_addr().expect("addr"));
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let _ = socket.read(&mut [0u8; 1024]).await;
                let _ = socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", packed.len()).as_bytes()).await;
                let _ = socket.write_all(&packed).await;
            }
        });
        let router = NetworkRouter::new(None).expect("router");
        assert!(router.at_most(1 << 20).get_raw_deflate_text(&url).await.unwrap_err().to_string().contains("太大"));
        assert_eq!(router.at_most(4 << 20).get_raw_deflate_text(&url).await.expect("fits").len(), 3 << 20);
    }

    #[tokio::test]
    async fn what_a_list_names_leads_out_alone() {
        let secret = serve("HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsecret".to_string()).await;
        // A proxy of this computer would reach this computer.
        let proxy = ProxyConfig { url: format!("http://{secret}") };
        let router = NetworkRouter::new(Some(proxy)).expect("router").outward().expect("guarded");
        for host in ["127.0.0.1", "localhost", "nas.local", "[::1]", "192.168.1.1"] {
            let url = format!("http://{host}:{}/", secret.port());
            for policy in [RoutePolicy::Direct, RoutePolicy::Proxy] {
                assert!(router.open_stream(policy, &url, &HashMap::new()).await.is_err(), "{host}");
            }
        }
        assert!(router.open_stream(RoutePolicy::Proxy, "http://video.example/", &HashMap::new()).await.is_ok(), "by the proxy");
        assert!(!NetworkRouter::leads_out("http://127.0.0.1/").await && !NetworkRouter::leads_out("http://localhost/").await);
        assert!(NetworkRouter::leads_out("http://93.184.216.34/").await);
    }

    #[tokio::test]
    async fn get_bytes_range_sends_exact_range_header() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buf = [0u8; 1024];
            let n = socket.read(&mut buf).await.expect("read");
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.to_ascii_lowercase().contains("range: bytes=4-7"));
            let resp = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 4-7/16\r\nContent-Length: 4\r\n\r\n4567";
            let _ = socket.write_all(resp.as_bytes()).await;
        });

        let router = NetworkRouter::new(None).expect("router");
        let resp = router
            .get_bytes_range(
                RoutePolicy::Direct,
                &format!("http://{addr}/video.mp4"),
                4,
                Some(7),
                &HashMap::new(),
                Duration::from_secs(5),
            )
            .await
            .expect("range fetch");

        assert_eq!(resp.status, 206);
        assert_eq!(&resp.body[..], b"4567");
    }
}
