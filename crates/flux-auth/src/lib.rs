mod secrets;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use flux_core::{FluxError, FluxResult, PlatformId};
use serde::{Deserialize, Serialize};

/// Where the logins are kept. The one there is, `LocalAuthStore`, writes them as plain text to a file that on
/// macOS and Linux only its owner may read; nothing is encrypted, and no keychain of the system is used.
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> FluxResult<Option<String>>;
    fn set(&self, key: &str, value: &str) -> FluxResult<()>;
    fn delete(&self, key: &str) -> FluxResult<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FavoriteCategory {
    Video,
    Drama,
    Live,
    Book,
    Audio,
}

impl FavoriteCategory {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "video" => Some(Self::Video),
            "drama" => Some(Self::Drama),
            "live" => Some(Self::Live),
            "book" => Some(Self::Book),
            "audio" => Some(Self::Audio),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceProfile {
    pub platform: PlatformId,
    pub device_id: String,
    pub install_id: String,
    pub ttwid: Option<String>,
    pub ms_token: Option<String>,
    pub extra: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub platform: PlatformId,
    pub item_id: String,
    pub title: String,
    pub cover_url: String,
    pub episode_id: Option<String>,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub updated_at_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FavoriteEntry {
    pub category: FavoriteCategory,
    pub platform: PlatformId,
    pub item_id: String,
    pub title: String,
    pub author: String,
    pub cover_url: String,
    pub added_at_secs: u64,
}

/// The entries that can be read. Those of a platform the app has no more are left out: one of them
/// must not cost the user the rest.
fn readable<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(from: D) -> Result<Vec<T>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(from)?;
    Ok(all.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedState {
    secrets: HashMap<String, String>,
    devices: HashMap<String, DeviceProfile>,
    #[serde(deserialize_with = "readable")]
    history: Vec<HistoryEntry>,
    #[serde(default, deserialize_with = "readable")]
    favorites: Vec<FavoriteEntry>,
    #[serde(default)]
    settings: HashMap<String, String>,
}

/// What a backup file holds: everything but the logins.
#[derive(Debug, Serialize, Deserialize)]
struct Backup {
    app: String,
    #[serde(deserialize_with = "readable")]
    history: Vec<HistoryEntry>,
    #[serde(deserialize_with = "readable")]
    favorites: Vec<FavoriteEntry>,
    settings: HashMap<String, String>,
}

const APP: &str = "FluxPlay";

/// Resolves the standard OS-native application data directory for FluxPlay (zero telemetry, local only).
pub fn default_app_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("FluxPlay");
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("FluxPlay");
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("fluxplay");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("fluxplay");
        }
    }
    std::env::temp_dir().join("fluxplay_data")
}

/// Resolves the user's download directory (`~/Downloads/FluxPlay`).
pub fn default_download_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        return PathBuf::from(home).join("Downloads").join("FluxPlay");
    }
    default_app_data_dir().join("downloads")
}

/// Short videos are watched by the hundred: they have a place of their own, and push nothing else out.
const MOST_SHORTS: usize = 200;
const MOST_OTHERS: usize = 500;

/// Leaves the first of each kind, `history` being latest first.
fn trim(history: &mut Vec<HistoryEntry>) {
    let (mut shorts, mut others) = (0, 0);
    history.retain(|h| {
        let (count, most) = match h.platform {
            PlatformId::Douyin | PlatformId::TikTok => (&mut shorts, MOST_SHORTS),
            _ => (&mut others, MOST_OTHERS),
        };
        *count += 1;
        *count <= most
    });
}

/// Local zero-telemetry store backed by atomic JSON files in the app data directory.
pub struct LocalAuthStore {
    path: PathBuf,
    state: RwLock<PersistedState>,
    /// Held from reading the state to having it on the disk: an older one never lands on a newer one.
    saving: Mutex<()>,
    warning: Option<String>,
}

impl LocalAuthStore {
    pub fn open(dir: impl AsRef<Path>) -> FluxResult<Self> {
        let dir = dir.as_ref();
        fs::create_dir_all(dir)
            .map_err(|e| FluxError::Internal(format!("failed to create auth dir: {e}")))?;
        let path = dir.join("fluxplay_state.json");
        let (mut state, mut warning) = (PersistedState::default(), None);
        if path.exists() {
            let raw = fs::read(&path)
                .map_err(|e| FluxError::Internal(format!("failed to read auth state: {e}")))?;
            match serde_json::from_slice(&raw) {
                Ok(read) => state = read,
                Err(_) => {
                    // The next change writes over it: a copy stays, or nothing is written.
                    let copy = path.with_extension("unreadable.json");
                    fs::copy(&path, &copy).map_err(|e| FluxError::Internal(format!("failed to keep the broken state: {e}")))?;
                    warning = Some(format!("数据文件损坏，登录、历史和设置已重新开始。原文件留在 {}", copy.display()));
                }
            }
        }
        Ok(Self { path, state: RwLock::new(state), saving: Mutex::new(()), warning })
    }

    pub fn in_memory() -> Self {
        Self { path: PathBuf::new(), state: RwLock::default(), saving: Mutex::new(()), warning: None }
    }

    /// As `open`; where that fails nothing is kept beyond this run, and `warning` says so.
    pub fn open_or_forget(dir: impl AsRef<Path>) -> Self {
        let dir = dir.as_ref();
        Self::open(dir).unwrap_or_else(|_| Self {
            warning: Some(format!("读不了数据文件，这次的登录、历史和设置不会保存。检查 {} 的权限和磁盘后重新打开应用", dir.display())),
            ..Self::in_memory()
        })
    }

    /// What the user has to know about their data, if there is anything.
    pub fn warning(&self) -> Option<String> {
        self.warning.clone()
    }

    pub fn storage_path(&self) -> String {
        if self.path.as_os_str().is_empty() {
            "in-memory".to_string()
        } else {
            self.path.display().to_string()
        }
    }

    pub fn get_device(&self, platform: PlatformId) -> Option<DeviceProfile> {
        self.state
            .read()
            .ok()
            .and_then(|g| g.devices.get(platform.as_str()).cloned())
    }

    pub fn save_device(&self, profile: DeviceProfile) -> FluxResult<()> {
        {
            let mut g = self
                .state
                .write()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            g.devices
                .insert(profile.platform.as_str().to_string(), profile);
        }
        self.flush()
    }

    pub fn upsert_history(&self, entry: HistoryEntry) -> FluxResult<()> {
        {
            let mut g = self
                .state
                .write()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            g.history
                .retain(|h| !(h.platform == entry.platform && h.item_id == entry.item_id));
            g.history.insert(0, entry);
            trim(&mut g.history);
        }
        self.flush()
    }

    pub fn list_history(&self, platform: Option<PlatformId>, limit: usize) -> Vec<HistoryEntry> {
        let Ok(g) = self.state.read() else {
            return vec![];
        };
        g.history
            .iter()
            .filter(|h| platform.map(|p| h.platform == p).unwrap_or(true))
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn remove_history(&self, platform: PlatformId, item_id: &str) -> FluxResult<()> {
        {
            let mut g = self
                .state
                .write()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            g.history.retain(|h| h.platform != platform || h.item_id != item_id);
        }
        self.flush()
    }

    pub fn clear_history(&self) -> FluxResult<()> {
        {
            let mut g = self
                .state
                .write()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            g.history.clear();
        }
        self.flush()
    }

    /// Toggles a favorite entry; returns `true` if now favorited, `false` if removed.
    pub fn toggle_favorite(&self, entry: FavoriteEntry) -> FluxResult<bool> {
        let added = {
            let mut g = self
                .state
                .write()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            if let Some(pos) = g
                .favorites
                .iter()
                .position(|f| f.platform == entry.platform && f.item_id == entry.item_id)
            {
                g.favorites.remove(pos);
                false
            } else {
                g.favorites.insert(0, entry);
                true
            }
        };
        self.flush()?;
        Ok(added)
    }

    pub fn list_favorites(&self, category: Option<FavoriteCategory>) -> Vec<FavoriteEntry> {
        let Ok(g) = self.state.read() else {
            return vec![];
        };
        g.favorites
            .iter()
            .filter(|f| category.map(|c| f.category == c).unwrap_or(true))
            .cloned()
            .collect()
    }

    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.state
            .read()
            .ok()
            .and_then(|g| g.settings.get(key).cloned())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> FluxResult<()> {
        {
            let mut g = self
                .state
                .write()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            if value.is_empty() {
                g.settings.remove(key);
            } else {
                g.settings.insert(key.to_string(), value.to_string());
            }
        }
        self.flush()
    }

    /// Writes the history, favorites and settings to a file; logins stay out of it. So do the keys,
    /// tokens and passwords among the settings, unless `with_secrets`.
    pub fn export_to(&self, file: &Path, with_secrets: bool) -> FluxResult<()> {
        let json = {
            let g = self.state.read().map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            let settings = g.settings.iter();
            let settings = if with_secrets {
                settings.map(|(k, v)| (k.clone(), v.clone())).collect()
            } else {
                settings.filter_map(|(k, v)| Some((k.clone(), secrets::without(k, v)?))).collect()
            };
            serde_json::to_string_pretty(&Backup {
                app: APP.to_string(),
                history: g.history.clone(),
                favorites: g.favorites.clone(),
                settings,
            })
            .map_err(|e| FluxError::Internal(e.to_string()))?
        };
        write_private(file, &json).map_err(|e| FluxError::Internal(format!("备份没能写入：{e}")))
    }

    /// Adds what `export_to` wrote to what is here; its settings replace the ones here.
    pub fn import_from(&self, file: &Path) -> FluxResult<(usize, usize)> {
        let raw = fs::read_to_string(file).map_err(|e| FluxError::Internal(format!("备份没能读取：{e}")))?;
        let backup: Backup = serde_json::from_str(&raw)
            .ok()
            .filter(|b: &Backup| b.app == APP)
            .ok_or_else(|| FluxError::InvalidArgument("这不是 FluxPlay 的备份文件".to_string()))?;
        let added = {
            let mut g = self.state.write().map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            let before = (g.history.len(), g.favorites.len());
            for h in backup.history {
                if !g.history.iter().any(|o| o.platform == h.platform && o.item_id == h.item_id) {
                    g.history.push(h);
                }
            }
            for f in backup.favorites {
                if !g.favorites.iter().any(|o| o.platform == f.platform && o.item_id == f.item_id) {
                    g.favorites.push(f);
                }
            }
            g.history.sort_by_key(|h| std::cmp::Reverse(h.updated_at_secs));
            trim(&mut g.history);
            g.favorites.sort_by_key(|f| std::cmp::Reverse(f.added_at_secs));
            g.settings.extend(backup.settings);
            (g.history.len().saturating_sub(before.0), g.favorites.len() - before.1)
        };
        self.flush()?;
        Ok(added)
    }

    fn flush(&self) -> FluxResult<()> {
        if self.path.as_os_str().is_empty() {
            return Ok(());
        }
        let _only = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let json = {
            let g = self
                .state
                .read()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            serde_json::to_string_pretty(&*g)
                .map_err(|e| FluxError::Internal(format!("serialize auth state failed: {e}")))?
        };
        let tmp = self.path.with_extension("json.tmp");
        write_private(&tmp, &json)
            .map_err(|e| FluxError::Internal(format!("write auth tmp failed: {e}")))?;
        fs::rename(&tmp, &self.path)
            .map_err(|e| FluxError::Internal(format!("atomic rename auth state failed: {e}")))?;
        Ok(())
    }
}

/// Writes a file only its owner can read: it holds the logins.
fn write_private(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let _ = fs::remove_file(file);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(file)?;
    file.write_all(text.as_bytes())?;
    // Before it takes the place of the last one, it has to be there.
    file.sync_all()
}

impl SecretStore for LocalAuthStore {
    fn get(&self, key: &str) -> FluxResult<Option<String>> {
        let g = self
            .state
            .read()
            .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
        Ok(g.secrets.get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> FluxResult<()> {
        {
            let mut g = self
                .state
                .write()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            g.secrets.insert(key.to_string(), value.to_string());
        }
        self.flush()
    }

    fn delete(&self, key: &str) -> FluxResult<()> {
        {
            let mut g = self
                .state
                .write()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            g.secrets.remove(key);
        }
        self.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_platform_that_is_gone_costs_only_its_own_entries() {
        let dir = std::env::temp_dir().join(format!("flux_auth_gone_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let entry = |platform: &str| format!(r#"{{"platform":"{platform}","item_id":"1","title":"t","cover_url":"","episode_id":null,"position_ms":1,"duration_ms":2,"updated_at_secs":3}}"#);
        let raw = format!(r#"{{"secrets":{{"k":"v"}},"devices":{{}},"history":[{},{}]}}"#, entry("gone"), entry("bilibili"));
        fs::write(dir.join("fluxplay_state.json"), raw).unwrap();
        let store = LocalAuthStore::open(&dir).unwrap();
        assert_eq!(store.get("k").unwrap().as_deref(), Some("v"));
        assert_eq!(store.list_history(None, 10).iter().map(|h| h.platform).collect::<Vec<_>>(), [PlatformId::Bilibili]);

        fs::write(dir.join("fluxplay_state.json"), "{broken").unwrap();
        LocalAuthStore::open(&dir).unwrap();
        assert_eq!(fs::read_to_string(dir.join("fluxplay_state.unreadable.json")).unwrap(), "{broken");

        // Not even text: it is kept too, the user hears of it, and what comes next is saved.
        fs::write(dir.join("fluxplay_state.json"), b"{\"secrets\":\xff").unwrap();
        let store = LocalAuthStore::open_or_forget(&dir);
        assert!(store.warning().unwrap().contains("unreadable"));
        assert_eq!(fs::read(dir.join("fluxplay_state.unreadable.json")).unwrap(), b"{\"secrets\":\xff");
        store.set("k", "v").unwrap();
        let store = LocalAuthStore::open_or_forget(&dir);
        assert_eq!((store.get("k").unwrap().as_deref(), store.warning()), (Some("v"), None));

        // It cannot be read at all: nothing is written over it.
        fs::remove_file(dir.join("fluxplay_state.json")).unwrap();
        fs::create_dir(dir.join("fluxplay_state.json")).unwrap();
        let store = LocalAuthStore::open_or_forget(&dir);
        assert!(store.warning().unwrap().contains("不会保存") && store.set("k", "v").is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_at_once_lose_nothing() {
        let dir = std::env::temp_dir().join(format!("flux_auth_parallel_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for round in 0..5 {
            let store = std::sync::Arc::new(LocalAuthStore::open(&dir).unwrap());
            let save = |n: usize| {
                let store = store.clone();
                std::thread::spawn(move || (0..10).for_each(|i| store.set_setting(&format!("k{n}_{i}"), &round.to_string()).expect("saved")))
            };
            (0..4).map(save).collect::<Vec<_>>().into_iter().for_each(|t| t.join().unwrap());
            let again = LocalAuthStore::open(&dir).unwrap();
            assert!((0..4).all(|n| (0..10).all(|i| again.get_setting(&format!("k{n}_{i}")) == Some(round.to_string()))));
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_videos_and_films_do_not_push_each_other_out() {
        let entry = |platform: PlatformId, id: String, at: u64| HistoryEntry {
            platform, item_id: id.clone(), title: id, cover_url: String::new(), episode_id: None, position_ms: 1, duration_ms: 2, updated_at_secs: at,
        };
        let count = |store: &LocalAuthStore, p: PlatformId| store.list_history(Some(p), usize::MAX).len();
        let store = LocalAuthStore::in_memory();
        store.upsert_history(entry(PlatformId::Renren, "film".into(), 1)).unwrap();
        (0..600).for_each(|n| store.upsert_history(entry(PlatformId::Douyin, format!("s{n}"), 2 + n)).unwrap());
        assert_eq!((count(&store, PlatformId::Renren), count(&store, PlatformId::Douyin)), (1, MOST_SHORTS));
        assert_eq!(store.list_history(None, 1)[0].item_id, "s599");
        (0..600).for_each(|n| store.upsert_history(entry(PlatformId::Bilibili, format!("b{n}"), 700 + n)).unwrap());
        assert_eq!((count(&store, PlatformId::Bilibili), count(&store, PlatformId::Douyin)), (MOST_OTHERS, MOST_SHORTS));

        // A backup keeps to it too: its newer short videos leave the older film.
        let file = std::env::temp_dir().join(format!("flux_auth_trim_{}.json", std::process::id()));
        store.export_to(&file, false).unwrap();
        let other = LocalAuthStore::in_memory();
        other.upsert_history(entry(PlatformId::Renren, "film".into(), 1)).unwrap();
        (0..150).for_each(|n| other.upsert_history(entry(PlatformId::TikTok, format!("t{n}"), 2000 + n)).unwrap());
        (0..499).for_each(|n| other.upsert_history(entry(PlatformId::Renren, format!("r{n}"), 2000 + n)).unwrap());
        other.import_from(&file).unwrap();
        assert_eq!((count(&other, PlatformId::TikTok), count(&other, PlatformId::Douyin)), (150, 50));
        assert_eq!(count(&other, PlatformId::Renren) + count(&other, PlatformId::Bilibili), MOST_OTHERS);
        let _ = fs::remove_file(file);
    }

    #[test]
    fn persists_secrets_devices_history_favorites_and_settings_atomically() {
        let dir = std::env::temp_dir().join(format!("flux_auth_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        {
            let store = LocalAuthStore::open(&dir).expect("open store");
            store.set("douyin_cookie", "sessionid=abc").expect("set secret");
            store.set_setting("overseas_proxy", "http://127.0.0.1:7890").expect("set setting");
            store
                .save_device(DeviceProfile {
                    platform: PlatformId::Hongguo,
                    device_id: "731234567890".to_string(),
                    install_id: "739876543210".to_string(),
                    ttwid: None,
                    ms_token: None,
                    extra: HashMap::new(),
                })
                .expect("save device");
            store
                .upsert_history(HistoryEntry {
                    platform: PlatformId::Douyin,
                    item_id: "v1".to_string(),
                    title: "Demo Video".to_string(),
                    cover_url: String::new(),
                    episode_id: None,
                    position_ms: 12000,
                    duration_ms: 60000,
                    updated_at_secs: 100,
                })
                .expect("save history");
            let added = store
                .toggle_favorite(FavoriteEntry {
                    category: FavoriteCategory::Drama,
                    platform: PlatformId::Hongguo,
                    item_id: "d1".to_string(),
                    title: "重生之 Rust 架构师".to_string(),
                    author: "红果剧场".to_string(),
                    cover_url: String::new(),
                    added_at_secs: 101,
                })
                .expect("add favorite");
            assert!(added);
        }

        let reopened = LocalAuthStore::open(&dir).expect("reopen");
        assert_eq!(
            reopened.get("douyin_cookie").expect("get"),
            Some("sessionid=abc".to_string())
        );
        assert_eq!(
            reopened.get_setting("overseas_proxy"),
            Some("http://127.0.0.1:7890".to_string())
        );
        assert_eq!(
            reopened.get_device(PlatformId::Hongguo).map(|d| d.device_id),
            Some("731234567890".to_string())
        );
        assert_eq!(reopened.list_history(Some(PlatformId::Douyin), 10).len(), 1);
        assert_eq!(reopened.list_favorites(Some(FavoriteCategory::Drama)).len(), 1);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("fluxplay_state.json")).expect("state").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // A backup has all but the login, and brings back what is missing.
        let file = dir.join("backup.json");
        reopened.export_to(&file, false).expect("export");
        assert!(!fs::read_to_string(&file).expect("backup").contains("sessionid"));
        let fresh = LocalAuthStore::in_memory();
        assert_eq!(fresh.import_from(&file), Ok((1, 1)));
        assert_eq!(fresh.import_from(&file), Ok((0, 0)));
        assert_eq!(fresh.get_setting("overseas_proxy").as_deref(), Some("http://127.0.0.1:7890"));

        // Keys and tokens only go along when asked for; those here stay when the backup has none.
        for (key, value) in [("ui_ai_api_key", "sk-one"), ("ui_volume", "0.5"), ("ui_webdav", "https://me:pw@nas.example/dav")] {
            reopened.set_setting(key, value).expect("set");
        }
        fresh.set_setting("ui_ai_api_key", "sk-mine").expect("set");
        reopened.export_to(&file, false).expect("export");
        let text = fs::read_to_string(&file).expect("backup");
        assert!(!text.contains("sk-one") && !text.contains("me:pw"));
        fresh.import_from(&file).expect("import");
        assert_eq!(fresh.get_setting("ui_ai_api_key").as_deref(), Some("sk-mine"));
        assert_eq!(fresh.get_setting("ui_volume").as_deref(), Some("0.5"));
        assert_eq!(fresh.get_setting("ui_webdav"), None);
        reopened.export_to(&file, true).expect("export");
        fresh.import_from(&file).expect("import");
        assert_eq!(fresh.get_setting("ui_ai_api_key").as_deref(), Some("sk-one"));
        assert_eq!(fresh.get_setting("ui_webdav").as_deref(), Some("https://me:pw@nas.example/dav"));

        fs::write(&file, "{}").expect("write");
        assert!(fresh.import_from(&file).is_err());

        // Toggle again removes it.
        let still_fav = reopened
            .toggle_favorite(FavoriteEntry {
                category: FavoriteCategory::Drama,
                platform: PlatformId::Hongguo,
                item_id: "d1".to_string(),
                title: String::new(),
                author: String::new(),
                cover_url: String::new(),
                added_at_secs: 102,
            })
            .expect("remove favorite");
        assert!(!still_fav);
        assert!(reopened.list_favorites(None).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
