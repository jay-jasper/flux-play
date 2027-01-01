//! Pure-Rust DLNA / UPnP AVTransport discovery (SSDP multicast) and one-click casting.
//! Casts any LAN-accessible StreamProxy URL (HTTP, HLS, MKV-Remux, or built-in BT) to TVs and projectors.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use flux_core::{FluxError, FluxResult, RoutePolicy};
use flux_net::{NetworkRouter, RequestOptions};
use serde::Serialize;
use tokio::net::UdpSocket;
use url::Url;

#[derive(Debug, Clone, Serialize)]
pub struct DlnaDevice {
    pub name: String,
    pub location: String,
    pub control_url: String,
}

const SSDP_ADDR: &str = "239.255.255.250:1900";
const MSEARCH: &str = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:service:AVTransport:1\r\n\r\n";

/// Discovers DLNA MediaRenderers on the local network via SSDP M-SEARCH (2.5s window).
pub async fn discover(router: &NetworkRouter) -> FluxResult<Vec<DlnaDevice>> {
    let sock = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .await
        .map_err(|e| FluxError::Network(format!("无法创建 SSDP 发现套接字：{e}")))?;
    let _ = sock.send_to(MSEARCH.as_bytes(), SSDP_ADDR).await;
    let _ = sock.send_to(MSEARCH.as_bytes(), SSDP_ADDR).await;

    let mut locations: Vec<String> = vec![];
    let mut buf = [0u8; 4096];
    let deadline = tokio::time::Instant::now() + Duration::from_millis(2200);
    while tokio::time::Instant::now() < deadline {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(left, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, _))) => {
                let text = String::from_utf8_lossy(&buf[..n]);
                if let Some(loc) = text
                    .lines()
                    .find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("location")).map(|(_, v)| v.trim().to_string()))
                {
                    if loc.starts_with("http") && !locations.contains(&loc) {
                        locations.push(loc);
                    }
                }
            }
            _ => break,
        }
    }

    let mut devices = vec![];
    for loc in locations.into_iter().take(12) {
        if let Ok(xml) = router.get_text(RoutePolicy::Direct, &loc, &RequestOptions { timeout: Duration::from_secs(3), ..Default::default() }).await {
            if let Some(dev) = parse_device_xml(&loc, &xml) {
                devices.push(dev);
            }
        }
    }
    Ok(devices)
}

/// Sends `SetAVTransportURI` + `Play` SOAP actions to a DLNA MediaRenderer's AVTransport control URL.
pub async fn cast(control_url: &str, media_url: &str, title: &str) -> FluxResult<()> {
    let escaped_url = xml_escape(media_url);
    let escaped_title = xml_escape(title);
    let metadata = xml_escape(&format!(
        r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/"><item id="0" parentID="-1" restricted="1"><dc:title>{escaped_title}</dc:title><upnp:class>object.item.videoItem</upnp:class><res protocolInfo="http-get:*:video/*:*">{escaped_url}</res></item></DIDL-Lite>"#
    ));

    let set_uri_body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:SetAVTransportURI xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><InstanceID>0</InstanceID><CurrentURI>{escaped_url}</CurrentURI><CurrentURIMetaData>{metadata}</CurrentURIMetaData></u:SetAVTransportURI></s:Body></s:Envelope>"#
    );
    soap_post(control_url, "\"urn:schemas-upnp-org:service:AVTransport:1#SetAVTransportURI\"", &set_uri_body).await?;

    let play_body = r#"<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:Play xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><InstanceID>0</InstanceID><Speed>1</Speed></u:Play></s:Body></s:Envelope>"#;
    soap_post(control_url, "\"urn:schemas-upnp-org:service:AVTransport:1#Play\"", play_body).await?;
    Ok(())
}

async fn soap_post(control_url: &str, soap_action: &str, body: &str) -> FluxResult<()> {
    let url = Url::parse(control_url).map_err(|_| FluxError::InvalidArgument("DLNA 控制地址无效".to_string()))?;
    let host = url.host_str().ok_or_else(|| FluxError::InvalidArgument("DLNA 地址缺少主机名".to_string()))?;
    let port = url.port_or_known_default().unwrap_or(80);
    let path = match url.query() {
        Some(q) => format!("{}?{q}", url.path()),
        None => url.path().to_string(),
    };
    let mut stream = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect((host, port)))
        .await
        .map_err(|_| FluxError::NetworkTimeout("连接 DLNA 设备超时".to_string()))?
        .map_err(|e| FluxError::Network(format!("无法连接 DLNA 设备：{e}")))?;

    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPACTION: {soap_action}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    stream.write_all(req.as_bytes()).await.map_err(|e| FluxError::Network(e.to_string()))?;
    let mut resp = vec![0u8; 2048];
    let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut resp))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or(0);
    let head = String::from_utf8_lossy(&resp[..n]);
    if !head.contains("200 OK") && !head.is_empty() {
        return Err(FluxError::Network(format!("DLNA 设备拒绝投屏：{}", head.lines().next().unwrap_or(""))));
    }
    Ok(())
}

fn parse_device_xml(location: &str, xml: &str) -> Option<DlnaDevice> {
    let name = between(xml, "<friendlyName>", "</friendlyName>")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("DLNA 电视/投影仪")
        .to_string();
    let av_pos = xml.find("AVTransport:1")?;
    let after = &xml[av_pos..];
    let raw_ctrl = between(after, "<controlURL>", "</controlURL>")?.trim();
    let base = Url::parse(location).ok()?;
    // A device takes its commands itself: another host would be one it wants called.
    let control_url = base.join(raw_ctrl).ok().filter(|u| u.host_str() == base.host_str())?.to_string();
    Some(DlnaDevice {
        name,
        location: location.to_string(),
        control_url,
    })
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let a = text.find(start)? + start.len();
    let b = text[a..].find(end)?;
    Some(&text[a..a + b])
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_names_only_itself_as_control() {
        let xml = |at: &str| format!("<friendlyName>客厅</friendlyName><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>{at}</controlURL>");
        let found = parse_device_xml("http://192.168.1.9:8080/d.xml", &xml("/av/control")).unwrap();
        assert_eq!((found.name.as_str(), found.control_url.as_str()), ("客厅", "http://192.168.1.9:8080/av/control"));
        assert!(parse_device_xml("http://192.168.1.9:8080/d.xml", &xml("http://127.0.0.1:9000/x")).is_none());
    }
}
