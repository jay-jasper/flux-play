//! Asks a platform's real servers and prints what comes back:
//! `cargo run -p flux-providers --example live -- renren feed TV:美国:hot`.
//!
//! `feed [channel] [play]`, `search <words>`, `about <id>`, `play <id> [episode] [quality]`,
//! `filters [channel]`, `suggest [words]`, `related <id>`, `author <id>`, `replies <id>`; `FILTERS=key=option&…`
//! narrows a list. For `fanqie` and `ximalaya`: `list [category]`, `filters [category]`; for `huya`, `douyu`, `bilibili`, `douyin` also `rooms [category]`, `find <words>`, `room <id>`.

use std::sync::Arc;

use flux_auth::LocalAuthStore;
use flux_core::*;
use flux_net::NetworkRouter;
use flux_providers::ProviderRegistry;

fn show(page: &FeedPage) {
    for i in &page.items {
        println!("{} | {} | {} | {}s | {:?} {:?} | {}", i.id, i.title, i.author, i.duration_secs, i.episode_count, i.tags, i.cover_url);
    }
    println!("-- {} items, more: {} {:?}", page.items.len(), page.has_more, page.next_cursor.as_ref().map(String::len));
}

#[tokio::main]
async fn main() -> FluxResult<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).cloned().unwrap_or_default();
    let some = |i: usize| args.get(i).cloned().filter(|a| !a.is_empty());
    let registry = ProviderRegistry::new(Arc::new(NetworkRouter::new(None)?), Arc::new(LocalAuthStore::in_memory()));
    if arg(0) == "places" {
        println!("{:#?}", registry.places().of(&arg(1)).await?);
        return Ok(());
    }
    if arg(0) == "rules" {
        // rules <address> <words>
        let tv = registry.mytv();
        let rules = tv.rules();
        let found = rules.preview(&arg(1)).await?;
        println!("{:?}", found);
        rules.add(&found.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>())?;
        for item in rules.search(&arg(2)).await.into_iter().flatten().flatten().take(4) {
            let episodes = rules.episodes(&item.id).await;
            println!("{} | {} | {:?}", item.id, item.title, episodes.as_ref().map(|e| e.iter().take(2).map(|e| e.title.clone()).collect::<Vec<_>>()));
            let first = episodes.ok().and_then(|e| e.first().map(|e| e.id.clone()));
            let play = rules.playback(&PlaybackRequest { item_id: item.id.clone(), episode_id: first, quality: None }).await;
            println!("  {:?}", play.map(|p| (p.mime_type, p.urls, p.subtitles.len())));
        }
        for r in rules.list() {
            println!("{:?}", rules.check(&r.name, &arg(2)).await);
        }
        return Ok(());
    }
    if arg(0) == "server" {
        println!("{:?}", registry.mytv().server().connect(&arg(1), &arg(2), &arg(3)).await?);
        let page = registry.mytv().server().feed(&Default::default(), None).await?;
        println!("{:#?}", registry.mytv().server().filters().await?);
        for i in &page.items {
            println!("{} {} {} {:?}", i.id, i.title, i.author, i.tags);
            let episodes = registry.mytv().server().episodes(&i.id).await?;
            let req = PlaybackRequest { item_id: i.id.clone(), episode_id: None, quality: None };
            let play = registry.mytv().server().playback(&req).await?;
            println!("   {} episodes; {} {} {} subtitles", episodes.len(), play.quality_label, play.mime_type, play.subtitles.len());
        }
        println!("{:#?}", registry.mytv().server().search("pioneer").await?.len());
        return Ok(());
    }
    let filters: Filters =
        std::env::var("FILTERS").iter().flat_map(|f| f.split('&')).filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let tell = |groups: Vec<FilterGroup>| {
        for g in groups {
            println!("{} {}: {}", g.key, g.name, g.options.iter().map(|o| format!("{}={}", o.id, o.name)).collect::<Vec<_>>().join(" "));
        }
    };
    if arg(0) == "fanqie" {
        let reader = registry.reader();
        if arg(1) == "filters" {
            tell(reader.list_filters(&arg(2)).await?);
        } else {
            for b in reader.fetch_discover(some(2), &filters, 1).await? {
                println!("{} | {} | {} | {} | {} | {}", b.id, b.title, b.author, b.word_count, b.status, b.cover_url);
            }
        }
        return Ok(());
    }
    if let "ximalaya" | "podcast" = arg(0).as_str() {
        let audio = registry.audio(&arg(0));
        match arg(1).as_str() {
            "tracks" => {
                let all = audio.list_tracks(&arg(2), 1).await?;
                println!("{} {:#?}", all.len(), all.first());
                println!("{:?}", audio.resolve_audio_stream(&all[0].id).await?);
            }
            "filters" => {
                println!("{:?}", audio.list_categories().await?.iter().map(|c| format!("{}={}", c.id, c.name)).collect::<Vec<_>>());
                tell(audio.list_filters(&arg(2)).await?);
            }
            "suggest" => println!("{:?}", audio.suggest(&arg(2)).await?),
            how => {
                for page in 1..=2 {
                    let found = match how {
                        "search" => audio.search_albums(&arg(2), &filters, page).await?,
                        "author" => audio.fetch_author(&arg(2), page).await?,
                        _ => audio.fetch_discover(some(2), &filters, page).await?,
                    };
                    for a in &found {
                        println!("{} | {} | {} {} | {} | {} | {} | {}", a.id, a.title, a.author, a.author_id, a.track_count, a.play_count, a.is_paid, a.cover_url);
                    }
                    println!("-- {}", found.len());
                }
            }
        }
        return Ok(());
    }
    if let "rooms" | "room" | "find" | "chat" = arg(1).as_str() {
        let sub = LiveSubPlatform::parse(&arg(0)).expect("live platform");
        let live = registry.live();
        if arg(1) == "chat" {
            let id = live.chat_open(sub, &arg(2)).await?;
            for _ in 0..8 {
                let batch = live.chat_next(id).await?;
                println!("{:?} {:?}", batch.state, batch.items.iter().map(|d| (d.sender.as_deref().unwrap_or(""), d.text.as_str(), d.color_rgb)).take(3).collect::<Vec<_>>());
            }
        } else if arg(1) == "find" {
            for r in live.search_rooms(sub, &arg(2), 1).await? {
                println!("{} | {} | {} | {} | {} | {}", r.room_id, r.title, r.streamer, r.viewer_count, r.category, r.cover_url);
            }
        } else if arg(1) == "room" {
            println!("{:#?}", live.resolve_live_stream(sub, &arg(2), &arg(3)).await?);
        } else {
            tell(live.list_filters(sub, &arg(2)).await?);
            println!("{:?}", live.list_categories(sub).await?.iter().map(|c| format!("{}={}", c.id, c.name)).collect::<Vec<_>>());
            for page in 1..=2 {
                for r in live.fetch_rooms(sub, some(2), &filters, page).await? {
                    println!("{} | {} | {} | {} | {} | {}", r.room_id, r.title, r.streamer, r.viewer_count, r.category, r.cover_url);
                }
            }
        }
        return Ok(());
    }
    let media = registry.media(PlatformId::parse(&arg(0)).expect("platform")).expect("media platform");
    match arg(1).as_str() {
        "feed" | "search" => {
            let mut cursor = None;
            for _ in 0..2 {
                let page = if arg(1) == "feed" {
                    media.fetch_feed(FeedRequest { cursor, channel: some(2), filters: filters.clone(), count: 20 }).await?
                } else {
                    media.search(SearchRequest { query: arg(2), cursor, filters: filters.clone(), count: 20 }).await?
                };
                show(&page);
                if let Some(first) = page.items.first().filter(|_| some(3).as_deref() == Some("play")) {
                    let req = PlaybackRequest { item_id: first.id.clone(), ..Default::default() };
                    let source = media.resolve_playback(req).await?;
                    let router = NetworkRouter::new(None)?;
                    let time = std::time::Duration::from_secs(20);
                    let url = source.tracks.first().map_or(&source.urls[0], |t| &t.urls[0]);
                    let got = router.get_bytes_range(source.route_policy, url, 0, Some(999), &source.headers, time).await?;
                    println!("{source:#?}\n-> {} with {} bytes", got.status, got.body.len());
                    return Ok(());
                }
                cursor = page.next_cursor;
                if cursor.is_none() {
                    break;
                }
            }
        }
        "filters" => {
            tell(media.list_filters(&arg(2)).await?);
        }
        "suggest" => println!("{:?}", media.suggest(&arg(2)).await?),
        "related" | "author" => {
            let mut cursor = None;
            for _ in 0..2 {
                let page = if arg(1) == "related" { media.fetch_related(&arg(2), cursor).await? } else { media.fetch_author(&arg(2), cursor).await? };
                show(&page);
                cursor = page.next_cursor;
                if cursor.is_none() {
                    break;
                }
            }
        }
        "replies" => {
            let all = media.fetch_comments(&arg(2), None).await?;
            let with = all.items.iter().find(|c| c.reply_count > 0);
            println!("{with:#?}");
            if let Some((c, cursor)) = with.and_then(|c| Some((c, c.reply_cursor.clone()?))) {
                let got = media.fetch_replies(&arg(2), &c.id, &cursor).await?;
                println!("{} {:?} {:#?}", got.items.len(), got.next_cursor, got.items.first());
            }
        }
        "about" => {
            println!("{:#?}", media.get_detail(&arg(2)).await);
            println!("{:#?}", media.list_episodes(&arg(2)).await.map(|e| (e.len(), e.first().cloned(), e.last().cloned())));
            println!("{:#?}", media.fetch_comments(&arg(2), None).await.map(|c| (c.items.len(), c.has_more, c.items.first().cloned())));
            println!("{:#?}", media.fetch_danmaku(&arg(2)).await.map(|d| (d.len(), d.first().cloned())));
        }
        _ => {
            let req = PlaybackRequest { item_id: arg(2), episode_id: some(3), quality: some(4) };
            println!("{:#?}", media.resolve_playback(req).await?);
        }
    }
    Ok(())
}
