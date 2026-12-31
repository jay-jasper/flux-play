
const MS_TOKEN_ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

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

/// Converts watermarked Douyin playback URLs (`playwm`) to watermark-free direct URLs (`play`).
pub fn strip_watermark_url(url: &str) -> String {
    url.replace("/playwm/", "/play/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ms_token_is_deterministic() {
        let t1 = generate_ms_token(12345);
        let t2 = generate_ms_token(12345);
        assert_eq!(t1.len(), 107);
        assert_eq!(t1, t2);
    }

    #[test]
    fn strips_douyin_watermark_segment() {
        assert_eq!(
            strip_watermark_url("https://aweme.snssdk.com/aweme/v1/playwm/?video_id=abc"),
            "https://aweme.snssdk.com/aweme/v1/play/?video_id=abc"
        );
    }
}
