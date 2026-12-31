//! What 哔哩哔哩 keeps for a signed-in user: whom they follow, what they put aside, watched and collected.

use flux_core::*;
use serde_json::{Value, json};

use super::{clock_secs, https_url, parse_bili_feed};
use crate::json::{count, first_text, list, number, text};

/// Starts the channels only an account has.
pub const MINE: &str = "my:";

fn video(id: String, v: &Value, title: &str, cover: &str) -> Option<MediaItem> {
    let title = text(v, title);
    (!id.is_empty() && !title.is_empty()).then(|| MediaItem {
        id,
        platform: PlatformId::Bilibili,
        title,
        author: String::new(),
        author_id: String::new(),
        cover_url: https_url(&text(v, cover)),
        duration_secs: 0,
        like_count: 0,
        comment_count: 0,
        tags: vec![],
        episode_count: None,
    })
}

fn page(items: Vec<MediaItem>, next: Option<String>) -> FeedPage {
    FeedPage { items, has_more: next.is_some(), next_cursor: next }
}

/// The newest videos of whom the user follows; the cursor is the site's `offset`.
pub fn parse_following(json: &Value) -> FeedPage {
    let items = list(json, "/data/items").iter().filter_map(|d| {
        let v = d.pointer("/modules/module_dynamic/major/archive")?;
        let author = d.pointer("/modules/module_author").unwrap_or(&Value::Null);
        let item = video(text(v, "/bvid"), v, "/title", "/cover")?;
        Some(MediaItem {
            author: text(author, "/name"),
            author_id: text(author, "/mid"),
            duration_secs: clock_secs(&text(v, "/duration_text")),
            like_count: count(&text(d, "/modules/module_stat/like/count")),
            ..item
        })
    });
    let next = Some(text(json, "/data/offset")).filter(|o| !o.is_empty());
    let more = json.pointer("/data/has_more").and_then(Value::as_bool) == Some(true);
    page(items.collect(), next.filter(|_| more))
}

pub fn parse_later(json: &Value) -> FeedPage {
    parse_bili_feed(&json!({ "data": { "list": list(json, "/data/list") } }), 1)
}

/// The watched videos and seasons; live rooms and articles are left out. The cursor is `<max>-<view_at>`.
pub fn parse_watched(json: &Value) -> FeedPage {
    let items = list(json, "/data/list").iter().filter_map(|v| {
        let id = match text(v, "/history/business").as_str() {
            "archive" => text(v, "/history/bvid"),
            // Its `kid` is the season.
            "pgc" => format!("{}{}", super::SEASON, Some(text(v, "/kid")).filter(|k| !k.is_empty() && k != "0")?),
            _ => return None,
        };
        let item = video(id, v, "/title", "/cover")?;
        Some(MediaItem {
            author: first_text(v, &["/author_name", "/show_title"]),
            author_id: Some(text(v, "/author_mid")).filter(|m| m != "0").unwrap_or_default(),
            duration_secs: number(v, "/duration"),
            ..item
        })
    });
    let (max, at) = (number(json, "/data/cursor/max"), number(json, "/data/cursor/view_at"));
    let more = max > 0 && !list(json, "/data/list").is_empty();
    page(items.collect(), more.then(|| format!("{max}-{at}")))
}

pub fn parse_folders(json: &Value) -> FilterGroup {
    let folders = list(json, "/data/list").iter();
    FilterGroup::new("folder", "收藏夹", folders.map(|f| (text(f, "/id"), format!("{} {}", text(f, "/title"), number(f, "/media_count")))))
}

pub fn parse_folder(json: &Value, at: u32) -> FeedPage {
    let items = list(json, "/data/medias").iter().filter_map(|v| {
        // Deleted videos stay in a folder without their title.
        let gone = number(v, "/attr") != 0 || number(v, "/type") != 2;
        let item = video(first_text(v, &["/bvid", "/bv_id"]), v, "/title", "/cover").filter(|_| !gone)?;
        Some(MediaItem {
            author: text(v, "/upper/name"),
            author_id: text(v, "/upper/mid"),
            duration_secs: number(v, "/duration"),
            ..item
        })
    });
    let more = json.pointer("/data/has_more").and_then(Value::as_bool) == Some(true);
    page(items.collect(), more.then(|| (at + 1).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_an_account_keeps() {
        let followed = parse_following(&json!({ "data": { "has_more": true, "offset": "77", "items": [
            { "modules": { "module_author": { "name": "甲", "mid": 5 }, "module_stat": { "like": { "count": 9 } },
              "module_dynamic": { "major": { "archive": { "bvid": "BV1", "title": "新", "cover": "http://c", "duration_text": "01:02" } } } } },
            { "modules": { "module_dynamic": { "major": null } } }
        ] } }));
        assert_eq!((followed.items.len(), followed.next_cursor.as_deref()), (1, Some("77")));
        let i = &followed.items[0];
        assert_eq!((i.author_id.as_str(), i.duration_secs, i.like_count, i.cover_url.as_str()), ("5", 62, 9, "https://c"));

        let watched = parse_watched(&json!({ "data": { "cursor": { "max": 3, "view_at": 4 }, "list": [
            { "title": "看过", "history": { "business": "archive", "bvid": "BV2" }, "author_name": "乙", "author_mid": 6, "duration": 8 },
            { "title": "番", "history": { "business": "pgc" }, "kid": 12 },
            { "title": "直播", "history": { "business": "live" } }
        ] } }));
        assert_eq!(watched.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["BV2", "ss12"]);
        assert_eq!(watched.next_cursor.as_deref(), Some("3-4"));

        assert_eq!(parse_folders(&json!({ "data": { "list": [{ "id": 1, "title": "默认", "media_count": 2 }] } })).options[0].name, "默认 2");
        let folder = parse_folder(&json!({ "data": { "has_more": false, "medias": [
            { "type": 2, "attr": 0, "bvid": "BV3", "title": "藏", "upper": { "name": "丙", "mid": 7 } },
            { "type": 2, "attr": 9, "bvid": "BV4", "title": "已失效视频" }
        ] } }), 1);
        assert_eq!((folder.items.len(), folder.has_more), (1, false));
    }
}
