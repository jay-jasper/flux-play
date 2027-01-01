use aes::Aes128;
use ctr::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
use flux_core::{FluxError, FluxResult};

type Aes128Ctr = ctr::Ctr128BE<Aes128>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FourCcPatch {
    pub file_offset: u64,
    pub replacement: [u8; 4],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubsampleEntry {
    pub clear_bytes: u16,
    pub encrypted_bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedSample {
    pub offset: u64,
    pub size: u32,
    pub iv: [u8; 16],
    pub subsamples: Vec<SubsampleEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct Mp4CencIndex {
    pub patches: Vec<FourCcPatch>,
    pub samples: Vec<EncryptedSample>,
}

pub struct CencDecryptor {
    key: [u8; 16],
    index: Mp4CencIndex,
}

impl CencDecryptor {
    pub fn new(key: [u8; 16], index: Mp4CencIndex) -> Self {
        Self { key, index }
    }

    pub fn from_moov_probe(key: [u8; 16], probe_base_offset: u64, probe_bytes: &[u8]) -> FluxResult<Self> {
        let index = parse_mp4_cenc(probe_base_offset, probe_bytes)?;
        Ok(Self { key, index })
    }

    pub fn index(&self) -> &Mp4CencIndex {
        &self.index
    }

    /// Decrypts any encrypted sample ranges and applies `encv`/`enca` -> `frma` fourcc patches
    /// overlapping `[file_offset, file_offset + buf.len())` in place.
    pub fn decrypt_range(&self, file_offset: u64, buf: &mut [u8]) {
        let range_end = file_offset.saturating_add(buf.len() as u64);

        // 1. Patch encrypted codec fourccs (`encv` -> `avc1`/`hvc1`, `enca` -> `mp4a`).
        for patch in &self.index.patches {
            let patch_end = patch.file_offset + 4;
            if patch.file_offset < range_end && patch_end > file_offset {
                for i in 0..4u64 {
                    let abs = patch.file_offset + i;
                    if abs >= file_offset && abs < range_end {
                        buf[(abs - file_offset) as usize] = patch.replacement[i as usize];
                    }
                }
            }
        }

        // 2. Decrypt overlapping AES-128-CTR sample bytes.
        for sample in &self.index.samples {
            let sample_end = sample.offset.saturating_add(sample.size as u64);
            if sample.offset >= range_end || sample_end <= file_offset {
                continue;
            }
            decrypt_sample_overlap(&self.key, sample, file_offset, buf);
        }
    }
}

fn decrypt_sample_overlap(
    key: &[u8; 16],
    sample: &EncryptedSample,
    buf_file_offset: u64,
    buf: &mut [u8],
) {
    let buf_end = buf_file_offset.saturating_add(buf.len() as u64);

    if sample.subsamples.is_empty() {
        let start = sample.offset.max(buf_file_offset);
        let end = (sample.offset + sample.size as u64).min(buf_end);
        if start < end {
            let cipher_offset = start - sample.offset;
            let mut cipher = Aes128Ctr::new(key.into(), &sample.iv.into());
            cipher.seek(cipher_offset);
            let dst_start = (start - buf_file_offset) as usize;
            let dst_end = (end - buf_file_offset) as usize;
            cipher.apply_keystream(&mut buf[dst_start..dst_end]);
        }
        return;
    }

    let mut pos = sample.offset;
    let mut enc_stream_pos: u64 = 0;
    for sub in &sample.subsamples {
        pos = pos.saturating_add(sub.clear_bytes as u64);
        let enc_start = pos;
        let enc_end = pos.saturating_add(sub.encrypted_bytes as u64);

        let ov_start = enc_start.max(buf_file_offset);
        let ov_end = enc_end.min(buf_end);
        if ov_start < ov_end {
            let cipher_offset = enc_stream_pos + (ov_start - enc_start);
            let mut cipher = Aes128Ctr::new(key.into(), &sample.iv.into());
            cipher.seek(cipher_offset);
            let dst_start = (ov_start - buf_file_offset) as usize;
            let dst_end = (ov_end - buf_file_offset) as usize;
            cipher.apply_keystream(&mut buf[dst_start..dst_end]);
        }

        enc_stream_pos = enc_stream_pos.saturating_add(sub.encrypted_bytes as u64);
        pos = enc_end;
    }
}

/// The most samples a track may tell of: a day of sound has fewer.
const MOST_SAMPLES: usize = 8_000_000;

/// Parses ISO BMFF `moov` boxes from a probe buffer to build the CENC sample & patch index.
pub fn parse_mp4_cenc(base_offset: u64, data: &[u8]) -> FluxResult<Mp4CencIndex> {
    let mut index = Mp4CencIndex::default();
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let Some((box_size, header_len, box_type)) = read_box_header(data, pos) else {
            break;
        };
        let end = pos.saturating_add(box_size).min(data.len());
        if &box_type == b"moov" {
            parse_moov(
                base_offset + pos as u64 + header_len as u64,
                &data[pos + header_len..end],
                &mut index,
            )?;
        }
        if box_size == 0 || end <= pos {
            break;
        }
        pos = end;
    }
    Ok(index)
}

fn parse_moov(base_offset: u64, data: &[u8], index: &mut Mp4CencIndex) -> FluxResult<()> {
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let Some((box_size, header_len, box_type)) = read_box_header(data, pos) else {
            break;
        };
        let end = pos.saturating_add(box_size).min(data.len());
        if &box_type == b"trak" {
            parse_trak(
                base_offset + pos as u64 + header_len as u64,
                &data[pos + header_len..end],
                index,
            )?;
        }
        if box_size == 0 || end <= pos {
            break;
        }
        pos = end;
    }
    Ok(())
}

fn parse_trak(base_offset: u64, data: &[u8], index: &mut Mp4CencIndex) -> FluxResult<()> {
    let mut stco_offsets: Vec<u64> = Vec::new();
    let mut sample_sizes: Vec<u32> = Vec::new();
    let mut senc_entries: Vec<([u8; 16], Vec<SubsampleEntry>)> = Vec::new();

    walk_container(
        base_offset,
        data,
        &mut |box_type, payload_offset, payload| {
            match &box_type {
                b"stsd" => parse_stsd(payload_offset, payload, index),
                b"stco" => {
                    if payload.len() >= 8 {
                        let count = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
                        for i in 0..count {
                            let p = 8 + i * 4;
                            if p + 4 <= payload.len() {
                                stco_offsets.push(u32::from_be_bytes([
                                    payload[p],
                                    payload[p + 1],
                                    payload[p + 2],
                                    payload[p + 3],
                                ]) as u64);
                            }
                        }
                    }
                }
                b"co64" => {
                    if payload.len() >= 8 {
                        let count = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
                        for i in 0..count {
                            let p = 8 + i * 8;
                            if p + 8 <= payload.len() {
                                stco_offsets.push(u64::from_be_bytes([
                                    payload[p],
                                    payload[p + 1],
                                    payload[p + 2],
                                    payload[p + 3],
                                    payload[p + 4],
                                    payload[p + 5],
                                    payload[p + 6],
                                    payload[p + 7],
                                ]));
                            }
                        }
                    }
                }
                b"stsz" => {
                    if payload.len() >= 12 {
                        let default_size = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                        let count = u32::from_be_bytes([payload[8], payload[9], payload[10], payload[11]]) as usize;
                        if default_size > 0 {
                            sample_sizes.extend(std::iter::repeat_n(default_size, count.min(MOST_SAMPLES.saturating_sub(sample_sizes.len()))));
                        } else {
                            for i in 0..count {
                                let p = 12 + i * 4;
                                if p + 4 <= payload.len() {
                                    sample_sizes.push(u32::from_be_bytes([
                                        payload[p],
                                        payload[p + 1],
                                        payload[p + 2],
                                        payload[p + 3],
                                    ]));
                                }
                            }
                        }
                    }
                }
                b"senc" => {
                    parse_senc(payload, &mut senc_entries);
                }
                _ => {}
            }
        },
    );

    if !senc_entries.is_empty() && !stco_offsets.is_empty() && !sample_sizes.is_empty() {
        // Compute sequential sample offsets starting from the first chunk offset (or per-chunk if matching count).
        let mut cursor = stco_offsets[0];
        let count = sample_sizes.len().min(senc_entries.len());
        for i in 0..count {
            if stco_offsets.len() == sample_sizes.len() {
                cursor = stco_offsets[i];
            }
            let (iv, subsamples) = senc_entries[i].clone();
            index.samples.push(EncryptedSample {
                offset: cursor,
                size: sample_sizes[i],
                iv,
                subsamples,
            });
            cursor = cursor.saturating_add(sample_sizes[i] as u64);
        }
    }

    Ok(())
}

fn walk_container<F: FnMut([u8; 4], u64, &[u8])>(base_offset: u64, data: &[u8], f: &mut F) {
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let Some((box_size, header_len, box_type)) = read_box_header(data, pos) else {
            break;
        };
        let end = pos.saturating_add(box_size).min(data.len());
        let payload_offset = base_offset + pos as u64 + header_len as u64;
        let payload = &data[pos + header_len..end];
        if matches!(&box_type, b"mdia" | b"minf" | b"stbl") {
            walk_container(payload_offset, payload, f);
        } else {
            f(box_type, payload_offset, payload);
        }
        if box_size == 0 || end <= pos {
            break;
        }
        pos = end;
    }
}

fn parse_stsd(payload_offset: u64, payload: &[u8], index: &mut Mp4CencIndex) {
    if payload.len() < 8 {
        return;
    }
    let entry_count = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
    let mut pos = 8usize;
    for _ in 0..entry_count {
        if pos + 8 > payload.len() {
            break;
        }
        let Some((box_size, header_len, entry_type)) = read_box_header(payload, pos) else {
            break;
        };
        let end = pos.saturating_add(box_size).min(payload.len());
        if &entry_type == b"encv" || &entry_type == b"enca" {
            let fourcc_file_offset = payload_offset + pos as u64 + 4;
            if let Some(orig_fmt) = find_frma(&payload[pos + header_len..end]) {
                index.patches.push(FourCcPatch {
                    file_offset: fourcc_file_offset,
                    replacement: orig_fmt,
                });
            }
        }
        if box_size == 0 || end <= pos {
            break;
        }
        pos = end;
    }
}

fn find_frma(entry_body: &[u8]) -> Option<[u8; 4]> {
    // Scan for `frma` box inside `sinf` (works for both visual and audio sample entry fixed headers).
    if entry_body.len() < 12 {
        return None;
    }
    for i in 0..=(entry_body.len() - 12) {
        if &entry_body[i + 4..i + 8] == b"frma" {
            let size = u32::from_be_bytes([
                entry_body[i],
                entry_body[i + 1],
                entry_body[i + 2],
                entry_body[i + 3],
            ]);
            if size == 12 {
                return Some([
                    entry_body[i + 8],
                    entry_body[i + 9],
                    entry_body[i + 10],
                    entry_body[i + 11],
                ]);
            }
        }
    }
    None
}

fn parse_senc(payload: &[u8], out: &mut Vec<([u8; 16], Vec<SubsampleEntry>)>) {
    if payload.len() < 8 {
        return;
    }
    let flags = u32::from_be_bytes([0, payload[1], payload[2], payload[3]]);
    let use_subsamples = (flags & 0x02) != 0;
    let sample_count = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
    if sample_count == 0 {
        return;
    }

    // Detect 8-byte vs 16-byte IV heuristic when subsamples are absent; default to 8-byte IV for cenc.
    let remaining = payload.len() - 8;
    let iv_len = if !use_subsamples && remaining == sample_count * 16 {
        16
    } else {
        8
    };

    let mut pos = 8usize;
    for _ in 0..sample_count {
        if pos + iv_len > payload.len() {
            break;
        }
        let mut iv = [0u8; 16];
        iv[..iv_len].copy_from_slice(&payload[pos..pos + iv_len]);
        pos += iv_len;

        let mut subs = Vec::new();
        if use_subsamples {
            if pos + 2 > payload.len() {
                break;
            }
            let sub_count = u16::from_be_bytes([payload[pos], payload[pos + 1]]) as usize;
            pos += 2;
            for _ in 0..sub_count {
                if pos + 6 > payload.len() {
                    break;
                }
                let clear_bytes = u16::from_be_bytes([payload[pos], payload[pos + 1]]);
                let encrypted_bytes = u32::from_be_bytes([
                    payload[pos + 2],
                    payload[pos + 3],
                    payload[pos + 4],
                    payload[pos + 5],
                ]);
                pos += 6;
                subs.push(SubsampleEntry {
                    clear_bytes,
                    encrypted_bytes,
                });
            }
        }
        out.push((iv, subs));
    }
}

fn read_box_header(data: &[u8], pos: usize) -> Option<(usize, usize, [u8; 4])> {
    if pos + 8 > data.len() {
        return None;
    }
    let size32 = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
    let box_type = [data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]];
    if size32 == 1 {
        if pos + 16 > data.len() {
            return None;
        }
        let size64 = u64::from_be_bytes([
            data[pos + 8],
            data[pos + 9],
            data[pos + 10],
            data[pos + 11],
            data[pos + 12],
            data[pos + 13],
            data[pos + 14],
            data[pos + 15],
        ]);
        // One shorter than its own header is broken.
        (size64 >= 16).then_some((size64 as usize, 16, box_type))
    } else if size32 == 0 {
        Some((data.len() - pos, 8, box_type))
    } else if (size32 as usize) < 8 {
        None
    } else {
        Some((size32 as usize, 8, box_type))
    }
}

/// Helper to build an MP4 box for tests and synthetic fixtures.
pub fn make_box(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let size = (8 + payload.len()) as u32;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(fourcc);
    out.extend_from_slice(payload);
    out
}

pub fn encrypt_aes128_ctr(key: &[u8; 16], iv: &[u8; 16], plaintext: &[u8]) -> Vec<u8> {
    let mut out = plaintext.to_vec();
    let mut cipher = Aes128Ctr::new(key.into(), iv.into());
    cipher.apply_keystream(&mut out);
    out
}

pub fn validate_cenc_key(hex: &str) -> FluxResult<[u8; 16]> {
    flux_core::CencKey {
        key_hex: hex.to_string(),
        kid_hex: None,
    }
    .key_bytes()
    .map_err(|e| FluxError::DrmKeyError(e.to_string()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn build_synthetic_cenc_mp4(key: &[u8; 16], plaintext_sample: &[u8]) -> (Vec<u8>, usize) {
        let mut iv = [0u8; 16];
        iv[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let encrypted = encrypt_aes128_ctr(key, &iv, plaintext_sample);

        let ftyp = make_box(b"ftyp", b"isom\x00\x00\x02\x00isom");
        let frma = make_box(b"frma", b"avc1");
        let sinf = make_box(b"sinf", &frma);
        let encv = make_box(b"encv", &sinf);

        let mut stsd_payload = vec![0u8; 8];
        stsd_payload[7] = 1; // 1 entry
        stsd_payload.extend_from_slice(&encv);
        let stsd = make_box(b"stsd", &stsd_payload);

        let mut stsz_payload = vec![0u8; 12];
        stsz_payload[4..8].copy_from_slice(&(encrypted.len() as u32).to_be_bytes());
        stsz_payload[8..12].copy_from_slice(&1u32.to_be_bytes());
        let stsz = make_box(b"stsz", &stsz_payload);

        let mut senc_payload = vec![0u8; 8];
        senc_payload[4..8].copy_from_slice(&1u32.to_be_bytes());
        senc_payload.extend_from_slice(&iv[..8]);
        let senc = make_box(b"senc", &senc_payload);

        // Compute mdat payload offset once stco (16 bytes) is included.
        let stco_placeholder = make_box(b"stco", &[0u8; 12]);
        let mut stbl_inner = Vec::new();
        stbl_inner.extend_from_slice(&stsd);
        stbl_inner.extend_from_slice(&stsz);
        stbl_inner.extend_from_slice(&stco_placeholder);
        stbl_inner.extend_from_slice(&senc);
        let stbl_size = 8 + stbl_inner.len();
        let minf_size = 8 + stbl_size;
        let mdia_size = 8 + minf_size;
        let trak_size = 8 + mdia_size;
        let moov_size = 8 + trak_size;
        let mdat_payload_offset = ftyp.len() + moov_size + 8;

        let mut stco_payload = vec![0u8; 12];
        stco_payload[4..8].copy_from_slice(&1u32.to_be_bytes());
        stco_payload[8..12].copy_from_slice(&(mdat_payload_offset as u32).to_be_bytes());
        let stco = make_box(b"stco", &stco_payload);

        let mut stbl_body = Vec::new();
        stbl_body.extend_from_slice(&stsd);
        stbl_body.extend_from_slice(&stsz);
        stbl_body.extend_from_slice(&stco);
        stbl_body.extend_from_slice(&senc);
        let stbl = make_box(b"stbl", &stbl_body);
        let minf = make_box(b"minf", &stbl);
        let mdia = make_box(b"mdia", &minf);
        let trak = make_box(b"trak", &mdia);
        let moov = make_box(b"moov", &trak);
        let mdat = make_box(b"mdat", &encrypted);

        let mut mp4 = Vec::new();
        mp4.extend_from_slice(&ftyp);
        mp4.extend_from_slice(&moov);
        mp4.extend_from_slice(&mdat);
        (mp4, mdat_payload_offset)
    }

    #[test]
    fn broken_boxes_are_left_alone() {
        for size in [0u64, 4, 8, 15, 16, u64::MAX] {
            let mut data = vec![0, 0, 0, 1];
            data.extend(b"moov");
            data.extend(size.to_be_bytes());
            data.extend([0u8; 32]);
            let _ = parse_mp4_cenc(0, &data);
            // Also within one another.
            let _ = parse_mp4_cenc(0, &make_box(b"moov", &make_box(b"trak", &data)));
        }
        // Four billion samples of one size, told in twenty bytes.
        let mut stsz = vec![0u8; 12];
        stsz[4..8].copy_from_slice(&1u32.to_be_bytes());
        stsz[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        let all: Vec<u8> = make_box(b"stsz", &stsz).repeat(4);
        assert!(parse_mp4_cenc(0, &make_box(b"moov", &make_box(b"trak", &all))).is_ok());
    }

    #[test]
    fn cenc_decryptor_patches_encv_and_decrypts_arbitrary_ranges() {
        let key = [0x42u8; 16];
        let plaintext = b"Hello Hongguo CENC streaming decryptor with arbitrary seek support!";
        let (mp4, mdat_offset) = build_synthetic_cenc_mp4(&key, plaintext);

        let decryptor = CencDecryptor::from_moov_probe(key, 0, &mp4).expect("parse moov");
        assert_eq!(decryptor.index().patches.len(), 1);
        assert_eq!(decryptor.index().samples.len(), 1);

        // Full buffer decryption patches encv -> avc1 and restores plaintext.
        let mut full = mp4.clone();
        decryptor.decrypt_range(0, &mut full);
        assert!(full.windows(4).any(|w| w == b"avc1"));
        assert!(!full.windows(4).any(|w| w == b"encv"));
        assert_eq!(&full[mdat_offset..mdat_offset + plaintext.len()], plaintext);

        // Random mid-sample seek decryption matches exact slice.
        let seek_offset = mdat_offset + 14;
        let mut slice = mp4[seek_offset..seek_offset + 20].to_vec();
        decryptor.decrypt_range(seek_offset as u64, &mut slice);
        assert_eq!(&slice[..], &plaintext[14..34]);
    }
}
