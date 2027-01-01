//! Books of this computer: EPUB, and plain text with or without chapters.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use flux_core::{FluxError, FluxResult};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use serde_json::{Value, json};
use zip::ZipArchive;

/// The most a part of a book, and all of it, may take unpacked: a small file can hold a huge one.
const PART: u64 = 8 << 20;
const WHOLE: u64 = 96 << 20;
/// A text without chapters is cut after so many paragraphs.
const CUT: usize = 120;

struct Chapter {
    title: String,
    paragraphs: Vec<String>,
}

fn bad(why: impl Into<String>) -> FluxError {
    FluxError::ParseError(why.into())
}

/// Reads a book: `{ title, chapters: [{ id, title, paragraphs }] }`.
pub fn read(path: &str) -> FluxResult<Value> {
    let path = Path::new(path.trim());
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("本地电子书").to_string();
    let epub = path.extension().and_then(|s| s.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("epub"));
    let (title, chapters) = if epub {
        let file = File::open(path).map_err(|e| bad(format!("打不开这本书：{e}")))?;
        let (title, chapters) = Epub::open(file)?.read()?;
        (title.unwrap_or(name), chapters)
    } else {
        let bytes = std::fs::read(path).map_err(|e| bad(format!("打不开这本书：{e}")))?;
        (name, text_chapters(&decode(&bytes)))
    };
    if chapters.is_empty() {
        return Err(bad("这本书里没有找到文字"));
    }
    let chapters: Vec<Value> = chapters
        .into_iter()
        .enumerate()
        .map(|(i, c)| json!({ "id": format!("ch_{i}"), "title": c.title, "paragraphs": c.paragraphs }))
        .collect();
    Ok(json!({ "title": title, "chapters": chapters }))
}

// Plain text

/// Chinese novels are often in GBK.
fn decode(bytes: &[u8]) -> String {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding.decode(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::GB18030.decode(bytes).0.into_owned(),
    }
}

fn text_chapters(raw: &str) -> Vec<Chapter> {
    let heading = Regex::new(r"^(第[零〇一二三四五六七八九十百千万两0-9]+[章回节卷].*|#+\s+.+|Chapter\s+\d+.*)$").expect("pattern");
    let mut chapters: Vec<Chapter> = vec![];
    let mut now = Chapter { title: "正文".to_string(), paragraphs: vec![] };
    let mut named = false;
    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.chars().count() <= 60 && heading.is_match(line) {
            named = true;
            let title = line.trim_start_matches('#').trim().to_string();
            let before = std::mem::replace(&mut now, Chapter { title, paragraphs: vec![] });
            if !before.paragraphs.is_empty() {
                chapters.push(before);
            }
        } else {
            now.paragraphs.push(line.to_string());
        }
    }
    if named || now.paragraphs.len() <= CUT {
        if !now.paragraphs.is_empty() {
            chapters.push(now);
        }
        return chapters;
    }
    let parts = now.paragraphs.chunks(CUT).enumerate();
    parts.map(|(i, p)| Chapter { title: format!("第 {} 节", i + 1), paragraphs: p.to_vec() }).collect()
}

// EPUB

struct Epub<R> {
    zip: ZipArchive<R>,
    left: u64,
}

#[derive(Default)]
struct Package {
    title: Option<String>,
    /// The files, in the order they are read.
    spine: Vec<String>,
    contents: Option<String>,
}

impl<R: Read + std::io::Seek> Epub<R> {
    fn open(file: R) -> FluxResult<Self> {
        let zip = ZipArchive::new(file).map_err(|_| bad("这个文件不是完整的 EPUB"))?;
        Ok(Self { zip, left: WHOLE })
    }

    fn part(&mut self, name: &str) -> FluxResult<String> {
        let file = self.zip.by_name(name).map_err(|_| bad(format!("书里缺少 {name}")))?;
        let limit = PART.min(self.left);
        let mut bytes = vec![];
        file.take(limit + 1).read_to_end(&mut bytes).map_err(|e| bad(format!("书里的 {name} 读不出来：{e}")))?;
        if bytes.len() as u64 > limit {
            return Err(bad("这本书解压后太大，没有打开"));
        }
        self.left -= bytes.len() as u64;
        Ok(decode(&bytes))
    }

    fn read(mut self) -> FluxResult<(Option<String>, Vec<Chapter>)> {
        if self.zip.index_for_name("META-INF/rights.xml").is_some() {
            return Err(bad("这本书有版权保护（DRM），只能在购买它的应用里读"));
        }
        let package = self.package()?;
        let names = match &package.contents {
            Some(file) => self.part(file).map(|text| titles(&text, file)).unwrap_or_default(),
            None => HashMap::new(),
        };
        let mut chapters = vec![];
        for file in &package.spine {
            // One missing file costs its own chapter; one too large, the book.
            if self.zip.index_for_name(file).is_none() {
                continue;
            }
            let (heading, paragraphs) = paragraphs_of(&self.part(file)?);
            if paragraphs.is_empty() || Some(file) == package.contents.as_ref() {
                continue;
            }
            let title = names.get(file).cloned().or(heading).unwrap_or_else(|| format!("第 {} 章", chapters.len() + 1));
            chapters.push(Chapter { title, paragraphs });
        }
        Ok((package.title, chapters))
    }

    fn package(&mut self) -> FluxResult<Package> {
        let mut at = String::new();
        each_tag(&self.part("META-INF/container.xml")?, |tag, name, _| {
            if name == "rootfile" && at.is_empty() {
                at = attribute(tag, "full-path").unwrap_or_default();
            }
        })?;
        let text = self.part(&at)?;
        let mut files: HashMap<String, String> = HashMap::new();
        let mut order: Vec<String> = vec![];
        let (mut nav, mut ncx, mut title) = (None, None, None);
        each_tag(&text, |tag, name, inside| match name {
            "title" if title.is_none() && !inside.trim().is_empty() => title = Some(inside.trim().to_string()),
            "item" => {
                let (Some(id), Some(href)) = (attribute(tag, "id"), attribute(tag, "href")) else { return };
                let file = beside(&at, &href);
                if attribute(tag, "properties").is_some_and(|p| p.split(' ').any(|p| p == "nav")) {
                    nav = Some(file.clone());
                } else if attribute(tag, "media-type").is_some_and(|m| m.contains("ncx")) {
                    ncx = Some(file.clone());
                }
                files.insert(id, file);
            }
            "itemref" => order.extend(attribute(tag, "idref")),
            _ => {}
        })?;
        let spine: Vec<String> = order.iter().filter_map(|id| files.get(id).cloned()).collect();
        if spine.is_empty() {
            return Err(bad("这本书没有写明章节顺序"));
        }
        Ok(Package { title, spine, contents: nav.or(ncx) })
    }
}

/// Calls `with` for each element of an XML text: its tag, its name without a prefix, the text before its first child.
fn each_tag(xml: &str, mut with: impl FnMut(&BytesStart, &str, &str)) -> FluxResult<()> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().check_end_names = false;
    let mut open: Option<(BytesStart, String)> = None;
    loop {
        let event = reader.read_event().map_err(|e| bad(format!("书的目录读不出来：{e}")))?;
        match &event {
            Event::Text(t) => {
                if let Some((_, text)) = &mut open {
                    text.push_str(&t.unescape().unwrap_or_default());
                }
                continue;
            }
            Event::CData(t) => {
                if let Some((_, text)) = &mut open {
                    text.push_str(&String::from_utf8_lossy(t));
                }
                continue;
            }
            Event::Comment(_) => continue,
            _ => {}
        }
        if let Some((tag, text)) = open.take() {
            with(&tag, &String::from_utf8_lossy(tag.local_name().as_ref()), &text);
        }
        match event {
            Event::Start(tag) => open = Some((tag.into_owned(), String::new())),
            Event::Empty(tag) => with(&tag, &String::from_utf8_lossy(tag.local_name().as_ref()), ""),
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

fn attribute(tag: &BytesStart, name: &str) -> Option<String> {
    let found = tag.attributes().flatten().find(|a| a.key.local_name().as_ref() == name.as_bytes())?;
    Some(found.unescape_value().ok()?.into_owned())
}

/// The file `href` names, as seen from the file `from`.
fn beside(from: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or_default();
    // `%20` and the like.
    let bytes = href.as_bytes();
    let mut plain = vec![];
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| href.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        plain.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    let href = String::from_utf8_lossy(&plain).into_owned();
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    if href.starts_with('/') {
        parts.clear();
    }
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The chapters' names in a table of contents (`nav` of EPUB 3 or `ncx` of EPUB 2), by their files.
fn titles(text: &str, file: &str) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let mut keep = |href: &str, name: &str| {
        let name = squeezed(name);
        if !name.is_empty() {
            names.entry(beside(file, href)).or_insert(name);
        }
    };
    if text.contains("<ncx") || text.contains(":ncx") {
        let mut label = String::new();
        let _ = each_tag(text, |tag, name, inside| match name {
            "text" => label = inside.to_string(),
            "content" => {
                if let Some(src) = attribute(tag, "src") {
                    keep(&src, &label);
                }
            }
            _ => {}
        });
    } else {
        let page = Html::parse_document(&closed(text));
        for a in page.select(&Selector::parse("nav a[href]").expect("selector")) {
            keep(a.value().attr("href").unwrap_or_default(), &a.text().collect::<String>());
        }
    }
    names
}

fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Books are XHTML, where `<title/>` is whole; an HTML parser would take all that follows for the title.
fn closed(xhtml: &str) -> String {
    let empty = Regex::new(r"<(title|script|style|textarea|iframe|a|p|div|span|i|b|em|strong|td|th|li|h[1-6]|section)(\s[^<>]*)?/>").expect("pattern");
    empty.replace_all(xhtml, "<$1$2></$1>").into_owned()
}

/// The first heading of a chapter and its paragraphs, each once.
fn paragraphs_of(xhtml: &str) -> (Option<String>, Vec<String>) {
    let page = Html::parse_document(&closed(xhtml));
    let first = |css: &str| {
        let found = page.select(&Selector::parse(css).expect("selector")).next()?;
        Some(squeezed(&found.text().collect::<String>())).filter(|t| !t.is_empty())
    };
    let heading = first("h1, h2, h3").or_else(|| first("title"));
    let mut out = vec![];
    let mut line = String::new();
    if let Some(body) = page.select(&Selector::parse("body").expect("selector")).next() {
        walk(body, &mut line, &mut out);
    }
    end_line(&mut line, &mut out);
    (heading, out)
}

fn end_line(line: &mut String, out: &mut Vec<String>) {
    let text = squeezed(line);
    line.clear();
    if !text.is_empty() {
        out.push(text);
    }
}

fn walk(element: ElementRef, line: &mut String, out: &mut Vec<String>) {
    // A tree as deep as this is no book's.
    let mut stack = vec![(element.children(), true)];
    while let Some((children, block)) = stack.last_mut() {
        let block = *block;
        let Some(child) = children.next() else {
            if block {
                end_line(line, out);
            }
            stack.pop();
            continue;
        };
        match child.value() {
            Node::Text(t) => line.push_str(t),
            Node::Element(e) => match e.name() {
                // The readings of characters would stand between them.
                "script" | "style" | "rt" | "rp" | "template" => {}
                "br" | "hr" => end_line(line, out),
                name => {
                    let inline = matches!(name, "a" | "abbr" | "b" | "bdi" | "bdo" | "big" | "cite" | "code" | "em" | "font" | "i" | "img" | "kbd" | "mark" | "q" | "rb" | "ruby" | "s" | "small" | "span" | "strong" | "sub" | "sup" | "tt" | "u" | "var");
                    if !inline {
                        end_line(line, out);
                    }
                    stack.push((child.children(), !inline));
                }
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::{SimpleFileOptions, ZipWriter};

    fn epub(files: &[(&str, &str)]) -> Epub<Cursor<Vec<u8>>> {
        let mut zip = ZipWriter::new(Cursor::new(vec![]));
        for (name, text) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        Epub::open(zip.finish().unwrap()).unwrap()
    }
    const CONTAINER: (&str, &str) = ("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="OEBPS/c.opf"/></rootfiles></container>"#);

    #[test]
    fn chapters_come_in_the_books_order_with_its_names() {
        let opf = r#"<package xmlns:dc="d"><metadata><dc:title>一本 &amp; 书</dc:title></metadata><manifest>
            <item id="a" href="ch%2010.xhtml" media-type="application/xhtml+xml"/><item id="b" href="ch2.xhtml" media-type="application/xhtml+xml"/>
            <item id="c" href="[1].xhtml" media-type="application/xhtml+xml"/><item id="x" href="gone.xhtml"/>
            <item id="n" href="toc.ncx" media-type="application/x-dtbncx+xml"/></manifest>
            <spine toc="n"><itemref idref="c"/><itemref idref="b"/><itemref idref="x"/><itemref idref="a"/></spine></package>"#;
        let ncx = r#"<ncx><navMap><navPoint><navLabel><text>楔子</text></navLabel><content src="[1].xhtml#top"/></navPoint></navMap></ncx>"#;
        let book = epub(&[
            CONTAINER,
            ("OEBPS/c.opf", opf),
            ("OEBPS/toc.ncx", ncx),
            ("OEBPS/ch 10.xhtml", "<html><head><title/></head><body><h2>第十章</h2><div><p>十</p></div></body></html>"),
            ("OEBPS/ch2.xhtml", "<html><head><title>T</title></head><body><div><p>一<b>二</b></p>散<br/>落<p><ruby>漢<rt>かん</rt></ruby>字</p></div><script>no</script></body></html>"),
            ("OEBPS/[1].xhtml", "<html><body><p>开头</p></body></html>"),
        ]);
        let (title, chapters) = book.read().unwrap();
        assert_eq!(title.as_deref(), Some("一本 & 书"));
        assert_eq!(chapters.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["楔子", "T", "第十章"]);
        assert_eq!(chapters[1].paragraphs, ["一二", "散", "落", "漢字"]);
        assert_eq!(chapters[2].paragraphs, ["第十章", "十"]);
    }

    #[test]
    fn a_book_that_unpacks_too_large_or_is_locked_is_refused() {
        let opf = r#"<package><manifest><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
        let huge = "a".repeat(PART as usize + 1);
        let book = epub(&[CONTAINER, ("OEBPS/c.opf", opf), ("OEBPS/a.xhtml", &huge)]);
        assert!(book.read().err().unwrap().to_string().contains("太大"));
        let book = epub(&[CONTAINER, ("META-INF/rights.xml", "<r/>")]);
        assert!(book.read().err().unwrap().to_string().contains("DRM"));
        assert!(Epub::open(Cursor::new(b"not a zip".to_vec())).is_err());
    }

    #[test]
    fn plain_texts_in_gbk_and_without_chapters() {
        let (gbk, _, _) = encoding_rs::GBK.encode("第一章 起\n他来了。\n第二章 落\n他走了。");
        let chapters = text_chapters(&decode(&gbk));
        assert_eq!(chapters.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["第一章 起", "第二章 落"]);
        assert_eq!(chapters[1].paragraphs, ["他走了。"]);
        let long = "一段。\n".repeat(CUT * 2 + 1);
        assert_eq!(text_chapters(&long).iter().map(|c| c.paragraphs.len()).collect::<Vec<_>>(), [CUT, CUT, 1]);
        assert_eq!(beside("a/b/c.opf", "../d%20e.html#x"), "a/d e.html");
    }
}
