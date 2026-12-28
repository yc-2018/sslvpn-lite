//! Per-user logon scheduled task. Highest run level avoids a UAC prompt at logon.
//! No secrets are placed in the task: the GUI reads the password from Credential Manager.

use std::os::windows::process::CommandExt;
use std::process::Command;

const TASK: &str = "SSLVPNLiteAutostart";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn run(args: &[String]) -> std::io::Result<std::process::Output> {
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
}

fn detail(out: &std::process::Output) -> String {
    let mut text = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if text.is_empty() {
        text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    }
    text
}

pub fn is_enabled() -> bool {
    let args = vec![
        "/Query".to_string(),
        "/TN".to_string(),
        TASK.to_string(),
    ];
    run(&args).map(|o| o.status.success()).unwrap_or(false)
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("找不到自身程序路径: {e}"))?;
        let command = format!("\"{}\" --autostart", exe.display());
        let args = vec![
            "/Create".to_string(),
            "/TN".to_string(),
            TASK.to_string(),
            "/SC".to_string(),
            "ONLOGON".to_string(),
            "/RL".to_string(),
            "HIGHEST".to_string(),
            "/TR".to_string(),
            command,
            "/F".to_string(),
        ];
        let out = run(&args).map_err(|e| format!("无法运行 schtasks: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!("创建开机启动任务失败: {}", detail(&out)))
        }
    } else {
        let args = vec![
            "/Delete".to_string(),
            "/TN".to_string(),
            TASK.to_string(),
            "/F".to_string(),
        ];
        let out = run(&args).map_err(|e| format!("无法运行 schtasks: {e}"))?;
        if out.status.success() || !is_enabled() {
            Ok(())
        } else {
            Err(format!("删除开机启动任务失败: {}", detail(&out)))
        }
    }
}
