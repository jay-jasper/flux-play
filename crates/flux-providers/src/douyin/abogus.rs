//! The `a_bogus` signature Douyin's web API asks for.
//!
//! Ported from `internal/sign` of https://github.com/margbug01/MyDouyin (Apache-2.0), itself from
//! https://github.com/Evil0ctal/Douyin_TikTok_Download_API (Apache-2.0).

const SALT: &str = "dhzx";
const PAGE_ID: u64 = 6241;
const AID: u64 = 6383;
/// 2024-07-24T16:00:00Z: one field counts the fortnights since.
const FORTNIGHT_EPOCH: u64 = 1_721_836_800_000;
const UA_ALPHABET: &[u8; 64] = b"ckdp1h4ZKsUB80/Mfvw36XIgR25+WQAlEi7NLboqYTOPuzmFjJnryx9HVGDaStCe";
const ALPHABET: &[u8; 64] = b"Dkdpgh2ZmsQB80/MfvV36XI1R45-WUAlEixNLwoqYTOPuzKFjJnry79HbGcaStCe";
/// Inner, outer, available and screen sizes, and the platform.
const BROWSER: &str = "1920|947|1920|1032|1920|1032|1920|1080|Win32";
const NOISE_MASKS: [u8; 3] = [0x91, 0x42, 0x2C];
const DATA_MASKS: [u8; 3] = [0x6E, 0xBD, 0xD3];
const FIELD_ORDER: [usize; 50] = [
    34, 44, 56, 61, 73, 29, 70, 45, 35, 49, 38, 66, 51, 68, 28, 48, 64, 47, 30, 71, 26, 55, 31, 69, 59, 40, 62,
    63, 27, 72, 41, 74, 57, 52, 42, 39, 33, 67, 53, 43, 65, 46, 36, 24, 60, 32, 79, 80, 84, 85,
];

/// Signs `query`, which goes out exactly as given, for a GET request.
pub fn sign(query: &str, user_agent: &str) -> String {
    let mut seed = crate::json::random();
    sign_at(query, user_agent, crate::json::now_ms(), &mut |below| {
        // SplitMix64
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % u64::from(below)) as u32
    })
}

/// `random` draws a number below its argument.
fn sign_at(query: &str, user_agent: &str, now: u64, random: &mut dyn FnMut(u32) -> u32) -> String {
    let fields = fields(query, user_agent, now);
    let mut version = mask_pair(1, 0, None, None, random).to_vec();
    let mut probe = random(240);
    if probe > 109 {
        probe += probe % 2 + 1;
    }
    let intact = random(255) & 0x4D | 0xB2;
    version.extend(mask_pair(1, 0, Some(probe as u8), Some(intact as u8), random));

    let mut plain: Vec<u8> = FIELD_ORDER.iter().map(|&n| fields[n]).collect();
    let checksum = version.iter().chain(&plain).fold(0, |sum, b| sum ^ b);
    plain.extend(BROWSER.bytes());
    plain.extend(tail(now).bytes());
    plain.push(checksum);

    let low = random(40) as u8;
    let mut out = mask_pair(3, 82, None, Some(low), random).to_vec();
    version.extend(expand(&plain, random));
    out.extend(rc4(&[0xD3], &version));
    base64(&out, ALPHABET)
}

fn tail(now: u64) -> String {
    format!("{},", (now + 3) & 0xFF)
}

fn fields(query: &str, user_agent: &str, now: u64) -> [u8; 86] {
    let mut f = [0; 86];
    f[24] = 41;
    f[26] = (now.saturating_sub(FORTNIGHT_EPOCH) / (1000 * 60 * 60 * 24 * 14)) as u8;
    f[27] = 6;
    f[28] = 3;
    f[35] = 1;
    f[38] = 0x21;
    f[66] = 3;
    let mut number = |first: usize, value: u64, bytes: usize| {
        for i in 0..bytes {
            f[first + i] = (value >> (8 * i)) as u8;
        }
    };
    number(79, BROWSER.len() as u64, 2);
    number(84, tail(now).len() as u64, 2);
    number(29, now, 6);
    number(44, 14, 4);
    number(60, now - 1, 6);
    number(67, PAGE_ID, 4);
    number(71, AID, 4);

    let twice = |text: &str| sm3(&sm3(format!("{text}{SALT}").as_bytes()));
    let agent = base64(&rc4(&[0, 1, 14], user_agent.trim().as_bytes()), UA_ALPHABET);
    // Two bytes of each digest, and its first byte from `from` on that is not `not`.
    let mut digest = |d: [u8; 32], slots: [usize; 3], at: [usize; 2], from: usize, not: u8, other: u8| {
        f[slots[0]] = d[at[0]];
        f[slots[1]] = d[at[1]];
        f[slots[2]] = d[from..].iter().copied().find(|b| *b != not).unwrap_or(other);
    };
    digest(twice(query), [48, 49, 51], [9, 18], 3, 11, 12);
    digest(twice(""), [52, 53, 55], [10, 19], 4, 8, 9);
    digest(sm3(agent.as_bytes()), [56, 57, 59], [11, 21], 5, 12, 13);
    f
}

/// Spreads two bytes over four, half of each from noise.
fn mask_pair(a: u8, b: u8, low: Option<u8>, high: Option<u8>, random: &mut dyn FnMut(u32) -> u32) -> [u8; 4] {
    let noise = random(65535);
    let (l, h) = (low.unwrap_or(noise as u8), high.unwrap_or((noise >> 8) as u8));
    [l & 0xAA | a & 0x55, l & 0x55 | a & 0xAA, h & 0xAA | b & 0x55, h & 0x55 | b & 0xAA]
}

/// Turns each three bytes and one of noise into four.
fn expand(body: &[u8], random: &mut dyn FnMut(u32) -> u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() / 3 * 4 + 2);
    for group in body.chunks(3) {
        let &[a, b, c] = group else {
            out.push(group[0]);
            out.extend(group.get(1).filter(|b| **b != 0));
            continue;
        };
        let noise = random(1000) as u8;
        out.extend([a, b, c].iter().zip(NOISE_MASKS.iter().zip(DATA_MASKS)).map(|(x, (n, d))| noise & n | x & d));
        out.push(a & NOISE_MASKS[0] | b & NOISE_MASKS[1] | c & NOISE_MASKS[2]);
    }
    out
}

/// RC4 with a descending box and a multiplying key schedule.
fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut boxed: [usize; 256] = std::array::from_fn(|i| 255 - i);
    let mut j = 0;
    for i in 0..256 {
        j = (j * boxed[i] + j + key[i % key.len()] as usize) % 256;
        boxed.swap(i, j);
    }
    let (mut i, mut j) = (0, 0);
    data.iter()
        .map(|c| {
            i = (i + 1) % 256;
            j = (j + boxed[i]) % 256;
            boxed.swap(i, j);
            c ^ boxed[(boxed[i] + boxed[j]) % 256] as u8
        })
        .collect()
}

fn base64(data: &[u8], alphabet: &[u8; 64]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bits = chunk.iter().chain([&0, &0]).take(3).fold(0u32, |v, b| v << 8 | u32::from(*b));
        for i in 0..4 {
            out.push(if i <= chunk.len() { alphabet[(bits >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// The SM3 digest (GB/T 32905-2016).
fn sm3(message: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x7380_166F, 0x4914_B2B9, 0x1724_42D7, 0xDA8A_0600, 0xA96F_30BC, 0x1631_38AA, 0xE38D_EE4D, 0xB0FB_0E4E,
    ];
    let mut padded = message.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend((message.len() as u64 * 8).to_be_bytes());

    for block in padded.chunks_exact(64) {
        let mut w = [0u32; 68];
        for (word, bytes) in w.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        for j in 16..68 {
            let x = w[j - 16] ^ w[j - 9] ^ w[j - 3].rotate_left(15);
            w[j] = (x ^ x.rotate_left(15) ^ x.rotate_left(23)) ^ w[j - 13].rotate_left(7) ^ w[j - 6];
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for j in 0..64 {
            let (t, ff, gg) = if j < 16 {
                (0x79CC_4519u32, a ^ b ^ c, e ^ f ^ g)
            } else {
                (0x7A87_9D8A, a & b | a & c | b & c, e & f | !e & g)
            };
            let ss1 = a.rotate_left(12).wrapping_add(e).wrapping_add(t.rotate_left(j as u32 % 32)).rotate_left(7);
            let ss2 = ss1 ^ a.rotate_left(12);
            let tt1 = ff.wrapping_add(d).wrapping_add(ss2).wrapping_add(w[j] ^ w[j + 4]);
            let tt2 = gg.wrapping_add(h).wrapping_add(ss1).wrapping_add(w[j]);
            (d, c, b, a) = (c, b.rotate_left(9), a, tt1);
            (h, g, f, e) = (g, f.rotate_left(19), e, tt2 ^ tt2.rotate_left(9) ^ tt2.rotate_left(17));
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s ^= v;
        }
    }
    let mut out = [0; 32];
    for (bytes, word) in out.chunks_exact_mut(4).zip(state) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn sm3_matches_the_standard() {
        assert_eq!(hex(&sm3(b"abc")), "66c7f0f462eeedd9d1f2d46bdc10e4e24167c4875cf2f7a2297da02b8f4ba8e0");
        assert_eq!(
            hex(&sm3(&b"abcd".repeat(16))),
            "debe9ff92275b8a138604889c18e5a4d6fdb70e5387e5765293dcba39c0c5732"
        );
        // Lengths around the end of a block.
        for n in [55, 56, 57, 63, 64] {
            assert_eq!(sm3(&vec![0; n]).len(), 32);
        }
    }

    #[test]
    fn signs_the_same_with_the_same_noise() {
        let sign = |q| sign_at(q, "Mozilla/5.0", 1_798_636_456_000, &mut |below| 7 % below);
        assert_eq!(sign("aid=6383"), sign("aid=6383"));
        assert_ne!(sign("aid=6383"), sign("aid=6384"));
        assert!(sign("aid=6383").len() > 150);
    }
}
