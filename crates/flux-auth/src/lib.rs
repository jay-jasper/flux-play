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

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedState {
    secrets: HashMap<String, String>,
    devices: HashMap<String, DeviceProfile>,
    history: Vec<HistoryEntry>,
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
    fn persists_secrets_devices_and_history_atomically() {
        let dir = std::env::temp_dir().join(format!("flux_auth_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        {
            let store = LocalAuthStore::open(&dir).expect("open store");
            store.set("douyin_cookie", "sessionid=abc").expect("set secret");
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
        }

        let reopened = LocalAuthStore::open(&dir).expect("reopen");
        assert_eq!(
            reopened.get("douyin_cookie").expect("get"),
            Some("sessionid=abc".to_string())
        );
        assert_eq!(
            reopened.get_device(PlatformId::Hongguo).map(|d| d.device_id),
            Some("731234567890".to_string())
        );
        assert_eq!(reopened.list_history(Some(PlatformId::Douyin), 10).len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
