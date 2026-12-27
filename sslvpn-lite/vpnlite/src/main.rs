//! SSL VPN Lite: a four-input front end for the vendored, MIT-licensed
//! vpnconnect-helper (FortiGate SSL VPN: HTTP login + PPP over TLS).
//!
//! The password is handed to the helper as one JSON line over its per-user
//! Windows named pipe. It is never written to disk or put on a command line.

#![cfg_attr(not(windows), allow(dead_code))]

use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const PIPE_PATH: &str = r"\\.\pipe\vpnconnect-helper";
const PASSWORD_ENV: &str = "SSLVPN_LITE_PASSWORD";
const PROBE_ENV: &str = "SSLVPN_LITE_PROBE";

const HELP: &str = "\
SSL VPN Lite — 最小 FortiGate SSL-VPN 客户端

用法（交互式）:
    sslvpn-lite.exe
会依次询问网关地址、端口、账号和密码（密码不回显）。

用法（四项参数）:
    sslvpn-lite.exe --host 网关地址 --port 端口 --user 账号
    密码由 SSLVPN_LITE_PASSWORD 环境变量或隐藏输入提示提供。
    也可写 --password 密码（不推荐：会出现在进程命令行）。

选项:
    --check         连接成功后立即断开并用退出码报告结果
    --probe         只验证登录和 PPP/IPCP 协商，不创建 Wintun 网卡（无需管理员）
    --pin <sha256>  固定网关证书的 SHA-256 指纹（可重复）；没有系统信任的证书时使用
    --insecure      约等于忽略证书校验（仅调试；不建议，--pin 更安全）
    --timeout <秒>  本次尝试的最长等待时间（默认 60）
    --help          显示本帮助

完整 VPN（创建 Wintun 适配器、设置路由/DNS）需要以管理员身份运行。
--probe 不修改系统网络，只证明账号、登录握手和 PPP 协商是否通过。
";

#[derive(Default)]
struct Options {
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
    password: Option<String>,
    check: bool,
    probe: bool,
    insecure: bool,
    pins: Vec<String>,
    timeout: u64,
    help: bool,
    disconnect: bool,
    helper: Option<PathBuf>,
}

fn main() {
    match real_main() {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("错误: {error}");
            std::process::exit(2);
        }
    }
}

fn real_main() -> Result<i32, String> {
    let mut options = parse_args()?;
    if options.help {
        print!("{HELP}");
        return Ok(0);
    }
    if options.disconnect {
        let mut pipe = OpenOptions::new()
            .read(true)
            .write(true)
            .open(PIPE_PATH)
            .map_err(|e| format!("无法打开 Helper 管道: {e}"))?;
        send_json(&mut pipe, &json!({"v": 2, "cmd": "disconnect"}))?;
        thread::sleep(Duration::from_secs(1));
        println!("[*] 已向正在运行的 Helper 发送 disconnect。");
        return Ok(0);
    }
    if options.probe {
        options.check = true;
    }
    fill_interactive(&mut options)?;
    if options.timeout == 0 {
        options.timeout = 60;
    }

    let helper = options.helper.clone().unwrap_or_else(default_helper);
    if !helper.is_file() {
        return Err(format!(
            "找不到 vpnconnect-helper.exe：{}\n请将它与 sslvpn-lite.exe 放在同一目录。",
            helper.display()
        ));
    }

    // Start the MIT-licensed engine in this console. In --probe mode it skips
    // only the Wintun/route step after a real PPP/IPCP negotiation succeeded.
    let mut command = Command::new(&helper);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    if options.probe {
        command.env(PROBE_ENV, "1");
    } else {
        command.env_remove(PROBE_ENV);
    }
    let mut child = ChildGuard(Some(
        command.spawn().map_err(|e| format!("启动 Helper 失败: {e}"))?,
    ));

    let pipe = match wait_for_pipe(Duration::from_secs(8)) {
        Ok(pipe) => pipe,
        Err(error) => return Err(error),
    };
    // Let the server see the first bytes before its Windows identity check.
    thread::sleep(Duration::from_millis(30));
    let read_pipe = pipe.try_clone().map_err(|e| format!("复制管道句柄失败: {e}"))?;
    let mut writer = pipe;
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

    let profile = json!({
        "id": "sslvpn-lite",
        "host": options.host.as_deref().unwrap_or_default(),
        "port": options.port.unwrap_or(443),
        "auth": "password",
        "username": options.username.as_deref().unwrap_or_default(),
        "trusted_certs": options.pins,
        "ignore_cert_errors": options.insecure,
    });
    let request = json!({
        "v": 2,
        "cmd": "connect",
        "profile": profile,
        "password": options.password.as_deref().unwrap_or_default(),
        "otp": null,
        "auto_reconnect": false,
    });
    send_json(&mut writer, &request)?;

    let timeout = Duration::from_secs(options.timeout);
    let deadline = Instant::now() + timeout;
    let mut saw_connecting = false;
    let mut connected = false;
    let mut probe_ok = false;
    let mut disconnect_sent = false;
    let mut exit_code = 1;

    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            eprintln!("超时：{} 秒内没有收到最终状态。", timeout.as_secs());
            break;
        }
        let line = match line_rx.recv_timeout(left) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => {
                eprintln!("超时：{} 秒内没有收到最终状态。", timeout.as_secs());
                break;
            }
            Err(RecvTimeoutError::Disconnected) => {
                eprintln!("Helper 连接已关闭。");
                break;
            }
        };
        let Ok(frame) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match frame.get("type").and_then(Value::as_str) {
            Some("response") => {
                if frame.get("ok").and_then(Value::as_bool) == Some(false) {
                    eprintln!(
                        "Helper 拒绝请求: {}",
                        frame
                            .get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown error")
                    );
                }
            }
            Some("event") => match frame.get("event").and_then(Value::as_str) {
                Some("state") => {
                    let state = frame.get("state").and_then(Value::as_str).unwrap_or("");
                    match state {
                        "connecting" => {
                            saw_connecting = true;
                            println!("[*] 正在登录并协商 SSL-VPN 隧道…");
                        }
                        "connected" if !connected => {
                            connected = true;
                            let ip = frame.get("ip").and_then(Value::as_str).unwrap_or("?");
                            let full = frame
                                .get("full_tunnel")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            println!(
                                "[+] 连接成功：隧道 IP {ip}，{}",
                                if full { "全流量进入 VPN" } else { "按网关下发的分流路由" }
                            );
                            if let Some(dns) = frame.get("dns_servers").and_then(Value::as_array) {
                                if !dns.is_empty() {
                                    let servers: Vec<String> = dns
                                        .iter()
                                        .filter_map(|d| d.as_str().map(str::to_owned))
                                        .collect();
                                    println!("    DNS: {}", servers.join(", "));
                                }
                            }
                            if options.check {
                                send_json(&mut writer, &json!({"v": 2, "cmd": "disconnect"}))?;
                                disconnect_sent = true;
                            } else {
                                print!("按 Enter 断开 VPN… ");
                                let _ = io::stdout().flush();
                                let mut enter = String::new();
                                let _ = io::stdin().read_line(&mut enter);
                                send_json(&mut writer, &json!({"v": 2, "cmd": "disconnect"}))?;
                                disconnect_sent = true;
                            }
                        }
                        "disconnected" if saw_connecting => {
                            if connected || probe_ok {
                                exit_code = 0;
                                if disconnect_sent || options.check {
                                    println!("[*] 已断开。");
                                }
                                break;
                            }
                            let reason = frame
                                .get("reason")
                                .and_then(Value::as_str)
                                .unwrap_or("网关断开（没有给出原因）");
                            eprintln!("[-] 连接失败: {reason}");
                            if let Some(digest) = frame.get("cert_digest").and_then(Value::as_str) {
                                eprintln!("    服务器证书 SHA-256: {digest}");
                                eprintln!("    如确认这是公司网关，可加 --pin {digest} 重试。");
                            }
                            if !options.probe {
                                eprintln!(
                                    "    提示：完整隧道需要管理员权限（创建 Wintun 网卡并配置路由）。\n    可先用 --probe 验证账号和协议是否正常。"
                                );
                            }
                            break;
                        }
                        "waiting-push" => {
                            println!("[*] 网关要求 FortiToken 手机推送，请在手机上确认（最长 60 秒）…");
                        }
                        "waiting-otp" => {
                            println!("[*] 网关要求一次性验证码；本四输入版本未提供 OTP 输入。");
                        }
                        "waiting-saml" => {
                            println!("[*] 网关要求浏览器 SAML 登录；本四输入版本未实现。");
                        }
                        _ => {}
                    }
                }
                Some("log") => {
                    let text = frame.get("line").and_then(Value::as_str).unwrap_or("");
                    if text.contains("SSLVPN_LITE_PROBE_OK") {
                        probe_ok = true;
                        println!("[+] 登录与 PPP/IPCP 协商通过（--probe：未创建虚拟网卡）。");
                    }
                    if !text.is_empty() {
                        println!("    {text}");
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    // Best-effort graceful disconnect if the caller gave up while connected.
    if connected && !disconnect_sent {
        let _ = send_json(&mut writer, &json!({"v": 2, "cmd": "disconnect"}));
    }
    if let Some(mut child) = child.0.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    Ok(exit_code)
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

fn default_helper() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("vpnconnect-helper.exe")
}

fn wait_for_pipe(timeout: Duration) -> Result<File, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match OpenOptions::new().read(true).write(true).open(PIPE_PATH) {
            Ok(file) => return Ok(file),
            Err(error) if Instant::now() >= deadline => {
                return Err(format!("无法连接 Helper 命名管道 {PIPE_PATH}: {error}"));
            }
            Err(_) => {}
        }
        thread::sleep(Duration::from_millis(100));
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

fn parse_args() -> Result<Options, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut options = Options::default();
    let mut positional = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let mut value = |name: &str| -> Result<String, String> {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| format!("{name} 后面缺少值"))
        };
        match arg {
            "-h" | "--help" => options.help = true,
            "--host" | "--gateway" => options.host = Some(value(arg)?),
            "--port" => {
                let text = value(arg)?;
                options.port = Some(
                    text.parse()
                        .map_err(|_| format!("端口不是有效数字: {text}"))?,
                );
            }
            "--user" | "--username" => options.username = Some(value(arg)?),
            "--password" => options.password = Some(value(arg)?),
            "--pin" => options.pins.push(value(arg)?),
            "--timeout" => {
                let text = value(arg)?;
                options.timeout = text
                    .parse()
                    .map_err(|_| format!("timeout 不是有效数字: {text}"))?;
            }
            "--helper" => options.helper = Some(PathBuf::from(value(arg)?)),
            "--check" => options.check = true,
            "--probe" => options.probe = true,
            "--disconnect" => options.disconnect = true,
            "--insecure" => options.insecure = true,
            other if other.starts_with('-') => return Err(format!("未知选项: {other}\n\n{HELP}")),
            other => positional.push(other.to_owned()),
        }
        i += 1;
    }
    if positional.len() > 4 {
        return Err("位置参数最多为：网关 端口 账号 [密码]".into());
    }
    if options.host.is_none() && !positional.is_empty() {
        options.host = Some(positional[0].clone());
    }
    if options.port.is_none() && positional.len() >= 2 {
        options.port = Some(
            positional[1]
                .parse()
                .map_err(|_| "第二个位置参数必须是端口号".to_string())?,
        );
    }
    if options.username.is_none() && positional.len() >= 3 {
        options.username = Some(positional[2].clone());
    }
    if options.password.is_none() && positional.len() >= 4 {
        options.password = Some(positional[3].clone());
    }
    for pin in &options.pins {
        if pin.len() != 64 || !pin.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("--pin 必须是 64 位 SHA-256 十六进制字符串: {pin}"));
        }
    }
    Ok(options)
}

fn fill_interactive(options: &mut Options) -> Result<(), String> {
    if options.host.is_none() {
        options.host = Some(prompt_line("网关地址: ")?);
    }
    if options.host.as_deref().unwrap_or_default().trim().is_empty() {
        return Err("网关地址不能为空".into());
    }
    if options.port.is_none() {
        let text = prompt_line("端口 [443]: ")?;
        let text = text.trim();
        options.port = Some(if text.is_empty() {
            443
        } else {
            text.parse().map_err(|_| format!("端口不是有效数字: {text}"))?
        });
    }
    if options.username.is_none() {
        options.username = Some(prompt_line("账号: ")?.trim().to_owned());
    }
    if options.username.as_deref().unwrap_or_default().is_empty() {
        return Err("账号不能为空".into());
    }
    if options.password.is_none() {
        if let Ok(value) = env::var(PASSWORD_ENV) {
            options.password = Some(value);
        } else {
            options.password = Some(
                rpassword::prompt_password("密码: ").map_err(|e| format!("读取密码失败: {e}"))?,
            );
        }
    }
    if options.password.as_deref().unwrap_or_default().is_empty() {
        return Err("密码不能为空".into());
    }
    Ok(())
}

fn prompt_line(prompt: &str) -> Result<String, String> {
    print!("{prompt}");
    io::stdout().flush().ok();
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|e| format!("读取输入失败: {e}"))?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}
