//! The films and series of 哔哩哔哩 and how its lists are narrowed.

use flux_core::*;
use serde_json::Value;

use super::https_url;
use crate::json::{first_text, list, number, plain, text};

/// Starts the id of a season, where a video has `BV`.
pub const SEASON: &str = "ss";
/// Starts the channel of a kind of season; its number follows.
pub const LIBRARY: &str = "pgc:";
/// Every option the site means by "all".
const ANY: &str = "-1";

const RANKS: [(&str, &str); 23] = [
    ("0", "全站"), ("pgc:1", "番剧"), ("pgc:4", "国创"), ("pgc:2", "电影"), ("pgc:5", "电视剧"), ("pgc:3", "纪录片"),
    ("pgc:7", "综艺"), ("1005", "动画"), ("1008", "游戏"), ("1010", "知识"), ("1012", "科技"), ("1002", "娱乐"),
    ("1003", "音乐"), ("1001", "影视"), ("1020", "美食"), ("1007", "鬼畜"), ("1004", "舞蹈"), ("1013", "汽车"),
    ("1014", "时尚"), ("1018", "运动"), ("1024", "动物"), ("1021", "小剧场"), ("1022", "生活"),
];
const ZONES: [(&str, &str); 64] = [
    ("21", "日常"), ("138", "搞笑"), ("17", "单机游戏"), ("172", "手机游戏"), ("65", "网络游戏"), ("171", "电子竞技"),
    ("173", "桌游棋牌"), ("121", "GMV"), ("136", "音游"), ("19", "Mugen"), ("76", "美食制作"), ("212", "美食侦探"),
    ("213", "美食测评"), ("28", "原创音乐"), ("31", "翻唱"), ("30", "VOCALOID"), ("193", "MV"), ("29", "音乐现场"),
    ("130", "音乐综合"), ("20", "宅舞"), ("154", "舞蹈综合"), ("156", "舞蹈教程"), ("198", "街舞"), ("199", "明星舞蹈"),
    ("24", "MAD·AMV"), ("25", "MMD·3D"), ("27", "动画综合"), ("47", "同人·手书"), ("201", "科学科普"), ("124", "社科法律"),
    ("228", "人文历史"), ("207", "财经商业"), ("208", "校园学习"), ("209", "职业职场"), ("229", "设计创意"),
    ("122", "野生技能"), ("95", "数码"), ("230", "软件应用"), ("231", "计算机技术"), ("232", "科工机械"), ("233", "极客 DIY"),
    ("235", "篮球"), ("249", "足球"), ("164", "健身"), ("236", "竞技体育"), ("237", "运动文化"), ("182", "影视杂谈"),
    ("183", "影视剪辑"), ("85", "小剧场"), ("184", "预告资讯"), ("71", "综艺"), ("241", "娱乐杂谈"), ("137", "明星"),
    ("22", "鬼畜调教"), ("26", "音 MAD"), ("126", "人力 VOCALOID"), ("157", "美妆护肤"), ("158", "穿搭"),
    ("218", "喵星人"), ("219", "汪星人"), ("75", "动物综合"), ("176", "汽车生活"), ("250", "出行"), ("251", "三农"),
];
const PARTITIONS: [(&str, &str); 18] = [
    ("0", "全部分区"), ("1", "动画"), ("3", "音乐"), ("4", "游戏"), ("36", "知识"), ("188", "科技"), ("160", "生活"),
    ("211", "美食"), ("119", "鬼畜"), ("155", "时尚"), ("129", "舞蹈"), ("181", "影视"), ("5", "娱乐"), ("217", "动物圈"),
    ("223", "汽车"), ("234", "运动"), ("13", "番剧"), ("167", "国创"),
];

/// The filters that are always the same; those of the library are told by the site.
pub fn fixed_filters(scope: &str) -> Vec<FilterGroup> {
    match scope {
        "rank" => vec![FilterGroup::new("list", "榜单", RANKS)],
        "zone" => vec![
            FilterGroup::new("zone", "分区", ZONES),
            FilterGroup::new("order", "排序", [("click", "播放最多"), ("scores", "评论最多"), ("stow", "收藏最多"), ("dm", "弹幕最多")]),
            FilterGroup::new("days", "时间", [("7", "一周内"), ("1", "一天内"), ("30", "一月内"), ("90", "三月内")]),
        ],
        "search" => vec![
            FilterGroup::new("order", "排序", [
                ("totalrank", "综合"), ("click", "播放最多"), ("pubdate", "最新发布"), ("dm", "弹幕最多"), ("stow", "收藏最多"),
            ]),
            FilterGroup::new("duration", "时长", [
                ("0", "全部时长"), ("1", "10 分钟以下"), ("2", "10–30 分钟"), ("3", "30–60 分钟"), ("4", "60 分钟以上"),
            ]),
            FilterGroup::new("tids", "分区", PARTITIONS),
        ],
        _ => vec![],
    }
}

/// The filters of a kind of season, from its `condition`.
pub fn parse_conditions(json: &Value) -> Vec<FilterGroup> {
    let order = list(json, "/data/order").iter().map(|o| (text(o, "/field"), text(o, "/name")));
    let order = FilterGroup::new("order", "排序", order);
    let groups = list(json, "/data/filter").iter().map(|f| {
        let options = list(f, "/values").iter().map(|v| (text(v, "/keyword"), text(v, "/name")));
        FilterGroup::new(&text(f, "/field"), &text(f, "/name"), options)
    });
    std::iter::once(order).chain(groups).filter(|g| g.options.len() > 1).collect()
}

/// The query of a page of a kind of season.
pub fn library_query(kind: &str, filters: &Filters, page: u32) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("season_type", kind).append_pair("type", "1").append_pair("sort", "0");
    query.append_pair("page", &page.to_string()).append_pair("pagesize", "24");
    for (key, value) in filters.iter().filter(|(_, v)| *v != ANY) {
        query.append_pair(key, value);
    }
    query.finish()
}

pub fn parse_seasons(json: &Value, page: u32) -> FeedPage {
    let lists = ["/data/list", "/result/list", "/data/season"];
    let found = lists.iter().map(|p| list(json, p)).find(|l| !l.is_empty()).unwrap_or(&[]);
    let items: Vec<MediaItem> = found.iter().filter_map(parse_season).collect();
    let has_more = !items.is_empty() && number(json, "/data/has_next") == 1;
    FeedPage { items, next_cursor: has_more.then(|| (page + 1).to_string()), has_more }
}

fn parse_season(v: &Value) -> Option<MediaItem> {
    let (id, title) = (text(v, "/season_id"), text(v, "/title"));
    let score = first_text(v, &["/score", "/rating/score"]);
    let score = if score.is_empty() { text(v, "/rating") } else { score };
    let score = score.trim_end_matches('分');
    let facts = [
        if score.is_empty() || score == "0" { String::new() } else { format!("{score} 分") },
        first_text(v, &["/index_show", "/new_ep/index_show", "/new_ep/title"]),
        text(v, "/badge"),
    ];
    (!id.is_empty() && !title.is_empty()).then(|| MediaItem {
        id: format!("{SEASON}{id}"),
        platform: PlatformId::Bilibili,
        title,
        author: facts.into_iter().filter(|f| !f.is_empty()).collect::<Vec<_>>().join(" · "),
        author_id: String::new(),
        cover_url: https_url(&first_text(v, &["/cover", "/new_ep/cover"])),
        duration_secs: 0,
        like_count: 0,
        comment_count: 0,
        tags: vec![],
        episode_count: None,
    })
}

/// The films and series among the results of a search of everything.
pub fn parse_found_seasons(json: &Value) -> Vec<MediaItem> {
    let groups = list(json, "/data/result").iter().filter(|g| text(g, "/result_type").starts_with("media_"));
    groups
        .flat_map(|g| list(g, "/data"))
        .filter_map(|v| {
            let mut item = parse_season(v)?;
            item.title = plain(&item.title);
            let score = v.pointer("/media_score/score").and_then(Value::as_f64).filter(|s| *s > 0.0);
            let facts = [score.map(|s| format!("{s:.1} 分")).unwrap_or_default(), text(v, "/index_show"), text(v, "/season_type_name")];
            item.author = facts.into_iter().filter(|f| !f.is_empty()).collect::<Vec<_>>().join(" · ");
            Some(item)
        })
        .collect()
}

/// The details of a season's page, whose data is in `result`.
pub fn parse_season_detail(json: &Value) -> FluxResult<MediaDetail> {
    let season = json.get("result").unwrap_or(&Value::Null);
    let mut item = parse_season(season).ok_or_else(|| FluxError::NotFound("没有找到这部影视".to_string()))?;
    item.episode_count = Some(list(season, "/episodes").len() as u32);
    let mut styles: Vec<&str> = list(season, "/areas").iter().filter_map(|a| a.get("name")?.as_str()).collect();
    styles.extend(list(season, "/styles").iter().filter_map(Value::as_str));
    let about = [styles.join(" · "), text(season, "/publish/pub_time_show"), text(season, "/evaluate"), text(season, "/actors")];
    Ok(MediaDetail {
        item,
        description: about.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n"),
        publish_time: None,
        chapters: vec![],
        extra: Default::default(),
    })
}

/// `id` is `<ep id>-<cid>`: a stream is asked for with both.
pub fn parse_season_episodes(json: &Value) -> Vec<EpisodeItem> {
    let episodes = list(json, "/result/episodes").iter().enumerate();
    episodes
        .map(|(i, e)| {
            let (short, long) = (text(e, "/title"), text(e, "/long_title"));
            let numbered = short.parse::<f64>().is_ok();
            let name = if numbered { format!("第 {short} 集") } else { short };
            EpisodeItem {
                id: format!("{}-{}", first_text(e, &["/ep_id", "/id"]), text(e, "/cid")),
                index: i as u32 + 1,
                title: [name, long, text(e, "/badge")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
                duration_secs: number(e, "/duration") / 1000,
                is_free: text(e, "/badge").is_empty(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_library() {
        let page = parse_seasons(&json!({ "data": { "has_next": 1, "list": [
            { "season_id": 7, "title": "甲", "cover": "http://c", "score": "9.7", "index_show": "全12话", "badge": "会员专享" }
        ] } }), 2);
        assert_eq!((page.items[0].id.as_str(), page.items[0].author.as_str()), ("ss7", "9.7 分 · 全12话 · 会员专享"));
        assert_eq!(page.next_cursor.as_deref(), Some("3"));
        let found = parse_found_seasons(&json!({ "data": { "result": [
            { "result_type": "video", "data": [{ "title": "投稿" }] },
            { "result_type": "media_bangumi", "data": [{ "season_id": 9, "title": "<em>丙</em>传", "index_show": "全12话", "season_type_name": "国创", "media_score": { "score": 9.6 } }] },
        ] } }));
        assert_eq!((found.len(), found[0].id.as_str(), found[0].title.as_str(), found[0].author.as_str()), (1, "ss9", "丙传", "9.6 分 · 全12话 · 国创"));

        let ranked = parse_seasons(&json!({ "result": { "list": [{ "season_id": 8, "title": "乙", "rating": "8.8分" }] } }), 1);
        assert_eq!((ranked.items[0].author.as_str(), ranked.has_more), ("8.8 分", false));
        let episodes = parse_season_episodes(&json!({ "result": { "episodes": [
            { "id": 5, "cid": 6, "title": "1", "long_title": "开始", "duration": 1203160 }
        ] } }));
        assert_eq!((episodes[0].id.as_str(), episodes[0].title.as_str(), episodes[0].duration_secs), ("5-6", "第 1 集 · 开始", 1203));
    }

    #[test]
    fn narrows_the_library() {
        let groups = parse_conditions(&json!({ "data": {
            "order": [{ "field": "3", "name": "追番人数" }, { "field": "0", "name": "更新时间" }],
            "filter": [{ "field": "year", "name": "年份", "values": [{ "keyword": "-1", "name": "全部" }, { "keyword": "[2026,2027)", "name": "2026" }] }]
        } }));
        assert_eq!(groups.iter().map(|g| g.key.as_str()).collect::<Vec<_>>(), ["order", "year"]);
        let filters = Filters::from([("year".to_string(), "[2026,2027)".to_string()), ("area".to_string(), "-1".to_string())]);
        assert!(library_query("1", &filters, 1).ends_with("&year=%5B2026%2C2027%29"));
    }
}
