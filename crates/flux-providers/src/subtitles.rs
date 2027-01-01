//! Subtitle files as cues: WebVTT, SRT, ASS, and the JSON of YouTube and 哔哩哔哩.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::{list, number, text};

/// The name of a language code such as `eng-US` or `zh-Hans`.
pub fn language(code: &str) -> String {
    let names = [
        ("zh-Hant", "繁体中文"), ("zh-TW", "繁体中文"), ("zh-HK", "繁体中文"), ("zh", "中文"), ("chi", "中文"), ("zho", "中文"), ("cmn-Hant", "繁体中文"),
        ("cmn", "中文"), ("en", "英语"), ("ja", "日语"), ("jpn", "日语"), ("ko", "韩语"), ("es", "西班牙语"),
        ("spa", "西班牙语"), ("fr", "法语"), ("fre", "法语"), ("fra", "法语"), ("kor", "韩语"), ("ger", "德语"), ("de", "德语"), ("deu", "德语"), ("pt", "葡萄牙语"), ("por", "葡萄牙语"),
        ("ru", "俄语"), ("rus", "俄语"), ("ar", "阿拉伯语"), ("ara", "阿拉伯语"), ("vi", "越南语"), ("vie", "越南语"),
        ("th", "泰语"), ("tha", "泰语"), ("id", "印尼语"), ("ind", "印尼语"), ("it", "意大利语"), ("ita", "意大利语"),
        ("hi", "印地语"), ("tr", "土耳其语"), ("tur", "土耳其语"),
    ];
    names.iter().find(|(c, _)| code.starts_with(c)).map_or(code, |(_, name)| name).to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

fn parse_webvtt(vtt: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut lines = vtt.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some((start_s, end_s)) = trimmed.split_once("-->") {
            let Some(start_ms) = parse_vtt_ts(start_s.trim()) else {
                continue;
            };
            let end_token = end_s.split_whitespace().next().unwrap_or("");
            let Some(end_ms) = parse_vtt_ts(end_token) else {
                continue;
            };
            let mut text_lines = Vec::new();
            while let Some(next) = lines.peek() {
                if next.trim().is_empty() {
                    lines.next();
                    break;
                }
                text_lines.push(lines.next().unwrap_or("").trim());
            }
            if !text_lines.is_empty() {
                cues.push(Cue {
                    start_ms,
                    end_ms,
                    text: text_lines.join("\n"),
                });
            }
        }
    }
    cues
}

fn parse_vtt_ts(ts: &str) -> Option<u64> {
    let (hms, ms_str) = ts.split_once('.').or_else(|| ts.split_once(','))?;
    let ms: u64 = ms_str.get(..3).unwrap_or(ms_str).parse().ok()?;
    let parts: Vec<u64> = hms.split(':').filter_map(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [m, s] => Some((m * 60 + s) * 1000 + ms),
        [h, m, s] => Some((h * 3600 + m * 60 + s) * 1000 + ms),
        _ => None,
    }
}

/// The text of a file in UTF-8, UTF-16 or, as many Chinese subtitles are, GB 18030.
pub fn decode(bytes: &[u8]) -> String {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding.decode(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => {
            let (text, _, wrong) = encoding_rs::GB18030.decode(bytes);
            if wrong { encoding_rs::BIG5.decode(bytes).0.into_owned() } else { text.into_owned() }
        }
    }
}

/// The lines of an ASS file, without their looks. Drawings and signs that are moved about are left out.
fn parse_ass(file: &str) -> Vec<Cue> {
    let time = |t: &str| {
        let secs = t.trim().split(':').try_fold(0.0, |n, p| Some(n * 60.0 + p.parse::<f64>().ok()?))?;
        Some((secs * 1000.0).round() as u64)
    };
    let mut cues: Vec<Cue> = Vec::new();
    for line in file.lines().filter_map(|l| l.trim().strip_prefix("Dialogue:")) {
        let parts: Vec<&str> = line.splitn(10, ',').collect();
        let [_, start, end, _, _, _, _, _, _, said] = parts.as_slice() else { continue };
        let (Some(start_ms), Some(end_ms)) = (time(start), time(end)) else { continue };
        if ["\\p1", "\\pos(", "\\move(", "\\p2", "\\p4"].iter().any(|m| said.contains(m)) {
            continue;
        }
        let mut text = String::new();
        let mut looks = false;
        for c in said.chars() {
            match c {
                '{' => looks = true,
                '}' => looks = false,
                c if !looks => text.push(c),
                _ => {}
            }
        }
        let text = text.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ").trim().to_string();
        if text.is_empty() {
            continue;
        }
        // Two languages at once come as two lines of one time.
        match cues.iter_mut().rev().take(4).find(|c| c.start_ms == start_ms && c.end_ms == end_ms) {
            Some(same) if same.text != text => same.text = format!("{}\n{text}", same.text),
            Some(_) => {}
            None => cues.push(Cue { start_ms, end_ms, text }),
        }
    }
    cues
}

/// Reads a subtitle file of any kind.
pub fn parse(file: &str) -> Vec<Cue> {
    let mut cues = match serde_json::from_str::<Value>(file) {
        Ok(json) => parse_json3(&json),
        Err(_) if file.contains("[Events]") => parse_ass(file),
        Err(_) => parse_webvtt(file),
    };
    // `<i>`, `<font …>`, and looks an ASS file left in an SRT.
    for c in cues.iter_mut().filter(|c| c.text.contains(['<', '{', '&'])) {
        c.text = crate::json::plain(&c.text);
        while let Some((from, to)) = c.text.find("{\\").and_then(|a| Some((a, a + c.text[a..].find('}')?))) {
            c.text.replace_range(from..=to, "");
        }
    }
    cues.retain(|c| !c.text.trim().is_empty());
    cues.sort_by_key(|c| c.start_ms);
    // Captions made by a machine stay until after the next ones came.
    for at in 1..cues.len() {
        let next = cues[at].start_ms;
        let cue = &mut cues[at - 1];
        cue.end_ms = cue.end_ms.min(next.max(cue.start_ms));
    }
    cues
}

fn parse_json3(json: &Value) -> Vec<Cue> {
    let cue = |e: &Value| {
        let text: String = list(e, "/segs").iter().filter_map(|s| s.get("utf8")?.as_str()).collect();
        let start_ms = number(e, "/tStartMs");
        let text = text.trim().to_string();
        (!text.is_empty()).then(|| Cue { start_ms, end_ms: start_ms + number(e, "/dDurationMs"), text })
    };
    let ms = |v: &Value, at: &str| (v.pointer(at).and_then(Value::as_f64).unwrap_or(0.0).max(0.0) * 1000.0).round() as u64;
    let line = |e: &Value| Cue { start_ms: ms(e, "/from"), end_ms: ms(e, "/to"), text: text(e, "/content") };
    list(json, "/events").iter().filter_map(cue).chain(list(json, "/body").iter().map(line)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_kinds() {
        let vtt = "WEBVTT\n\n00:00:01.250 --> 00:00:03.500\nHello world\n\n00:04.000 --> 00:06.100\nSecond cue\n";
        let cues = parse(vtt);
        assert_eq!(cues.len(), 2);
        assert_eq!((cues[0].start_ms, cues[0].end_ms, cues[0].text.as_str()), (1250, 3500, "Hello world"));
        let json = r#"{"events":[{"tStartMs":0,"dDurationMs":5000,"segs":[{"utf8":"a "},{"utf8":"b"}]},
            {"tStartMs":10,"aAppend":1,"segs":[{"utf8":"\n"}]},{"tStartMs":3000,"dDurationMs":2000,"segs":[{"utf8":"c"}]}]}"#;
        let cues = parse(json);
        assert_eq!(cues.len(), 2);
        assert_eq!((cues[0].end_ms, cues[0].text.as_str()), (3000, "a b"));
        let cues = parse(r#"{"font_size":0.4,"body":[{"from":1.25,"to":3.5,"location":2,"content":"你好"},{"from":4,"to":5,"content":"再见"}]}"#);
        assert_eq!(cues, vec![Cue { start_ms: 1250, end_ms: 3500, text: "你好".into() }, Cue { start_ms: 4000, end_ms: 5000, text: "再见".into() }]);
        assert_eq!(language("eng-US"), "英语");
        let srt = "1\r\n00:00:01,000 --> 00:00:04,000\r\n<i>你好</i>，{\\an8}世界\r\n\r\n2\r\n00:00:05,000 --> 00:00:09,000\r\n第二句\r\n";
        let (gbk, _, _) = encoding_rs::GB18030.encode(srt);
        let cues = parse(&decode(&gbk));
        assert_eq!((cues[0].text.as_str(), cues[1].start_ms), ("你好，世界", 5000));
        let ass = "[Events]\nDialogue: 0,0:00:01.50,0:00:03.00,Default,,0,0,0,,{\\fad(1,1)}你好,\\N世界\nDialogue: 0,0:00:01.50,0:00:03.00,JP,,0,0,0,,やあ\nDialogue: 0,0:00:01.50,0:00:03.00,Sign,,0,0,0,,{\\pos(1,2)}招牌";
        let cues = parse(ass);
        assert_eq!(cues, vec![Cue { start_ms: 1500, end_ms: 3000, text: "你好,\n世界\nやあ".into() }]);
    }
}
