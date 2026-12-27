//! GitHub-backed feedback link and update check (Windows built-in curl, no extra HTTP dependency).

use std::os::windows::process::CommandExt;
use std::process::Command;

use serde_json::Value;

pub const REPOSITORY: &str = "yc-2018/sslvpn-lite";
pub const REPO_URL: &str = "https://github.com/yc-2018/sslvpn-lite";
pub const ISSUES_URL: &str = "https://github.com/yc-2018/sslvpn-lite/issues/new";
pub const RELEASES_URL: &str = "https://github.com/yc-2018/sslvpn-lite/releases";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag: String,
    pub url: String,
}

/// Query the latest published GitHub Release for this repository.
pub fn latest_release() -> Result<Option<ReleaseInfo>, String> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
    let user_agent = format!("ssl-vpn-lite/{}", env!("CARGO_PKG_VERSION"));
    let output = Command::new("curl.exe")
        .args([
            "-sS",
            "-L",
            "--max-time",
            "15",
            "-H",
            &format!("User-Agent: {user_agent}"),
            "-H",
            "Accept: application/vnd.github+json",
            &url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法运行 Windows curl: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "GitHub 请求失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let value: Value = serde_json::from_str(&text).map_err(|e| format!("解析 GitHub 响应失败: {e}"))?;
    let tag = value.get("tag_name").and_then(Value::as_str).unwrap_or("").to_owned();
    if tag.is_empty() {
        // A repo with no published release returns 404 JSON: { "message": "Not Found" }.
        if value.get("message").and_then(Value::as_str) == Some("Not Found") {
            return Ok(None);
        }
        return Err("GitHub 响应没有 tag_name".into());
    }
    let url = value
        .get("html_url")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{RELEASES_URL}/tag/{tag}"));
    Ok(Some(ReleaseInfo { tag, url }))
}

fn parts(version: &str) -> Vec<u64> {
    version
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .take(3)
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect()
}

/// Compare semantic versions; GitHub tags and package versions both look like v0.3.0.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let mut latest = parts(latest);
    let mut current = parts(current);
    latest.resize(3, 0);
    current.resize(3, 0);
    latest > current
}
