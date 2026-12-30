use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use flux_core::{FluxError, FluxResult, PlatformId};
use serde::{Deserialize, Serialize};

/// Cross-platform secret storage abstraction (macOS Keychain / Windows DPAPI / Linux SecretService / local fallback).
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

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedState {
    secrets: HashMap<String, String>,
    devices: HashMap<String, DeviceProfile>,
    history: Vec<HistoryEntry>,
    #[serde(default)]
    favorites: Vec<FavoriteEntry>,
    #[serde(default)]
    settings: HashMap<String, String>,
}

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

/// Local zero-telemetry store backed by atomic JSON files in the app data directory.
pub struct LocalAuthStore {
    path: PathBuf,
    state: RwLock<PersistedState>,
}

impl LocalAuthStore {
    pub fn open(dir: impl AsRef<Path>) -> FluxResult<Self> {
        let dir = dir.as_ref();
        fs::create_dir_all(dir)
            .map_err(|e| FluxError::Internal(format!("failed to create auth dir: {e}")))?;
        let path = dir.join("fluxplay_state.json");
        let state = if path.exists() {
            let raw = fs::read_to_string(&path)
                .map_err(|e| FluxError::Internal(format!("failed to read auth state: {e}")))?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            PersistedState::default()
        };
        Ok(Self {
            path,
            state: RwLock::new(state),
        })
    }

    pub fn in_memory() -> Self {
        Self {
            path: PathBuf::new(),
            state: RwLock::new(PersistedState::default()),
        }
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
            if g.history.len() > 500 {
                g.history.truncate(500);
            }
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

    fn flush(&self) -> FluxResult<()> {
        if self.path.as_os_str().is_empty() {
            return Ok(());
        }
        let json = {
            let g = self
                .state
                .read()
                .map_err(|e| FluxError::Internal(format!("auth lock poisoned: {e}")))?;
            serde_json::to_string_pretty(&*g)
                .map_err(|e| FluxError::Internal(format!("serialize auth state failed: {e}")))?
        };
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json)
            .map_err(|e| FluxError::Internal(format!("write auth tmp failed: {e}")))?;
        fs::rename(&tmp, &self.path)
            .map_err(|e| FluxError::Internal(format!("atomic rename auth state failed: {e}")))?;
        Ok(())
    }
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
