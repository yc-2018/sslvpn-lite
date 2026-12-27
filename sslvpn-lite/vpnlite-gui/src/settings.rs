use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Non-secret settings for one connection profile. The password is never serialized here.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub pin: String,
    pub auto_reconnect: bool,
    pub remember_password: bool,
    #[serde(skip)]
    pub password: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            host: String::new(),
            port: 443,
            username: String::new(),
            pin: String::new(),
            auto_reconnect: true,
            remember_password: true,
            password: String::new(),
        }
    }
}

impl Profile {
    fn from_legacy(legacy: &SavedSettings, id: &str, name: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            host: legacy.host.clone(),
            port: legacy.port,
            username: legacy.username.clone(),
            pin: legacy.pin.clone(),
            auto_reconnect: legacy.auto_reconnect,
            remember_password: legacy.remember_password,
            password: String::new(),
        }
    }
}

/// Legacy single-profile file format, kept for migration and `default_profile.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSettings {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub pin: String,
    pub auto_reconnect: bool,
    pub remember_password: bool,
}

impl Default for SavedSettings {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 443,
            username: String::new(),
            pin: String::new(),
            auto_reconnect: true,
            remember_password: true,
        }
    }
}

/// Multi-profile settings. `active` is the index of the profile shown in the GUI.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedState {
    pub version: u32,
    pub active: usize,
    pub profiles: Vec<Profile>,
}

impl Default for SavedState {
    fn default() -> Self {
        Self {
            version: 1,
            active: 0,
            profiles: Vec::new(),
        }
    }
}

impl SavedState {
    pub fn normalize(&mut self) {
        if self.profiles.is_empty() {
            self.profiles.push(Profile::from_legacy(
                &SavedSettings::default(),
                "default",
                "默认配置",
            ));
        }
        let mut seen = HashSet::new();
        for index in 0..self.profiles.len() {
            if self.profiles[index].id.trim().is_empty() {
                let mut candidate = format!("p{}", index + 1);
                let mut suffix = 1;
                while seen.contains(&candidate)
                    || self.profiles.iter().any(|profile| profile.id == candidate)
                {
                    candidate = format!("p{}-{}", index + 1, suffix);
                    suffix += 1;
                }
                self.profiles[index].id = candidate;
            }
            if self.profiles[index].name.trim().is_empty() {
                self.profiles[index].name = if self.profiles[index].host.trim().is_empty() {
                    format!("配置 {}", index + 1)
                } else {
                    self.profiles[index].host.clone()
                };
            }
            let base = self.profiles[index].id.clone();
            let mut id = base.clone();
            let mut suffix = 2;
            while !seen.insert(id.clone()) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
            self.profiles[index].id = id;
        }
        if self.active >= self.profiles.len() {
            self.active = 0;
        }
        self.version = 1;
    }
}

fn config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SSLVPN_LITE_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("SSLVPNLite")
}

fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

pub fn settings_path_display() -> String {
    settings_path().display().to_string()
}

fn parse_state(text: &str) -> Option<SavedState> {
    let value: Value = serde_json::from_str(text).ok()?;
    if value.get("profiles").is_some() {
        let mut state: SavedState = serde_json::from_value(value).ok()?;
        state.normalize();
        Some(state)
    } else {
        let legacy: SavedSettings = serde_json::from_value(value).ok()?;
        let mut state = SavedState {
            version: 1,
            active: 0,
            profiles: vec![Profile::from_legacy(&legacy, "default", "默认配置")],
        };
        state.normalize();
        Some(state)
    }
}

/// Load saved profiles. Legacy single-profile settings and `default_profile.json` are migrated.
pub fn load() -> SavedState {
    let mut candidates = vec![settings_path()];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("default_profile.json"));
        }
    }
    for path in candidates {
        if let Ok(text) = fs::read_to_string(path) {
            if let Some(state) = parse_state(&text) {
                return state;
            }
        }
    }
    let mut state = SavedState::default();
    state.normalize();
    state
}

pub fn save(state: &SavedState) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建配置目录 {}: {e}", dir.display()))?;
    let path = settings_path();
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
    fs::write(&tmp, text).map_err(|e| format!("无法写设置: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("无法保存设置: {e}"))?;
    Ok(())
}
