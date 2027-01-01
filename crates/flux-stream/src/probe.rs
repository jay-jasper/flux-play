//! What is in a video file, as `ffprobe` tells, and where its key frames are.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use flux_core::{FluxError, FluxResult, GET_FFMPEG};
use serde_json::Value;
use tokio::process::Command;

/// A program of FFmpeg, where Homebrew puts it or on the `PATH`: an app opened from the Finder has a short one.
pub fn tool(name: &str) -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    let usual = ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"].map(PathBuf::from);
    usual.into_iter().chain(on_path).map(|d| d.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))).find(|p| p.is_file())
}

pub fn has_ffmpeg() -> bool {
    tool("ffmpeg").is_some() && tool("ffprobe").is_some()
}

/// Runs a program of FFmpeg and gives what it wrote.
pub async fn run_tool(name: &str, args: &[&str], limit: Duration) -> FluxResult<Vec<u8>> {
    let path = tool(name).ok_or_else(|| FluxError::NotFound(format!("没有找到 ffmpeg，请先安装（{GET_FFMPEG}）")))?;
    let work = Command::new(path).args(args).stdin(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true).output();
    let out = tokio::time::timeout(limit, work)
        .await
        .map_err(|_| FluxError::Internal(format!("{name} 用时太久")))?
        .map_err(|e| FluxError::Internal(e.to_string()))?;
    if !out.status.success() && out.stdout.is_empty() {
        let said = String::from_utf8_lossy(&out.stderr);
        return Err(FluxError::ParseError(said.lines().last().unwrap_or("文件读不出来").to_string()));
    }
    Ok(out.stdout)
}

/// Writes the picture at `seconds` of what plays at `url` to the file `to`.
pub async fn save_frame(url: &str, seconds: f64, to: &std::path::Path) -> FluxResult<()> {
    let from = match url::Url::parse(url) {
        Ok(u) if u.scheme() == "file" => u.to_file_path().map_err(|()| FluxError::InvalidArgument("文件地址不对".to_string()))?.to_string_lossy().into_owned(),
        Ok(u) if matches!(u.scheme(), "http" | "https") => url.to_string(),
        _ => return Err(FluxError::InvalidArgument("这个视频截不了图".to_string())),
    };
    let (at, file) = (format!("{:.3}", seconds.max(0.0)), to.to_string_lossy().into_owned());
    run_tool("ffmpeg", &["-v", "error", "-y", "-ss", &at, "-i", &from, "-frames:v", "1", &file], Duration::from_secs(25)).await?;
    if to.is_file() { Ok(()) } else { Err(FluxError::ParseError("这里没有画面".to_string())) }
}

/// Clips an audio snippet (`[start_secs, start_secs + duration_secs]`) from `url` as `.mp3` for language-learning flashcards.
pub async fn clip_audio(url: &str, start_secs: f64, duration_secs: f64, to: &std::path::Path) -> FluxResult<()> {
    let from = match url::Url::parse(url) {
        Ok(u) if u.scheme() == "file" => u.to_file_path().map_err(|()| FluxError::InvalidArgument("文件地址不对".to_string()))?.to_string_lossy().into_owned(),
        Ok(u) if matches!(u.scheme(), "http" | "https") => url.to_string(),
        _ => return Err(FluxError::InvalidArgument("这个视频暂不支持切音频".to_string())),
    };
    let at = format!("{:.3}", start_secs.max(0.0));
    let dur = format!("{:.3}", duration_secs.clamp(0.4, 20.0));
    let file = to.to_string_lossy().into_owned();
    run_tool(
        "ffmpeg",
        &["-v", "error", "-y", "-ss", &at, "-t", &dur, "-i", &from, "-vn", "-acodec", "libmp3lame", "-ab", "128k", &file],
        Duration::from_secs(25),
    )
    .await?;
    if to.is_file() { Ok(()) } else { Err(FluxError::ParseError("没有裁切到音频片段".to_string())) }
}

/// Extracts a compact 16kHz mono speech track (`mp3`) from `url` for Whisper ASR subtitle generation.
pub async fn extract_speech_audio(url: &str, to: &std::path::Path) -> FluxResult<()> {
    let from = match url::Url::parse(url) {
        Ok(u) if u.scheme() == "file" => u.to_file_path().map_err(|()| FluxError::InvalidArgument("文件地址不对".to_string()))?.to_string_lossy().into_owned(),
        Ok(u) if matches!(u.scheme(), "http" | "https") => url.to_string(),
        _ => return Err(FluxError::InvalidArgument("这个视频暂不支持提取语音".to_string())),
    };
    let file = to.to_string_lossy().into_owned();
    run_tool(
        "ffmpeg",
        &["-v", "error", "-y", "-i", &from, "-vn", "-ar", "16000", "-ac", "1", "-b:a", "48k", &file],
        Duration::from_secs(120),
    )
    .await?;
    if to.is_file() { Ok(()) } else { Err(FluxError::ParseError("未能提取出语音轨道".to_string())) }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stream {
    pub index: usize,
    /// `video`, `audio` or `subtitle`.
    pub kind: String,
    pub codec: String,
    pub pix_fmt: String,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub lang: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Probe {
    pub container: String,
    pub secs: f64,
    pub start: f64,
    pub streams: Vec<Stream>,
}

impl Probe {
    pub fn of<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Stream> {
        self.streams.iter().filter(move |s| s.kind == kind)
    }

    pub fn video(&self) -> Option<&Stream> {
        self.of("video").next()
    }

    /// The system decodes this picture.
    pub fn picture_plays(&self) -> bool {
        self.video().is_none_or(|v| match v.codec.as_str() {
            "h264" => matches!(v.pix_fmt.as_str(), "yuv420p" | "yuvj420p"),
            "hevc" => matches!(v.pix_fmt.as_str(), "yuv420p" | "yuvj420p" | "yuv420p10le"),
            _ => false,
        })
    }

    /// The system plays the file as it is.
    pub fn plays(&self) -> bool {
        let sound = |s: &Stream| matches!(s.codec.as_str(), "aac" | "ac3" | "eac3" | "mp3" | "alac") || s.codec.starts_with("pcm_");
        let container = self.container.split(',').any(|c| c == "mp4" || c == "mov");
        container && self.picture_plays() && self.of("audio").next().is_none_or(sound)
    }
}

pub fn parse_probe(json: &Value) -> Probe {
    let text = |v: &Value, p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or("").to_string();
    let secs = |v: &Value, p: &str| text(v, p).parse::<f64>().unwrap_or(0.0);
    let int = |v: &Value, p: &str| v.pointer(p).and_then(Value::as_u64).unwrap_or(0) as u32;
    let streams = json.pointer("/streams").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let streams = streams
        .iter()
        // The cover inside a file is no picture to play.
        .filter(|s| int(s, "/disposition/attached_pic") == 0)
        .map(|s| Stream {
            index: int(s, "/index") as usize,
            kind: text(s, "/codec_type"),
            codec: text(s, "/codec_name"),
            pix_fmt: text(s, "/pix_fmt"),
            width: int(s, "/width"),
            height: int(s, "/height"),
            channels: int(s, "/channels"),
            lang: text(s, "/tags/language"),
            title: text(s, "/tags/title"),
        })
        .collect();
    Probe { container: text(json, "/format/format_name"), secs: secs(json, "/format/duration"), start: secs(json, "/format/start_time"), streams }
}

pub async fn probe(file: &Path) -> FluxResult<Probe> {
    probe_at(&file.to_string_lossy(), Duration::from_secs(20)).await
}

/// What is in the file or at the address `input`, told within `limit`.
pub async fn probe_at(input: &str, limit: Duration) -> FluxResult<Probe> {
    let args = ["-v", "error", "-print_format", "json", "-show_format", "-show_streams", input];
    let out = run_tool("ffprobe", &args, limit).await?;
    let json: Value = serde_json::from_slice(&out).map_err(|e| FluxError::ParseError(e.to_string()))?;
    let found = parse_probe(&json);
    if found.streams.is_empty() {
        return Err(FluxError::ParseError("这个文件里没有画面和声音".to_string()));
    }
    Ok(found)
}

/// Files up to this size are read through for their key frames.
const SCANNED: u64 = 4 << 30;

/// The times of all key frames, or `None` where finding them is not sure or takes too long.
pub async fn key_frames(file: &Path, found: &Probe) -> Option<Vec<f64>> {
    if found.container.contains("matroska") {
        let path = file.to_path_buf();
        let cues = tokio::task::spawn_blocking(move || matroska_cues(std::fs::File::open(path).ok()?)).await.ok().flatten();
        if let Some(cues) = cues {
            if cues_hold(&cues, &file.to_string_lossy(), 60, Duration::from_secs(40)).await? {
                return Some(cues);
            }
        }
    }
    if std::fs::metadata(file).ok()?.len() > SCANNED {
        return None;
    }
    let all = packets(&file.to_string_lossy(), None, Duration::from_secs(40)).await?;
    (!all.is_empty()).then_some(all)
}

/// Whether the list a file has of its key frames is whole, as its first `secs` seconds tell.
pub(crate) async fn cues_hold(cues: &[f64], input: &str, secs: u32, limit: Duration) -> Option<bool> {
    let until = f64::from(secs) * 5.0 / 6.0;
    let start = packets(input, Some(secs), limit).await?;
    let told: Vec<f64> = cues.iter().copied().filter(|t| *t < until).collect();
    let real: Vec<f64> = start.into_iter().filter(|t| *t < until).collect();
    Some(told.len() == real.len() && told.iter().zip(&real).all(|(a, b)| (a - b).abs() < 0.05))
}

async fn packets(name: &str, first_secs: Option<u32>, limit: Duration) -> Option<Vec<f64>> {
    let part = format!("%+{}", first_secs.unwrap_or(0));
    let mut args = vec!["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time,flags", "-of", "csv=p=0"];
    if first_secs.is_some() {
        args.extend(["-read_intervals", &part]);
    }
    args.push(name);
    let out = run_tool("ffprobe", &args, limit).await.ok()?;
    let text = String::from_utf8_lossy(&out);
    let mut times: Vec<f64> = text
        .lines()
        .filter_map(|l| l.split_once(','))
        .filter(|(_, flags)| flags.starts_with('K'))
        .filter_map(|(t, _)| t.parse().ok())
        .collect();
    times.sort_by(f64::total_cmp);
    Some(times)
}

// Matroska keeps the times of its key frames in one place, read here without the rest of the file.

struct Element {
    id: u32,
    /// Where its content begins.
    at: u64,
    len: u64,
}

fn vint(data: &[u8], keep_mark: bool) -> Option<(u64, usize)> {
    let first = *data.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || data.len() < len {
        return None;
    }
    let mark = if keep_mark { 0xff } else { ((1u16 << (8 - len)) - 1) as u8 };
    let start = u64::from(first & mark);
    Some((data[1..len].iter().fold(start, |n, b| n << 8 | u64::from(*b)), len))
}

fn header(data: &[u8], at: u64) -> Option<Element> {
    let (id, a) = vint(data, true)?;
    let (len, b) = vint(&data[a..], false)?;
    Some(Element { id: id as u32, at: at + (a + b) as u64, len })
}

/// The elements in `data`.
fn children(data: &[u8]) -> Vec<(u32, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while let Some(e) = data.get(at..).and_then(|rest| header(rest, at as u64)) {
        let from = e.at as usize;
        let Some(content) = from.checked_add(e.len as usize).and_then(|to| data.get(from..to)) else { break };
        out.push((e.id, content));
        at = from + content.len();
    }
    out
}

fn uint(data: &[u8]) -> u64 {
    data.iter().take(8).fold(0, |n, b| n << 8 | u64::from(*b))
}

pub(crate) fn matroska_cues(mut file: impl Read + Seek) -> Option<Vec<f64>> {
    let mut element = |at: u64, with_content: bool| -> Option<(Element, Vec<u8>)> {
        let mut head = [0u8; 12];
        file.seek(SeekFrom::Start(at)).ok()?;
        let n = Read::by_ref(&mut file).take(12).read(&mut head).ok()?;
        let e = header(&head[..n], at)?;
        let mut content = Vec::new();
        if with_content && e.len < 64 << 20 {
            file.seek(SeekFrom::Start(e.at)).ok()?;
            Read::by_ref(&mut file).take(e.len).read_to_end(&mut content).ok()?;
        }
        Some((e, content))
    };
    let (ebml, _) = element(0, false).filter(|(e, _)| e.id == 0x1A45_DFA3)?;
    let (segment, _) = element(ebml.at + ebml.len, false).filter(|(e, _)| e.id == 0x1853_8067)?;
    let mut parts: HashMap<u32, Vec<u8>> = HashMap::new();
    let mut at = segment.at;
    for _ in 0..32 {
        let Some((e, content)) = element(at, true) else { break };
        // The pictures begin: what else there is, the list at the start tells.
        if e.id == 0x1F43_B675 {
            break;
        }
        parts.insert(e.id, content);
        at = e.at + e.len;
    }
    for (id, seek) in parts.get(&0x114D_9B74).map(|d| children(d)).unwrap_or_default().into_iter().map(|(i, d)| (i, children(d))).collect::<Vec<_>>() {
        let of = |wanted: u32| seek.iter().find(|(i, _)| *i == wanted).map(|(_, d)| uint(d));
        if id == 0x4DBB && of(0x53AB) == Some(0x1C53_BB6B) {
            let (e, content) = element(segment.at + of(0x53AC)?, true)?;
            parts.insert(e.id, content);
            break;
        }
    }
    let scale = children(parts.get(&0x1549_A966)?).iter().find(|(i, _)| *i == 0x2A_D7B1).map_or(1_000_000, |(_, d)| uint(d));
    let track = children(parts.get(&0x1654_AE6B)?).into_iter().find_map(|(_, entry)| {
        let entry = children(entry);
        let of = |wanted: u32| entry.iter().find(|(i, _)| *i == wanted).map(|(_, d)| uint(d));
        (of(0x83) == Some(1)).then(|| of(0xD7)).flatten()
    })?;
    let mut times: Vec<f64> = children(parts.get(&0x1C53_BB6B)?)
        .into_iter()
        .filter_map(|(_, point)| {
            let point = children(point);
            let ours = |d: &[u8]| children(d).iter().any(|(i, n)| *i == 0xF7 && uint(n) == track);
            let time = point.iter().find(|(i, _)| *i == 0xB3).map(|(_, d)| uint(d))?;
            point.iter().any(|(i, d)| *i == 0xB7 && ours(d)).then_some(time as f64 * scale as f64 / 1e9)
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    (!times.is_empty()).then_some(times)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_the_system_plays() {
        let of = |container: &str, video: &str, pix: &str, audio: &str| {
            parse_probe(&serde_json::json!({
                "format": { "format_name": container, "duration": "90.5" },
                "streams": [
                    { "index": 0, "codec_type": "video", "codec_name": "mjpeg", "disposition": { "attached_pic": 1 } },
                    { "index": 1, "codec_type": "video", "codec_name": video, "pix_fmt": pix, "height": 1080 },
                    { "index": 2, "codec_type": "audio", "codec_name": audio, "tags": { "language": "jpn" } },
                ],
            }))
        };
        let mp4 = "mov,mp4,m4a,3gp,3g2,mj2";
        assert!(of(mp4, "h264", "yuv420p", "aac").plays());
        assert!(!of(mp4, "h264", "yuv420p", "dts").plays());
        assert!(!of("matroska,webm", "h264", "yuv420p", "aac").plays());
        // The ten bit H.264 of many anime releases.
        assert!(!of("matroska,webm", "h264", "yuv420p10le", "flac").picture_plays());
        let p = of("matroska,webm", "hevc", "yuv420p10le", "flac");
        assert!(p.picture_plays());
        assert_eq!((p.secs, p.video().unwrap().index, p.of("audio").next().unwrap().lang.as_str()), (90.5, 1, "jpn"));
    }

    #[test]
    fn reads_matroska_numbers() {
        assert_eq!(vint(&[0x81], false), Some((1, 1)));
        assert_eq!(vint(&[0x40, 0x02], false), Some((2, 2)));
        assert_eq!(vint(&[0x1A, 0x45, 0xDF, 0xA3], true), Some((0x1A45_DFA3, 4)));
        assert_eq!(vint(&[0x40], false), None);
        assert_eq!(children(&[0xB3, 0x82, 0x01, 0x00, 0xF7, 0x81, 0x05]), vec![(0xB3, &[1u8, 0][..]), (0xF7, &[5u8][..])]);
    }
}
