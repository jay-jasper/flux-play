mod guard;

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use bytes::Bytes;
use flux_core::{FluxError, FluxResult, RoutePolicy};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RANGE, USER_AGENT};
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

pub struct NetworkRouter {
    direct_client: reqwest::Client,
    /// Hands bodies over as sent, for servers that mislabel their compression.
    undecoded_client: reqwest::Client,
    /// Speaks HTTP/1.1 alone, from which a connection can go on as a socket.
    socket_client: reqwest::Client,
    proxy_state: Arc<RwLock<(Option<ProxyConfig>, reqwest::Client)>>,
    /// The most a body may have.
    most: usize,
    /// Refuses the addresses of this computer and its network.
    guard: Option<guard::Guard>,
}

impl NetworkRouter {
    pub fn new(overseas_proxy: Option<ProxyConfig>) -> FluxResult<Self> {
        let direct_client = build_client(None)?;
        let proxy_client = build_client(overseas_proxy.as_ref())?;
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
        let guard = guard::Guard::default();
        let build = |b: reqwest::ClientBuilder| {
            b.connect_timeout(Duration::from_secs(5))
                .no_proxy()
                .dns_resolver(Arc::new(guard.clone()))
                .redirect(guard.redirects())
                .build()
                .map_err(|e| FluxError::Internal(format!("failed to build http client: {e}")))
        };
        let client = build(reqwest::Client::builder())?;
        Ok(Self {
            undecoded_client: build(reqwest::Client::builder().no_gzip().no_brotli().no_deflate())?,
            socket_client: build(reqwest::Client::builder().http1_only())?,
            proxy_state: Arc::new(RwLock::new((None, client.clone()))),
            direct_client: client,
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
        let client = build_client(proxy.as_ref())?;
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

    pub fn client_for(&self, policy: RoutePolicy) -> reqwest::Client {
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
        self.may(url)?;
        let client = self.client_for(policy);
        let header_map = build_headers(&opts.headers)?;

        let mut last_err = None;
        let attempts = opts.max_retries.saturating_add(1);
        for attempt in 0..attempts {
            let req = client
                .get(url)
                .headers(header_map.clone())
                .timeout(opts.timeout);

            match req.send().await {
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
                Err(err) => {
                    // Where a network lets nothing through, asking on and on only keeps the user waiting.
                    let shut = policy == RoutePolicy::Proxy && err.is_connect() && attempt > 0;
                    let mapped = map_reqwest_error(err);
                    if attempt + 1 < attempts && !shut {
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
        self.may(url)?;
        let client = self.client_for(policy);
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

        let resp = client
            .get(url)
            .headers(header_map)
            .timeout(timeout)
            .send()
            .await
            .map_err(map_reqwest_error)?;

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
        self.may(url)?;
        self.client_for(policy)
            .get(url)
            .headers(build_headers(headers)?)
            .send()
            .await
            .map_err(map_reqwest_error)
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
        // A plain body stays as it is.
        match flate2::read::DeflateDecoder::new(&resp.body[..]).read_to_string(&mut text) {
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

fn build_client(proxy: Option<&ProxyConfig>) -> FluxResult<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .pool_idle_timeout(Duration::from_secs(45))
        .pool_max_idle_per_host(12);

    match proxy {
        Some(cfg) if !cfg.url.trim().is_empty() => {
            let p = reqwest::Proxy::all(cfg.url.trim())
                .map_err(|e| FluxError::InvalidArgument(format!("invalid proxy url: {e}")))?;
            builder = builder.proxy(p);
        }
        _ => {
            // Direct domestic pool explicitly bypasses OS proxy to avoid domestic slowdown.
            builder = builder.no_proxy();
        }
    }

    builder
        .build()
        .map_err(|e| FluxError::Internal(format!("failed to build http client: {e}")))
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
    let too_long = || FluxError::ParseError(format!("对方的回答太大（超过 {} MB）", most >> 20));
    if resp.content_length().is_some_and(|n| n > most as u64) {
        return Err(too_long());
    }
    let mut body = bytes::BytesMut::new();
    while let Some(part) = resp.chunk().await.map_err(map_reqwest_error)? {
        if body.len() + part.len() > most {
            return Err(too_long());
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
