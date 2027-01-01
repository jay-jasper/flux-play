//! Plays files the system cannot open: FFmpeg turns them into HLS while they play.
//!
//! The playlist of the whole file is told at once, so the player can jump anywhere. FFmpeg writes
//! segments from where the player is, starts anew after a far jump, and rests when it is well ahead.
//! H.264 and HEVC pictures are only repacked; others are encoded anew, by the system's own encoder on macOS and by x264 elsewhere.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use flux_core::{FluxError, FluxResult};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use crate::probe::{Probe, key_frames, tool};

/// The length of an encoded segment.
const PART: f64 = 4.0;
/// How far ahead FFmpeg writes before it rests, and when it goes on, in seconds.
const AHEAD: (f64, f64) = (90.0, 45.0);
/// How many segments behind the player are kept.
const BEHIND: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Picture {
    None,
    /// As it is: each segment is one group of pictures.
    Copied,
    Encoded { height: u32 },
}

struct Job {
    child: Child,
    /// The first segment it does not have yet.
    next: usize,
    resting: bool,
}

/// How long a segment of a file of this computer may take.
const PATIENCE: Duration = Duration::from_secs(40);

pub struct Remux {
    /// The file, or the address it is read from.
    input: String,
    patience: Duration,
    dir: PathBuf,
    picture: Picture,
    hevc: bool,
    video: Option<usize>,
    /// The sound's stream, and whether it is AAC already.
    audio: Option<(usize, bool)>,
    /// Where the file's own clock starts.
    clock: f64,
    /// Where each segment starts, then the end.
    marks: Vec<f64>,
    wanted: AtomicUsize,
    job: Mutex<Option<Job>>,
}

/// Segments of `PART` seconds, or one for each group of pictures.
fn marks_of(keys: Option<&[f64]>, clock: f64, secs: f64) -> Vec<f64> {
    let mut marks: Vec<f64> = match keys {
        Some(keys) => keys.iter().map(|k| (k - clock).max(0.0)).filter(|k| *k < secs - 0.05).collect(),
        None => (0..).map(|n| f64::from(n) * PART).take_while(|t| *t < secs - 0.05).collect(),
    };
    if marks.is_empty() {
        marks.push(0.0);
    }
    marks.push(secs.max(marks[marks.len() - 1] + 0.1));
    marks
}

/// Groups of pictures that can be segments: neither too many nor too long.
fn fit(marks: &[f64]) -> bool {
    let count = marks.len() - 1;
    let longest = marks.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    marks[0] < 0.5 && longest <= 30.0 && marks[count] / count as f64 >= 0.4
}

impl Remux {
    /// Prepares `file` with one of its sounds, by its stream's index.
    pub async fn open(file: &Path, found: &Probe, audio: Option<usize>, dir: PathBuf) -> FluxResult<Arc<Self>> {
        let keys = if found.video().is_some() && found.picture_plays() { key_frames(file, found).await } else { None };
        Self::of(file.to_string_lossy().into_owned(), found, keys, audio, dir, PATIENCE).await
    }

    /// Prepares what is read from `input`. `keys` are the times of all its key frames: without them,
    /// or where the system cannot show the picture, it is encoded anew.
    pub async fn of(input: String, found: &Probe, keys: Option<Vec<f64>>, audio: Option<usize>, dir: PathBuf, patience: Duration) -> FluxResult<Arc<Self>> {
        if found.secs <= 0.0 {
            return Err(FluxError::ParseError("读不出这个文件有多长".to_string()));
        }
        tokio::fs::create_dir_all(&dir).await.map_err(|e| FluxError::Internal(e.to_string()))?;
        let keys = keys.filter(|_| found.picture_plays()).map(|k| marks_of(Some(&k), found.start, found.secs)).filter(|m| fit(m));
        let picture = match (found.video(), &keys) {
            (None, _) => Picture::None,
            (_, Some(_)) => Picture::Copied,
            (Some(v), None) => Picture::Encoded { height: v.height },
        };
        let sound = found.of("audio").find(|a| audio.is_none_or(|i| a.index == i)).map(|a| (a.index, a.codec == "aac"));
        let this = Arc::new(Self {
            input,
            patience,
            dir,
            hevc: found.video().is_some_and(|v| v.codec == "hevc"),
            video: found.video().map(|v| v.index),
            picture,
            audio: sound,
            clock: found.start,
            marks: keys.unwrap_or_else(|| marks_of(None, 0.0, found.secs)),
            wanted: AtomicUsize::new(0),
            job: Mutex::new(None),
        });
        tokio::spawn(keep_pace(Arc::downgrade(&this)));
        Ok(this)
    }

    /// Where its segments are.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The pictures are not encoded anew.
    pub fn is_copy(&self) -> bool {
        self.picture == Picture::Copied
    }

    pub fn playlist(&self, query: &str) -> String {
        let longest = self.marks.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
        let mut out = format!(
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{}\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-INDEPENDENT-SEGMENTS\n#EXT-X-MAP:URI=\"init.mp4?{query}\"\n",
            longest.ceil() as u64
        );
        for (n, w) in self.marks.windows(2).enumerate() {
            out.push_str(&format!("#EXTINF:{:.6},\n{n}.m4s?{query}\n", w[1] - w[0]));
        }
        out.push_str("#EXT-X-ENDLIST\n");
        out
    }

    fn args(&self, from: usize) -> Vec<String> {
        let start = self.marks[from];
        let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"].map(String::from).to_vec();
        let mut add = |list: &[&str]| args.extend(list.iter().map(|s| s.to_string()));
        if from > 0 {
            // A little after the key frame, whose time may be rounded up.
            let at = if self.is_copy() { start + 0.02 } else { start };
            add(&["-ss", &format!("{at:.6}")]);
        }
        add(&["-i", &self.input, "-map_metadata", "-1", "-map_chapters", "-1", "-sn", "-dn"]);
        if let Some(v) = self.video {
            add(&["-map", &format!("0:{v}")]);
        }
        if let Some((a, _)) = self.audio {
            add(&["-map", &format!("0:{a}")]);
        }
        // The segments keep the file's own times, so they fit together after a new start.
        add(&["-copyts", "-avoid_negative_ts", "disabled", "-output_ts_offset", &format!("{:.6}", -self.clock)]);
        match self.picture {
            Picture::None => {}
            Picture::Copied => {
                add(&["-c:v", "copy"]);
                if self.hevc {
                    add(&["-tag:v", "hvc1"]);
                }
            }
            Picture::Encoded { height } => {
                let rate = match height {
                    2000.. => "25M",
                    1300.. => "16M",
                    1000.. => "10M",
                    700.. => "6M",
                    _ => "3M",
                };
                let keys = format!("expr:gte(t,{:.6}+n_forced*{PART})", start + self.clock);
                // VideoToolbox is there on macOS only; which hardware another computer has is not known.
                add(if cfg!(target_os = "macos") { &["-c:v", "h264_videotoolbox", "-allow_sw", "1"] } else { &["-c:v", "libx264", "-preset", "veryfast"] });
                add(&["-pix_fmt", "yuv420p", "-b:v", rate, "-force_key_frames", &keys]);
            }
        }
        match self.audio {
            // In MPEG-TS each packet has a header that MP4 has no place for; from others they pass as they are.
            Some((_, true)) => add(&["-c:a", "copy", "-bsf:a", "aac_adtstoasc"]),
            Some(_) => add(&["-c:a", "aac", "-b:a", "192k", "-ac", "2"]),
            None => {}
        }
        let part = if self.is_copy() { "0.01".to_string() } else { PART.to_string() };
        let segments = self.dir.join("%d.m4s");
        add(&["-max_muxing_queue_size", "2048", "-f", "hls", "-hls_time", &part, "-hls_list_size", "0", "-hls_segment_type", "fmp4"]);
        add(&["-hls_fmp4_init_filename", "init.mp4", "-hls_segment_options", "movflags=+frag_discont", "-hls_flags", "temp_file"]);
        add(&["-start_number", &from.to_string(), "-hls_segment_filename", &segments.to_string_lossy()]);
        add(&[&self.dir.join("made.m3u8").to_string_lossy()]);
        args
    }

    fn part(&self, n: usize) -> PathBuf {
        self.dir.join(format!("{n}.m4s"))
    }

    async fn start(&self, from: usize) -> FluxResult<Job> {
        for n in 0..self.marks.len() {
            let _ = tokio::fs::remove_file(self.part(n)).await;
        }
        let ffmpeg = tool("ffmpeg").ok_or_else(|| FluxError::NotFound("没有找到 ffmpeg".to_string()))?;
        let log = std::fs::File::create(self.dir.join("log.txt")).map_err(|e| FluxError::Internal(e.to_string()))?;
        let child = Command::new(ffmpeg)
            .args(self.args(from))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| FluxError::Internal(e.to_string()))?;
        Ok(Job { child, next: from, resting: false })
    }

    /// The segment that holds this second.
    pub fn at(&self, seconds: f64) -> usize {
        self.marks.partition_point(|m| *m <= seconds).saturating_sub(1).min(self.marks.len() - 2)
    }

    /// The start of every segment: what the tracks are.
    pub async fn init(&self) -> FluxResult<Vec<u8>> {
        let at = self.wanted.load(Ordering::Relaxed);
        self.made(at).await?;
        tokio::fs::read(self.dir.join("init.mp4")).await.map_err(|e| FluxError::Internal(e.to_string()))
    }

    pub async fn segment(&self, n: usize) -> FluxResult<Vec<u8>> {
        if n + 1 >= self.marks.len() {
            return Err(FluxError::NotFound("没有这一段".to_string()));
        }
        self.wanted.store(n, Ordering::Relaxed);
        self.made(n).await?;
        tokio::fs::read(self.part(n)).await.map_err(|e| FluxError::Internal(e.to_string()))
    }

    /// Waits until segment `n` is there, moving FFmpeg to it when it is elsewhere.
    async fn made(&self, n: usize) -> FluxResult<()> {
        let until = Instant::now() + self.patience;
        let mut starts = 0;
        while Instant::now() < until {
            if self.part(n).exists() {
                return Ok(());
            }
            let mut job = self.job.lock().await;
            let mut ended = None;
            let near = match job.as_mut() {
                None => false,
                Some(j) => {
                    self.look(j);
                    ended = j.child.try_wait().ok().flatten();
                    let soon = self.marks[n] - self.marks[j.next.min(self.marks.len() - 1)] < 30.0;
                    ended.is_none() && n >= j.next && soon
                }
            };
            if !near && !self.part(n).exists() {
                // It wrote all it could and this one is not there.
                if starts > 0 && ended.is_some() {
                    let log = std::fs::read_to_string(self.dir.join("log.txt")).unwrap_or_default();
                    let said = log.lines().last().unwrap_or("这一段转不出来").to_string();
                    return Err(FluxError::ParseError(said));
                }
                starts += 1;
                *job = None;
                *job = Some(self.start(n).await?);
            } else if let Some(j) = job.as_mut() {
                rest(j, false);
            }
            drop(job);
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        Err(FluxError::NetworkTimeout("转换这一段用时太久".to_string()))
    }

    fn look(&self, job: &mut Job) {
        while job.next + 1 < self.marks.len() && self.part(job.next).exists() {
            job.next += 1;
        }
    }
}

impl Drop for Remux {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rest(job: &mut Job, on: bool) {
    if job.resting == on {
        return;
    }
    #[cfg(unix)]
    if let Some(pid) = job.child.id() {
        // SAFETY: a signal to our own child, which has not been waited for.
        unsafe { libc::kill(pid as libc::pid_t, if on { libc::SIGSTOP } else { libc::SIGCONT }) };
        job.resting = on;
    }
}

/// Lets FFmpeg rest when it is far ahead and clears away what was played, until the stream is closed.
async fn keep_pace(of: Weak<Remux>) {
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let Some(this) = of.upgrade() else { return };
        let mut job = this.job.lock().await;
        let Some(j) = job.as_mut() else { continue };
        this.look(j);
        let wanted = this.wanted.load(Ordering::Relaxed);
        let ahead = this.marks[j.next.min(this.marks.len() - 1)] - this.marks[wanted.min(this.marks.len() - 1)];
        if ahead > AHEAD.0 {
            rest(j, true);
        } else if ahead < AHEAD.1 {
            rest(j, false);
        }
        drop(job);
        for n in (0..wanted.saturating_sub(BEHIND)).rev().take(40) {
            let _ = std::fs::remove_file(this.part(n));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_are_even_or_begin_with_key_frames() {
        assert_eq!(marks_of(None, 0.0, 9.0), vec![0.0, 4.0, 8.0, 9.0]);
        let marks = marks_of(Some(&[1.4, 3.4, 6.4]), 1.4, 7.0);
        assert!(marks.iter().zip([0.0, 2.0, 5.0, 7.0]).all(|(a, b)| (a - b).abs() < 1e-9));
        assert!(fit(&marks));
        assert!(!fit(&[0.0, 50.0, 60.0]));
        assert!(!fit(&[0.0, 0.1, 0.2]));
    }

    /// A file FFmpeg makes, or `None` where it is not installed.
    fn sample(name: &str, args: &[&str]) -> Option<PathBuf> {
        let ffmpeg = tool("ffmpeg")?;
        let file = std::env::temp_dir().join(format!("flux_{}_{name}", std::process::id()));
        let start = ["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=24:d=30", "-f", "lavfi", "-i", "sine=440:d=30"];
        let made = std::process::Command::new(ffmpeg).args(start).args(args).arg(&file).status().ok()?;
        made.success().then_some(file)
    }

    async fn plays_from_anywhere(name: &str, args: &[&str], copied: bool) {
        let Some(file) = sample(name, args) else { return };
        let found = crate::probe::probe(&file).await.expect("probe");
        let dir = std::env::temp_dir().join(format!("flux_remux_{}_{name}", std::process::id()));
        let remux = Remux::open(&file, &found, None, dir.clone()).await.expect("open");
        assert_eq!(remux.is_copy(), copied);
        let count = remux.marks.len() - 1;
        assert_eq!([0.0, remux.marks[1] + 0.01, 1e9].map(|s| remux.at(s)), [0, 1, count - 1]);
        assert!(remux.playlist("t=x").contains(&format!("\n{}.m4s?t=x\n", count - 1)));
        // From the middle, then back, then the end.
        for n in [count / 2, 0, count - 1] {
            let mut whole = remux.init().await.expect("init");
            whole.extend(remux.segment(n).await.expect("segment"));
            let one = dir.with_extension(format!("{n}.mp4"));
            std::fs::write(&one, whole).expect("write");
            let out = crate::probe::run_tool("ffprobe", &["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0", &one.to_string_lossy()], Duration::from_secs(9)).await.expect("read");
            let first: f64 = String::from_utf8_lossy(&out).lines().next().and_then(|l| l.trim_end_matches(',').parse().ok()).expect("time");
            assert!((first - remux.marks[n]).abs() < 0.12, "segment {n} begins at {first}, not {}", remux.marks[n]);
            let _ = std::fs::remove_file(one);
        }
        drop(remux);
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!dir.exists());
        let _ = std::fs::remove_file(file);
    }

    #[tokio::test]
    async fn repacks_h264_in_matroska() {
        plays_from_anywhere("a.mkv", &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "40", "-c:a", "flac"], true).await;
    }

    #[tokio::test]
    async fn encodes_what_the_system_cannot_show() {
        plays_from_anywhere("b.avi", &["-c:v", "mpeg4", "-c:a", "mp3"], false).await;
    }

    #[tokio::test]
    async fn repacks_a_transport_stream_with_its_own_clock() {
        plays_from_anywhere("c.ts", &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "48", "-c:a", "aac"], true).await;
    }
}
