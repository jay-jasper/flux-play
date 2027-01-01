//! The vocabulary cards and the study log. There is one copy of them, changed card by card, for the
//! desktop, the phone and the cloud: whoever changes one card leaves the others as they are.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use flux_auth::LocalAuthStore;
use flux_core::{FluxError, FluxResult};
use serde_json::{Value, json};

const CARDS: &str = "study_cards_v1";
/// When cards were deleted, by their id: a copy from elsewhere must not bring them back.
const GONE: &str = "study_deleted_v1";
const LOG: &str = "study_log_v1";
/// Where the interface kept a second copy before.
const OLD_CARDS: &str = "ui_study_cards_v1";
const OLD_LOG: &str = "ui_study_log_v1";
/// Lists of the interface a backup adds to instead of replacing: arrays of `{ id }`.
const LISTS: [&str; 2] = ["ui_custom_playlists_v1", "ui_waifu_wallpapers_fav_v1"];
/// Notes on videos: an object of arrays.
const NOTES: &str = "ui_personal_danmaku_notes_v1";

const DAY_MS: u64 = 86_400_000;
const AGAIN_MS: u64 = 10 * 60_000;

static LOCK: Mutex<()> = Mutex::new(());
static VERSION: AtomicU64 = AtomicU64::new(1);

fn alone() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Changes with every change of the cards or the log, whoever made it.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A setting the interface saved (it puts `ui_` before its names).
pub fn ui_setting(auth: &LocalAuthStore, key: &str) -> String {
    auth.get_setting(&format!("ui_{key}")).or_else(|| auth.get_setting(key)).unwrap_or_default()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub cards: Vec<Value>,
    pub gone: BTreeMap<String, u64>,
    pub log: Value,
}

fn unreadable(what: &str) -> FluxError {
    FluxError::ParseError(format!("{what}读不出来，没有改动它"))
}

fn number(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(|n| n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64))).unwrap_or(0)
}

fn id_of(card: &Value) -> &str {
    card.get("id").and_then(Value::as_str).unwrap_or_default()
}

/// When a card last changed. Older cards do not say: their last review follows from what it led to.
fn changed_at(card: &Value) -> u64 {
    let told = number(card, "updatedAt");
    if told > 0 {
        return told;
    }
    let (made, due, days) = (number(card, "createdAt"), number(card, "dueAt"), number(card, "intervalDays"));
    let reviewed = if days > 0 { due.saturating_sub(days * DAY_MS) } else { due.saturating_sub(AGAIN_MS) };
    made.max(reviewed)
}

fn list(raw: &str) -> Option<Vec<Value>> {
    if raw.trim().is_empty() {
        return Some(vec![]);
    }
    serde_json::from_str(raw).ok()
}

fn read(auth: &LocalAuthStore) -> FluxResult<State> {
    let raw = auth.get_setting(CARDS).or_else(|| auth.get_setting(OLD_CARDS)).unwrap_or_default();
    let cards = list(&raw).ok_or_else(|| unreadable("生词本"))?;
    let gone = auth.get_setting(GONE).and_then(|g| serde_json::from_str(&g).ok()).unwrap_or_default();
    let log_of = |key: &str| auth.get_setting(key).and_then(|l| serde_json::from_str::<Value>(&l).ok());
    // The phone once counted days of its own beside the desktop's.
    let log = log_of(LOG).filter(|l| day_of(l).is_some()).or_else(|| log_of(OLD_LOG)).unwrap_or_else(|| json!({}));
    Ok(State { cards, gone, log })
}

fn write(auth: &LocalAuthStore, state: &State) -> FluxResult<()> {
    let text = |v: &Value| v.to_string();
    auth.set_setting(CARDS, &text(&json!(state.cards)))?;
    auth.set_setting(GONE, &text(&json!(state.gone)))?;
    auth.set_setting(LOG, &text(&state.log))?;
    for old in [OLD_CARDS, OLD_LOG] {
        if auth.get_setting(old).is_some() {
            auth.set_setting(old, "")?;
        }
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

pub fn state(auth: &LocalAuthStore) -> FluxResult<State> {
    let _alone = alone();
    read(auth)
}

/// Reads, changes and writes with nobody between.
fn change<T>(auth: &LocalAuthStore, work: impl FnOnce(&mut State) -> FluxResult<T>) -> FluxResult<T> {
    let _alone = alone();
    let mut state = read(auth)?;
    let out = work(&mut state)?;
    write(auth, &state)?;
    Ok(out)
}

/// Adds a card and gives it as it was kept.
pub fn add(auth: &LocalAuthStore, card: Value) -> FluxResult<Value> {
    let word = card.get("word").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    if word.is_empty() {
        return Err(FluxError::InvalidArgument("生词不能为空".into()));
    }
    let now = now_ms();
    let mut kept = json!({
        "reading": "", "meaning": "", "level": "", "sentence": "", "translation": "", "grammar": "",
        "animeTitle": "", "screenshotPath": "", "audioPath": "", "ankiSynced": false,
        "createdAt": now, "reps": 0, "intervalDays": 0, "ease": 2.5, "dueAt": now,
    });
    let (Some(to), Some(from)) = (kept.as_object_mut(), card.as_object()) else {
        return Err(FluxError::InvalidArgument("生词卡的格式不对".into()));
    };
    to.extend(from.clone());
    change(auth, |s| {
        if id_of(&kept).is_empty() {
            kept["id"] = json!(format!("m_{now}_{}", s.cards.len()));
        }
        kept["word"] = json!(word);
        kept["updatedAt"] = json!(now);
        let id = id_of(&kept).to_string();
        s.cards.retain(|c| id_of(c) != id);
        s.cards.insert(0, kept.clone());
        Ok(kept)
    })
}

/// How long until a card comes again, in days, and its new ease (SM-2). `quality` is 0, 3, 4 or 5.
pub fn schedule(card: &Value, quality: u64) -> (u64, f64) {
    let ease = card.get("ease").and_then(Value::as_f64).unwrap_or(2.5);
    if quality < 3 {
        return (0, ease);
    }
    let days = match number(card, "reps") + 1 {
        1 => if quality >= 5 { 4 } else { 1 },
        2 => 6,
        _ => ((number(card, "intervalDays").max(1) as f64) * ease).round() as u64,
    };
    let off = 5.0 - quality.min(5) as f64;
    (days, (ease + 0.1 - off * (0.08 + off * 0.02)).max(1.3))
}

/// Notes how well a card was known. `today` is the user's day, `YYYY-MM-DD`.
pub fn review(auth: &LocalAuthStore, id: &str, quality: u64, today: &str) -> FluxResult<Value> {
    let now = now_ms();
    change(auth, |s| {
        let card = s.cards.iter_mut().find(|c| id_of(c) == id).ok_or_else(|| FluxError::NotFound("这张生词卡已经删除了".into()))?;
        let (days, ease) = schedule(card, quality);
        card["reps"] = json!(if quality < 3 { 0 } else { number(card, "reps") + 1 });
        card["intervalDays"] = json!(days);
        card["ease"] = json!(ease);
        card["dueAt"] = json!(now + if quality < 3 { AGAIN_MS } else { days * DAY_MS });
        card["updatedAt"] = json!(now);
        let card = card.clone();
        count(&mut s.log, today);
        Ok(card)
    })
}

pub fn remove(auth: &LocalAuthStore, id: &str) -> FluxResult<bool> {
    change(auth, |s| {
        let before = s.cards.len();
        s.cards.retain(|c| id_of(c) != id);
        if s.cards.len() < before {
            s.gone.insert(id.to_string(), now_ms());
        }
        Ok(s.cards.len() < before)
    })
}

/// Anki has the card now. That is so on this computer alone, so it is no change of the card.
pub fn mark_synced(auth: &LocalAuthStore, id: &str) -> FluxResult<bool> {
    change(auth, |s| {
        let found = s.cards.iter_mut().find(|c| id_of(c) == id);
        Ok(found.map(|c| c["ankiSynced"] = json!(true)).is_some())
    })
}

// The log

/// Days since 1970 of `YYYY-MM-DD`; `None` for anything else.
fn day_number(day: &str) -> Option<i64> {
    let parts: Vec<&str> = day.split('-').collect();
    let [y, m, d] = parts.as_slice() else { return None };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    Some(era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468)
}

fn day_of(log: &Value) -> Option<i64> {
    day_number(log.get("lastDay")?.as_str()?)
}

/// One more review on `today`.
fn count(log: &mut Value, today: &str) {
    let Some(now) = day_number(today) else { return };
    let last = day_of(log);
    let (streak, done) = (number(log, "streak"), number(log, "todayCount"));
    let (streak, done) = match last {
        Some(l) if l == now => (streak.max(1), done + 1),
        Some(l) if l == now - 1 => (streak + 1, 1),
        _ => (1, 1),
    };
    *log = json!({ "lastDay": today, "streak": streak, "todayCount": done });
}

/// `(streak, today's count)` as they stand on `today`: a day left out ends the streak.
pub fn standing(log: &Value, today: &str) -> (u64, u64) {
    let (Some(now), Some(last)) = (day_number(today), day_of(log)) else { return (0, 0) };
    let streak = if now - last <= 1 { number(log, "streak") } else { 0 };
    (streak, if now == last { number(log, "todayCount") } else { 0 })
}

fn merge_logs(a: &Value, b: &Value) -> Value {
    let (Some(x), Some(y)) = (day_of(a), day_of(b)) else { return if day_of(a).is_some() { a.clone() } else { b.clone() } };
    let (early, late, apart) = if x <= y { (a, b, (y - x) as u64) } else { (b, a, (x - y) as u64) };
    let (before, after) = (number(early, "streak"), number(late, "streak"));
    // The later days join the earlier ones when they reach back to them.
    let streak = if after >= apart { after.max(before + apart) } else { after };
    let done = number(late, "todayCount");
    let done = if apart == 0 { done.max(number(early, "todayCount")) } else { done };
    json!({ "lastDay": late["lastDay"], "streak": streak, "todayCount": done })
}

// Copies from elsewhere

/// Puts two states together: of each card the one changed last, and none that was deleted since.
pub fn merged(ours: State, theirs: State) -> State {
    let mut gone = ours.gone;
    for (id, at) in theirs.gone {
        let kept = gone.entry(id).or_insert(at);
        *kept = at.max(*kept);
    }
    let mut cards: Vec<Value> = vec![];
    for card in ours.cards.into_iter().chain(theirs.cards) {
        let id = id_of(&card).to_string();
        if id.is_empty() || gone.get(&id).is_some_and(|at| *at >= changed_at(&card)) {
            continue;
        }
        match cards.iter_mut().find(|c| id_of(c) == id) {
            Some(kept) if changed_at(&card) > changed_at(kept) => {
                let mut card = card;
                // The files are on the computer that made them.
                for file in ["screenshotPath", "audioPath", "ankiSynced"] {
                    if kept.get(file).is_some_and(|v| v != "" && v != false) {
                        card[file] = kept[file].clone();
                    }
                }
                *kept = card;
            }
            Some(_) => {}
            None => cards.push(card),
        }
    }
    cards.sort_by_key(|c| std::cmp::Reverse(number(c, "createdAt")));
    State { cards, gone, log: merge_logs(&ours.log, &theirs.log) }
}

/// What a cloud copy or a backup holds: `{ cards, gone, log }`.
pub fn from_json(v: &Value) -> State {
    State {
        cards: v.get("cards").and_then(Value::as_array).cloned().unwrap_or_default(),
        gone: v.get("gone").and_then(|g| serde_json::from_value(g.clone()).ok()).unwrap_or_default(),
        log: v.get("log").cloned().unwrap_or_else(|| json!({})),
    }
}

pub fn merge(auth: &LocalAuthStore, theirs: State) -> FluxResult<()> {
    change(auth, |s| {
        *s = merged(std::mem::take(s), theirs);
        Ok(())
    })
}

/// What a backup must not replace, taken before it is read.
pub struct Kept {
    study: State,
    lists: Vec<(&'static str, String)>,
    notes: String,
}

pub fn before_import(auth: &LocalAuthStore) -> FluxResult<Kept> {
    let _alone = alone();
    let study = read(auth)?;
    // One copy is left, so that a second one is the backup's.
    write(auth, &study)?;
    Ok(Kept {
        study,
        lists: LISTS.map(|k| (k, auth.get_setting(k).unwrap_or_default())).to_vec(),
        notes: auth.get_setting(NOTES).unwrap_or_default(),
    })
}

/// Puts what was here before together with what the backup brought.
pub fn after_import(auth: &LocalAuthStore, kept: Kept) -> FluxResult<()> {
    let _alone = alone();
    let mut all = kept.study;
    let object = |key: &str| auth.get_setting(key).and_then(|t| serde_json::from_str::<Value>(&t).ok());
    for (cards, log) in [(CARDS, LOG), (OLD_CARDS, OLD_LOG)] {
        let gone = object(GONE).unwrap_or_else(|| json!({}));
        let brought = json!({ "cards": object(cards).unwrap_or_else(|| json!([])), "gone": gone, "log": object(log).unwrap_or_else(|| json!({})) });
        all = merged(all, from_json(&brought));
    }
    write(auth, &all)?;
    for (key, was) in kept.lists {
        let mut both = list(&auth.get_setting(key).unwrap_or_default()).unwrap_or_default();
        for item in list(&was).unwrap_or_default() {
            if !both.iter().any(|o| id_of(o) == id_of(&item)) {
                both.push(item);
            }
        }
        if !both.is_empty() {
            auth.set_setting(key, &json!(both).to_string())?;
        }
    }
    let notes = |raw: &str| serde_json::from_str::<BTreeMap<String, Vec<Value>>>(raw).unwrap_or_default();
    let mut both = notes(&auth.get_setting(NOTES).unwrap_or_default());
    for (video, mine) in notes(&kept.notes) {
        let to = both.entry(video).or_default();
        for note in mine {
            if !to.contains(&note) {
                to.push(note);
            }
        }
    }
    if !both.is_empty() {
        auth.set_setting(NOTES, &json!(both).to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> LocalAuthStore {
        LocalAuthStore::in_memory()
    }
    fn card(id: &str) -> Value {
        json!({ "id": id, "word": id })
    }
    fn ids(s: &State) -> Vec<&str> {
        let mut all: Vec<&str> = s.cards.iter().map(id_of).collect();
        all.sort_unstable();
        all
    }

    #[test]
    fn one_change_leaves_the_other_cards_alone() {
        let auth = store();
        add(&auth, card("desk")).unwrap();
        let before = version();
        // The phone adds one and reviews one while the desktop still shows the old list.
        add(&auth, card("phone")).unwrap();
        review(&auth, "desk", 4, "2026-12-31").unwrap();
        assert!(version() > before);
        // The desktop deletes another.
        add(&auth, card("x")).unwrap();
        assert!(remove(&auth, "x").unwrap());
        let s = state(&auth).unwrap();
        assert_eq!(ids(&s), ["desk", "phone"]);
        assert_eq!(number(s.cards.iter().find(|c| id_of(c) == "desk").unwrap(), "reps"), 1);
        assert!(review(&auth, "x", 4, "2026-12-31").is_err());
        assert!(add(&auth, json!({ "word": " " })).is_err());
    }

    #[test]
    fn intervals_follow_sm2() {
        let mut c = json!({ "reps": 0, "intervalDays": 0, "ease": 2.5 });
        assert_eq!(schedule(&c, 4), (1, 2.5));
        assert_eq!(schedule(&c, 5).0, 4);
        c["reps"] = json!(1);
        assert_eq!(schedule(&c, 3).0, 6);
        c = json!({ "reps": 2, "intervalDays": 6, "ease": 2.5 });
        assert_eq!(schedule(&c, 4).0, 15);
        assert!(schedule(&c, 3).1 < 2.5);
        assert_eq!(schedule(&c, 0), (0, 2.5));
        assert_eq!(schedule(&json!({ "ease": 1.3, "reps": 1 }), 3).1, 1.3);
    }

    #[test]
    fn a_streak_ends_with_a_day_left_out() {
        let mut log = json!({});
        for day in ["2026-12-30", "2026-12-31", "2027-01-01", "2027-01-01"] {
            count(&mut log, day);
        }
        assert_eq!(standing(&log, "2027-01-01"), (3, 2));
        assert_eq!(standing(&log, "2027-01-02"), (3, 0));
        assert_eq!(standing(&log, "2027-01-03"), (0, 0));
        count(&mut log, "2027-01-05");
        assert_eq!(standing(&log, "2027-01-05"), (1, 1));
        count(&mut log, "today");
        assert_eq!(standing(&log, "2027-01-05"), (1, 1));
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2028-03-01").unwrap() - day_number("2028-02-28").unwrap(), 2);
        assert_eq!(day_number("d20818"), None);
    }

    #[test]
    fn days_learnt_on_two_devices_make_one_streak() {
        let log = |day: &str, streak: u64, done: u64| json!({ "lastDay": day, "streak": streak, "todayCount": done });
        let both = |a: &Value, b: &Value| {
            assert_eq!(merge_logs(a, b), merge_logs(b, a));
            merge_logs(a, b)
        };
        let laptop = log("2026-12-31", 10, 7);
        assert_eq!(both(&laptop, &log("2027-01-01", 1, 3)), log("2027-01-01", 11, 3));
        // The same days on both count once.
        assert_eq!(both(&laptop, &log("2027-01-02", 4, 3)), log("2027-01-02", 12, 3));
        assert_eq!(both(&laptop, &log("2026-12-31", 2, 9)), log("2026-12-31", 10, 9));
        // A day between them was left out.
        assert_eq!(both(&laptop, &log("2027-01-02", 1, 3)), log("2027-01-02", 1, 3));
        assert_eq!(both(&laptop, &json!({})), laptop);
    }

    #[test]
    fn of_two_copies_the_later_change_counts_and_deleted_stays_deleted() {
        let at = |id: &str, reps: u64, updated: u64| json!({ "id": id, "word": id, "reps": reps, "updatedAt": updated, "createdAt": 1 });
        let ours = State { cards: vec![at("forgot", 0, 900), at("new", 0, 5)], gone: BTreeMap::from([("dead".to_string(), 500)]), log: json!({}) };
        let theirs = State { cards: vec![at("forgot", 8, 100), at("dead", 3, 400), at("cloud", 2, 7)], gone: BTreeMap::new(), log: json!({ "lastDay": "2026-12-30", "streak": 4, "todayCount": 2 }) };
        let all = merged(ours.clone(), theirs.clone());
        assert_eq!(ids(&all), ["cloud", "forgot", "new"]);
        // Forgotten since: the older copy with more repetitions does not win.
        assert_eq!(number(all.cards.iter().find(|c| id_of(c) == "forgot").unwrap(), "reps"), 0);
        assert_eq!(standing(&all.log, "2026-12-31").0, 4);
        // The other way around it comes to the same.
        assert_eq!(ids(&merged(theirs, ours)), ids(&all));
        // An empty copy takes nothing away.
        assert_eq!(ids(&merged(State::default(), all.clone())), ids(&all));
    }

    #[test]
    fn cards_without_a_time_of_change_tell_it_by_their_review() {
        let day = DAY_MS;
        assert_eq!(changed_at(&json!({ "createdAt": 5, "dueAt": 20 * day, "intervalDays": 6 })), 14 * day);
        assert_eq!(changed_at(&json!({ "createdAt": 5, "dueAt": 5, "intervalDays": 0 })), 5);
    }

    #[test]
    fn the_second_copy_of_older_versions_is_taken_over_once() {
        let auth = store();
        auth.set_setting(OLD_CARDS, r#"[{"id":"a","word":"a"}]"#).unwrap();
        auth.set_setting(LOG, r#"{"lastDay":"d20818","streak":99,"todayCount":1}"#).unwrap();
        auth.set_setting(OLD_LOG, r#"{"lastDay":"2026-12-31","streak":3,"todayCount":1}"#).unwrap();
        assert_eq!(standing(&state(&auth).unwrap().log, "2026-12-31"), (3, 1));
        review(&auth, "a", 4, "2026-12-31").unwrap();
        assert_eq!(auth.get_setting(OLD_CARDS), None);
        assert_eq!(standing(&state(&auth).unwrap().log, "2026-12-31"), (3, 2));
        // What cannot be read is not written over.
        auth.set_setting(CARDS, "[broken").unwrap();
        assert!(add(&auth, card("b")).is_err());
        assert_eq!(auth.get_setting(CARDS).as_deref(), Some("[broken"));
    }

    #[test]
    fn the_phone_reads_the_key_where_the_desktop_keeps_it() {
        let auth = store();
        assert_eq!(ui_setting(&auth, "ai_api_key"), "");
        auth.set_setting("ui_ai_api_key", "k").unwrap();
        assert_eq!(ui_setting(&auth, "ai_api_key"), "k");
    }

    #[test]
    fn a_backup_adds_cards_and_playlists() {
        let auth = store();
        add(&auth, card("here")).unwrap();
        auth.set_setting(LISTS[0], r#"[{"id":"p1","name":"mine"}]"#).unwrap();
        auth.set_setting(NOTES, r#"{"v":[{"time_ms":1,"text":"a"}]}"#).unwrap();
        let kept = before_import(&auth).unwrap();
        // As `import_from` does: the settings of the file replace the ones here.
        auth.set_setting(CARDS, r#"[{"id":"backup","word":"b","updatedAt":3}]"#).unwrap();
        auth.set_setting(OLD_CARDS, r#"[{"id":"older","word":"o","updatedAt":2}]"#).unwrap();
        auth.set_setting(LISTS[0], r#"[{"id":"p2","name":"theirs"}]"#).unwrap();
        auth.set_setting(NOTES, r#"{"v":[{"time_ms":2,"text":"b"}]}"#).unwrap();
        after_import(&auth, kept).unwrap();
        assert_eq!(ids(&state(&auth).unwrap()), ["backup", "here", "older"]);
        let lists = auth.get_setting(LISTS[0]).unwrap();
        assert!(lists.contains("p1") && lists.contains("p2"));
        let notes = auth.get_setting(NOTES).unwrap();
        assert!(notes.contains("\"a\"") && notes.contains("\"b\""));
    }
}
