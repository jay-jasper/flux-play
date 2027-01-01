//! Reads text aloud with the system's own voices: macOS `say`, Windows SAPI, Linux `espeak-ng`.
//! One text at a time; the next one ends the one before.

use std::process::Stdio;
use std::sync::{Mutex, PoisonError};

use flux_core::{FluxError, FluxResult};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::oneshot;

/// Ends the text that is read now.
static NOW: Mutex<Option<oneshot::Sender<()>>> = Mutex::new(None);

fn take_over(next: Option<oneshot::Sender<()>>) {
    let before = std::mem::replace(&mut *NOW.lock().unwrap_or_else(PoisonError::into_inner), next);
    if let Some(stop) = before {
        let _ = stop.send(());
    }
}

/// Falls silent at once.
pub fn stop() {
    take_over(None);
}

/// The language of `text`: what was asked for, or what its letters tell.
pub fn language(text: &str, asked: &str) -> &'static str {
    match asked.get(..2).unwrap_or_default() {
        "zh" => return "zh",
        "ja" => return "ja",
        "ko" => return "ko",
        "en" => return "en",
        _ => {}
    }
    let has = |from: char, to: char| text.chars().any(|c| (from..=to).contains(&c));
    if has('\u{3040}', '\u{30ff}') {
        "ja"
    } else if has('\u{ac00}', '\u{d7af}') {
        "ko"
    } else if has('\u{4e00}', '\u{9fff}') || has('\u{3400}', '\u{4dbf}') {
        "zh"
    } else {
        "en"
    }
}

/// The programs that may read it, the first that works. All take the text on their input: in an
/// argument, or in a script, it could be read as something else.
fn voices(lang: &str) -> Vec<Command> {
    let command = |name: &str, args: &[&str]| {
        let mut c = Command::new(name);
        c.args(args);
        c
    };
    if cfg!(target_os = "macos") {
        let voice = match lang {
            "zh" => "Tingting",
            "ja" => "Kyoko",
            "ko" => "Yuna",
            _ => "Samantha",
        };
        vec![command("say", &["-v", voice, "-f", "-"]), command("say", &["-f", "-"])]
    } else if cfg!(target_os = "windows") {
        const SCRIPT: &str = "$ErrorActionPreference='Stop';\
            [Console]::InputEncoding=New-Object Text.UTF8Encoding $false;\
            $t=[Console]::In.ReadToEnd();\
            Add-Type -AssemblyName System.Speech;\
            $s=New-Object System.Speech.Synthesis.SpeechSynthesizer;\
            try{$s.SelectVoiceByHints(0,0,0,[Globalization.CultureInfo]$env:FLUX_VOICE)}catch{};\
            $s.Speak($t)";
        let culture = match lang {
            "zh" => "zh-CN",
            "ja" => "ja-JP",
            "ko" => "ko-KR",
            _ => "en-US",
        };
        let mut c = command("powershell", &["-NoProfile", "-NonInteractive", "-Command", SCRIPT]);
        c.env("FLUX_VOICE", culture);
        #[cfg(target_os = "windows")]
        c.creation_flags(0x0800_0000);
        vec![c]
    } else {
        let voice = if lang == "zh" { "cmn" } else { lang };
        vec![command("espeak-ng", &["-v", voice, "--stdin"]), command("espeak", &["-v", voice, "--stdin"])]
    }
}

/// Reads `text` to its end: `false` when it was stopped before.
pub async fn speak(text: &str, asked: &str) -> FluxResult<bool> {
    let clean = text.trim();
    if clean.is_empty() {
        return Ok(true);
    }
    read_with(voices(language(clean, asked)), clean).await
}

async fn read_with(voices: Vec<Command>, text: &str) -> FluxResult<bool> {
    let (stop, mut stopped) = oneshot::channel();
    take_over(Some(stop));
    let mut why = String::new();
    for mut voice in voices {
        let started = voice.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true).spawn();
        let mut child = match started {
            Ok(child) => child,
            Err(e) => {
                why = e.to_string();
                continue;
            }
        };
        let mut input = child.stdin.take();
        let work = async {
            if let Some(mut input) = input.take() {
                let _ = input.write_all(text.as_bytes()).await;
                let _ = input.shutdown().await;
            }
            child.wait_with_output().await
        };
        // Leaving `work` ends the program.
        let done = tokio::select! {
            _ = &mut stopped => return Ok(false),
            done = work => done,
        };
        match done {
            Ok(out) if out.status.success() => return Ok(true),
            Ok(out) => why = String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or_default().to_string(),
            Err(e) => why = e.to_string(),
        }
    }
    Err(FluxError::Internal(format!("系统朗读没有成功：{}", if why.is_empty() { "没有可用的语音" } else { &why })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_text_is_read_in_its_own_language() {
        assert_eq!(language("今天天气很好。", ""), "zh");
        assert_eq!(language("今日はいい天気", ""), "ja");
        assert_eq!(language("안녕하세요", ""), "ko");
        assert_eq!(language("Hello", ""), "en");
        // Japanese in characters alone: whoever knows says so.
        assert_eq!(language("東京都", "ja"), "ja");
        assert_eq!(language("OK", "zh-CN"), "zh");
    }

    /// Stands in for a voice, without a sound.
    #[cfg(unix)]
    fn quiet(script: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        c
    }

    // One test: they share what is read now.
    #[cfg(unix)]
    #[tokio::test]
    async fn it_ends_when_told_and_says_when_it_failed() {
        // The text arrives whole and as text, whatever is in it.
        let text = "-v ’; rm x; ’ \"$(id)\"";
        let check = format!("test \"$(cat)\" = '{}'", text.replace('\'', "'\\''"));
        assert_eq!(read_with(vec![quiet(&check)], text).await, Ok(true));
        assert_eq!(read_with(vec![quiet("cat >/dev/null; exit 1"), quiet("cat >/dev/null")], "a").await, Ok(true));
        let failed = read_with(vec![quiet("cat >/dev/null; echo no voice >&2; exit 1")], "a").await;
        assert!(failed.unwrap_err().to_string().contains("no voice"));

        let from = Instant::now();
        let long = tokio::spawn(read_with(vec![quiet("exec sleep 20")], "a"));
        tokio::time::sleep(Duration::from_millis(200)).await;
        stop();
        assert_eq!(long.await.unwrap(), Ok(false));
        let first = tokio::spawn(read_with(vec![quiet("exec sleep 20")], "a"));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(read_with(vec![quiet("cat >/dev/null")], "b").await, Ok(true));
        assert_eq!(first.await.unwrap(), Ok(false));
        assert!(from.elapsed() < Duration::from_secs(15));
    }
}
