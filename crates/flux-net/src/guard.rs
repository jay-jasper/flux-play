//! Keeps requests of code that is not the app's own away from this computer and the network it is in.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
#[cfg(any(test, feature = "test-allowance"))]
use std::sync::{Arc, RwLock};

use flux_core::{FluxError, FluxResult};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};

const REFUSED: &str = "不能访问本机和局域网的地址";

#[derive(Clone, Default)]
pub struct Guard {
    /// Takes what a proxy of the whole system says of a name: it gives each one an address of a range no network
    /// uses (198.18.0.0/15), and finds the real one itself.
    made_up: bool,
    #[cfg(any(test, feature = "test-allowance"))]
    allowed: Arc<RwLock<Vec<SocketAddr>>>,
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        || a >= 240
        // Carriers' own networks (Tailscale uses them too), protocol assignments, benchmarks.
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19)))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    // Addresses that hold one of the older kind lead there.
    let s = ip.segments();
    let inner = |a: u16, b: u16| public_v4(Ipv4Addr::from((u32::from(a) << 16) | u32::from(b)));
    if let Some(old) = ip.to_ipv4() {
        return public_v4(old) && ip.to_ipv4_mapped().is_some();
    }
    match s[0] {
        0x0064 if s[1] == 0xff9b => s[2] == 0 && inner(s[6], s[7]),
        0x2002 => inner(s[1], s[2]),
        0x2001 if s[1] == 0 || s[1] == 0x0db8 => false,
        first => first & 0xe000 == 0x2000,
    }
}

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => public_v6(ip),
    }
}

impl Guard {
    /// For addresses that the user's own sources name.
    pub fn outward() -> Self {
        Self { made_up: true, ..Default::default() }
    }

    #[cfg(any(test, feature = "test-allowance"))]
    pub fn allow(&self, at: SocketAddr) {
        self.allowed.write().expect("allowance").push(at);
    }

    fn lets_found(&self, ip: IpAddr) -> bool {
        is_public(ip) || (self.made_up && matches!(ip, IpAddr::V4(v4) if v4.octets()[0] == 198 && matches!(v4.octets()[1], 18 | 19)))
    }

    /// Whether the address leads out of this computer and its network, names looked up.
    pub async fn leads_out(&self, url: &str) -> bool {
        let Ok(url) = url::Url::parse(url) else { return false };
        let Some(url::Host::Domain(name)) = url.host() else { return self.lets_url(&url) };
        // What cannot be found leads nowhere.
        tokio::net::lookup_host((name, 0)).await.map_or(true, |found| found.into_iter().all(|a| self.lets_found(a.ip())))
    }

    fn lets(&self, ip: IpAddr, port: u16) -> bool {
        #[cfg(any(test, feature = "test-allowance"))]
        if self.allowed.read().expect("allowance").contains(&SocketAddr::new(ip, port)) {
            return true;
        }
        let _ = port;
        is_public(ip)
    }

    /// An address written as numbers is never looked up: it is judged here, names where they are looked up.
    fn lets_url(&self, url: &url::Url) -> bool {
        let port = url.port_or_known_default().unwrap_or(0);
        matches!(url.scheme(), "http" | "https" | "ws" | "wss")
            && match url.host() {
                Some(url::Host::Ipv4(ip)) => self.lets(ip.into(), port),
                Some(url::Host::Ipv6(ip)) => self.lets(ip.into(), port),
                // Where a proxy looks names up, they are not seen here: these always mean this network.
                Some(url::Host::Domain(name)) => !self.made_up || !(name.trim_end_matches('.') == "localhost" || [".localhost", ".local", ".lan", ".internal"].iter().any(|e| name.trim_end_matches('.').ends_with(e))),
                None => false,
            }
    }

    pub fn check(&self, url: &str) -> FluxResult<()> {
        let url = url::Url::parse(url).map_err(|_| FluxError::InvalidArgument("地址不对".to_string()))?;
        if self.lets_url(&url) { Ok(()) } else { Err(FluxError::InvalidArgument(REFUSED.to_string())) }
    }

    pub fn redirects(&self) -> reqwest::redirect::Policy {
        let guard = self.clone();
        reqwest::redirect::Policy::custom(move |to| {
            if !guard.lets_url(to.url()) {
                to.error(REFUSED)
            } else if to.previous().len() > 8 {
                to.error("too many redirects")
            } else {
                to.follow()
            }
        })
    }
}

impl Resolve for Guard {
    fn resolve(&self, name: Name) -> Resolving {
        let guard = self.clone();
        Box::pin(async move {
            // What it connects to is what was judged: a name cannot lead elsewhere in between.
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let good: Vec<SocketAddr> = found.filter(|a| guard.lets_found(a.ip())).collect();
            if good.is_empty() {
                return Err(REFUSED.into());
            }
            Ok(Box::new(good.into_iter()) as Addrs)
        })
    }
}
