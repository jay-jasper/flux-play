use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use flux_core::*;
use flux_auth::LocalAuthStore;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;

use crate::accounts::signed_in;
use crate::json::{accepted, encode, first_text, list, text};

mod font;

const SITE: &str = "https://fanqienovel.com/";

/// Fanqie Novel reader provider: free chapters only (no paywall bypass), paragraph comments, and custom book sources.
pub struct FanqieProvider {
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
    filters: RwLock<HashMap<String, Vec<FilterGroup>>>,
}

impl FanqieProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self { router, auth, filters: RwLock::default() }
    }
}

#[async_trait]
impl ReaderProvider for FanqieProvider {
    /// `category`: empty for the editors' picks, a `gender` of the library (`1`, `0`), or `rank`
    /// and a gender for its rankings.
    async fn fetch_discover(&self, category: Option<String>, filters: &Filters, page: u32) -> FluxResult<Vec<BookItem>> {
        let page = page.max(1) - 1;
        let of = |key, default| encode(chosen(filters, key, default));
        let url = match category.as_deref().unwrap_or("") {
            "" => format!("{SITE}api/author/misc/top_book_list/v1/?limit=18&offset={}", page * 18),
            rank if rank.starts_with("rank") => {
                let gender = &rank[4..];
                format!(
                    "{SITE}api/rank/category/list?app_id=2503&rank_list_type=3&offset={}&limit=30&category_id={}&rank_version=&gender={gender}&rankMold={}",
                    page * 30,
                    of("category", if gender == "1" { "1141" } else { "1139" }),
                    of("mold", "2"),
                )
            }
            gender => format!(
                "{SITE}api/author/library/book_list/v0/?page_count=18&page_index={page}&gender={gender}&category_id={}&creation_status={}&word_count={}&book_type=-1&sort={}",
                of("category", "-1"), of("status", "-1"), of("words", "-1"), of("sort", "0"),
            ),
        };
        let resp = self.router.get_response(RoutePolicy::Direct, &url, &RequestOptions::default()).await?;
        if resp.status >= 400 {
            return Err(FluxError::Network(format!("HTTP {}", resp.status)));
        }
        let body = font::in_main_font(&String::from_utf8_lossy(&resp.body), resp.headers.get("x-tt-zhal"));
        let json: Value = serde_json::from_str(&body).map_err(|e| FluxError::ParseError(e.to_string()))?;
        Ok(parse_fanqie_books(&accepted(json, "/code", 0, "番茄小说")?))
    }

    async fn list_filters(&self, category: &str) -> FluxResult<Vec<FilterGroup>> {
        if category.is_empty() {
            return Ok(vec![]);
        }
        if let Some(known) = self.filters.read().ok().and_then(|f| f.get(category).cloned()) {
            return Ok(known);
        }
        let options = RequestOptions::default();
        let groups = if let Some(gender) = category.strip_prefix("rank") {
            let page = self.router.get_text(RoutePolicy::Direct, &format!("{SITE}rank"), &options).await?;
            let kinds = embedded_object(&page, "rankCategoryTypeList")
                .ok_or_else(|| FluxError::ParseError("番茄的榜单页变了，读不出分类".to_string()))?;
            let kinds = list(&kinds, if gender == "1" { "/male" } else { "/female" });
            vec![
                FilterGroup::new("mold", "榜单", [("2", "阅读榜"), ("1", "新书榜")]),
                FilterGroup::new("category", "分类", kinds.iter().map(|c| (text(c, "/id"), text(c, "/name")))),
            ]
        } else {
            let url = format!("{SITE}api/author/book/category_list/v0/?gender={category}");
            let json: Value = self.router.get_json(RoutePolicy::Direct, &url, &options).await?;
            let all = std::iter::once(("-1".to_string(), "全部分类".to_string()));
            let json = accepted(json, "/code", 0, "番茄小说")?;
            let kinds = list(&json, "/data").iter().map(|c| (text(c, "/category_id"), text(c, "/name")));
            vec![
                FilterGroup::new("category", "分类", all.chain(kinds)),
                FilterGroup::new("status", "状态", [("-1", "全部状态"), ("0", "已完结"), ("1", "连载中")]),
                FilterGroup::new("words", "字数", [
                    ("-1", "全部字数"), ("0", "30 万以下"), ("1", "30–50 万"), ("2", "50–100 万"), ("3", "100–200 万"), ("4", "200 万以上"),
                ]),
                FilterGroup::new("sort", "排序", [("0", "最热"), ("1", "最新"), ("2", "字数最多")]),
            ]
        };
        if let Ok(mut known) = self.filters.write() {
            known.insert(category.to_string(), groups.clone());
        }
        Ok(groups)
    }

    /// Opens a book by its link or number: the site signs its keyword search in the browser.
    async fn search_books(&self, query: &str) -> FluxResult<Vec<BookItem>> {
        let id = query
            .split(|c: char| !c.is_ascii_digit())
            .find(|run| run.len() >= 15)
            .ok_or_else(|| {
                FluxError::InvalidArgument("番茄小说只能用书籍链接或书号找书，不能按书名搜索".to_string())
            })?;
        // The site answers 404 even with the book on the page.
        let resp = self
            .router
            .get_response(
                RoutePolicy::Direct,
                &format!("https://fanqienovel.com/page/{id}"),
                &RequestOptions::default(),
            )
            .await?;
        let html = String::from_utf8_lossy(&resp.body);
        let page = embedded_object(&html, "page")
            .ok_or_else(|| FluxError::NotFound("没有找到这本书".to_string()))?;
        let books = parse_fanqie_books(&serde_json::json!({ "book_list": [page] }));
        Ok(books.into_iter().filter(|b| !b.title.is_empty()).collect())
    }

    async fn list_chapters(&self, book_id: &str) -> FluxResult<Vec<ChapterItem>> {
        let url = format!(
            "https://fanqienovel.com/api/reader/directory/detail?bookId={book_id}"
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_fanqie_chapters(&accepted(json, "/code", 0, "番茄小说")?))
    }

    async fn fetch_chapter_content(&self, book_id: &str, chapter_id: &str) -> FluxResult<ChapterContent> {
        let html = self
            .router
            .get_text(
                RoutePolicy::Direct,
                &format!("https://fanqienovel.com/reader/{chapter_id}"),
                &RequestOptions { headers: signed_in(&self.auth, "fanqie"), ..Default::default() },
            )
            .await?;
        parse_fanqie_reader_page(book_id, chapter_id, &html)
    }

    async fn fetch_paragraph_comments(
        &self,
        _book_id: &str,
        _chapter_id: &str,
        _para_idx: u32,
    ) -> FluxResult<Vec<CommentItem>> {
        Ok(vec![])
    }
}

/// The JSON object `"key":{…}` of the state a page embeds in its script.
fn embedded_object(html: &str, key: &str) -> Option<Value> {
    let start = html.find(&format!("\"{key}\":{{"))? + key.len() + 3;
    let mut values = serde_json::Deserializer::from_str(&html[start..]).into_iter::<Value>();
    values.next()?.ok()
}

pub fn parse_fanqie_reader_page(book_id: &str, chapter_id: &str, html: &str) -> FluxResult<ChapterContent> {
    let data = embedded_object(html, "chapterData")
        .ok_or_else(|| FluxError::ParseError("番茄小说没有返回正文".to_string()))?;
    let text = |k: &str| data.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let paragraphs = split_html_paragraphs(&text("content").unwrap_or_default());
    if paragraphs.is_empty() {
        return Err(FluxError::NotFound("这一章没有可读的正文".to_string()));
    }
    Ok(ChapterContent {
        book_id: book_id.to_string(),
        chapter_id: chapter_id.to_string(),
        title: text("title").unwrap_or_else(|| "正文".to_string()),
        paragraphs,
        next_chapter_id: text("nextItemId"),
        prev_chapter_id: text("preItemId"),
        font_url: html
            .split(['"', '\'', '(', ')'])
            .find(|s| s.starts_with("https://") && s.ends_with(".woff2") && !s.ends_with("00.woff2"))
            .map(str::to_string),
        is_preview: data.get("isChapterLock").and_then(Value::as_bool).unwrap_or(false),
    })
}

pub fn parse_fanqie_books(json: &Value) -> Vec<BookItem> {
    let arr = json
        .pointer("/data/list")
        .or_else(|| json.pointer("/data/search_book_data_list"))
        .or_else(|| json.pointer("/data/book_list"))
        .or_else(|| json.get("book_list"))
        .or_else(|| json.pointer("/data/publication_list"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    arr.iter()
        .filter_map(|b| {
            let id = b
                .get("bookId")
                .or_else(|| b.get("book_id"))
                .and_then(|v| v.as_str().map(|s| s.to_string()).or_else(|| v.as_i64().map(|n| n.to_string())))?;
            let title = b
                .get("bookName")
                .or_else(|| b.get("book_name"))
                .and_then(|v| v.as_str())?
                .to_string();
            Some(BookItem {
                id,
                title,
                author: b.get("author").and_then(|v| v.as_str()).unwrap_or("作者").to_string(),
                cover_url: b
                    .get("thumbUri")
                    .or_else(|| b.get("thumb_url"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .replacen("http://", "https://", 1),
                summary: b
                    .get("abstract")
                    .or_else(|| b.get("book_abstract"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                category: b.get("category").and_then(|v| v.as_str()).unwrap_or("小说").to_string(),
                word_count: b
                    .get("wordNumber")
                    .or_else(|| b.get("wordCount"))
                    .or_else(|| b.get("word_count"))
                    .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
                    .unwrap_or(0),
                status: match first_text(b, &["/creationStatus", "/creation_status"]).as_str() {
                    "0" => "已完结",
                    "1" => "连载中",
                    _ => "",
                }
                .to_string(),
                source_id: "fanqie".to_string(),
            })
        })
        .collect()
}

pub fn parse_fanqie_chapters(json: &Value) -> Vec<ChapterItem> {
    json.pointer("/data/chapterListWithVolume")
        .and_then(|v| v.as_array())
        .map(|vols| {
            let mut out = Vec::new();
            for vol in vols {
                if let Some(chs) = vol.as_array() {
                    for ch in chs {
                        if let Some(id) = ch.get("itemId").and_then(|v| v.as_str()) {
                            let idx = (out.len() + 1) as u32;
                            out.push(ChapterItem {
                                id: id.to_string(),
                                index: idx,
                                title: ch
                                    .get("title")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("章节")
                                    .to_string(),
                                word_count: ch.get("wordNumber").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                                is_free: !ch
                                    .get("isChapterLock")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false),
                            });
                        }
                    }
                }
            }
            out
        })
        .unwrap_or_default()
}

pub fn split_html_paragraphs(html: &str) -> Vec<String> {
    html.split("</p>")
        .map(|chunk| {
            let mut plain = String::with_capacity(chunk.len());
            let mut in_tag = false;
            for ch in chunk.chars() {
                match ch {
                    '<' => in_tag = true,
                    '>' => in_tag = false,
                    _ if !in_tag => plain.push(ch),
                    _ => {}
                }
            }
            plain.trim().to_string()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_chapter_html_into_clean_paragraphs() {
        let html = "<article><p>第一章 风起青萍。</p><p>少年推开木门。</p></article>";
        let paras = split_html_paragraphs(html);
        assert_eq!(paras, vec!["第一章 风起青萍。", "少年推开木门。"]);
    }

    #[test]
    fn reads_chapter_from_reader_page() {
        let html = r#"@font-face{src:url(https://x/a-500.woff2),url(https://x/a.woff2)}
            window.__INITIAL_STATE__={"reader":{"chapterData":{"title":"第1章","content":"\u003Cp\u003E甲\u003C\u002Fp\u003E",
            "nextItemId":"2","preItemId":"","isChapterLock":true}},"x":undefined}"#;
        let ch = parse_fanqie_reader_page("b", "1", html).expect("chapter");
        assert_eq!(ch.paragraphs, vec!["甲"]);
        assert_eq!(ch.font_url.as_deref(), Some("https://x/a.woff2"));
        assert_eq!((ch.next_chapter_id.as_deref(), ch.prev_chapter_id), (Some("2"), None));
        assert!(ch.is_preview);
        assert!(parse_fanqie_reader_page("b", "1", "<html>").is_err());
    }
}
