//! What tests of several providers share.

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// A site on this machine: `answer` gets the path, and what was sent. `None` is a 404, and a text
/// that begins with `!401` is refused so; `!cookie a=b` sets a cookie.
pub async fn site(answer: fn(&str, &str) -> Option<String>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut to, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut got = vec![0; 8192];
                let n = to.read(&mut got).await.unwrap_or(0);
                let got = String::from_utf8_lossy(&got[..n]).into_owned();
                let path = got.split(' ').nth(1).unwrap_or_default().to_string();
                let mut cookie = String::new();
                let (status, body) = answer(&path, &got).map_or(("404 Not Found", String::new()), |b| match b.strip_prefix("!401") {
                    Some(rest) => ("401 Unauthorized", rest.to_string()),
                    None => {
                        cookie = b.strip_prefix("!cookie ").map(|c| format!("Set-Cookie: {c}; Path=/\r\n")).unwrap_or_default();
                        ("200 OK", b)
                    }
                });
                let _ = to.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{cookie}\r\n{body}", body.len()).as_bytes()).await;
            });
        }
    });
    at
}
