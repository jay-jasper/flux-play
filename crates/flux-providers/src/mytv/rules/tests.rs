use super::*;
use crate::testing::site;

fn rules() -> Rules {
    Rules::new(Arc::new(NetworkRouter::new(None).unwrap()), Arc::new(LocalAuthStore::in_memory()))
}

/// Adds all that is found: how many, and how many cannot be used.
async fn bring(rules: &Rules, what: &str) -> (usize, usize) {
    let found = rules.preview(what).await.unwrap();
    let names: Vec<String> = found.entries.into_iter().map(|e| e.name).collect();
    (rules.add(&names).unwrap(), found.skipped)
}

/// What all rules in use find.
async fn find(rules: &Rules, words: &str) -> Vec<MediaItem> {
    rules.search(words).await.into_iter().flatten().flatten().collect()
}

fn pages(path: &str, got: &str) -> Option<String> {
    let low = got.to_lowercase();
    let host = low.lines().find_map(|l| l.strip_prefix("host: ")).unwrap_or_default().to_string();
    Some(match path.split('?').next().unwrap() {
        "/s" => r#"<ul><li><h3><a href="/t/1">测试 动画</a></h3></li><li><h3><a href="/t/2">别的</a></h3></li><li>广告</li></ul>"#.into(),
        "/t/1" => r#"<div class="l"><a href="/p/1-2">第2集</a><a href="/p/1-1">第1集</a></div><div class="l"><a href="/q/1-1">第01集</a></div>"#.into(),
        // The first line of the first episode only plays in its page; the second has the stream.
        "/p/1-1" => "<video></video>".into(),
        "/q/1-1" => format!(r#"<script>var p={{"url":"http:\/\/{}\/v\/1.m3u8"}}</script>"#, got.lines().find_map(|l| l.to_lowercase().strip_prefix("host: ").map(str::to_string))?),
        "/p/1-2" => "<iframe src='/x'></iframe>".into(),
        // Only for who comes from the page.
        "/v/1.m3u8" if got.to_lowercase().contains("referer: ") => "#EXTM3U\n".into(),
        "/repo/index.json" => r#"[{"name":"甲","version":"1"},{"name":"没了","version":"1"}]"#.into(),
        "/repo/%E7%94%B2.json" => r#"{"api":"1","name":"甲","searchURL":"http://a.example/?q=@keyword","searchList":"//li","searchName":"//a","searchResult":"//a","chapterRoads":"//ul","chapterResult":"//a"}"#.into(),
        "/many.json" => json!(["一", "二", "三"].map(|n| json!({ "name": n, "searchURL": format!("http://{n}.example/?q=@keyword") }))).to_string(),
        "/page" => "<!doctype html><title>x</title>".into(),
        "/addon/manifest.json" => r#"{"id":"x","name":"插件","resources":["catalog","meta",{"name":"stream"}],"catalogs":[{"type":"series","id":"c","extra":[{"name":"search"}]}]}"#.into(),
        "/addon/catalog/series/c/search=%E6%B5%8B%E8%AF%95.json" => r#"{"metas":[{"id":"s:1","type":"series","name":"测试","poster":"http://a.example/c.jpg"}]}"#.into(),
        "/addon/meta/series/s%3A1.json" => r#"{"meta":{"videos":[{"id":"s:1:0:1","title":"特典","season":0,"episode":1},{"id":"s:1:1:1","title":"开始","season":1,"episode":1}]}}"#.into(),
        "/addon/stream/series/s%3A1%3A1%3A1.json" => format!(r#"{{"streams":[{{"infoHash":"00"}},{{"url":"http://{host}/ref.mp4","behaviorHints":{{"proxyHeaders":{{"request":{{"Referer":"http://b.example/"}}}}}}}}]}}"#),
        "/ref.mp4" if low.contains("referer: http://b.example/") => "video".into(),
        "/api/search" => r#"{"items":[{"id":7,"title":"测试"}]}"#.into(),
        "/api/subject/7" => r#"[{"id":"e1","title":"开始","episode_number":1}]"#.into(),
        "/api/play/7/e1" => format!(r#"{{"url":"http://{host}/7.m3u8"}}"#),
        "/7.m3u8" => "#EXTM3U\n".into(),
        // Its stream is two frames down, and only for who comes from there.
        "/n/1" => r#"<iframe src="/ad"></iframe><iframe data-src="/n/play?x=1"></iframe>"#.into(),
        "/n/play" if low.contains("referer: http://") && low.contains("/n/1") => r#"<iframe src="inner"></iframe>"#.into(),
        "/n/inner" if low.contains("/n/play") => format!(r#"var u = "http%3A%2F%2F{}%2Fd%2F1.m3u8&next=1""#, host.replace(':', "%3A")),
        "/d/1.m3u8" if low.contains("/n/inner") => "#EXTM3U\n".into(),
        "/rx" => format!(r#"<a href="http://{host}/go?v=http://{host}/file/77">x</a>"#),
        "/file/77" if low.contains("cookie: quality=1080") && low.contains("user-agent: own") => "video".into(),
        "/post" if got.starts_with("POST") && got.contains("q=%E6%B5%8B%E8%AF%95") && low.contains("referer: http://") && low.contains("user-agent: own") => pages("/s", got)?,
        "/guard" => r#"<div class="check"><img id="code"></div>"#.into(),
        "/json/find" if got.starts_with("POST") && got.contains(r#""word":"测试""#) && low.contains("x-key: k") => r#"{"data":[{"name":"测试","url":"5"}]}"#.into(),
        "/json/of/5" if path.contains("lang=zh") => format!(r#"{{"key":"z","data":{{"roads":[{{"name":"甲","episodes":[{{"name":"第1集","url":"http://{host}/v/1.m3u8"}}]}},{{"name":"乙","episodes":[{{"name":"第1集","url":"/q/1-1"}},{{"name":"第2集","url":"/p/1-2"}}]}}]}}}}"#),
        "/g/find" => r#"{"items":[{"id":9,"title":"Ceshi","also":["测试","テスト"]}]}"#.into(),
        "/g/of/9" => r#"{"lines":[{"name":"A线","list":[{"id":"a1","title":"开始","n":1},{"id":"a0","title":"特典","n":1,"kind":"sp"}]},{"name":"B线","list":[{"id":"b1","title":"开始","n":1},{"id":"b2","title":"继续","n":2}]}]}"#.into(),
        "/g/play" if path.contains("e=b1") && path.contains("c=B%E7%BA%BF") => format!(r#"{{"all":[{{"line":"A线","u":"http://{host}/none.m3u8"}},{{"line":"B线","u":"/g/b.m3u8"}}]}}"#),
        "/g/b.m3u8" if low.contains("x-ep: b1") => "#EXTM3U\n".into(),
        "/text" => format!("好用的规则：kazumi://{}\n", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"api":"1","name":"文本","searchURL":"http://t.example/?q=@keyword"}"#)),
        "/newer/index.json" => r#"[{"name":"甲","api":"1"},{"name":"太新","api":"99"}]"#.into(),
        "/newer/%E7%94%B2.json" => pages("/repo/%E7%94%B2.json", got)?,
        // An addon of streams alone, and the catalogue whose ids it takes.
        "/only/manifest.json" => r#"{"id":"o","name":"只有流","types":["series"],"resources":[{"name":"stream","types":["series"],"idPrefixes":["tt"]}],"catalogs":[]}"#.into(),
        "/titles/catalog/series/top/search=Test.json" => r#"{"metas":[{"id":"tt1","type":"series","name":"Test"}]}"#.into(),
        "/titles/meta/series/tt1.json" => r#"{"meta":{"videos":[{"id":"tt1:0:1","season":0,"episode":1,"name":"x"},{"id":"tt1:1:1","season":1,"episode":1,"name":"a"},{"id":"tt1:2:1","season":2,"episode":1,"name":"b"},{"id":"tt1:2:2","season":2,"episode":2,"name":"c"}]}}"#.into(),
        "/only/stream/series/tt1%3A2%3A1.json" => format!(r#"{{"streams":[{{"infoHash":"00"}},{{"url":"http://{host}/none.mp4"}},{{"url":"http://{host}/s.mp4","subtitles":[{{"id":"1","lang":"chi","url":"http://{host}/s.srt"}}]}}]}}"#),
        "/s.mp4" => "video".into(),
        "/only/stream/series/tt1%3A2%3A2.json" => r#"{"streams":[{"ytId":"abc"}]}"#.into(),
        _ => return None,
    })
}

async fn play(rules: &Rules, item: &str, episode: &str) -> FluxResult<PlayableSource> {
    rules.playback(&PlaybackRequest { item_id: item.into(), episode_id: Some(episode.into()), quality: None }).await
}

#[tokio::test]
async fn a_kazumi_rule_from_search_to_stream() {
    let at = site(pages).await;
    let rules = rules();
    let rule = json!({ "api": "1", "name": "站:一", "baseURL": at, "searchURL": format!("{at}/s?q=@keyword"), "searchList": "//ul/li", "searchName": "//h3/a", "searchResult": "//h3/a", "chapterRoads": "//div[@class='l']", "chapterResult": "//a" });
    let link = format!("看这个 kazumi://{} 好用", base64::engine::general_purpose::STANDARD.encode(rule.to_string()));
    assert_eq!(bring(&rules, &link).await, (1, 0));
    let found = find(&rules, "测试").await;
    assert_eq!(found.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["测试 动画", "别的"]);
    assert_eq!(found[0].author, "站:一");
    let all = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(all.iter().map(|e| (e.index, e.id.lines().count())).collect::<Vec<_>>(), [(1, 2), (2, 1)]);
    let stream = play(&rules, &found[0].id, &all[0].id).await.unwrap();
    assert_eq!(stream.urls, [format!("{at}/v/1.m3u8")]);
    assert_eq!(stream.headers["Referer"], format!("{at}/q/1-1"));
    let page = play(&rules, &found[0].id, &all[1].id).await.unwrap();
    assert_eq!((page.mime_type.as_str(), page.urls[0].as_str()), ("text/html", format!("{at}/p/1-2").as_str()));

    rules.set_off("站:一", true).unwrap();
    assert!(find(&rules, "测试").await.is_empty());
    let told = rules.check("站:一", "测试").await.unwrap();
    assert_eq!((told.titles, told.episodes, told.plays), (2, 2, "stream"));
    // Brought again, it stays off; and it is kept.
    bring(&rules, &rule.to_string()).await;
    assert!(rules.list()[0].off);
    assert_eq!(Rules::new(rules.router.clone(), rules.auth.clone()).list().len(), 1);
    rules.remove("").unwrap();
    assert!(rules.list().is_empty());
}

#[tokio::test]
async fn animeko_sources_of_both_kinds() {
    let at = site(pages).await;
    let rules = rules();
    let subscription = json!({ "exportedMediaSourceDataList": { "mediaSources": [
        { "factoryId": "web-selector", "version": 2, "arguments": { "name": "选择器", "searchConfig": { "searchUrl": format!("{at}/s?q={{keyword}}"),
            "selectorSubjectFormatA": { "selectLists": "li h3 > a" }, "channelFormatId": "index-grouped", "selectorChannelFormatFlattened": { "selectEpisodeLists": ".l" } } } },
        { "factoryId": "json-api", "version": 1, "arguments": { "name": "接口", "searchConfig": { "search": { "request": { "url": format!("{at}/api/search?q={{keyword}}") }, "selectItems": "$.items[*]" },
            "subject": { "request": { "url": format!("{at}/api/subject/{{id}}") } }, "play": { "request": { "url": format!("{at}/api/play/{{subjectId}}/{{id}}") }, "referer": "http://r.example/" } } } },
        { "factoryId": "rss", "version": 1, "arguments": { "name": "BT" } } ] } });
    assert_eq!(bring(&rules, &subscription.to_string()).await, (2, 1));
    let found = find(&rules, "测试 第二季").await;
    assert_eq!(found.iter().map(|i| (i.author.as_str(), i.title.as_str())).collect::<Vec<_>>(), [("选择器", "测试 动画"), ("选择器", "别的"), ("接口", "测试")]);
    assert_eq!(rules.episodes(&found[0].id).await.unwrap().len(), 2);
    let all = rules.episodes(&found[2].id).await.unwrap();
    assert_eq!((all[0].index, all[0].title.as_str()), (1, "第1话 开始"));
    let stream = play(&rules, &found[2].id, &all[0].id).await.unwrap();
    assert_eq!((stream.urls[0].as_str(), stream.headers["Referer"].as_str()), (format!("{at}/7.m3u8").as_str(), "http://r.example/"));
}

#[tokio::test]
async fn repositories_and_addons_by_their_address() {
    let at = site(pages).await;
    let rules = rules();
    assert_eq!(bring(&rules, &format!("{at}/repo/")).await, (1, 1));
    bring(&rules, &format!("{at}/addon/manifest.json")).await;
    assert_eq!(rules.refresh().await.unwrap(), 2);
    rules.set_off("甲", true).unwrap();
    let found = find(&rules, "测试").await;
    assert_eq!(found[0].cover_url, "http://a.example/c.jpg");
    let all = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!((all.len(), all[0].index), (1, 1));
    let stream = play(&rules, &found[0].id, &all[0].id).await.unwrap();
    assert_eq!((stream.urls[0].as_str(), stream.headers["Referer"].as_str()), (format!("{at}/ref.mp4").as_str(), "http://b.example/"));
    assert!(rules.preview(&format!("{at}/none")).await.is_err());
    assert!(rules.preview("随便写的").await.is_err());
}

#[test]
fn delimited_answers() {
    let rule = Rule { name: "n".into(), format: Format::Kazumi, rule: json!({ "baseURL": "https://a.example" }), from: String::new(), off: false };
    let by = json!({ "format": "delimited", "roadEpisodesPath": "$.u", "variables": { "vid": "$.id" }, "episodePage": { "url": "/play/@vid/@roadNumber", "query": { "n": "@episodeNumber" } } });
    let lines = kazumi_json_lines(&rule, &by, &json!({ "id": 5, "u": "第1集$x#第2集$y$$$全$z" }), "s").unwrap();
    assert_eq!(lines[0][1], ("第2集".to_string(), "https://a.example/play/5/1?n=2".to_string()));
    assert_eq!(lines[1][0].1, "https://a.example/play/5/2?n=1");
}

#[tokio::test]
async fn only_the_chosen_rules_are_added_and_brought_anew() {
    let at = site(pages).await;
    let rules = rules();
    let many = format!("{at}/many.json");
    let names = |p: &Preview| p.entries.iter().map(|e| (e.name.clone(), e.had)).collect::<Vec<_>>();
    let found = rules.preview(&many).await.unwrap();
    assert_eq!(names(&found), [("一".into(), false), ("二".into(), false), ("三".into(), false)]);
    assert!(rules.list().is_empty());
    assert_eq!(rules.add(&["二".to_string(), "不在里面".to_string()]).unwrap(), 1);
    assert_eq!(rules.list().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["二"]);
    assert_eq!(rules.refresh().await.unwrap(), 1);
    assert_eq!(rules.list().len(), 1);
    assert!(rules.preview(&many).await.unwrap().entries[1].had);
    assert!(rules.add(&[]).is_err());

    let why = |e: FluxResult<Preview>| e.unwrap_err().to_string();
    assert!(why(rules.preview(&format!("{at}/none.json")).await).contains("404"));
    assert!(why(rules.preview(&format!("{at}/page")).await).contains("网页"));
    assert!(why(rules.preview("http://127.0.0.1:1/x.json").await).starts_with("连不上"));
}

/// A Kazumi rule for the site, with `more` over it.
fn kazumi(at: &str, name: &str, more: Value) -> String {
    let mut rule = json!({ "api": "1", "name": name, "userAgent": "own", "baseURL": at, "searchURL": format!("{at}/s?q=@keyword"), "searchList": "//ul/li", "searchName": "//h3/a", "searchResult": "//h3/a", "chapterRoads": "//div[@class='l']", "chapterResult": "//a" });
    rule.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    rule.to_string()
}

#[tokio::test]
async fn posts_guards_and_json_answers_of_kazumi() {
    let at = site(pages).await;
    let rules = rules();
    bring(&rules, &kazumi(&at, "表单", json!({ "usePost": true, "searchURL": format!("{at}/post?q=@keyword") }))).await;
    assert_eq!(find(&rules, "测试").await.len(), 2);
    rules.remove("").unwrap();

    bring(&rules, &kazumi(&at, "验证", json!({ "searchURL": format!("{at}/guard"), "antiCrawlerConfig": { "enabled": true, "captchaImage": "//img[@id='code']" } }))).await;
    assert!(matches!(rules.check("验证", "测试").await, Err(FluxError::AuthRequired(_))));
    rules.remove("").unwrap();

    let api = json!({ "searchMode": "api", "chapterMode": "api",
        "searchApiConfig": { "request": { "method": "POST", "url": format!("{at}/json/find"), "headers": { "X-Key": "k" }, "bodyType": "json", "body": { "word": "@keyword", "n": 20 } } },
        "chapterApiConfig": { "request": { "url": format!("{at}/json/of/@source"), "query": { "lang": "zh" } } } });
    bring(&rules, &kazumi(&at, "接口", api)).await;
    let found = find(&rules, "测试").await;
    let all = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(all.iter().map(|e| e.id.lines().count()).collect::<Vec<_>>(), [2, 1]);
    // The first line's file wants a referer it does not get; the second line's page gives it one.
    let stream = play(&rules, &found[0].id, &all[0].id).await.unwrap();
    assert_eq!(stream.urls, [format!("{at}/v/1.m3u8")]);
}

#[tokio::test]
async fn players_in_frames_and_by_a_rules_own_pattern() {
    let at = site(pages).await;
    let rules = rules();
    let source = json!({ "factoryId": "web-selector", "arguments": { "name": "选", "searchConfig": { "searchUrl": format!("{at}/s?q={{keyword}}"), "userAgent": "own", "selectorSubjectFormatA": { "selectLists": "li h3 > a" },
        "matchVideo": { "matchVideoUrl": r"^http.+?v=(?<v>http(?!s).+)$", "cookies": "quality=1080" } } } });
    bring(&rules, &source.to_string()).await;
    let item = find(&rules, "测试").await[0].id.clone();
    let stream = play(&rules, &item, &format!("{at}/n/1")).await.unwrap();
    assert_eq!((stream.urls[0].clone(), stream.headers["Referer"].clone()), (format!("{at}/d/1.m3u8"), format!("{at}/n/inner")));
    let stream = play(&rules, &item, &format!("{at}/rx")).await.unwrap();
    assert_eq!((stream.urls[0].clone(), stream.headers["Cookie"].as_str()), (format!("{at}/file/77"), "quality=1080"));
    // A dead line hands over to the next.
    let stream = play(&rules, &item, &format!("{at}/gone\n{at}/n/1")).await.unwrap();
    assert_eq!(stream.mime_type, "application/vnd.apple.mpegurl");
}

#[tokio::test]
async fn grouped_lines_of_animekos_json_sources() {
    let at = site(pages).await;
    let rules = rules();
    let source = json!({ "mediaSources": [{ "factoryId": "json-api", "arguments": { "name": "分组", "searchConfig": { "baseUrl": at,
        "search": { "request": { "url": format!("{at}/g/find") }, "selectItems": "$.items[*]", "selectAliases": "$.also" },
        "subject": { "request": { "url": format!("{at}/g/of/{{id}}") }, "channelFormatId": "grouped", "episodes": { "selectEpisodes": "$.list", "selectSort": "$.n" } },
        "play": { "request": { "url": format!("{at}/g/play?e={{id}}&c={{channel}}") }, "selectCandidates": "$.all", "selectCandidateChannel": "$.line", "selectVideoUrl": "$.u", "videoHeaders": "X-Ep: {id}" } } } }] });
    bring(&rules, &source.to_string()).await;
    let found = find(&rules, "测试").await;
    assert_eq!(found[0].title, "测试");
    let all = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(all.iter().map(|e| (e.index, e.id.lines().count())).collect::<Vec<_>>(), [(1, 2), (2, 1)]);
    assert_eq!(play(&rules, &found[0].id, &all[0].id).await.unwrap().urls, [format!("{at}/g/b.m3u8")]);
}

#[tokio::test]
async fn addons_of_streams_alone_go_by_the_common_ids() {
    let at = site(pages).await;
    let mut rules = rules();
    rules.titles = format!("{at}/titles");
    assert_eq!(bring(&rules, &format!("{}/only/configure", at)).await, (1, 0));
    let found = find(&rules, "Test").await;
    assert_eq!(found.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Test", "Test 第2季"]);
    let all = rules.episodes(&found[1].id).await.unwrap();
    assert_eq!(all.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["tt1:2:1", "tt1:2:2"]);
    let stream = play(&rules, &found[1].id, &all[0].id).await.unwrap();
    assert_eq!((stream.urls[0].clone(), stream.subtitles[0].lang.as_str()), (format!("{at}/s.mp4"), "chi"));
    let page = play(&rules, &found[1].id, &all[1].id).await.unwrap();
    assert_eq!((page.mime_type.as_str(), page.urls[0].as_str()), ("text/html", "https://www.youtube.com/watch?v=abc"));
}

#[tokio::test]
async fn many_addresses_newer_rules_and_ones_own_list() {
    let at = site(pages).await;
    let rules = rules();
    assert_eq!(bring(&rules, &format!("{at}/text\n{at}/newer\n{at}/gone.json")).await, (2, 1));
    rules.set_off("文本", true).unwrap();
    let kept = rules.export();
    rules.remove("").unwrap();
    assert_eq!(bring(&rules, &kept).await, (2, 0));
    assert_eq!(rules.list().iter().map(|r| (r.name.as_str(), r.off)).collect::<Vec<_>>(), [("文本", true), ("甲", false)]);
    // It still knows where each came from.
    assert_eq!(rules.refresh().await.unwrap(), 2);
}

fn maccms_pages(path: &str, got: &str) -> Option<String> {
    let low = got.to_lowercase();
    let host = low.lines().find_map(|l| l.strip_prefix("host: ")).unwrap_or_default().to_string();
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    Some(match route {
        "/api.php/provide/vod" | "/api.php/provide/vod/" => {
            if query.contains("ids=42") {
                format!(
                    r#"{{"code":1,"list":[{{"vod_id":42,"vod_name":"进击的巨人","vod_pic":"http://{host}/c.jpg","vod_play_from":"webline$$$m3u8line","vod_play_url":"第1集$http://{host}/web/1#第2集$http://{host}/web/2$$$第1集$http://{host}/hls/1.m3u8#第2集$http://{host}/hls/2.m3u8"}}]}}"#
                )
            } else if query.contains("wd=") {
                format!(r#"{{"code":1,"list":[{{"vod_id":42,"vod_name":"进击的巨人","vod_pic":"http://{host}/c.jpg"}}]}}"#)
            } else {
                r#"{"code":1,"total":1,"class":[{"type_id":4,"type_name":"动漫"}],"list":[{"vod_id":42,"vod_name":"进击的巨人"}]}"#.into()
            }
        }
        "/api.php/provide/vod/at/xml" | "/api.php/provide/vod/at/xml/" => {
            if query.contains("ids=99") {
                format!(
                    r#"<?xml version="1.0" encoding="utf-8"?><rss version="5.1"><list page="1"><video><id>99</id><name><![CDATA[葬送的芙莉莲]]></name><pic>http://{host}/f.jpg</pic><dl><dd flag="web"><![CDATA[第01话$http://{host}/web/1]]></dd><dd flag="direct"><![CDATA[第01话$http://{host}/hls/1.m3u8#第02话$http://{host}/hls/2.m3u8]]></dd></dl></video></list></rss>"#
                )
            } else if query.contains("wd=") {
                format!(
                    r#"<?xml version="1.0" encoding="utf-8"?><rss version="5.1"><list page="1"><video><id>99</id><name><![CDATA[葬送的芙莉莲]]></name><pic>http://{host}/f.jpg</pic></video></list></rss>"#
                )
            } else {
                r#"<?xml version="1.0" encoding="utf-8"?><rss version="5.1"><class><ty id="4">动漫</ty></class><list page="1"><video><id>99</id><name><![CDATA[葬送的芙莉莲]]></name></video></list></rss>"#.into()
            }
        }
        "/hls/1.m3u8" | "/hls/2.m3u8" => "#EXTM3U\n#EXT-X-VERSION:3\n".into(),
        "/web/1" => "<html><body>player</body></html>".into(),
        _ => return None,
    })
}

#[tokio::test]
async fn maccms_json_and_xml_probe_search_episodes_and_bulk_import() {
    let at = site(maccms_pages).await;
    let rules = rules();

    // 1. Bare JSON MacCMS URL auto-probe
    let json_api = format!("{at}/api.php/provide/vod/?ac=list&pg=1");
    assert_eq!(bring(&rules, &json_api).await, (1, 0));
    assert_eq!(rules.list()[0].format, Format::MacCms);
    let found = find(&rules, "巨人").await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "进击的巨人");
    let eps = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(eps.len(), 2);
    // Direct .m3u8 line must be prioritized first over web line.
    assert!(eps[0].id.lines().next().unwrap().ends_with("/hls/1.m3u8"));
    let stream = play(&rules, &found[0].id, &eps[0].id).await.unwrap();
    assert_eq!(stream.urls, [format!("{at}/hls/1.m3u8")]);
    rules.remove("").unwrap();

    // 2. Bare XML MacCMS URL auto-probe
    let xml_api = format!("{at}/api.php/provide/vod/at/xml/");
    assert_eq!(bring(&rules, &xml_api).await, (1, 0));
    assert_eq!(rules.list()[0].format, Format::MacCms);
    let found = find(&rules, "芙莉莲").await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "葬送的芙莉莲");
    let eps = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(eps.len(), 2);
    assert!(eps[0].id.lines().next().unwrap().ends_with("/hls/1.m3u8"));
    let stream = play(&rules, &found[0].id, &eps[0].id).await.unwrap();
    assert_eq!(stream.urls, [format!("{at}/hls/1.m3u8")]);
    rules.remove("").unwrap();

    // 3. Bulk TVBox sites & LibreTV api_site import
    let tvbox = json!({
        "sites": [
            { "name": "TV站JSON", "api": format!("{at}/api.php/provide/vod/"), "type": 1 },
            { "name": "TV站XML", "api": format!("{at}/api.php/provide/vod/at/xml/"), "type": 0 },
            { "name": "爬虫JAR", "api": "csp_XBPQ", "type": 3 }
        ]
    });
    assert_eq!(bring(&rules, &tvbox.to_string()).await, (2, 1));
    rules.remove("").unwrap();

    let libretv = json!({
        "api_site": {
            "a": { "name": "自由站", "api": format!("{at}/api.php/provide/vod/") },
            "b": { "name": "坏站", "api": "not-a-url" }
        }
    });
    assert_eq!(bring(&rules, &libretv.to_string()).await, (1, 1));
}

fn custom_pages(path: &str, got: &str) -> Option<String> {
    let low = got.to_lowercase();
    let host = low.lines().find_map(|l| l.strip_prefix("host: ")).unwrap_or_default().to_string();
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    Some(match route {
        "/search" => r#"<div class="list"><article class="card"><a href="/show/101"><img data-src="/img/101.jpg"><span class="t">孤独摇滚</span></a></article></div>"#.into(),
        "/show/101" => r#"<div class="playlist"><a href="/watch/101-1">第1话</a><a href="/watch/101-2">第2话</a></div><div class="playlist"><a href="/watch/101-1-b">第1话</a></div>"#.into(),
        "/watch/101-1" => format!(r#"<script>window.__PLAY__ = {{"stream":"http://{host}/media/101-1.m3u8"}};</script>"#),
        "/media/101-1.m3u8" if low.contains("referer: https://custom.example/") => "#EXTM3U\n".into(),
        "/api/s" if query.contains("q=") => r#"{"data":{"items":[{"id":"k7","name":"药屋少女的呢喃","cover":"/p.jpg"}]}}"#.into(),
        "/api/ep/k7" => r#"{"lines":[{"eps":[{"ep_id":"e1","title":"第1集"},{"ep_id":"e2","title":"第2集"}]}]}"#.into(),
        "/api/play" if query.contains("id=e1") => format!(r#"{{"play":{{"src":"http://{host}/media/k7.mp4"}}}}"#),
        "/media/k7.mp4" if low.contains("x-token: secret") => "video-bytes".into(),
        _ => return None,
    })
}

#[tokio::test]
async fn custom_rule_html_css_xpath_regex_and_json_api() {
    let at = site(custom_pages).await;
    let rules = rules();

    // 1. HTML Custom Rule with CSS selectors + regex play extractor + custom Referer
    let html_rule = json!({
        "fluxplay": "rule",
        "name": "自定HTML",
        "baseUrl": at,
        "search": {
            "request": "/search?wd={keyword}",
            "list": "css:.card",
            "title": "css:.t@text",
            "url": "css:a@href",
            "cover": "css:img@data-src"
        },
        "episodes": {
            "lines": "css:.playlist",
            "items": "css:a",
            "title": "@text",
            "url": "@href"
        },
        "play": {
            "url": r#"regex:"stream":"(?<v>https?://[^"]+\.m3u8)""#,
            "headers": { "Referer": "https://custom.example/" }
        }
    });
    assert_eq!(bring(&rules, &html_rule.to_string()).await, (1, 0));
    assert_eq!(rules.list()[0].format, Format::Custom);
    let found = find(&rules, "孤独").await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "孤独摇滚");
    assert_eq!(found[0].cover_url, format!("{at}/img/101.jpg"));
    let eps = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(eps.len(), 2);
    let stream = play(&rules, &found[0].id, &eps[0].id).await.unwrap();
    assert_eq!(stream.urls, [format!("{at}/media/101-1.m3u8")]);
    assert_eq!(stream.headers["Referer"], "https://custom.example/");
    rules.remove("").unwrap();

    // 2. HTML Custom Rule with XPath selectors
    let xpath_rule = json!({
        "fluxplay": "rule",
        "name": "自定XPath",
        "baseUrl": at,
        "search": {
            "request": "/search?wd={keyword}",
            "list": "xpath://article[@class='card']",
            "title": "xpath:.//span",
            "url": "xpath:.//a/@href"
        },
        "episodes": {
            "lines": "xpath://div[@class='playlist']",
            "items": "xpath:.//a",
            "title": "xpath:.",
            "url": "xpath:./@href"
        }
    });
    assert_eq!(bring(&rules, &xpath_rule.to_string()).await, (1, 0));
    let found = find(&rules, "孤独").await;
    assert_eq!(found[0].title, "孤独摇滚");
    let eps = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(eps.len(), 2);
    rules.remove("").unwrap();

    // 3. JSON API Custom Rule with secondary play request + custom headers
    let json_rule = json!({
        "fluxplay": "rule",
        "name": "自定API",
        "baseUrl": at,
        "search": {
            "request": { "url": "/api/s", "query": { "q": "{keyword}" } },
            "list": "json:$.data.items[*]",
            "title": "json:$.name",
            "url": "json:$.id",
            "cover": "json:$.cover"
        },
        "episodes": {
            "request": { "url": "/api/ep/{url}" },
            "lines": "json:$.lines[*]",
            "items": "json:$.eps[*]",
            "title": "json:$.title",
            "url": "json:$.ep_id"
        },
        "play": {
            "request": { "url": "/api/play", "query": { "id": "{url}" } },
            "url": "json:$.play.src",
            "headers": { "X-Token": "secret" }
        }
    });
    assert_eq!(bring(&rules, &json_rule.to_string()).await, (1, 0));
    let found = find(&rules, "药屋").await;
    assert_eq!(found[0].title, "药屋少女的呢喃");
    let eps = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(eps.len(), 2);
    let stream = play(&rules, &found[0].id, &eps[0].id).await.unwrap();
    assert_eq!(stream.urls, [format!("{at}/media/k7.mp4")]);
    assert_eq!(stream.headers["X-Token"], "secret");
    rules.remove("").unwrap();

    // 4. Invalid custom rule (missing search.list) is skipped
    let bad = json!([{ "fluxplay": "rule", "name": "坏规则", "search": { "request": "/s" } }, html_rule]);
    assert_eq!(bring(&rules, &bad.to_string()).await, (1, 1));
}

fn rss_pages(path: &str, _got: &str) -> Option<String> {
    let (route, _) = path.split_once('?').unwrap_or((path, ""));
    Some(match route {
        "/mikan/rss" => r#"<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:nyaa="https://nyaa.si/xmlns/nyaa">
  <channel>
    <title>Mikan Project - 番剧订阅</title>
    <item>
      <title>[字幕组A] 葬送的芙莉莲 [01][720P][繁日]</title>
      <enclosure url="magnet:?xt=urn:btih:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" type="application/x-bittorrent" />
    </item>
    <item>
      <title>[字幕组B] 葬送的芙莉莲 [01][1080P][简日][MP4]</title>
      <nyaa:infoHash>bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb</nyaa:infoHash>
    </item>
    <item>
      <title>[字幕组B] 葬送的芙莉莲 - 02 [1080P][CHS]</title>
      <enclosure url="https://mikan.example/ep2.torrent" type="application/x-bittorrent" />
    </item>
  </channel>
</rss>"#.into(),
        _ => return None,
    })
}

#[tokio::test]
async fn rss_magnet_probe_search_episodes_and_stremio_bt() {
    let at = site(rss_pages).await;
    let rules = rules();

    // 1. Bare RSS URL auto-probe
    let rss_url = format!("{at}/mikan/rss?searchstr={{keyword}}");
    assert_eq!(bring(&rules, &rss_url).await, (1, 0));
    assert_eq!(rules.list()[0].format, Format::Rss);
    assert_eq!(rules.list()[0].name, "Mikan Project - 番剧订阅");

    // 2. Search & episodes grouped by episode number, 1080P+CHS prioritized over 720P
    let found = find(&rules, "芙莉莲").await;
    assert_eq!(found.len(), 1);
    let eps = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(eps.len(), 2);
    assert_eq!(eps[0].index, 1);
    assert!(eps[0].id.lines().next().unwrap().contains("btih:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    let src1 = play(&rules, &found[0].id, &eps[0].id).await.unwrap();
    assert_eq!(src1.mime_type, "application/x-bittorrent");
    assert!(src1.urls[0].starts_with("magnet:?xt=urn:btih:bbbb"));

    let src2 = play(&rules, &found[0].id, &eps[1].id).await.unwrap();
    assert_eq!(src2.mime_type, "application/x-bittorrent");
    assert_eq!(src2.urls[0], "https://mikan.example/ep2.torrent");
}

fn js_pages(path: &str, got: &str) -> Option<String> {
    let low = got.to_lowercase();
    let host = low.lines().find_map(|l| l.strip_prefix("host: ")).unwrap_or_default().to_string();
    let (route, _) = path.split_once('?').unwrap_or((path, ""));
    Some(match route {
        "/miru/search" => r#"<div class="item"><a href="/miru/detail/1"><span>电锯人</span></a></div>"#.into(),
        "/miru/detail/1" => r#"{"eps":[{"name":"第1话","url":"/miru/watch/1"}]}"#.into(),
        "/miru/watch/1" => format!(r#"{{"url":"http://{host}/miru/1.m3u8"}}"#),
        "/miru/1.m3u8" if low.contains("referer: https://miru.example/") => "#EXTM3U\n".into(),
        "/sora/manifest.json" => format!(r#"{{"sourceName":"Sora番剧","baseUrl":"http://{host}","scriptUrl":"http://{host}/sora/mod.js"}}"#),
        "/sora/mod.js" => format!(r#"
async function searchResults(keyword) {{
  const res = await fetchv2("http://{host}/sora/search?q=" + encodeURIComponent(keyword));
  const data = await res.json();
  return JSON.stringify(data.list.map(x => ({{ title: x.n, href: x.u, image: "" }})));
}}
async function extractEpisodes(url) {{
  const res = await fetchv2(url);
  const data = await res.json();
  return JSON.stringify(data.eps.map((e, i) => ({{ number: i + 1, href: e.u }})));
}}
async function extractStreamUrl(url) {{
  const res = await fetchv2(url);
  const data = await res.json();
  return JSON.stringify({{ stream: data.m3u8, headers: {{ "X-Sora": "ok" }} }});
}}
"#),
        "/sora/search" => format!(r#"{{"list":[{{"n":"间谍过家家","u":"http://{host}/sora/ep/5"}}]}}"#),
        "/sora/ep/5" => format!(r#"{{"eps":[{{"u":"http://{host}/sora/play/5-1"}}]}}"#),
        "/sora/play/5-1" => format!(r#"{{"m3u8":"http://{host}/sora/5-1.m3u8"}}"#),
        "/sora/5-1.m3u8" if low.contains("x-sora: ok") => "#EXTM3U\n".into(),
        _ => return None,
    })
}

#[tokio::test]
async fn js_sandbox_runs_miru_and_sora_extensions_end_to_end() {
    let at = site(js_pages).await;
    let rules = rules();
    let_scripts_ask(&rules, &at);

    // 1. Pasted Miru extension script using Extension.request + querySelectorAll + watch headers
    let miru_script = format!(r#"
// ==MiruExtension==
// @name         Miru测试源
// @version      v0.0.1
// @type         bangumi
// @webSite      {at}
// ==/MiruExtension==

export default class extends Extension {{
  async search(kw, page) {{
    const html = await this.request("/miru/search?q=" + encodeURIComponent(kw));
    const items = this.querySelectorAll(html, ".item a");
    return items.map(a => ({{ title: a.text, url: a.getAttributeText("href"), cover: "" }}));
  }}
  async detail(url) {{
    const data = await this.request(url);
    return {{ episodes: [{{ title: "主线", urls: data.eps }}] }};
  }}
  async watch(url) {{
    const data = await this.request(url);
    return {{ url: data.url, headers: {{ Referer: "https://miru.example/" }} }};
  }}
}}
"#);
    assert_eq!(bring(&rules, &miru_script).await, (1, 0));
    assert_eq!(rules.list()[0].format, Format::Js);
    assert_eq!(rules.list()[0].name, "Miru测试源");
    let found = find(&rules, "电锯人").await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "电锯人");
    let eps = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(eps.len(), 1);
    let stream = play(&rules, &found[0].id, &eps[0].id).await.unwrap();
    assert_eq!(stream.urls, [format!("{at}/miru/1.m3u8")]);
    assert_eq!(stream.headers["Referer"], "https://miru.example/");
    rules.remove("").unwrap();

    // 2. Remote Sora manifest JSON with scriptUrl using fetchv2
    let manifest_url = format!("{at}/sora/manifest.json");
    assert_eq!(bring(&rules, &manifest_url).await, (1, 0));
    assert_eq!(rules.list()[0].format, Format::Js);
    assert_eq!(rules.list()[0].name, "Sora番剧");
    let found = find(&rules, "间谍").await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "间谍过家家");
    let eps = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(eps.len(), 1);
    let stream = play(&rules, &found[0].id, &eps[0].id).await.unwrap();
    assert_eq!(stream.urls, [format!("{at}/sora/5-1.m3u8")]);
    assert_eq!(stream.headers["X-Sora"], "ok");
}

#[tokio::test]
async fn rule_debugger_extracts_css_xpath_json_and_regex() {
    let at = site(custom_pages).await;
    let rules = rules();

    let css_hits = rules.debug_extract(&format!("{at}/search"), "css:.t@text").await.unwrap();
    assert_eq!(css_hits, ["孤独摇滚"]);

    let xp_hits = rules.debug_extract(&format!("{at}/search"), "xpath://article//a/@href").await.unwrap();
    assert_eq!(xp_hits, ["/show/101"]);

    let json_hits = rules.debug_extract(&format!("{at}/api/s?q=1"), "json:$.data.items[*].name").await.unwrap();
    assert_eq!(json_hits, ["药屋少女的呢喃"]);

    let rx_hits = rules
        .debug_extract(&format!("{at}/watch/101-1"), r#"regex:"stream":"(?<v>https?://[^"]+\.m3u8)""#)
        .await
        .unwrap();
    assert_eq!(rx_hits.len(), 1);
    assert!(rx_hits[0].ends_with("/media/101-1.m3u8"));
}

/// Scripts reach no server of this computer, but for the one a test names.
fn let_scripts_ask(rules: &Rules, at: &str) {
    rules.scripts.allow_for_test(at.trim_start_matches("http://").parse().unwrap());
}

fn sora(search: &str) -> String {
    format!("async function searchResults(k) {{ {search} }}\nasync function extractEpisodes(u) {{ return []; }}")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_without_end_is_stopped() {
    let rules = rules();
    for (name, body) in [
        ("loop", "while (true) {}"),
        ("jobs", "const again = () => Promise.resolve().then(again); await again();"),
        ("failing", "const again = () => { queueMicrotask(again); throw new Error('x'); }; again();"),
        ("regex", "/(a+)+$/.test('a'.repeat(40) + 'b'); while (true) {}"),
        ("caught", "while (true) { try { while (true) {} } catch (e) {} }"),
    ] {
        let rule = js::from_script(&sora(body), "", name, "").unwrap();
        let start = std::time::Instant::now();
        // More than may run at once: were one not stopped, the last would never have a turn.
        let all = join_all((0..14).map(|_| js::run_for(rules.scripts.clone(), &rule, "searchResults('x')", Duration::from_millis(300)))).await;
        // The endless jobs may fill their memory before their time is over: that ends them as well.
        let stopped = |r: &FluxResult<serde_json::Value>| match r {
            Err(FluxError::NetworkTimeout(_)) => true,
            Err(FluxError::ParseError(why)) => name == "jobs" && why.contains("内存用完了"),
            _ => false,
        };
        assert!(all.iter().all(stopped), "{name}: {all:?}");
        assert!(start.elapsed() < Duration::from_secs(12), "{name} took {:?}", start.elapsed());
    }
    let rule = js::from_script(&sora("return 'x'.repeat(10)"), "", "good", "").unwrap();
    assert_eq!(js::run_for(rules.scripts.clone(), &rule, "searchResults('x')", Duration::from_secs(5)).await.unwrap(), "xxxxxxxxxx");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_reaches_neither_this_computer_nor_its_network() {
    static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let at = site(|path, _| {
        ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        (path == "/secret").then(|| "secret".to_string())
    })
    .await;
    let port = at.rsplit(':').next().unwrap().to_string();
    let rules = rules();
    for host in ["127.0.0.1", "localhost", "[::1]", "0.0.0.0", "2130706433", "192.168.0.1", "169.254.169.254"] {
        for method in ["GET", "POST"] {
            let body = format!("const r = await fetch('http://{host}:{port}/secret', {{ method: '{method}', body: '{{}}' }}); return [r.status, await r.text()];");
            let rule = js::from_script(&sora(&body), "", "x", "").unwrap();
            let got = js::run_for(rules.scripts.clone(), &rule, "searchResults('x')", Duration::from_secs(5)).await.unwrap();
            assert_eq!(got, json!([0, ""]), "{method} {host}");
        }
    }
    // Nor does what it names as a video.
    let script = format!("async function searchResults(k) {{ return []; }}\nasync function extractEpisodes(u) {{ return []; }}\nasync function extractStreamUrl(u) {{ return '{at}/secret'; }}");
    rules.preview(&script).await.unwrap();
    rules.add(&["JS 扩展".to_string()]).unwrap();
    let item = format!("{RULE}{}:x", escape("JS 扩展"));
    assert!(play(&rules, &item, "jsplay:x").await.is_err());
    assert_eq!(ASKED.load(std::sync::atomic::Ordering::Relaxed), 0);

    // With leave it gets there, but not without end.
    let_scripts_ask(&rules, &at);
    let body = format!("let n = 0; for (let i = 0; i < 90; i++) {{ const r = await fetch('{at}/secret'); if (r.ok) n++; }} return n;");
    let rule = js::from_script(&sora(&body), "", "x", "").unwrap();
    assert_eq!(js::run_for(rules.scripts.clone(), &rule, "searchResults('x')", Duration::from_secs(14)).await.unwrap(), 40);
}

#[tokio::test]
async fn all_that_is_exported_can_be_read_again() {
    let at = site(kept_pages).await;
    let from = rules();
    let miru = "// ==MiruExtension==\n// @name 甲扩展\n// @type bangumi\n// ==/MiruExtension==\nexport default class extends Extension {}";
    for what in [
        sora("return []"),
        miru.to_string(),
        json!({ "format": "js", "name": "乙扩展", "script": sora("return 1") }).to_string(),
        json!({ "format": "rss", "name": "丙", "url": format!("{at}/rss") }).to_string(),
        json!({ "format": "alist", "name": "丁", "url": at, "token": "t" }).to_string(),
        json!({ "name": "戊", "api": format!("{at}/api.php") }).to_string(),
        kazumi(&at, "己", json!({})),
    ] {
        assert_eq!(bring(&from, &what).await, (1, 0), "{what}");
    }
    from.set_off("丙", true).unwrap();
    let to = rules();
    assert_eq!(bring(&to, &from.export()).await, (7, 0));
    assert_eq!(serde_json::from_str::<Value>(&to.export()).unwrap(), serde_json::from_str::<Value>(&from.export()).unwrap());
    // Written for people to read, as the app saves it, and as a list alone.
    let pretty = serde_json::to_string_pretty(&serde_json::from_str::<Value>(&from.export()).unwrap()).unwrap();
    assert_eq!(bring(&rules(), &pretty).await, (7, 0));
}

fn kept_pages(_: &str, _: &str) -> Option<String> {
    None
}

#[tokio::test]
async fn a_feed_that_answers_with_all_it_has_is_looked_through() {
    let at = site(rss_pages).await;
    let rules = rules();
    // It takes no words.
    bring(&rules, &json!({ "format": "rss", "name": "全部", "url": format!("{at}/mikan/rss") }).to_string()).await;
    assert_eq!(find(&rules, "葬送的芙莉莲 第二季").await.len(), 1);
    assert!(find(&rules, "海贼王").await.is_empty());
    assert!(find(&rules, "第二季").await.is_empty());
}

fn addon_pages(path: &str, _: &str) -> Option<String> {
    Some(match path {
        "/manifest.json" => r#"{"id":"a","name":"合集","resources":["stream"],"types":["series"],"idPrefixes":["tt"],"catalogs":[]}"#.into(),
        "/stream/series/tt1%3A1%3A5.json" => r#"{"streams":[{"infoHash":"cccccccccccccccccccccccccccccccccccccccc","fileIdx":4,"sources":["tracker:udp://t.example:1"]}]}"#.into(),
        _ => return None,
    })
}

#[tokio::test]
async fn an_addon_names_the_file_of_an_episode() {
    let at = site(addon_pages).await;
    let rules = rules();
    assert_eq!(bring(&rules, &format!("{at}/manifest.json")).await, (1, 0));
    let found = play(&rules, &format!("{RULE}{}:series/tt1#1", escape("合集")), "tt1:1:5").await.unwrap();
    assert!(found.urls[0].contains("btih:cccc") && found.urls[0].ends_with("&so=4"), "{}", found.urls[0]);
}

static SERVICE: Mutex<Vec<String>> = Mutex::new(vec![]);
fn service_pages(path: &str, got: &str) -> Option<String> {
    let host = got.to_lowercase().lines().find_map(|l| l.strip_prefix("host: ").map(str::to_string)).unwrap_or_default();
    let body = got.rsplit("\r\n\r\n").next().unwrap_or_default();
    SERVICE.lock().unwrap().push(format!("{} {path} {body}", got.split(' ').next().unwrap_or_default()));
    let files = |id: &str, name: &str, size: &str| {
        let of = |n: u32, f: &str, s: u32| format!(r#"{{"{id}":{n},"{name}":"{f}","{size}":{s}}}"#);
        [of(1, "/a/E01.mkv", 900), of(2, "/a/E02.mkv", 800), of(3, "/a/x.zip", 9000)].join(",")
    };
    Some(match path.split('?').next()? {
        "/rd/torrents/addMagnet" if got.contains("Bearer good") => r#"{"id":"R1"}"#.into(),
        "/rd/torrents/addMagnet" => "!401".into(),
        "/rd/torrents/info/R1" => {
            let link = if SERVICE.lock().unwrap().iter().any(|l| l.contains("selectFiles") && l.contains("files=2")) { r#""http://rd.example/2""# } else { "" };
            format!(r#"{{"files":[{}],"links":[{link}]}}"#, files("id", "path", "bytes"))
        }
        "/rd/torrents/selectFiles/R1" => "{}".into(),
        "/rd/unrestrict/link" => format!(r#"{{"download":"http://{host}/direct.mkv"}}"#),
        "/tb/torrents/createtorrent" => r#"{"data":{"torrent_id":7}}"#.into(),
        "/tb/torrents/mylist" => format!(r#"{{"data":{{"files":[{}]}}}}"#, files("id", "name", "size")),
        "/tb/torrents/requestdl" => format!(r#"{{"data":"http://{host}/tb.mkv?{}"}}"#, path.split("file_id=").nth(1)?),
        _ => return None,
    })
}

#[tokio::test]
async fn services_of_the_user_find_the_right_file_and_are_left_alone_by_checks() {
    let at = site(service_pages).await;
    let auth = Arc::new(LocalAuthStore::in_memory());
    let mut rules = Rules::new(Arc::new(NetworkRouter::new(None).unwrap()), auth.clone());
    rules.debrid = debrid::Services { real_debrid: format!("{at}/rd"), torbox: format!("{at}/tb") };
    bring(&rules, &json!({ "format": "rss", "name": "源", "url": "http://a.example/{keyword}" }).to_string()).await;
    let ask = |episode: &str| PlaybackRequest { item_id: format!("{RULE}{}:x", escape("源")), episode_id: Some(episode.to_string()), quality: None };
    let link = format!("magnet:?xt=urn:btih:{}", "d".repeat(40));
    let asked = || SERVICE.lock().unwrap().drain(..).collect::<Vec<_>>();

    // Without a service, and while it is only looked at, nothing is asked.
    assert_eq!(rules.playback(&ask(&link)).await.unwrap().mime_type, TORRENT);
    auth.set_setting("debrid_rd_token", "good").unwrap();
    assert_eq!(rules.look(&ask(&link)).await.unwrap().mime_type, TORRENT);
    assert!(asked().is_empty());

    let found = rules.playback(&ask(&format!("{link}&so=1"))).await.unwrap();
    assert_eq!(found.urls, [format!("{at}/direct.mkv")]);
    assert!(!asked().iter().any(|l| l.starts_with("DELETE")));

    // Not there yet: the largest is chosen, nothing comes, and the task goes again.
    assert_eq!(rules.playback(&ask(&link)).await.unwrap().mime_type, TORRENT);
    let all = asked();
    assert!(all.iter().any(|l| l.contains("selectFiles") && l.ends_with("files=1")), "{all:?}");
    assert!(all.iter().any(|l| l.starts_with("DELETE /rd/torrents/delete/R1")));

    // A torrent that is not there yet plays by itself, and says so; a refused token is told.
    let own = rules.playback(&ask(&link)).await.unwrap();
    assert!(own.mime_type == TORRENT && own.quality_label.contains("尚未缓存"), "{}", own.quality_label);
    auth.set_setting("debrid_rd_token", "old").unwrap();
    assert!(rules.playback(&ask(&link)).await.unwrap_err().to_string().contains("不认这个令牌"));
    auth.set_setting("debrid_rd_token", "").unwrap();
    auth.set_setting("debrid_tb_token", "secret-token").unwrap();
    assert_eq!(rules.playback(&ask(&format!("{link}&so=1"))).await.unwrap().urls, [format!("{at}/tb.mkv?2")]);
}

static DRIVE: Mutex<Vec<String>> = Mutex::new(vec![]);
fn drive_pages(path: &str, got: &str) -> Option<String> {
    DRIVE.lock().unwrap().push(path.to_string());
    let content = r#"{"code":200,"data":{"content":[{"name":"番 02.mkv","parent":"/a"},{"name":"番 01.mp4","parent":"/a"},{"name":"番 01.ass","parent":"/a"},{"name":"番","parent":"/","is_dir":true}]}}"#;
    Some(match path {
        "/api/fs/search" => content.into(),
        "/api/fs/get" if got.contains("/a/番 01.mp4") => r#"{"code":200,"data":{"raw_url":"http://drive.example/signed?x=1"}}"#.into(),
        "/api/fs/get" => r#"{"code":500,"message":"object not found"}"#.into(),
        _ => return None,
    })
}

#[tokio::test]
async fn files_on_a_drive_are_asked_for_when_they_play() {
    let at = site(drive_pages).await;
    let rules = rules();
    bring(&rules, &json!({ "format": "alist", "name": "盘", "url": at }).to_string()).await;
    let found = find(&rules, "番").await;
    let eps = rules.episodes(&found[0].id).await.unwrap();
    assert_eq!(eps.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["番 01.mp4", "番 02.mkv"]);
    assert!(!DRIVE.lock().unwrap().iter().any(|p| p.ends_with("/get")));
    assert_eq!(play(&rules, &found[0].id, &eps[0].id).await.unwrap().urls, ["http://drive.example/signed?x=1"]);
    assert!(play(&rules, &found[0].id, &eps[1].id).await.unwrap_err().to_string().contains("object not found"));
}

#[tokio::test(flavor = "multi_thread")]
async fn endless_scripts_leave_a_search_time_for_the_others() {
    let rules = rules();
    let endless = (0..6).map(|n| js::from_script(&sora("while (true) {}"), "", &format!("loop{n}"), "").unwrap());
    let good = js::from_script(&sora("return [{ title: 'x', href: 'http://a.example/1' }]"), "", "good", "").unwrap();
    rules.keep(endless.chain([good]).collect()).unwrap();
    let start = std::time::Instant::now();
    assert_eq!(find(&rules, "x").await.len(), 1);
    assert!(start.elapsed() < Duration::from_secs(12), "{:?}", start.elapsed());
}

#[test]
fn entities_of_feeds_and_collections_come_out_whole() {
    let feed = "<rss><channel><title>A &amp; B</title><item><title>Tom &amp; Jerry &#91;01&#93;</title><link>magnet:?xt=urn:btih:aa&amp;dn=x</link></item></channel></rss>";
    let all = rss::parse_rss_entries(feed).unwrap();
    assert_eq!((all[0].title.as_str(), all[0].magnet_or_torrent.as_str()), ("Tom & Jerry [01]", "magnet:?xt=urn:btih:aa&dn=x"));
    let list = "<rss><list><video><id>1</id><name>Tom &amp; Jerry</name><pic>http://a.example/?a=1&amp;b=2</pic><dl><dd>1$http://a.example/1.m3u8?a=1&amp;b=2</dd></dl></video></list></rss>";
    assert_eq!(maccms::parse_xml_search(list).unwrap(), [("Tom & Jerry".to_string(), "1".to_string(), "http://a.example/?a=1&b=2".to_string())]);
    assert_eq!(maccms::parse_xml_episodes(list).unwrap()[0][0].1, "http://a.example/1.m3u8?a=1&b=2");
}

#[tokio::test]
async fn rules_of_a_backup_join_those_in_use() {
    let rules = rules();
    let rule = |name: &str, token: &str| json!({ "format": "alist", "name": name, "url": "http://a.example", "token": token });
    bring(&rules, &rule("盘", "secret").to_string()).await;
    let other = self::rules();
    bring(&other, &json!([rule("盘", ""), rule("新", "")]).to_string()).await;
    // As the import of a backup leaves the settings.
    rules.auth.set_setting(SETTING, &other.auth.get_setting(SETTING).unwrap()).unwrap();
    rules.join_saved().unwrap();
    assert_eq!(rules.list().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["盘", "新"]);
    assert_eq!(rules.rule("盘").unwrap().get("/token"), "secret");
    assert!(rules.auth.get_setting(SETTING).unwrap().contains("secret"));
}
