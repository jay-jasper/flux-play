#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
mod windows;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleMode {
    Fit,
    Fill,
    Zoom110,
    Zoom125,
    Zoom150,
    Crop16x9,
    Crop9x16,
}

impl ScaleMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fill" => ScaleMode::Fill,
            "zoom_110" | "110%" => ScaleMode::Zoom110,
            "zoom_125" | "125%" => ScaleMode::Zoom125,
            "zoom_150" | "150%" => ScaleMode::Zoom150,
            "crop_16x9" | "16:9" => ScaleMode::Crop16x9,
            "crop_9x16" | "9:16" => ScaleMode::Crop9x16,
            _ => ScaleMode::Fit,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    pub player_id: String,
    pub backend_name: String,
    pub hardware_decode: bool,
    pub zero_disk_cache: bool,
    pub url: Option<String>,
    pub playing: bool,
    pub suspended: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub rate: f64,
    pub volume: f64,
    pub scale_mode: ScaleMode,
}

/// Cross-platform native hardware-accelerated video/audio backend contract.
pub trait NativePlayerBackend: Send + Sync {
    fn backend_name(&self) -> &'static str;
    fn supports_zero_disk_cache(&self) -> bool;
    fn load(&self, url: &str);
    fn play(&self);
    fn pause(&self);
    fn seek(&self, position_ms: u64);
    fn set_rate(&self, rate: f64);
    fn set_volume(&self, volume: f64);
    fn set_scale_mode(&self, mode: ScaleMode);
    fn set_background_suspended(&self, suspended: bool);
    fn snapshot(&self, player_id: &str) -> PlayerSnapshot;
}

pub fn create_platform_backend() -> Arc<dyn NativePlayerBackend> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        Arc::new(apple::AppleAvFoundationBackend::new())
    }
    #[cfg(target_os = "windows")]
    {
        Arc::new(windows::WindowsMediaFoundationBackend::new())
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(linux::LinuxGStreamerBackend::new())
    }
    #[cfg(target_os = "android")]
    {
        Arc::new(android::AndroidMedia3Backend::new())
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "windows",
        target_os = "linux",
        target_os = "android"
    )))]
    {
        Arc::new(PortableFallbackBackend::new())
    }
}

/// Multi-instance native player pool supporting single VOD, 2x2 live grid, and persistent background audio.
pub struct PlayerPool {
    instances: RwLock<HashMap<String, Arc<dyn NativePlayerBackend>>>,
}

impl Default for PlayerPool {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerPool {
    pub fn new() -> Self {
        Self {
            instances: RwLock::new(HashMap::new()),
        }
    }

    pub fn get_or_create(&self, player_id: &str) -> Arc<dyn NativePlayerBackend> {
        if let Ok(g) = self.instances.read() {
            if let Some(existing) = g.get(player_id) {
                return existing.clone();
            }
        }
        let created = create_platform_backend();
        if let Ok(mut g) = self.instances.write() {
            g.insert(player_id.to_string(), created.clone());
        }
        created
    }

    pub fn destroy(&self, player_id: &str) {
        if let Ok(mut g) = self.instances.write() {
            if let Some(backend) = g.remove(player_id) {
                backend.pause();
            }
        }
    }

    pub fn active_count(&self) -> usize {
        self.instances.read().map(|g| g.len()).unwrap_or(0)
    }

    pub fn snapshot(&self, player_id: &str) -> PlayerSnapshot {
        self.get_or_create(player_id).snapshot(player_id)
    }
}

#[allow(dead_code)]
pub(crate) struct SharedBackendState {
    pub url: Option<String>,
    pub playing: bool,
    pub suspended: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub rate: f64,
    pub volume: f64,
    pub scale_mode: ScaleMode,
}

impl Default for SharedBackendState {
    fn default() -> Self {
        Self {
            url: None,
            playing: false,
            suspended: false,
            position_ms: 0,
            duration_ms: 0,
            rate: 1.0,
            volume: 1.0,
            scale_mode: ScaleMode::Fit,
        }
    }
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "windows",
    target_os = "linux",
    target_os = "android"
)))]
struct PortableFallbackBackend {
    state: RwLock<SharedBackendState>,
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "windows",
    target_os = "linux",
    target_os = "android"
)))]
impl PortableFallbackBackend {
    fn new() -> Self {
        Self {
            state: RwLock::new(SharedBackendState::default()),
        }
    }
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "windows",
    target_os = "linux",
    target_os = "android"
)))]
impl NativePlayerBackend for PortableFallbackBackend {
    fn backend_name(&self) -> &'static str {
        "PortableFallback"
    }
    fn supports_zero_disk_cache(&self) -> bool {
        true
    }
    fn load(&self, url: &str) {
        if let Ok(mut s) = self.state.write() {
            s.url = Some(url.to_string());
            s.position_ms = 0;
        }
    }
    fn play(&self) {
        if let Ok(mut s) = self.state.write() {
            s.playing = true;
            s.suspended = false;
        }
    }
    fn pause(&self) {
        if let Ok(mut s) = self.state.write() {
            s.playing = false;
        }
    }
    fn seek(&self, position_ms: u64) {
        if let Ok(mut s) = self.state.write() {
            s.position_ms = position_ms;
        }
    }
    fn set_rate(&self, rate: f64) {
        if let Ok(mut s) = self.state.write() {
            s.rate = rate.clamp(0.25, 4.0);
        }
    }
    fn set_volume(&self, volume: f64) {
        if let Ok(mut s) = self.state.write() {
            s.volume = volume.clamp(0.0, 3.0);
        }
    }
    fn set_scale_mode(&self, mode: ScaleMode) {
        if let Ok(mut s) = self.state.write() {
            s.scale_mode = mode;
        }
    }
    fn set_background_suspended(&self, suspended: bool) {
        if let Ok(mut s) = self.state.write() {
            s.suspended = suspended;
        }
    }
    fn snapshot(&self, player_id: &str) -> PlayerSnapshot {
        let s = self.state.read().unwrap();
        PlayerSnapshot {
            player_id: player_id.to_string(),
            backend_name: self.backend_name().to_string(),
            hardware_decode: false,
            zero_disk_cache: true,
            url: s.url.clone(),
            playing: s.playing,
            suspended: s.suspended,
            position_ms: s.position_ms,
            duration_ms: s.duration_ms,
            rate: s.rate,
            volume: s.volume,
            scale_mode: s.scale_mode,
        }
    }
}
