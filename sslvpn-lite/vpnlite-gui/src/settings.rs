use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Non-secret settings. The password is never stored here.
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

/// Load saved settings. On first run, seed from `default_profile.json` beside the exe.
pub fn load() -> SavedSettings {
    if let Ok(text) = fs::read_to_string(settings_path()) {
        if let Ok(value) = serde_json::from_str::<SavedSettings>(&text) {
            return value;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Ok(text) = fs::read_to_string(dir.join("default_profile.json")) {
                if let Ok(value) = serde_json::from_str::<SavedSettings>(&text) {
                    return value;
                }
            }
        }
    }
    SavedSettings::default()
}

pub fn save(settings: &SavedSettings) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建配置目录 {}: {e}", dir.display()))?;
    let path = settings_path();
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&tmp, text).map_err(|e| format!("无法写设置: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("无法保存设置: {e}"))?;
    Ok(())
}
