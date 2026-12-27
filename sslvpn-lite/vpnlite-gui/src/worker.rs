//! Persistent Helper connection used by the GUI.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const PIPE_PATH: &str = r"\\.\pipe\vpnconnect-helper";
const EMBEDDED_HELPER: &[u8] = include_bytes!(env!("SSLVPN_LITE_EMBED_HELPER"));
const EMBEDDED_WINTUN: &[u8] = include_bytes!(env!("SSLVPN_LITE_EMBED_WINTUN"));
/// Do not create a console window for the console-subsystem Helper. Without
/// this flag a GUI-parented helper gets a black console; closing it kills the tunnel.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub struct ConnectConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub pin: String,
    pub auto_reconnect: bool,
}

pub enum WorkerCommand {
    Stop,
}

#[derive(Debug)]
pub enum UiEvent {
    Log(String),
    Connecting { resuming: bool },
    Connected {
        ip: String,
        full_tunnel: bool,
        dns_servers: Vec<String>,
    },
    WaitingPush,
    WaitingOtp,
    Disconnecting,
    Disconnected {
        reason: Option<String>,
        cert_digest: Option<String>,
        cause: Option<String>,
    },
    Bandwidth { rx: u64, tx: u64 },
    Fatal(String),
    Ended,
}

pub struct WorkerHandle {
    pub command: Sender<WorkerCommand>,
    pub join: JoinHandle<()>,
}

pub fn start(config: ConnectConfig, events: Sender<UiEvent>) -> WorkerHandle {
    let (command, receiver) = mpsc::channel();
    let sender = events.clone();
    let join = thread::spawn(move || {
        run_worker(config, sender.clone(), receiver);
        let _ = sender.send(UiEvent::Ended);
    });
    WorkerHandle { command, join }
}

struct ChildGuard(Option<Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn ensure_embedded(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if std::fs::read(path).map(|old| old == bytes).unwrap_or(false) {
        return Ok(());
    }
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, bytes).map_err(|e| format!("释放内嵌文件 {} 失败: {e}", path.display()))?;
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path).map_err(|e| format!("安装内嵌文件 {} 失败: {e}", path.display()))
}

/// A release is a single sslvpn-lite.exe: helper + wintun are inside the binary.
/// Materialize them once per version in a per-user folder, then run the helper from there.
fn helper_path() -> Result<std::path::PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("SSLVPNLite").join("bin").join(env!("CARGO_PKG_VERSION"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建内置引擎目录失败 {}: {e}", dir.display()))?;
    let helper = dir.join("vpnconnect-helper.exe");
    ensure_embedded(&helper, EMBEDDED_HELPER)?;
    ensure_embedded(&dir.join("wintun.dll"), EMBEDDED_WINTUN)?;
    Ok(helper)
}

fn wait_for_pipe(timeout: Duration, child: &mut Child) -> Result<File, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match OpenOptions::new().read(true).write(true).open(PIPE_PATH) {
            Ok(pipe) => return Ok(pipe),
            Err(error) => {
                if let Ok(Some(status)) = child.try_wait() {
                    return Err(format!("vpnconnect-helper 提前退出: {status}"));
                }
                if Instant::now() >= deadline {
                    return Err(format!("无法连接 Helper 命名管道 {PIPE_PATH}: {error}"));
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn send_json(writer: &mut File, value: &Value) -> Result<(), String> {
    let line = serde_json::to_string(value).map_err(|e| e.to_string())?;
    writer
        .write_all(line.as_bytes())
        .and_then(|_| writer.write_all(b"\n"))
        .and_then(|_| writer.flush())
        .map_err(|e| format!("写 Helper 管道失败: {e}"))
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn run_worker(config: ConnectConfig, events: Sender<UiEvent>, commands: mpsc::Receiver<WorkerCommand>) {
    let helper = match helper_path() {
        Ok(helper) => helper,
        Err(error) => {
            let _ = events.send(UiEvent::Fatal(error));
            return;
        }
    };
    if !helper.is_file() {
        let _ = events.send(UiEvent::Fatal(format!(
            "找不到 vpnconnect-helper.exe：{}",
            helper.display()
        )));
        return;
    }
    let mut command = Command::new(&helper);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .env_remove("SSLVPN_LITE_PROBE");
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = events.send(UiEvent::Fatal(format!("启动 Helper 失败: {error}")));
            return;
        }
    };
    let mut guard = ChildGuard(Some(child));
    let child_ref = guard.0.as_mut().expect("just spawned");
    let pipe = match wait_for_pipe(Duration::from_secs(8), child_ref) {
        Ok(pipe) => pipe,
        Err(error) => {
            let _ = events.send(UiEvent::Fatal(error));
            return;
        }
    };
    // The Helper's Windows peer check needs the first bytes in the pipe.
    thread::sleep(Duration::from_millis(30));

    let read_pipe = match pipe.try_clone() {
        Ok(pipe) => pipe,
        Err(error) => {
            let _ = events.send(UiEvent::Fatal(format!("复制管道句柄失败: {error}")));
            return;
        }
    };
    let (line_tx, line_rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        let reader = BufReader::new(read_pipe);
        for line in reader.lines() {
            match line {
                Ok(line) => {
                    if line_tx.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let mut writer = pipe;
    let profile = json!({
        "id": "sslvpn-lite-gui",
        "host": config.host,
        "port": config.port,
        "auth": "password",
        "username": config.username,
        "trusted_certs": if config.pin.trim().is_empty() { Vec::<String>::new() } else { vec![config.pin.trim().to_lowercase()] },
        "ignore_cert_errors": false,
    });
    let request = json!({
        "v": 2,
        "cmd": "connect",
        "profile": profile,
        "password": config.password,
        "otp": null,
        "auto_reconnect": config.auto_reconnect,
    });
    if let Err(error) = send_json(&mut writer, &request) {
        let _ = events.send(UiEvent::Fatal(error));
        return;
    }
    drop(request);

    let mut started = false;
    let mut stopping = false;
    let mut stop_deadline: Option<Instant> = None;

    loop {
        while let Ok(WorkerCommand::Stop) = commands.try_recv() {
            if !stopping {
                stopping = true;
                stop_deadline = Some(Instant::now() + Duration::from_secs(10));
                let _ = events.send(UiEvent::Disconnecting);
                if send_json(&mut writer, &json!({"v": 2, "cmd": "disconnect"})).is_err() {
                    return;
                }
            }
        }
        if stop_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            let _ = events.send(UiEvent::Fatal("断开超时，Helper 未响应".into()));
            break;
        }

        match line_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => {
                let Ok(frame) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                match frame.get("type").and_then(Value::as_str) {
                    Some("response") => {
                        if frame.get("ok").and_then(Value::as_bool) == Some(false) {
                            let message = text(&frame, "error").unwrap_or_else(|| "未知 Helper 错误".into());
                            let _ = events.send(UiEvent::Fatal(message));
                            break;
                        }
                    }
                    Some("event") => match frame.get("event").and_then(Value::as_str) {
                        Some("state") => {
                            let state = frame.get("state").and_then(Value::as_str).unwrap_or("");
                            match state {
                                "connecting" => {
                                    started = true;
                                    let resuming = frame.get("resuming").and_then(Value::as_bool) == Some(true);
                                    let _ = events.send(UiEvent::Connecting { resuming });
                                }
                                "connected" => {
                                    started = true;
                                    let ip = text(&frame, "ip").unwrap_or_default();
                                    let full_tunnel = frame.get("full_tunnel").and_then(Value::as_bool).unwrap_or(false);
                                    let dns_servers = frame
                                        .get("dns_servers")
                                        .and_then(Value::as_array)
                                        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                                        .unwrap_or_default();
                                    let _ = events.send(UiEvent::Connected { ip, full_tunnel, dns_servers });
                                }
                                "disconnected" if started => {
                                    let _ = events.send(UiEvent::Disconnected {
                                        reason: text(&frame, "reason"),
                                        cert_digest: text(&frame, "cert_digest"),
                                        cause: text(&frame, "cause"),
                                    });
                                    break;
                                }
                                "waiting-push" => {
                                    let _ = events.send(UiEvent::WaitingPush);
                                }
                                "waiting-otp" | "waiting-saml" => {
                                    let _ = events.send(UiEvent::WaitingOtp);
                                }
                                _ => {}
                            }
                        }
                        Some("log") => {
                            if let Some(line) = text(&frame, "line") {
                                let _ = events.send(UiEvent::Log(line));
                            }
                        }
                        Some("bandwidth") => {
                            let rx = frame.get("rx_bytes").and_then(Value::as_u64).unwrap_or(0);
                            let tx = frame.get("tx_bytes").and_then(Value::as_u64).unwrap_or(0);
                            let _ = events.send(UiEvent::Bandwidth { rx, tx });
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if started && !stopping {
                    let _ = events.send(UiEvent::Disconnected {
                        reason: Some("Helper 连接已关闭".into()),
                        cert_digest: None,
                        cause: None,
                    });
                }
                break;
            }
        }
    }
    // Guard drops here, ending the short-lived helper after its own teardown.
    let _ = &mut guard;
}
