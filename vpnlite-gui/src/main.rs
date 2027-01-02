#![windows_subsystem = "windows"]

mod autostart;
mod credstore;
mod github;
mod settings;
mod worker;

use std::env;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, RichText};
use winit::dpi::LogicalSize;
use worker::{ConnectConfig, UiEvent, WorkerCommand, WorkerHandle};

const BLUE: Color32 = Color32::from_rgb(36, 99, 170);
const GREEN: Color32 = Color32::from_rgb(22, 130, 72);
const ORANGE: Color32 = Color32::from_rgb(190, 110, 15);
const RED: Color32 = Color32::from_rgb(185, 48, 48);
const GREY: Color32 = Color32::from_rgb(95, 105, 117);
const DEFAULT_WINDOW_SIZE: [f32; 2] = [720.0, 600.0];
const MIN_WINDOW_SIZE: [f32; 2] = [460.0, 360.0];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Connecting,
    Connected,
    Reconnecting,
    Disconnecting,
    Error,
}

impl Phase {
    fn title(self) -> &'static str {
        match self {
            Self::Idle => "未连接",
            Self::Connecting => "正在连接…",
            Self::Connected => "已连接",
            Self::Reconnecting => "连接中断，正在自动重连…",
            Self::Disconnecting => "正在断开…",
            Self::Error => "连接失败",
        }
    }
    fn color(self) -> Color32 {
        match self {
            Self::Idle | Self::Disconnecting => GREY,
            Self::Connecting | Self::Reconnecting => ORANGE,
            Self::Connected => GREEN,
            Self::Error => RED,
        }
    }
}

fn form_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let label_width = 76.0;
        ui.add_sized(
            [label_width, 22.0],
            egui::Label::new(RichText::new(label).strong()),
        );
        let width = ui.available_width().max(120.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| add(ui),
        );
    });
}

struct App {
    host: String,
    port: String,
    username: String,
    password: String,
    pin: String,
    show_password: bool,
    remember_password: bool,
    auto_reconnect: bool,
    auto_start: bool,
    profile_name: String,
    profiles: Vec<settings::Profile>,
    active_profile: usize,

    phase: Phase,
    detail: String,
    tunnel_ip: String,
    ip_copied_at: Option<Instant>,
    notice: Option<String>,
    notice_ok: bool,
    logs: Vec<String>,
    bandwidth: (u64, u64),
    worker: Option<WorkerHandle>,
    events_tx: Sender<UiEvent>,
    events_rx: Receiver<UiEvent>,
    auto_connect_once: bool,
    tray_connect_pending: bool,
    connection_profile_id: Option<String>,
    auto_pin_retry_pending: bool,
    auto_pin_retry_used: bool,
    screenshot_path: Option<String>,
    screenshot_delay: Duration,
    screenshot_done: bool,
    started_at: Instant,
    winit_window: Option<std::sync::Arc<winit::window::Window>>,
    tray: Option<tray::TrayIcon>,
    tray_tooltip: String,
    icon_connected: Option<bool>,
    hidden_to_tray: bool,
    quitting: bool,
    exit_cleanup_thread: std::sync::Arc<std::sync::Mutex<Option<std::thread::JoinHandle<()>>>>,
    instance_mutex: Option<usize>,
    waiting_for_previous_exit: bool,
    wait_exit_started_at: Instant,
    wait_autostart_after_claim: bool,
    update_tx: Sender<Result<Option<github::ReleaseInfo>, String>>,
    update_rx: Receiver<Result<Option<github::ReleaseInfo>, String>>,
    update_status: Option<String>,
    update_url: Option<String>,
    update_waiting: bool,
    pending_delete_profile_id: Option<String>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, autostart: bool) -> Self {
        install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        // `egui-winit` applies `ViewportBuilder::with_min_inner_size` as a physical size
        // calculated for the monitor the window was created on. winit keeps physical minimum
        // sizes unchanged across DPI changes, which would leave a 200%-scaled minimum on a
        // 100%-scaled monitor. Set the minimum in logical points here; winit re-scales it after
        // every `WM_DPICHANGED`.
        if let Some(window) = cc.winit_window() {
            window.set_min_inner_size(Some(LogicalSize::new(
                MIN_WINDOW_SIZE[0],
                MIN_WINDOW_SIZE[1],
            )));
        }
        let mut state = settings::load();
        state.normalize();
        let active_profile = state.active.min(state.profiles.len().saturating_sub(1));
        let active = &state.profiles[active_profile];
        let password = if active.remember_password {
            credstore::read(&active.id).unwrap_or_default()
        } else {
            String::new()
        };
        let (events_tx, events_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let tray = make_tray_icon(false)
            .and_then(|icon| {
                tray::TrayIconBuilder::new()
                    .with_tooltip("SSL VPN Lite — 未连接")
                    .with_icon(icon)
                    .build()
                    .map_err(|e| e.to_string())
            })
            .ok();
        let mut app = Self {
            profile_name: active.name.clone(),
            host: active.host.clone(),
            port: active.port.to_string(),
            username: active.username.clone(),
            password,
            pin: active.pin.clone(),
            show_password: false,
            remember_password: active.remember_password,
            auto_reconnect: active.auto_reconnect,
            auto_start: autostart::is_enabled(),
            profiles: state.profiles,
            active_profile,
            phase: Phase::Idle,
            detail: String::new(),
            tunnel_ip: String::new(),
            ip_copied_at: None,
            notice: None,
            notice_ok: true,
            logs: Vec::new(),
            bandwidth: (0, 0),
            worker: None,
            events_tx,
            events_rx,
            auto_connect_once: false,
            tray_connect_pending: false,
            connection_profile_id: None,
            auto_pin_retry_pending: false,
            auto_pin_retry_used: false,
            screenshot_path: std::env::var("SSLVPN_LITE_SCREENSHOT").ok(),
            screenshot_delay: Duration::from_millis(
                std::env::var("SSLVPN_LITE_SCREENSHOT_DELAY_MS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(3000),
            ),
            screenshot_done: false,
            started_at: Instant::now(),
            winit_window: cc.winit_window().cloned(),
            tray,
            tray_tooltip: "SSL VPN Lite — 未连接".into(),
            icon_connected: None,
            hidden_to_tray: false,
            quitting: false,
            exit_cleanup_thread: std::sync::Arc::new(std::sync::Mutex::new(None)),
            instance_mutex: None,
            waiting_for_previous_exit: false,
            wait_exit_started_at: Instant::now(),
            wait_autostart_after_claim: false,
            update_tx,
            update_rx,
            update_status: None,
            update_url: None,
            update_waiting: false,
            pending_delete_profile_id: None,
        };
        if app.remember_password && !app.password.is_empty() {
            app.push_log("已从 Windows 凭据管理器载入保存的密码。");
        }
        if autostart {
            app.auto_connect_once = true;
        }
        // README screenshot only: pretend to be connected with made-up data. No network activity.
        if std::env::var_os("SSLVPN_LITE_DEMO").is_some() {
            app.phase = Phase::Connected;
            app.tunnel_ip = "10.0.0.5".into();
            app.detail = "按网关下发的分流路由".into();
            app.bandwidth = (1_030_000, 38_900);
            app.logs = vec![
                "已从 Windows 凭据管理器载入保存的密码。".into(),
                "开始连接…".into(),
                "connecting to vpn.example.com:443".into(),
                "routes from the gateway: 10.20.0.0/24, 10.20.1.0/24, 10.20.2.0/24, 10.20.3.0/24, 10.20.4.0/24 and 37 more".into(),
                "routes through the tunnel: 10.20.0.0/24, 10.20.1.0/24, 10.20.2.0/24, 10.20.3.0/24, 10.20.4.0/24 and 37 more".into(),
                "连接成功。".into(),
            ];
        }
        app.sync_icons();
        app
    }

    fn sync_icons(&mut self) {
        let connected = self.phase == Phase::Connected;
        if self.icon_connected == Some(connected) {
            return;
        }
        if let Ok(icon) = make_tray_icon(connected) {
            if let Some(tray) = &self.tray {
                let _ = tray.set_icon(Some(icon));
            }
        }
        if let Some(window) = &self.winit_window {
            if let Some(icon) = make_window_icon(connected) {
                // winit 的 set_window_icon 只设置 ICON_SMALL（标题栏），任务栏用的是 ICON_BIG。
                window.set_window_icon(Some(icon.clone()));
                #[cfg(target_os = "windows")]
                {
                    use winit::platform::windows::WindowExtWindows;
                    window.set_taskbar_icon(Some(icon));
                }
            }
        }
        self.icon_connected = Some(connected);
    }

    fn push_log(&mut self, line: impl Into<String>) {
        self.logs.push(line.into());
        if self.logs.len() > 200 {
            self.logs.drain(0..100);
        }
    }

    fn set_notice(&mut self, text: impl Into<String>, ok: bool) {
        self.notice = Some(text.into());
        self.notice_ok = ok;
    }

    fn parsed_port(&self) -> Result<u16, String> {
        self.port.trim().parse::<u16>().map_err(|_| "端口必须是 1–65535 的数字".into())
    }

    fn has_valid_pin(&self) -> Result<(), String> {
        let pin = self.pin.trim();
        if !pin.is_empty() && (pin.len() != 64 || !pin.bytes().all(|b| b.is_ascii_hexdigit())) {
            Err("证书指纹必须是 64 位 SHA-256 十六进制字符串".into())
        } else {
            Ok(())
        }
    }

    fn sync_active_profile(&mut self) {
        let port = self.port.trim().parse::<u16>().ok();
        if let Some(profile) = self.profiles.get_mut(self.active_profile) {
            profile.name = self.profile_name.trim().to_string();
            profile.host = self.host.trim().to_string();
            if let Some(port) = port {
                profile.port = port;
            }
            profile.username = self.username.trim().to_string();
            profile.pin = self.pin.trim().to_string();
            profile.auto_reconnect = self.auto_reconnect;
            profile.remember_password = self.remember_password;
            profile.password = self.password.clone();
        }
    }

    fn saved_state(&self) -> settings::SavedState {
        settings::SavedState {
            version: 1,
            active: self.active_profile,
            profiles: self.profiles.clone(),
        }
    }

    fn load_active_profile(&mut self) {
        let Some(profile) = self.profiles.get(self.active_profile).cloned() else {
            return;
        };
        let stored = if profile.remember_password {
            credstore::read(&profile.id).unwrap_or_default()
        } else {
            String::new()
        };
        self.profile_name = profile.name;
        self.host = profile.host;
        self.port = profile.port.to_string();
        self.username = profile.username;
        self.pin = profile.pin;
        self.auto_reconnect = profile.auto_reconnect;
        self.remember_password = profile.remember_password;
        self.password = if !stored.is_empty() {
            stored
        } else {
            profile.password
        };
        self.show_password = false;
        self.auto_pin_retry_pending = false;
        self.auto_pin_retry_used = false;
    }

    fn save_profiles_only(&mut self) -> Result<(), String> {
        self.sync_active_profile();
        settings::save(&self.saved_state())
    }

    fn switch_to_profile(&mut self, index: usize) {
        if self.worker.is_some() || index == self.active_profile || index >= self.profiles.len() {
            return;
        }
        self.sync_active_profile();
        self.active_profile = index;
        self.load_active_profile();
        self.phase = Phase::Idle;
        self.detail.clear();
        self.notice = None;
        if let Err(error) = self.save_profiles_only() {
            self.set_notice(format!("切换配置后保存失败：{error}"), false);
        }
    }

    fn next_profile_id(&self) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let base = format!("p{nanos:x}");
        let mut id = base.clone();
        let mut suffix = 2;
        while self.profiles.iter().any(|profile| profile.id == id) {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        id
    }

    fn add_profile(&mut self) {
        if self.worker.is_some() {
            return;
        }
        self.sync_active_profile();
        let mut number = self.profiles.len() + 1;
        let mut name = format!("配置 {number}");
        while self.profiles.iter().any(|profile| profile.name == name) {
            number += 1;
            name = format!("配置 {number}");
        }
        let profile = settings::Profile {
            id: self.next_profile_id(),
            name,
            port: 443,
            auto_reconnect: true,
            remember_password: true,
            ..Default::default()
        };
        self.profiles.push(profile);
        self.active_profile = self.profiles.len() - 1;
        self.load_active_profile();
        self.phase = Phase::Idle;
        self.detail.clear();
        self.set_notice(
            "已新建配置。填写网关、账号和密码后点“连接”。",
            true,
        );
        if let Err(error) = self.save_profiles_only() {
            self.set_notice(format!("新建配置后保存失败：{error}"), false);
        }
    }

    fn delete_active_profile(&mut self) {
        if self.worker.is_some() {
            return;
        }
        if self.profiles.len() <= 1 {
            self.set_notice("至少保留一个配置。", false);
            return;
        }
        self.sync_active_profile();
        let removed = self.profiles.remove(self.active_profile);
        let _ = credstore::delete(&removed.id);
        if self.active_profile >= self.profiles.len() {
            self.active_profile = self.profiles.len() - 1;
        }
        self.load_active_profile();
        self.phase = Phase::Idle;
        self.detail.clear();
        self.notice = None;
        if let Err(error) = self.save_profiles_only() {
            self.set_notice(format!("删除配置后保存失败：{error}"), false);
        }
    }

    fn save_all(&mut self) -> Result<(), String> {
        self.sync_active_profile();
        let _ = self.parsed_port()?;
        self.has_valid_pin()?;
        if self.remember_password && self.password.is_empty() {
            return Err("要保存密码，请先输入密码".into());
        }
        let state = self.saved_state();
        settings::save(&state)?;
        for profile in &self.profiles {
            if profile.remember_password {
                if !profile.password.is_empty() {
                    credstore::save(&profile.id, &profile.username, &profile.password)?;
                }
            } else {
                credstore::delete(&profile.id)?;
            }
        }
        Ok(())
    }

    fn start_connection(&mut self) {
        self.start_connection_inner(false);
    }

    fn start_connection_inner(&mut self, auto_pin_retry: bool) {
        if self.worker.is_some() {
            return;
        }
        if !auto_pin_retry {
            self.auto_pin_retry_pending = false;
            self.auto_pin_retry_used = false;
            self.notice = None;
        }
        let host = self.host.trim().to_string();
        let username = self.username.trim().to_string();
        if host.is_empty() || username.is_empty() {
            self.phase = Phase::Error;
            self.detail = "请填写网关地址和账号".into();
            return;
        }
        let port = match self.parsed_port() {
            Ok(port) if port != 0 => port,
            Ok(_) => {
                self.phase = Phase::Error;
                self.detail = "端口必须是 1–65535 的数字".into();
                return;
            }
            Err(error) => {
                self.phase = Phase::Error;
                self.detail = error;
                return;
            }
        };
        if let Err(error) = self.has_valid_pin() {
            self.phase = Phase::Error;
            self.detail = error;
            return;
        }
        if self.password.is_empty() {
            self.phase = Phase::Error;
            self.detail = "请输入密码".into();
            return;
        }

        // Saving before connect is what "记住密码" means in a one-click client.
        if self.remember_password {
            if let Err(error) = self.save_all() {
                self.set_notice(format!("设置保存失败（仍会尝试连接）：{error}"), false);
            }
        } else if let Err(error) = self.save_all() {
            self.set_notice(format!("设置保存失败：{error}"), false);
        }

        let config = ConnectConfig {
            host,
            port,
            username,
            password: self.password.clone(),
            pin: self.pin.trim().to_string(),
            auto_reconnect: self.auto_reconnect,
        };
        self.phase = Phase::Connecting;
        self.detail = "正在登录并协商 SSL-VPN 隧道…".into();
        self.bandwidth = (0, 0);
        self.push_log(if auto_pin_retry {
            "证书指纹已自动固定，正在重试连接…"
        } else {
            "开始连接…"
        });
        self.connection_profile_id = self
            .profiles
            .get(self.active_profile)
            .map(|profile| profile.id.clone());
        self.worker = Some(worker::start(config, self.events_tx.clone()));
    }

    fn tray_profile_items(&self) -> Vec<TrayProfileMenuItem> {
        self.profiles
            .iter()
            .enumerate()
            .map(|(index, profile)| {
                let is_active = index == self.active_profile;
                let raw_name = if is_active { self.profile_name.trim() } else { profile.name.trim() };
                let name = if raw_name.is_empty() {
                    format!("配置 {}", index + 1)
                } else {
                    raw_name.to_string()
                };
                let host = if is_active { self.host.trim() } else { profile.host.trim() };
                let username = if is_active { self.username.trim() } else { profile.username.trim() };
                let mut password_ok = is_active && !self.password.is_empty();
                if !password_ok && profile.remember_password {
                    password_ok = credstore::read(&profile.id).map(|p| !p.is_empty()).unwrap_or(false);
                }
                let mut missing = Vec::new();
                if host.is_empty() {
                    missing.push("网关");
                }
                if username.is_empty() {
                    missing.push("账号");
                }
                if !password_ok {
                    missing.push("密码");
                }
                let enabled = missing.is_empty();
                let label = if enabled {
                    name
                } else {
                    format!("{name}（缺{}）", missing.join("、"))
                };
                let connected_here = self.worker.is_some()
                    && self.phase != Phase::Disconnecting
                    && self.connection_profile_id.as_deref() == Some(profile.id.as_str());
                TrayProfileMenuItem {
                    label,
                    checked: connected_here,
                    enabled,
                }
            })
            .collect()
    }

    fn connect_profile_from_tray(&mut self, index: usize) {
        if self.quitting || index >= self.profiles.len() {
            return;
        }
        if self.phase == Phase::Connected
            && self.connection_profile_id.as_deref()
                == self.profiles.get(index).map(|p| p.id.as_str())
        {
            return;
        }
        if index != self.active_profile {
            self.sync_active_profile();
            self.active_profile = index;
            self.load_active_profile();
            let _ = self.save_profiles_only();
        }
        self.notice = None;
        self.auto_pin_retry_pending = false;
        self.auto_pin_retry_used = false;
        if self.worker.is_some() {
            self.tray_connect_pending = true;
            self.request_stop();
            self.phase = Phase::Disconnecting;
            self.detail = "正在断开当前连接，随后连接所选配置…".into();
        } else {
            self.tray_connect_pending = false;
            self.start_connection();
        }
    }

    fn request_stop(&mut self) {
        if let Some(worker) = &self.worker {
            let _ = worker.command.send(WorkerCommand::Stop);
            self.auto_pin_retry_pending = false;
            self.connection_profile_id = None;
            self.phase = Phase::Disconnecting;
            self.detail = "正在断开并恢复网络…".into();
        }
    }

    fn begin_quit(&mut self, ctx: &egui::Context) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        self.auto_connect_once = false;
        self.tray_connect_pending = false;
        self.auto_pin_retry_pending = false;
        self.phase = Phase::Disconnecting;
        self.detail = "正在退出，后台清理网络与路由…".into();
        if let Some(worker) = self.worker.take() {
            let _ = worker.command.send(WorkerCommand::Quit);
            let cleanup_slot = self.exit_cleanup_thread.clone();
            // 独立的 OS 线程负责计时与收尾，不依赖隐藏/关闭后的 UI 事件循环回调。
            let handle = std::thread::spawn(move || {
                worker.wait_or_kill_helper(Duration::from_secs(4));
                // 用内核级自终止直接结束整个进程并释放单实例互斥锁，避免 CRT exit() 与后台 IO 锁互等。
                unsafe {
                    windows_sys::Win32::System::Threading::TerminateProcess(
                        windows_sys::Win32::System::Threading::GetCurrentProcess(),
                        0,
                    );
                }
                std::process::exit(0);
            });
            {
                let mut slot = cleanup_slot.lock().unwrap_or_else(|e| e.into_inner());
                *slot = Some(handle);
            }
        }
        self.tray.take();
        // 窗口真正销毁立即消失（close_requested 检查已放行 quitting 状态）；
        // 若有后台清理，main() 在 eframe 退出后继续挂起等待守护线程。
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn start_update_check(&mut self) {
        if self.update_waiting {
            return;
        }
        self.update_waiting = true;
        self.update_status = Some("正在从 GitHub 检查更新…".into());
        self.update_url = None;
        let tx = self.update_tx.clone();
        std::thread::spawn(move || {
            let result = github::latest_release();
            let _ = tx.send(result);
        });
    }

    fn poll_events(&mut self) {
        while let Ok(event) = self.events_rx.try_recv() {
            match event {
                UiEvent::Log(line) => {
                    let short = summarize_log(&line);
                    if !short.is_empty() {
                        self.push_log(short);
                    }
                }
                UiEvent::Connecting { resuming } => {
                    if resuming {
                        self.phase = Phase::Reconnecting;
                        self.detail = "连接中断，正在自动重连…".into();
                        self.push_log("连接中断，Helper 正在自动重连…");
                    } else if self.phase != Phase::Disconnecting {
                        self.phase = Phase::Connecting;
                        self.detail = "正在登录并协商 SSL-VPN 隧道…".into();
                    }
                }
                UiEvent::Connected { ip, full_tunnel, dns_servers } => {
                    let was_reconnecting = self.phase == Phase::Reconnecting;
                    self.phase = Phase::Connected;
                    self.tunnel_ip = ip.to_string();
                    self.detail = (if full_tunnel {
                        "全流量进入 VPN"
                    } else {
                        "按网关下发的分流路由"
                    })
                    .to_string();
                    if !dns_servers.is_empty() {
                        self.detail = format!("{} · DNS {}", self.detail, dns_servers.join(", "));
                    }
                    self.bandwidth = (0, 0);
                    self.push_log(if was_reconnecting { "自动重连成功，隧道已恢复。" } else { "连接成功。" });
                }
                UiEvent::WaitingPush => {
                    self.phase = Phase::Connecting;
                    self.detail = "等待手机上的 FortiToken 推送确认…".into();
                }
                UiEvent::WaitingOtp => {
                    self.phase = Phase::Error;
                    self.detail = "网关要求一次性验证码；本简易界面只支持用户名密码。".into();
                }
                UiEvent::Disconnecting => {
                    self.phase = Phase::Disconnecting;
                    self.detail = "正在断开并恢复网络…".into();
                }
                UiEvent::Disconnected { reason, cert_digest, cause: _ } => {
                    let requested = self.phase == Phase::Disconnecting;
                    if requested {
                        self.phase = Phase::Idle;
                        self.detail = "已断开".into();
                    } else if let Some(reason) = reason {
                        self.phase = Phase::Error;
                        self.detail = reason.clone();
                        if let Some(digest) = cert_digest {
                            let pin_was_empty = self.pin.trim().is_empty();
                            let valid_digest = digest.len() == 64
                                && digest.bytes().all(|byte| byte.is_ascii_hexdigit());
                            self.pin = digest.clone();
                            if pin_was_empty && valid_digest && !self.auto_pin_retry_used && !self.quitting {
                                self.auto_pin_retry_used = true;
                                self.auto_pin_retry_pending = true;
                                self.phase = Phase::Connecting;
                                self.detail = "证书不受系统信任，已自动固定指纹，正在重新连接…".into();
                                self.set_notice(
                                    format!("已自动固定网关证书 SHA-256 指纹 {digest}，正在重试连接。"),
                                    true,
                                );
                                self.push_log("网关证书不受系统信任，已自动固定 SHA-256 指纹并重试一次。");
                            } else {
                                self.set_notice(
                                    format!("证书与已保存的指纹不一致。已填入新的 SHA-256 指纹 {digest}，请确认是公司网关后再次点连接。"),
                                    false,
                                );
                            }
                        }
                    } else {
                        self.phase = Phase::Idle;
                        self.detail = "已断开".into();
                    }
                }
                UiEvent::Bandwidth { rx, tx } => self.bandwidth = (rx, tx),
                UiEvent::Fatal(message) => {
                    self.phase = Phase::Error;
                    self.detail = message.clone();
                    self.set_notice(message, false);
                }
                UiEvent::Ended => {
                    if let Some(worker) = self.worker.take() {
                        if worker.join.is_finished() {
                            let _ = worker.join.join();
                        }
                    }
                    self.connection_profile_id = None;
                    if self.tray_connect_pending && !self.quitting {
                        self.tray_connect_pending = false;
                        self.auto_pin_retry_pending = false;
                        self.start_connection();
                        if self.worker.is_some() {
                            self.phase = Phase::Connecting;
                            self.detail = "已切换配置，正在重新连接…".into();
                        }
                    } else if self.auto_pin_retry_pending && !self.quitting {
                        self.auto_pin_retry_pending = false;
                        self.start_connection_inner(true);
                        if self.worker.is_some() {
                            self.phase = Phase::Connecting;
                            self.detail = "证书已自动固定，正在重新连接…".into();
                        }
                    } else if self.phase == Phase::Connecting {
                        self.phase = Phase::Error;
                        self.detail = "连接已结束".into();
                    }
                }
            }
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let mut connect_clicked = false;
        let mut disconnect_clicked = false;
        let mut hide_clicked = false;
        let mut quit_clicked = false;
        let mut update_clicked = false;
        let mut feedback_clicked = false;
        let mut release_clicked = false;
        let mut switch_profile = None;
        let mut add_profile_clicked = false;
        let mut delete_profile_clicked = false;
        let old_auto_start = self.auto_start;

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.heading(RichText::new("SSL VPN Lite").size(28.0).strong().color(BLUE));
                        ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).color(GREY));
                        if ui.button("检测更新").clicked() { update_clicked = true; }
                        if ui.button("问题反馈").clicked() { feedback_clicked = true; }
                    });
                    ui.label(RichText::new("极简 FortiGate SSL-VPN 客户端 · by:仰晨556").color(GREY));
                    if let Some(status) = &self.update_status {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(status).color(BLUE));
                            if self.update_url.is_some() && ui.button("打开发行页").clicked() { release_clicked = true; }
                        });
                    }
                    ui.add_space(8.0);

                    ui.group(|ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("●").size(24.0).color(self.phase.color()));
                            ui.heading(RichText::new(self.phase.title()).color(self.phase.color()));
                            if self.phase == Phase::Connected {
                                ui.label(format!("↓ {}   ↑ {}", format_bytes(self.bandwidth.0), format_bytes(self.bandwidth.1)));
                            }
                        });
                        if self.phase == Phase::Connected && !self.tunnel_ip.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("隧道 IP");
                                let copied = self
                                    .ip_copied_at
                                    .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
                                let label = if copied {
                                    format!("{} ✓", self.tunnel_ip)
                                } else {
                                    self.tunnel_ip.clone()
                                };
                                let accent = if copied { GREEN } else { BLUE };
                                let fill = if copied {
                                    Color32::from_rgb(232, 246, 238)
                                } else {
                                    Color32::from_rgb(234, 241, 252)
                                };
                                let button = egui::Button::new(RichText::new(label).color(accent).strong())
                                    .fill(fill)
                                    .stroke(egui::Stroke::new(1.0, accent));
                                let hint = if copied { "已复制到剪贴板" } else { "点击复制隧道 IP" };
                                if ui.add(button).on_hover_text(hint).clicked() {
                                    ui.ctx().copy_text(self.tunnel_ip.clone());
                                    self.ip_copied_at = Some(Instant::now());
                                }
                                if !self.detail.is_empty() {
                                    ui.label(format!("· {}", self.detail));
                                }
                            });
                        } else if !self.detail.is_empty() {
                            ui.label(&self.detail);
                        }
                        if let Some(notice) = &self.notice {
                            ui.label(RichText::new(notice).color(if self.notice_ok { GREEN } else { RED }));
                        }
                    });
                    ui.add_space(10.0);

                    let editable = self.worker.is_none();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("配置").strong());
                        ui.add_enabled_ui(editable, |ui| {
                            for (index, profile) in self.profiles.iter().enumerate() {
                                let name = if index == self.active_profile {
                                    self.profile_name.trim()
                                } else {
                                    profile.name.trim()
                                };
                                let label = if name.is_empty() {
                                    if profile.host.trim().is_empty() {
                                        format!("配置 {}", index + 1)
                                    } else {
                                        profile.host.clone()
                                    }
                                } else {
                                    name.to_string()
                                };
                                if ui
                                    .selectable_label(index == self.active_profile, label)
                                    .clicked()
                                {
                                    switch_profile = Some(index);
                                }
                            }
                            if ui.button("+ 新建配置").clicked() {
                                add_profile_clicked = true;
                            }
                            if ui.button("删除当前").clicked() {
                                delete_profile_clicked = true;
                            }
                        });
                    });
                    if let Some(index) = switch_profile {
                        self.switch_to_profile(index);
                    }
                    if add_profile_clicked {
                        self.add_profile();
                    }
                    if delete_profile_clicked {
                        if self.profiles.len() <= 1 {
                            self.set_notice("至少保留一个配置。", false);
                        } else if self.worker.is_none() {
                            self.pending_delete_profile_id = self
                                .profiles
                                .get(self.active_profile)
                                .map(|profile| profile.id.clone());
                        }
                    }
                    ui.add_space(6.0);

                    ui.add_enabled_ui(editable, |ui| {
                        form_row(ui, "配置名称", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.profile_name)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("例如：公司 VPN"),
                            );
                        });
                        form_row(ui, "网关地址", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.host)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("公司 VPN 网关地址，例如 vpn.example.com"),
                            );
                        });
                        form_row(ui, "端口", |ui| {
                            ui.add_sized(
                                [140.0, 24.0],
                                egui::TextEdit::singleline(&mut self.port),
                            );
                        });
                        form_row(ui, "账号", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.username)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                        form_row(ui, "密码", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.password)
                                    .desired_width(f32::INFINITY)
                                    .password(!self.show_password),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(84.0);
                            ui.checkbox(&mut self.show_password, "显示密码");
                        });

                        ui.add_space(4.0);
                        if ui.checkbox(&mut self.remember_password, "记住密码").changed()
                            && !self.remember_password
                        {
                            if let Some(profile) = self.profiles.get(self.active_profile) {
                                let _ = credstore::delete(&profile.id);
                            }
                        }
                        ui.label(RichText::new("密码写入 Windows 凭据管理器").small().color(GREY));
                        ui.checkbox(&mut self.auto_reconnect, "断线后自动重连");
                        ui.checkbox(&mut self.auto_start, "开机自动启动");

                        egui::CollapsingHeader::new("高级：服务器证书指纹（通常无需填写）")
                            .default_open(!self.pin.is_empty())
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.pin)
                                        .desired_width(f32::INFINITY)
                                        .hint_text("留空自动处理；仅证书更换或手动覆盖时填 64 位 SHA-256"),
                                );
                                ui.label(RichText::new("首次遇到不受信任的证书会自动固定并重试一次；已有指纹与网关不匹配时不会静默更换。这是证书固定，不是关闭 TLS 校验。").small().color(GREY));
                            });
                    });

                    ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if self.worker.is_some() {
                    let disconnecting = self.phase == Phase::Disconnecting;
                    let label = if disconnecting { "正在断开…" } else { "断开连接" };
                    let mut button = egui::Button::new(RichText::new(label).size(17.0).color(Color32::WHITE));
                    if !disconnecting {
                        button = button.fill(RED);
                    }
                    if ui.add_enabled(!disconnecting, button).clicked() {
                        disconnect_clicked = true;
                    }
                } else if ui
                    .add(egui::Button::new(RichText::new("连接").size(17.0).color(Color32::WHITE)).fill(BLUE))
                    .clicked()
                {
                    connect_clicked = true;
                }
                if ui.button("隐藏到托盘").clicked() {
                    hide_clicked = true;
                }
                if ui.button("退出").clicked() {
                    quit_clicked = true;
                }
                ui.label(RichText::new("设置文件: %APPDATA%\\SSLVPNLite\\settings.json").small().color(GREY));
            });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.label(RichText::new("运行日志").strong());
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            if self.logs.is_empty() {
                                ui.label(RichText::new("（暂无）").color(GREY));
                            }
                            for line in &self.logs {
                                ui.label(RichText::new(line).monospace().size(12.0).color(Color32::from_rgb(60, 72, 85)));
                            }
                        });
                });
        });

        let auto_start_changed = self.auto_start != old_auto_start;
        if auto_start_changed {
            match autostart::set_enabled(self.auto_start) {
                Ok(()) => {
                    self.set_notice(
                        if self.auto_start {
                            "已启用开机自动启动：登录 Windows 后将以最高权限启动并自动连接。"
                        } else {
                            "已取消开机自动启动。"
                        },
                        true,
                    );
                    let _ = self.save_all();
                }
                Err(error) => {
                    self.auto_start = old_auto_start;
                    self.set_notice(format!("开机自动启动设置失败：{error}"), false);
                }
            }
        }
        if connect_clicked { self.start_connection(); }
        if disconnect_clicked { self.request_stop(); }
        if hide_clicked {
            self.hidden_to_tray = true;
            self.set_notice("已隐藏到系统托盘；单击托盘图标可恢复窗口。", true);
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(false));
            native_hide_window();
        }
        if quit_clicked {
            self.begin_quit(ui.ctx());
        }
        if update_clicked { self.start_update_check(); }
        if feedback_clicked { open_url(github::ISSUES_URL); }
        if release_clicked {
            if let Some(url) = &self.update_url { open_url(url); }
        }

        if let Some(target_id) = self.pending_delete_profile_id.clone() {
            let target_index = self.profiles.iter().position(|p| p.id == target_id);
            if let Some(target_index) = target_index {
                let target_profile = &self.profiles[target_index];
                let target_label = if target_profile.name.trim().is_empty() {
                    if target_profile.host.trim().is_empty() {
                        format!("配置 {}", target_index + 1)
                    } else {
                        target_profile.host.trim().to_string()
                    }
                } else {
                    target_profile.name.trim().to_string()
                };
                let mut confirm_now = false;
                let mut cancel_now = false;
                egui::Window::new(RichText::new("确认删除配置").color(RED).strong())
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ui.ctx(), |ui| {
                        ui.set_min_width(340.0);
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(format!("确定要删除配置「{target_label}」吗？"))
                                .size(15.0)
                                .strong(),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(
                                "该配置在 Windows 凭据管理器中保存的密码也会一并清除，删除后无法恢复。",
                            )
                            .size(13.0)
                            .color(GREY),
                        );
                        ui.add_space(16.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("确认删除").color(Color32::WHITE))
                                        .fill(RED),
                                )
                                .clicked()
                            {
                                confirm_now = true;
                            }
                            ui.add_space(8.0);
                            if ui.button("取消").clicked() {
                                cancel_now = true;
                            }
                        });
                    });
                if confirm_now {
                    self.pending_delete_profile_id = None;
                    if self.active_profile != target_index {
                        self.sync_active_profile();
                        self.active_profile = target_index;
                        self.load_active_profile();
                    }
                    self.delete_active_profile();
                    if self.notice.is_none() {
                        self.set_notice("已删除该配置。", true);
                    }
                } else if cancel_now || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.pending_delete_profile_id = None;
                }
            } else {
                self.pending_delete_profile_id = None;
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.waiting_for_previous_exit {
            if ctx.input(|i| i.viewport().close_requested()) {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            if let Some(handle) = try_open_instance_mutex() {
                self.instance_mutex = Some(handle);
                self.waiting_for_previous_exit = false;
                self.auto_connect_once = self.wait_autostart_after_claim;
                self.push_log("上一次 VPN 后台清理已完成，继续启动。");
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
        }
        // Title-bar X means "hide to tray", not "exit": the tunnel lives in the
        // worker thread and must keep running while the window is hidden.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            native_hide_window();
            self.hidden_to_tray = true;
        }
        while let Ok(event) = tray::TrayIconEvent::receiver().try_recv() {
            if self.quitting {
                continue;
            }
            let show = matches!(
                &event,
                tray::TrayIconEvent::Click {
                    button: tray::MouseButton::Left,
                    button_state: tray::MouseButtonState::Up,
                    ..
                } | tray::TrayIconEvent::DoubleClick {
                    button: tray::MouseButton::Left,
                    ..
                }
            );
            let open_menu = matches!(
                &event,
                tray::TrayIconEvent::Click {
                    button: tray::MouseButton::Right,
                    button_state: tray::MouseButtonState::Up,
                    ..
                }
            );
            if show {
                self.hidden_to_tray = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                native_show_window();
            }
            if open_menu {
                let profile_items = self.tray_profile_items();
                let disconnect_checked = self.worker.is_none() || self.phase == Phase::Disconnecting;
                match show_tray_context_menu(&profile_items, disconnect_checked) {
                    Some(TrayMenuChoice::Show) => {
                        self.hidden_to_tray = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        native_show_window();
                    }
                    Some(TrayMenuChoice::Disconnect) => {
                        self.tray_connect_pending = false;
                        self.request_stop();
                    }
                    Some(TrayMenuChoice::ConnectProfile(index)) => {
                        self.connect_profile_from_tray(index);
                    }
                    Some(TrayMenuChoice::Quit) => {
                        self.begin_quit(ctx);
                    }
                    None => {}
                }
            }
        }
        self.poll_events();
        self.sync_icons();
        if self.quitting {
            return;
        }
        while let Ok(result) = self.update_rx.try_recv() {
            self.update_waiting = false;
            match result {
                Ok(Some(release)) => {
                    if github::is_newer(&release.tag, env!("CARGO_PKG_VERSION")) {
                        self.update_status = Some(format!("发现新版本 {}（当前 v{}）", release.tag, env!("CARGO_PKG_VERSION")));
                        self.update_url = Some(release.url);
                    } else {
                        self.update_status = Some(format!("已是最新版本 v{}（GitHub 最新 {}）", env!("CARGO_PKG_VERSION"), release.tag));
                        self.update_url = None;
                    }
                }
                Ok(None) => self.update_status = Some("GitHub 上还没有发行版".into()),
                Err(error) => self.update_status = Some(format!("检测更新失败：{error}")),
            }
        }
        let tooltip = format!("SSL VPN Lite — {}", self.phase.title());
        if tooltip != self.tray_tooltip {
            if let Some(tray) = &self.tray {
                let _ = tray.set_tooltip(Some(tooltip.clone()));
            }
            self.tray_tooltip = tooltip;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.waiting_for_previous_exit {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(110.0);
                    ui.add(egui::Spinner::new().size(38.0).color(BLUE));
                    ui.add_space(18.0);
                    ui.heading(RichText::new("正在等待上一次退出完成…").size(22.0).strong().color(BLUE));
                    ui.add_space(10.0);
                    ui.label(RichText::new("上一次 VPN 正在后台清理网络与路由（通常几秒内完成），完成后本窗口会自动进入主界面，无需重复双击。").size(14.0).color(GREY));
                    if self.wait_exit_started_at.elapsed() >= Duration::from_secs(12) {
                        ui.add_space(16.0);
                        if ui.button("旧进程似乎卡住，点此直接打开").clicked() {
                            self.waiting_for_previous_exit = false;
                            self.auto_connect_once = self.wait_autostart_after_claim;
                        }
                    }
                });
            });
            return;
        }
        if self.quitting {
            return;
        }
        self.draw(ui);
        if self.auto_connect_once {
            self.auto_connect_once = false;
            if self.password.is_empty() {
                self.set_notice("开机自动连接需要先在界面输入密码并勾选“记住密码”。", false);
            } else {
                self.start_connection();
            }
        }
        if !self.screenshot_done && self.started_at.elapsed() >= self.screenshot_delay {
            if let Some(path) = self.screenshot_path.clone() {
                self.screenshot_done = true;
                ui.ctx().request_screenshot(move |image| {
                    let [width, height] = image.resolution();
                    let mut rgba = Vec::with_capacity(width * height * 4);
                    for pixel in image.pixels() {
                        let [r, g, b, a] = pixel.to_array();
                        rgba.extend_from_slice(&[r, g, b, a]);
                    }
                    let _ = image::save_buffer(
                        &path,
                        &rgba,
                        width as u32,
                        height as u32,
                        image::ExtendedColorType::Rgba8,
                    );
                });
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // 绝不在 UI 线程阻塞 join：否则窗口尚未销毁，用户看到的就是卡死无响应。
        if let Some(worker) = self.worker.take() {
            let _ = worker.command.send(WorkerCommand::Quit);
            if worker.join.is_finished() {
                let _ = worker.join.join();
            } else {
                worker.kill_helper();
            }
        }
    }
}

fn format_bytes(n: u64) -> String {
    if n < 1024 { format!("{n} B") }
    else if n < 1024 * 1024 { format!("{:.1} KB", n as f64 / 1024.0) }
    else { format!("{:.1} MB", n as f64 / (1024.0 * 1024.0)) }
}

fn icon_png(connected: bool) -> &'static [u8] {
    if connected {
        include_bytes!("../assets/sslvpn-lite-red-256.png")
    } else {
        include_bytes!("../assets/sslvpn-lite-blue-256.png")
    }
}

fn make_tray_icon(connected: bool) -> Result<tray::Icon, String> {
    const SIDE: u32 = 32;
    let source = image::load_from_memory(icon_png(connected)).map_err(|e| e.to_string())?;
    let rgba = source
        .resize_exact(SIDE, SIDE, image::imageops::FilterType::Lanczos3)
        .to_rgba8()
        .into_raw();
    tray::Icon::from_rgba(rgba, SIDE, SIDE).map_err(|e| e.to_string())
}

fn make_window_icon(connected: bool) -> Option<winit::window::Icon> {
    const SIDE: u32 = 64;
    let source = image::load_from_memory(icon_png(connected)).ok()?;
    let rgba = source
        .resize_exact(SIDE, SIDE, image::imageops::FilterType::Lanczos3)
        .to_rgba8()
        .into_raw();
    winit::window::Icon::from_rgba(rgba, SIDE, SIDE).ok()
}

fn summarize_log(line: &str) -> String {
    if line.starts_with("routes from the gateway:") || line.starts_with("routes through the tunnel:") {
        return format!("{}…", line.chars().take(120).collect::<String>());
    }
    line.chars().take(260).collect()
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for path in [r"C:\Windows\Fonts\Deng.ttf", r"C:\Windows\Fonts\simhei.ttf", r"C:\Windows\Fonts\msyh.ttc"] {
        if let Ok(data) = std::fs::read(path) {
            fonts.font_data.insert("cjk".to_owned(), std::sync::Arc::new(egui::FontData::from_owned(data)));
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(family).or_default().insert(0, "cjk".to_owned());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn is_elevated() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// Re-launch ourselves elevated when invoked normally. The new process keeps the same args.
fn maybe_elevate(args: &[String]) -> bool {
    if is_elevated() {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let file = wide(&exe.to_string_lossy());
    let operation = wide("runas");
    let params = wide(&args.iter().skip(1).map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(" "));
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        show_message_box("SSL VPN Lite", &format!("无法请求管理员权限（错误 {}）。", result as isize));
    }
    true
}

fn show_message_box(title: &str, text: &str) {
    let title = wide(title);
    let text = wide(text);
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
        );
    }
}

fn open_url(url: &str) {
    let operation = wide("open");
    let target = wide(url);
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}

fn main_window_handle() -> windows_sys::Win32::Foundation::HWND {
    let title = wide("SSL VPN Lite");
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(
            std::ptr::null(),
            title.as_ptr(),
        )
    }
}

fn native_hide_window() {
    let hwnd = main_window_handle();
    if !hwnd.is_null() {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE,
            );
        }
    }
}

fn native_show_window() {
    let hwnd = main_window_handle();
    if !hwnd.is_null() {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            );
            windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
        }
    }
}

const SINGLE_INSTANCE_MUTEX: &str = "Local\\SSLVPNLite.SingleInstance";

/// Bring the already-running GUI back to the foreground. This also handles
/// windows hidden with "hide to tray" and older builds without the mutex.
fn activate_existing_window() -> bool {
    let hwnd = main_window_handle();
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
            hwnd,
            windows_sys::Win32::UI::WindowsAndMessaging::SW_RESTORE,
        );
        windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
            hwnd,
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
        windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
        if windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() != hwnd {
            windows_sys::Win32::UI::WindowsAndMessaging::FlashWindow(hwnd, 1);
        }
    }
    true
}

/// A normal, non-minimized window can be left in place when a second launch
/// happens. Hidden-to-tray and minimized windows need the elevated instance
/// to restore them, because Windows blocks ShowWindow across integrity levels.
fn existing_window_is_easy_to_activate() -> bool {
    let hwnd = main_window_handle();
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd) != 0
            && windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(hwnd) == 0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InstanceClaim {
    Acquired(usize),
    ActivatedExisting,
    WaitingPreviousExit,
}

/// Non-blocking mutex probe. Returns `Some(handle)` when acquired (kept open until
/// process exit); returns `None` when another process currently owns it.
fn try_open_instance_mutex() -> Option<usize> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name = wide(SINGLE_INSTANCE_MUTEX);
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            // Fail open: a broken mutex must never prevent the VPN client from starting.
            return Some(0);
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            None
        } else {
            Some(handle as usize)
        }
    }
}

/// Distinguish a normally running instance (visible or hidden to tray, still owning
/// its window) from one that already destroyed its window and is finishing network
/// cleanup in the background.
fn claim_single_instance() -> InstanceClaim {
    if activate_existing_window() {
        return InstanceClaim::ActivatedExisting;
    }
    match try_open_instance_mutex() {
        Some(handle) => InstanceClaim::Acquired(handle),
        None => InstanceClaim::WaitingPreviousExit,
    }
}

fn is_maintenance_invocation(args: &[String]) -> bool {
    args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--set-autostart-on"
                | "--set-autostart-off"
                | "--autostart-check"
        )
    })
}

const TRAY_MENU_SHOW: usize = 1001;
const TRAY_MENU_QUIT: usize = 1002;
const TRAY_MENU_DISCONNECT: usize = 1003;
const TRAY_MENU_PROFILE_BASE: usize = 2000;

struct TrayProfileMenuItem {
    label: String,
    checked: bool,
    enabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TrayMenuChoice {
    Show,
    Disconnect,
    ConnectProfile(usize),
    Quit,
}

/// The `tray` crate only emits click events; use a native Win32 popup menu for
/// the right-click menu. Returns `None` when the menu is cancelled.
fn show_tray_context_menu(items: &[TrayProfileMenuItem], disconnect_checked: bool) -> Option<TrayMenuChoice> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW, SetForegroundWindow,
        TrackPopupMenu, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD,
        TPM_RIGHTBUTTON, WM_NULL,
    };

    let hwnd = main_window_handle();
    if hwnd.is_null() {
        return None;
    }
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        let show = wide("显示主窗口");
        let disconnect = wide("断开连接");
        let quit = wide("退出并断开连接");
        AppendMenuW(menu, MF_STRING, TRAY_MENU_SHOW, show.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        let disconnect_flags = if disconnect_checked {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };
        AppendMenuW(
            menu,
            disconnect_flags,
            TRAY_MENU_DISCONNECT,
            disconnect.as_ptr(),
        );
        for (index, item) in items.iter().enumerate() {
            let mut flags = MF_STRING;
            if item.checked {
                flags |= MF_CHECKED;
            }
            if !item.enabled {
                flags |= MF_GRAYED;
            }
            let label = wide(&item.label.replace('&', "&&"));
            AppendMenuW(
                menu,
                flags,
                TRAY_MENU_PROFILE_BASE + index,
                label.as_ptr(),
            );
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, TRAY_MENU_QUIT, quit.as_ptr());

        let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        // TPM_RETURNCMD makes TrackPopupMenu return the selected command id.
        let command = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match command as usize {
            TRAY_MENU_SHOW => Some(TrayMenuChoice::Show),
            TRAY_MENU_DISCONNECT => Some(TrayMenuChoice::Disconnect),
            TRAY_MENU_QUIT => Some(TrayMenuChoice::Quit),
            id if id >= TRAY_MENU_PROFILE_BASE => {
                let index = id - TRAY_MENU_PROFILE_BASE;
                if index < items.len() {
                    Some(TrayMenuChoice::ConnectProfile(index))
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

fn credential_test(save: bool) -> i32 {
    let state = settings::load();
    let Some(profile) = state
        .profiles
        .get(state.active.min(state.profiles.len().saturating_sub(1)))
    else {
        return 2;
    };
    if save {
        let Ok(password) = env::var("SSLVPN_LITE_PASSWORD") else { return 2 };
        if settings::save(&state).is_err() {
            return 4;
        }
        match credstore::save(&profile.id, &profile.username, &password) {
            Ok(()) => 0,
            Err(error) => { eprintln!("{error}"); 3 }
        }
    } else {
        match credstore::read(&profile.id) {
            Ok(password) if !password.is_empty() => 0,
            _ => 1,
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--credential-save") {
        std::process::exit(credential_test(true));
    }
    if args.iter().any(|a| a == "--credential-check") {
        std::process::exit(credential_test(false));
    }
    let maintenance = is_maintenance_invocation(&args);
    // Avoid a UAC prompt for a second normal launch when the first GUI already
    // exists. After elevation the mutex below closes the remaining race.
    if !maintenance && !is_elevated() && existing_window_is_easy_to_activate() {
        activate_existing_window();
        return;
    }
    if maybe_elevate(&args) {
        return;
    }
    if args.iter().any(|a| a == "--set-autostart-on") {
        std::process::exit(if autostart::set_enabled(true).is_ok() { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--set-autostart-off") {
        std::process::exit(if autostart::set_enabled(false).is_ok() { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--autostart-check") {
        std::process::exit(if autostart::is_enabled() { 0 } else { 1 });
    }
    let claim = if maintenance {
        InstanceClaim::Acquired(0)
    } else {
        claim_single_instance()
    };
    if claim == InstanceClaim::ActivatedExisting {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let _ = std::env::set_current_dir(Path::new(dir));
        }
    }
    let autostart = args.iter().any(|a| a == "--autostart");
    let mut viewport = egui::ViewportBuilder::default().with_inner_size(DEFAULT_WINDOW_SIZE);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(icon_png(false)) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };
    let exit_cleanup_thread = std::sync::Arc::new(std::sync::Mutex::new(None));
    let exit_cleanup_for_app = exit_cleanup_thread.clone();
    let result = eframe::run_native(
        "SSL VPN Lite",
        options,
        Box::new(move |cc| {
            let mut app = App::new(cc, autostart);
            app.exit_cleanup_thread = exit_cleanup_for_app;
            match claim {
                InstanceClaim::Acquired(handle) => app.instance_mutex = Some(handle),
                InstanceClaim::WaitingPreviousExit => {
                    app.waiting_for_previous_exit = true;
                    app.wait_exit_started_at = Instant::now();
                    app.wait_autostart_after_claim = autostart;
                    app.auto_connect_once = false;
                }
                InstanceClaim::ActivatedExisting => {}
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(error) = result {
        show_message_box("SSL VPN Lite", &format!("界面启动失败：{error}"));
    }
    // 退出清理模式下窗口已销毁，主线程挂起等待后台守护线程收尾；守护线程最后会
    // 通过 TerminateProcess 终止整个进程并释放互斥锁，不会走到这里返回。
    let pending_cleanup = exit_cleanup_thread
        .lock()
        .ok()
        .and_then(|mut slot| slot.take());
    if let Some(handle) = pending_cleanup {
        let _ = handle.join();
        std::process::exit(0);
    }
}
