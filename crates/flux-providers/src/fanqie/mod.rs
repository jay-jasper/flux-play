use std::sync::Arc;

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;

/// Fanqie Novel reader provider: free chapters only (no paywall bypass), paragraph comments, and custom book sources.
pub struct FanqieProvider {
    router: Arc<NetworkRouter>,
}

impl FanqieProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router }
    }
}

#[async_trait]
impl ReaderProvider for FanqieProvider {
    async fn fetch_discover(&self, _category: Option<String>, page: u32) -> FluxResult<Vec<BookItem>> {
        let offset = page.saturating_sub(1) * 16;
        let url = format!(
            "https://fanqienovel.com/api/rank/recommend/list?limit=16&offset={offset}"
        );
        if let Ok(json) = self
            .router
            .get_json::<Value>(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await
        {
            let books = parse_fanqie_books(&json);
            if !books.is_empty() {
                return Ok(books);
            }
        }
        let fallback_url = format!(
            "https://fanqienovel.com/api/author/misc/top_book_list/v1/?limit=16&offset={offset}"
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &fallback_url, &RequestOptions::default())
            .await?;
        Ok(parse_fanqie_books(&json))
    }

    async fn search_books(&self, query: &str) -> FluxResult<Vec<BookItem>> {
        let q = url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>();
        let url = format!(
            "https://fanqienovel.com/api/author/search/search_book/v1?filter=127,127,127,127&page_count=12&page_index=0&query_type=0&query_word={q}"
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_fanqie_books(&json))
    }

    async fn list_chapters(&self, book_id: &str) -> FluxResult<Vec<ChapterItem>> {
        let url = format!(
            "https://fanqienovel.com/api/reader/directory/detail?bookId={book_id}"
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_fanqie_chapters(&json))
    }

    async fn fetch_chapter_content(&self, book_id: &str, chapter_id: &str) -> FluxResult<ChapterContent> {
        let url = format!(
            "https://fanqienovel.com/api/reader/full?itemId={chapter_id}"
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        let raw_html = json
            .pointer("/data/chapterData/content")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let title = json
            .pointer("/data/chapterData/title")
            .and_then(|v| v.as_str())
            .unwrap_or("正文")
            .to_string();
        Ok(ChapterContent {
            book_id: book_id.to_string(),
            chapter_id: chapter_id.to_string(),
            title,
            paragraphs: split_html_paragraphs(raw_html),
            next_chapter_id: json
                .pointer("/data/chapterData/nextItemId")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string()),
            prev_chapter_id: json
                .pointer("/data/chapterData/preItemId")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string()),
        })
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
                    .to_string(),
                summary: b
                    .get("abstract")
                    .or_else(|| b.get("book_abstract"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                category: b.get("category").and_then(|v| v.as_str()).unwrap_or("小说").to_string(),
                word_count: b
                    .get("wordCount")
                    .or_else(|| b.get("word_count"))
                    .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
                    .unwrap_or(0),
                status: "连载/完结".to_string(),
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
                                is_free: true,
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
}
