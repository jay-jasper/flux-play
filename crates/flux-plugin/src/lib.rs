use std::collections::HashMap;
use std::sync::RwLock;

use flux_core::{FluxError, FluxResult, ModeGroup, PluginHost, PluginManifest, PluginState};
use url::Url;

pub struct LocalPluginHost {
    plugins: RwLock<HashMap<String, PluginState>>,
}

impl Default for LocalPluginHost {
    fn default() -> Self {
        Self::with_builtin_catalog()
    }
}

impl LocalPluginHost {
    pub fn empty() -> Self {
        Self {
            plugins: RwLock::new(HashMap::new()),
        }
    }

    /// Initializes the plugin market with MyDouyin-aligned community plugin descriptors (disabled by default: zero background traffic).
    pub fn with_builtin_catalog() -> Self {
        let host = Self::empty();
        for manifest in builtin_plugin_manifests() {
            let _ = host.register_manifest(manifest);
        }
        host
    }

    pub fn validate_manifest(manifest: &PluginManifest) -> FluxResult<()> {
        if manifest.id.trim().is_empty()
            || !manifest
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        {
            return Err(FluxError::InvalidArgument(format!(
                "invalid plugin id: {}",
                manifest.id
            )));
        }
        if manifest.name.trim().is_empty() || manifest.entry.trim().is_empty() {
            return Err(FluxError::InvalidArgument(
                "plugin name and entry must not be empty".to_string(),
            ));
        }
        if manifest.allowed_hosts.is_empty() {
            return Err(FluxError::InvalidArgument(
                "plugin must declare explicit allowed_hosts".to_string(),
            ));
        }
        Ok(())
    }
}

impl PluginHost for LocalPluginHost {
    fn list_plugins(&self) -> Vec<PluginState> {
        let Ok(g) = self.plugins.read() else {
            return vec![];
        };
        let mut items: Vec<PluginState> = g.values().cloned().collect();
        items.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        items
    }

    fn register_manifest(&self, manifest: PluginManifest) -> FluxResult<()> {
        Self::validate_manifest(&manifest)?;
        let mut g = self
            .plugins
            .write()
            .map_err(|e| FluxError::Internal(format!("plugin lock poisoned: {e}")))?;
        g.insert(
            manifest.id.clone(),
            PluginState {
                manifest,
                enabled: false,
                installed: true,
            },
        );
        Ok(())
    }

    fn set_enabled(&self, plugin_id: &str, enabled: bool) -> FluxResult<PluginState> {
        let mut g = self
            .plugins
            .write()
            .map_err(|e| FluxError::Internal(format!("plugin lock poisoned: {e}")))?;
        let state = g
            .get_mut(plugin_id)
            .ok_or_else(|| FluxError::NotFound(format!("plugin {plugin_id} not found")))?;
        state.enabled = enabled;
        Ok(state.clone())
    }

    fn check_host_allowed(&self, plugin_id: &str, raw_url: &str) -> FluxResult<()> {
        let g = self
            .plugins
            .read()
            .map_err(|e| FluxError::Internal(format!("plugin lock poisoned: {e}")))?;
        let state = g
            .get(plugin_id)
            .ok_or_else(|| FluxError::NotFound(format!("plugin {plugin_id} not found")))?;

        if !state.enabled {
            return Err(FluxError::PluginPermissionDenied(format!(
                "plugin {plugin_id} is disabled"
            )));
        }

        let parsed = Url::parse(raw_url)
            .map_err(|e| FluxError::InvalidArgument(format!("invalid plugin url: {e}")))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| FluxError::InvalidArgument("url missing host".to_string()))?
            .to_ascii_lowercase();

        let allowed = state.manifest.allowed_hosts.iter().any(|pattern| {
            let p = pattern.trim().to_ascii_lowercase();
            if let Some(suffix) = p.strip_prefix("*.") {
                host == suffix || host.ends_with(&format!(".{suffix}"))
            } else {
                host == p
            }
        });

        if !allowed {
            return Err(FluxError::PluginPermissionDenied(format!(
                "plugin {plugin_id} is not allowed to access host {host}"
            )));
        }
        Ok(())
    }
}

pub fn builtin_plugin_manifests() -> Vec<PluginManifest> {
    vec![
        PluginManifest {
            id: "dongpian".to_string(),
            name: "懂片帝".to_string(),
            version: "1.0.0".to_string(),
            description: "影视秒开切线与毫秒级全量弹幕插件".to_string(),
            group: ModeGroup::CinemaTv,
            min_core_version: "0.1.0".to_string(),
            allowed_hosts: vec!["*.dongpiandi.com".to_string(), "dongpiandi.com".to_string()],
            entry: "plugins/dongpian/index.ts".to_string(),
        },
        PluginManifest {
            id: "xhs".to_string(),
            name: "小红书 (MyXHS)".to_string(),
            version: "1.0.0".to_string(),
            description: "小红书图文与视频笔记：推荐/频道信息流、搜索筛选、图集与视频播放".to_string(),
            group: ModeGroup::ShortVideo,
            min_core_version: "0.1.0".to_string(),
            allowed_hosts: vec![
                "*.xiaohongshu.com".to_string(),
                "*.xhscdn.com".to_string(),
            ],
            entry: "plugins/xhs/index.ts".to_string(),
        },
        PluginManifest {
            id: "zhihu".to_string(),
            name: "知乎 (MyZhihu)".to_string(),
            version: "1.0.0".to_string(),
            description: "知乎热榜、问答多回答阅读、专栏长文、想法图集与知乎视频".to_string(),
            group: ModeGroup::ReadAudio,
            min_core_version: "0.1.0".to_string(),
            allowed_hosts: vec!["*.zhihu.com".to_string(), "*.zhimg.com".to_string()],
            entry: "plugins/zhihu/index.ts".to_string(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_guard_enforces_enabled_state_and_allowed_hosts() {
        let host = LocalPluginHost::with_builtin_catalog();
        assert_eq!(host.list_plugins().len(), 3);

        // Disabled by default -> must reject any request.
        assert!(matches!(
            host.check_host_allowed("xhs", "https://edith.xiaohongshu.com/api/sns/web/v1/homefeed"),
            Err(FluxError::PluginPermissionDenied(_))
        ));

        host.set_enabled("xhs", true).expect("enable xhs");
        assert!(host
            .check_host_allowed("xhs", "https://edith.xiaohongshu.com/api/sns/web/v1/homefeed")
            .is_ok());
        assert!(matches!(
            host.check_host_allowed("xhs", "https://evil.example.com/steal"),
            Err(FluxError::PluginPermissionDenied(_))
        ));
    }
}
