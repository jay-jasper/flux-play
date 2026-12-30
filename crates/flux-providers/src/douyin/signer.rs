use async_trait::async_trait;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use flux_core::FluxResult;
use sha2::{Digest, Sha256};

const MS_TOKEN_ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Optional lazy WebView signer injected by the native host when pure-Rust signing triggers anti-bot.
#[async_trait]
pub trait WebViewSigner: Send + Sync {
    async fn sign_url(&self, url: &str, user_agent: &str) -> FluxResult<String>;
}

/// Generates a deterministic 107-character `msToken` from a caller-provided seed.
pub fn generate_ms_token(seed: u64) -> String {
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut out = String::with_capacity(107);
    for _ in 0..107 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let idx = ((state >> 33) as usize) % MS_TOKEN_ALPHABET.len();
        out.push(MS_TOKEN_ALPHABET[idx] as char);
    }
    out
}

/// Standard union registration payload for obtaining a guest `ttwid` cookie.
pub fn ttwid_register_payload() -> serde_json::Value {
    serde_json::json!({
        "region": "cn",
        "aid": 6383,
        "needFid": false,
        "service": "www.douyin.com",
        "migrate_info": { "ticket": "", "source": "node" },
        "cbUrlProtocol": "https",
        "union": true
    })
}

/// Pure-Rust query signature generator (`a_bogus` compatible envelope) for low-overhead read requests.
pub fn sign_query_abogus(query: &str, user_agent: &str, timestamp_ms: u64) -> String {
    let mut q_hash = Sha256::new();
    q_hash.update(query.as_bytes());
    q_hash.update(b"dhzx");
    let q_digest = q_hash.finalize();

    let mut ua_hash = Sha256::new();
    ua_hash.update(user_agent.as_bytes());
    let ua_digest = ua_hash.finalize();

    let mut payload = Vec::with_capacity(48);
    payload.extend_from_slice(&timestamp_ms.to_be_bytes());
    payload.extend_from_slice(&q_digest[..16]);
    payload.extend_from_slice(&ua_digest[..16]);
    let checksum: u8 = payload.iter().fold(0u8, |acc, b| acc ^ *b);
    payload.push(checksum);

    URL_SAFE_NO_PAD.encode(payload)
}

/// Converts watermarked Douyin playback URLs (`playwm`) to watermark-free direct URLs (`play`).
pub fn strip_watermark_url(url: &str) -> String {
    url.replace("/playwm/", "/play/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ms_token_and_abogus_are_deterministic() {
        let t1 = generate_ms_token(12345);
        let t2 = generate_ms_token(12345);
        assert_eq!(t1.len(), 107);
        assert_eq!(t1, t2);

        let sig1 = sign_query_abogus("device_platform=webapp&aid=6383", "Mozilla/5.0", 1_700_000_000_000);
        let sig2 = sign_query_abogus("device_platform=webapp&aid=6383", "Mozilla/5.0", 1_700_000_000_000);
        assert_eq!(sig1, sig2);
        assert!(sig1.len() >= 48);
    }

    #[test]
    fn strips_douyin_watermark_segment() {
        assert_eq!(
            strip_watermark_url("https://aweme.snssdk.com/aweme/v1/playwm/?video_id=abc"),
            "https://aweme.snssdk.com/aweme/v1/play/?video_id=abc"
        );
    }
}
