//! HLS playlists over fragmented MP4 files whose picture and sound are apart, as DASH has them.

use flux_core::{DashTrack, FluxError, FluxResult};

/// One fragment: where it starts in the file, its bytes and its seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub start: u64,
    pub len: u64,
    pub secs: f64,
}

/// Reads a `sidx` box, `data` being the index range of a file and `end` the byte after it.
pub fn parse_sidx(data: &[u8], end: u64) -> FluxResult<Vec<Segment>> {
    let bad = || FluxError::ParseError("视频的分段索引读不出来".to_string());
    let u32_at = |at: usize| -> FluxResult<u64> {
        let bytes = data.get(at..at + 4).ok_or_else(bad)?;
        Ok(u64::from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])))
    };
    let u64_at = |at: usize| -> FluxResult<u64> { Ok(u32_at(at)? << 32 | u32_at(at + 4)?) };
    if data.get(4..8) != Some(b"sidx") {
        return Err(bad());
    }
    let long = data[8] != 0;
    let timescale = u32_at(16)?;
    if timescale == 0 {
        return Err(bad());
    }
    let (first, table) = if long { (u64_at(28)?, 36) } else { (u32_at(24)?, 28) };
    let count = (u32_at(table)? & 0xFFFF) as usize;
    let mut start = end + first;
    let mut segments = Vec::with_capacity(count);
    for at in (0..count).map(|i| table + 4 + i * 12) {
        let size = u32_at(at)?;
        // The top bit points to another index, which these files do not have.
        if size >> 31 != 0 {
            return Err(bad());
        }
        segments.push(Segment { start, len: size, secs: u32_at(at + 4)? as f64 / timescale as f64 });
        start += size;
    }
    if segments.is_empty() {
        return Err(bad());
    }
    Ok(segments)
}

/// The playlist of one track, whose file is at `url`.
pub fn media_playlist(track: &DashTrack, segments: &[Segment], url: &str) -> String {
    let longest = segments.iter().map(|s| s.secs).fold(1.0, f64::max).ceil();
    let (first, last) = track.init;
    let mut out = format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{longest}\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n\
         #EXT-X-INDEPENDENT-SEGMENTS\n#EXT-X-MAP:URI=\"{url}\",BYTERANGE=\"{}@{first}\"\n",
        last - first + 1
    );
    for s in segments {
        out.push_str(&format!("#EXTINF:{:.5},\n#EXT-X-BYTERANGE:{}@{}\n{url}\n", s.secs, s.len, s.start));
    }
    out.push_str("#EXT-X-ENDLIST\n");
    out
}

/// The playlist of all `tracks`; `url` names the playlist of the one at an index.
pub fn master_playlist(tracks: &[DashTrack], url: impl Fn(usize) -> String) -> String {
    let mut out = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-INDEPENDENT-SEGMENTS\n".to_string();
    let sound = tracks.iter().position(|t| t.is_audio);
    if let Some(at) = sound {
        out.push_str(&format!(
            "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"sound\",DEFAULT=YES,AUTOSELECT=YES,URI=\"{}\"\n",
            url(at)
        ));
    }
    let sound = sound.map(|at| &tracks[at]);
    for (at, t) in tracks.iter().enumerate().filter(|(_, t)| !t.is_audio) {
        let bandwidth = t.bandwidth + sound.map_or(0, |s| s.bandwidth);
        let codecs = sound.map_or(t.codecs.clone(), |s| format!("{},{}", t.codecs, s.codecs));
        out.push_str(&format!("#EXT-X-STREAM-INF:BANDWIDTH={bandwidth},CODECS=\"{codecs}\",RESOLUTION={}x{}", t.width, t.height));
        if t.fps > 0 {
            out.push_str(&format!(",FRAME-RATE={}.000", t.fps));
        }
        if sound.is_some() {
            out.push_str(",AUDIO=\"a\"");
        }
        out.push_str(&format!("\n{}\n", url(at)));
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An index of fragments of `sizes` bytes, two seconds each.
    pub(crate) fn sidx(sizes: &[u32]) -> Vec<u8> {
        let mut out = vec![0; 4];
        out.extend(b"sidx");
        for v in [0, 1, 1000, 0, 0, sizes.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        for size in sizes {
            for v in [*size, 2000, 0x9000_0000] {
                out.extend(v.to_be_bytes());
            }
        }
        let len = out.len() as u32;
        out[..4].copy_from_slice(&len.to_be_bytes());
        out
    }

    pub(crate) fn track(is_audio: bool) -> DashTrack {
        DashTrack {
            urls: vec![],
            is_audio,
            codecs: if is_audio { "mp4a.40.2" } else { "avc1.640028" }.to_string(),
            bandwidth: 1000,
            width: 1920,
            height: 1080,
            fps: 30,
            init: (0, 99),
            index: (100, 155),
        }
    }

    #[test]
    fn names_every_fragment_by_its_bytes() {
        let segments = parse_sidx(&sidx(&[10, 20]), 156).expect("index");
        assert_eq!(segments[1], Segment { start: 166, len: 20, secs: 2.0 });
        assert!(parse_sidx(b"0000moof00000000", 0).is_err());
        assert!(parse_sidx(&sidx(&[10, 20])[..40], 0).is_err());

        let list = media_playlist(&track(false), &segments, "u");
        assert!(list.contains("#EXT-X-MAP:URI=\"u\",BYTERANGE=\"100@0\""));
        assert!(list.contains("#EXTINF:2.00000,\n#EXT-X-BYTERANGE:20@166\nu\n"));
        let master = master_playlist(&[track(false), track(true)], |i| format!("p{i}"));
        assert!(master.contains("URI=\"p1\""));
        assert!(master.contains("BANDWIDTH=2000,CODECS=\"avc1.640028,mp4a.40.2\",RESOLUTION=1920x1080"));
        assert!(master.ends_with("AUDIO=\"a\"\np0\n"));
    }
}
