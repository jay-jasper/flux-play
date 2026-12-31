//! How the web player of 人人视频 signs requests and reads the answers.
//!
//! Ported from `internal/rr/crypto.go` of https://github.com/margbug01/MyDouyin (Apache-2.0).

use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};
use aes::Aes128;
use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
    Engine,
};
use flux_core::{FluxError, FluxResult};
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub const CLIENT_TYPE: &str = "web_pc";
pub const CLIENT_VERSION: &str = "1.0.0";
const SIGN_SECRET: &[u8] = b"ES513W0B1CsdUrR13Qk5EgDAKPeeKZY";
const RESPONSE_KEY: &[u8; 16] = b"3b744389882a4067";
const PLAY_URL_IV: &[u8; 16] = b"b1da7878016e4e2b";

/// The `x-ca-sign` header. `target` is the path with its query, exactly as sent.
pub fn sign(method: &str, device: &str, time_ms: u64, target: &str) -> String {
    let text = format!(
        "{method}\naliId:{device}\nct:{CLIENT_TYPE}\ncv:{CLIENT_VERSION}\nt:{time_ms}\n{target}"
    );
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(SIGN_SECRET).expect("any key length");
    mac.update(text.as_bytes());
    STANDARD.encode(mac.finalize().into_bytes())
}

/// The JSON of an answer, which comes plain or encrypted.
pub fn open_response(body: &str) -> FluxResult<String> {
    let body = body.trim();
    if body.is_empty() || body.starts_with(['{', '[']) {
        return Ok(body.to_string());
    }
    decrypt(body.trim_matches('"'), RESPONSE_KEY, None)
}

/// A media url, which comes plain or encrypted under the answer's `newSign`.
pub fn open_play_url(raw: &str, new_sign: &str) -> FluxResult<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with("http") {
        return Ok(raw.to_string());
    }
    let key = new_sign
        .as_bytes()
        .get(4..20)
        .and_then(|k| k.try_into().ok())
        .ok_or_else(|| FluxError::ParseError("人人视频的播放签名不完整".to_string()))?;
    decrypt(raw, key, Some(PLAY_URL_IV)).map(|url| url.trim().to_string())
}

/// AES-128 with PKCS#7 padding: CBC with an `iv`, ECB without.
fn decrypt(text: &str, key: &[u8; 16], iv: Option<&[u8; 16]>) -> FluxResult<String> {
    let bad = |what: &str| FluxError::ParseError(format!("人人视频的数据解不开：{what}"));
    let text: String = text.split_whitespace().collect();
    let sealed = STANDARD
        .decode(&text)
        .or_else(|_| STANDARD_NO_PAD.decode(&text))
        .map_err(|_| bad("base64"))?;
    if sealed.is_empty() || sealed.len() % 16 != 0 {
        return Err(bad("长度"));
    }
    let cipher = Aes128::new(GenericArray::from_slice(key));
    let mut plain = Vec::with_capacity(sealed.len());
    let mut previous = iv.copied().unwrap_or_default();
    for sealed_block in sealed.chunks_exact(16) {
        let mut block = *GenericArray::from_slice(sealed_block);
        cipher.decrypt_block(&mut block);
        plain.extend(block.iter().zip(previous).map(|(b, p)| b ^ p));
        if iv.is_some() {
            previous.copy_from_slice(sealed_block);
        }
    }
    let padding = *plain.last().unwrap_or(&0) as usize;
    if !(1..=16).contains(&padding) || plain[plain.len() - padding..].iter().any(|b| *b as usize != padding) {
        return Err(bad("填充"));
    }
    plain.truncate(plain.len() - padding);
    String::from_utf8(plain).map_err(|_| bad("编码"))
}

#[cfg(test)]
mod tests {
    use aes::cipher::BlockEncrypt;

    use super::*;

    fn seal(text: &str, key: &[u8; 16], iv: Option<&[u8; 16]>) -> String {
        let mut data = text.as_bytes().to_vec();
        let padding = 16 - data.len() % 16;
        data.extend(std::iter::repeat_n(padding as u8, padding));
        let cipher = Aes128::new(GenericArray::from_slice(key));
        let mut previous = iv.copied().unwrap_or_default();
        for chunk in data.chunks_exact_mut(16) {
            chunk.iter_mut().zip(previous).for_each(|(b, p)| *b ^= p);
            cipher.encrypt_block(GenericArray::from_mut_slice(chunk));
            if iv.is_some() {
                previous.copy_from_slice(chunk);
            }
        }
        STANDARD.encode(data)
    }

    #[test]
    fn opens_what_the_site_seals() {
        let json = r#"{"code":"0000","data":[1,2,3]}"#;
        assert_eq!(open_response(json).unwrap(), json);
        assert_eq!(open_response(&seal(json, RESPONSE_KEY, None)).unwrap(), json);
        let new_sign = "abcd0123456789abcdefxyz";
        let url = "https://cdn.example/a.mp4?auth_key=1-0-0";
        let sealed = seal(url, b"0123456789abcdef", Some(PLAY_URL_IV));
        assert_eq!(open_play_url(&sealed, new_sign).unwrap(), url);
        assert_eq!(open_play_url(url, "").unwrap(), url);
        assert!(open_play_url(&sealed, "short").is_err());
    }
}
