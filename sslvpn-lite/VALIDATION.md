# Validation record (2026-12-27, Asia/Shanghai)

All gateway/account/credential/tunnel-IP values are redacted or replaced with synthetic placeholders in this public copy. The README screenshots use demo data only. The password was supplied only through the
`SSLVPN_LITE_PASSWORD` process environment (or a one-shot local named pipe into an elevated
child's environment) for these runs; it was not written to a file, argv or log.

## Environment

- FortiClient reference installed: 7.4.3.6002 (FortiSSLVPNdaemon.exe, sslvpnlib.dll, FortiVPN.exe).
- Session started as a standard user token (`IsAdmin=False`); UAC policy allowed a child process to
  be elevated for the full-tunnel test. Before elevation, normal-mode Helper correctly refused the
  standard user (`Refused user … in Windows session 1`) and no network change happened.
- Rust: rustc 1.101.0; target x86_64-pc-windows-gnu; w64devkit GCC 16.2.0.
- Gateway TCP reachability: `TCP_OK <gateway>:<port>` in ~221 ms.

## Build

- `cargo build --release --workspace` finished successfully for `sslvpn-lite 0.1.0` and patched
  `vpnconnect-helper 1.1.0`.
- `sslvpn-lite.exe --help` runs and prints the four-input usage.

## Protocol probe (no admin, no Wintun, no network changes)

1. `sslvpn-lite.exe --host <gateway> --port <port> --user <user> --probe --check --timeout 40`
   - exit 1, TLS certificate untrusted (UnknownIssuer).
   - Observed: `untrusted gateway certificate (invalid peer certificate: UnknownIssuer), sha256 digest <redacted-demo-fingerprint>`.
   - The client printed `--pin` instructions and sent no credentials past the failed TLS check.
2. Same command plus
   `--pin <redacted-demo-fingerprint>`
   - exit 0:
     - `routes from the gateway: …` (57 split routes)
     - `[+] 登录与 PPP/IPCP 协商通过（--probe：未创建虚拟网卡）。`
     - `SSLVPN_LITE_PROBE_OK: login and PPP negotiation succeeded (ip 10.0.0.2, mtu 1354); TUN setup skipped`
     - `logged out`
   - TLS login -> SVPNCOOKIE -> portal XML -> /remote/sslvpn-tunnel -> LCP -> IPCP -> IPv4 path
     negotiation all succeeded. `--probe` then skipped Wintun/routes/DNS and logged out.

## Full tunnel (elevated)

`sslvpn-lite.exe --host <gateway> --port <port> --user <user> --check --timeout 90 --pin <fingerprint>`
run in an elevated child (password transferred only through an in-memory pipe):

- exit code **0**, stdout ended:
  - `[+] 连接成功：隧道 IP 10.0.0.2，按网关下发的分流路由`
  - `[*] 已断开。`
- While connected (observed): Windows adapter **VPN Connect**, status **Up**, ifIndex 66; Wintun
  adapter created; 57 split routes (e.g. 10.20.0.0/24 …), gateway /32 preserved; bandwidth
  heartbeat showed tx bytes increasing (0 → 80 → 706 → 1160 → 1376 → 1706); state `full_tunnel:false`.
  Gateway XML did not supply DNS servers in this case (`dns_servers:[]`), so no DNS was installed.
- After the automatic `--check` disconnect: **no VPN adapter**, **0 VPN routes**, no index-66 DNS,
  no `sslvpn-lite`/`vpnconnect-helper` processes.
- Log showed `logout timed out` after the tunnel was closed (optional post-disconnect logout did not
  answer within 2 s); local teardown was complete and the connection reported success.
- A first elevated attempt before the pipe timing fix stalled at state delivery; the fix below was
  applied, then the elevated run above completed successfully.
- Code path: unmodified vpnconnect v1.1.0 Windows helper for Wintun/IP Helper route/NRPT DNS plus
  the three local edits in `UPSTREAM_CHANGES.md` (probe branches and the pipe timing wait).

## Root-cause notes from the real run

- `ImpersonateNamedPipeClient` can return Windows error 1368 (`ERROR_CANT_ACCESS_FILE`) if it is
  called before the first request bytes are in the pipe. The helper now waits 30 ms before its
  peer check and the launcher also waits 30 ms after opening the pipe. After that, repeated
  connects/disconnects and the full elevated run completed without the error.
- `wintun.dll` is loaded only from the helper executable directory (vpnconnect's loader), as shown
  by the successful full run after the DLL was placed next to `vpnconnect-helper.exe`.
- After a timeout we killed only the parent; this left child processes temporarily. We then sent
  `--disconnect` through the helper pipe, confirmed adapter/routes/DNS were gone, and only then
  stopped the residual processes. Final state was rechecked clean. The shipped CLI kills its
  child normally on a successful or failed run.

## GUI update validation (2026-12-27 evening)

New crate `vpnlite-gui 0.2.0` (eframe 0.38.1, glow renderer) builds to
`dist/sslvpn-lite-gui.exe` (about 5.9 MB). It uses the same Wintun helper and the same TLS pin.

- **Chinese rendering / layout**: egui-internal screenshot `screenshots/gui-egui.png` is
  1680x1400 (200% DPI). All Chinese labels render correctly (no cmd code page): 网关地址, 端口,
  账号, 密码, 保存账号和密码, 断线后自动重连, 开机自动启动, 运行日志. Fields were prefilled from the
  saved profile; password showed as dots. No console-window code page is involved.
- **Saved account/password**: setting via `SSLVPN_LITE_PASSWORD` then running
  `sslvpn-lite-gui.exe --credential-save` returned 0; `--credential-check` returned 0.
  Windows Credential Manager lists `LegacyGeneric:target=SSLVPNLite/password`; the password is
  not present in `%APPDATA%\SSLVPNLite\settings.json` (only host/port/username/pin/flags).
- **Auto-connect screenshot**: launching GUI with `--autostart` automatically connected using the
  credential-manager password. `screenshots/gui-connected.png` shows green 已连接, tunnel IP
  10.0.0.2, split-route mode, evolving byte counters, and log “连接成功。”.
  After an elevated `sslvpn-lite --disconnect` (exit 0): GUI remained open, Helper exited, VPN
  adapter gone, VPN route count 0, no DNS idx66, internet HTTP 200 — clean.
- **Auto reconnect**: the checkbox is on by default and worker sends `auto_reconnect:true`
  to the helper. Upstream fake-gateway tests run locally and passed:
  `dropped_tunnel_reopens_with_the_same_cookie_and_keeps_the_expiry`,
  `gateway_terminating_ppp_is_a_dropped_tunnel`,
  `drop_after_three_silent_logins_in_the_same_window_ends_tunnel_dropped`.
- **Autostart**: `sslvpn-lite-gui.exe --set-autostart-on` (elevated) exit 0 → Scheduled Task
  `SSLVPNLiteAutostart` exists, State=Ready, Principal.RunLevel=Highest, UserId=<user>, action
  `"D:\AllCode\ai code\SSL-VPN\sslvpn-lite\dist\sslvpn-lite-gui.exe" --autostart`.
  `--set-autostart-off` exit 0 → task removed. Final state: no task left installed.
- **Screenshot method note**: GDI CopyFromScreen returned black for the OpenGL/egui window. The
  images used here are produced by egui's own `Context::request_screenshot` inside the app
  (`SSLVPN_LITE_SCREENSHOT` test hook), so they are the actual rendered pixels.

## Tray / hidden-helper follow-up (2026-12-27 22:xx)

- **No black console**: `worker.rs` now starts `vpnconnect-helper.exe` with `CREATE_NO_WINDOW`
  (0x0800_0000). After the tray-enabled GUI was launched with `--autostart`, both
  `sslvpn-lite-gui.exe` (PID 11916/3916) and `vpnconnect-helper.exe` were alive, but
  `vpnconnect-helper.exe` had `MainWindowHandle=0` and no visible window — the previous black
  console box is gone.
- **Close = hide to tray, not exit**: after an elevated `PostMessage(hwnd, WM_CLOSE, 0, 0)`
  (medium PowerShell got `POSTED=False` due UIPI; elevated got `POSTED=True`), the main window
  changed `BEFORE_VISIBLE=True → AFTER_VISIBLE=False`, while `sslvpn-lite-gui.exe` stayed alive,
  `vpnconnect-helper.exe` stayed alive, `VPN Connect` adapter stayed `Up` and 69 VPN routes stayed.
  After elevated `sslvpn-lite --disconnect` exit 0: adapter gone, VPN route count 0; GUI process
  remained alive (hidden). This is the requested “close window, do not disconnect” behavior.
- **Tray icon is registered and clickable**: enum found the tray crate hidden window
  `tray_icon_app` (HWND 459358) for the GUI process. Elevated `PostMessage(tray_hwnd, 6002,
  0, WM_LBUTTONUP=0x0202)` produced `POSTED=True`, and the main window went
  `BEFORE_VISIBLE=False → AFTER_VISIBLE=True` — clicking the tray icon restores the window.
- The GUI has “隐藏到托盘” and “退出” buttons. `退出` sets quitting and sends Close → eframe
  exits → App::drop sends Stop and joins the worker (which disconnects); X only hides.
- `logic()` (called by eframe even when hidden) polls worker/tray events and refreshes the tray
  tooltip; `ui()` draws. eframe 0.38 split `App::logic` from `App::ui`.
- New dependency: tray 0.1.2 (MIT). Rebuilt GUI size 5,967,360 bytes.

## v0.3.0 GitHub publishing validation

- Public repository: https://github.com/yc-2018/sslvpn-lite (created via `gh repo create yc-2018/sslvpn-lite --public`).
  Initial commit `ad9d1ee`; 67 tracked files. Pre-commit scan of staged files found no real
  gateway/account/fingerprint/tunnel-IP values. Local-only `dist/`, `reference/`, `tools/`,
  `target/`, `default_profile.json`, `Connect.cmd`, `Probe.cmd` are gitignored.
- README screenshots are regenerated with synthetic data only: `vpn.example.com`, port `443`,
  `alice`, demo IP `10.0.0.5`, fake 64-hex pin and demo routes `10.20.0.0/24` etc.
  They also show `v0.3.0`, `检测更新` and `问题反馈` in the top-right.
- GUI v0.3.0 has top-right version `v0.3.0`; “问题反馈” opens
  `https://github.com/yc-2018/sslvpn-lite/issues/new`; “检测更新” runs (background thread)
  `curl.exe -sS -L --max-time 15 -H "User-Agent: ssl-vpn-lite/0.3.0" -H "Accept: application/vnd.github+json"
  https://api.github.com/repos/yc-2018/sslvpn-lite/releases/latest` and compares tag semver.
  After the release existed, the same API call returned `tag_name=v0.3.0` and
  `html_url=https://github.com/yc-2018/sslvpn-lite/releases/tag/v0.3.0`.
- GitHub Actions workflow `.github/workflows/release.yml`: tag `v0.3.0` push → run
  `52125044013` succeeded in 4m40s (all 10 jobs steps success): MSVC build, Wintun download +
  SHA-256 check, zip assembly, artifact upload, GitHub Release publish.
- Release: https://github.com/yc-2018/sslvpn-lite/releases/tag/v0.3.0 with
  `sslvpn-lite-v0.3.0-windows-x64.zip` (5,356,959 bytes) and `SHA256SUMS.txt`.
  Downloaded zip SHA-256 `743a724c3ad1ade04a3c832432eb48a542b9abf5edc1daf7e6a1e5b9a7f63ba7`
  matches the published file; zip contains sslvpn-lite-gui.exe, sslvpn-lite.exe,
  vpnconnect-helper.exe, wintun.dll, wintun-LICENSE.txt, README, license and demo profile.

## v0.3.1 single-EXE validation

- GUI version bumped to 0.3.1. `vpnlite-gui/build.rs` reads
  `SSLVPN_LITE_HELPER_BIN` / `SSLVPN_LITE_WINTUN_DLL` and `include_bytes!` embeds both into
  `sslvpn-lite-gui.exe`; runtime extracts them once to
  `%LOCALAPPDATA%\SSLVPNLite\bin\0.3.1\` (helper then loads wintun from its own directory).
- Test: copied only `target/release/sslvpn-lite-gui.exe` to an empty temp folder as
  `sslvpn-lite.exe` (10,131,968 bytes; folder contained no other file). Elevated `--autostart`:
  local embedded dir did not exist before → after it contained vpnconnect-helper.exe
  (3,702,784) + wintun.dll (427,552), GUI + helper ran, `VPN Connect` Up, 69 routes; disconnect
  exit 0 → adapter 0, routes 0; process killed. No sibling files were used.
- README screenshots regenerated with v0.3.1 (demo values only: vpn.example.com/443/alice/
  10.0.0.5/fake pin/10.20.* routes).
- GitHub workflow changed to attach EXE directly: release assets `sslvpn-lite.exe` (single GUI),
  `sslvpn-lite-cli.exe` (optional CLI), wintun-LICENSE.txt, README, THIRD_PARTY_NOTICES, SHA256SUMS.
  No ZIP is produced for v0.3.1.

## v0.3.2 single-EXE / responsive layout / tray menu validation

- Distribution is now exactly one file: `dist/sslvpn-lite.exe` (10,132,480 bytes), with helper and
  Wintun embedded. Empty-folder test: copied only that EXE to a temp folder; elevated `--autostart`
  extracted `%LOCALAPPDATA%\SSLVPNLite\bin\0.3.2\{vpnconnect-helper.exe,wintun.dll}`, started the
  helper, `VPN Connect` adapter was Up; `--disconnect` exited 0 and left 0 adapters.
- Multi-monitor DPI root cause: egui-winit was converting `with_min_inner_size` to a physical size at
  the creation DPI; winit keeps physical minimums fixed across `WM_DPICHANGED`, so a 200%-created
  window retained a 1560x1240 minimum on a 100% monitor. Fix: no builder minimum; set the minimum
  after creation as `LogicalSize(460, 360)`, which winit re-scales on DPI changes.
- Measured on this machine (primary 2880x1620 @200%, secondary 1920x1080 @100%):
  `WM_GETMINMAXINFO.ptMinTrackSize` was 946x791 at 192 DPI and 476x399 at 96 DPI (outer frame),
  matching 460x360 logical inner size instead of a fixed 1560x1240.
- Layout: default 720x600 logical, minimum 460x360; removed fixed 760 px content width; fields use
  available width; header/buttons/status wrap; whole page scrolls. Captured 484x361 inner-size
  screenshot on the 100% monitor with all fields and password toggle visible.
- Tray: right-click event is distinguished from left-click; a native Win32 popup menu was observed
  opening (window class `#32768`) with "显示主窗口" and "退出并断开连接".

## v0.3.3 clipboard / automatic certificate validation

- `eframe` now enables the `clipboard` feature (which enables `egui-winit/clipboard` and the
  Windows `arboard` backend). Previously the app only used egui-winit's private fallback clipboard,
  so selections and Ctrl+C could not be pasted into other applications.
- Demo test (synthetic `vpn.example.com` / `443` / `alice` only): selected the gateway field,
  pressed Ctrl+A and Ctrl+C; the Windows clipboard read back `vpn.example.com`.
- Quick-copy buttons were also tested, then removed from the UI at the user's request; Ctrl+C
  remains the copy path.
- Automatic certificate pinning: used a temporary copy of settings with `pin` cleared (real values
  were never printed or committed). Launched the GUI with `--autostart`; after the first rejected
  certificate the pin became 64 hex characters automatically, the connection was retried once, and
  the `VPN Connect` adapter came Up with helper extracted to
  `%LOCALAPPDATA%\SSLVPNLite\bin\0.3.3\`. Disconnect exited 0 and left 0 adapters.
- Existing saved pin that does not match a changed gateway certificate is still not replaced
  automatically and requires explicit user confirmation.
- Single-instance test: launched one demo GUI, then launched the same EXE again; process count
  stayed 1. Hid the window with `ShowWindow(SW_HIDE)`, launched again: still 1 process, and the
  original window became visible again. The non-elevated pre-check exits immediately when the
  existing window is normal; hidden/minimized windows go through elevation so Windows allows the
  existing elevated process to restore its window.

## v0.3.4 executable icon validation

- Added `vpnlite-gui/assets/sslvpn-lite.ico` (16/20/24/32/40/48/64/128/256 px) and
  `sslvpn-lite-256.png` (window icon).
- The build script embeds the icon as a Windows resource. GNU `windres` is run from a spaceless
  temporary directory because winresource's unquoted `-I` breaks on the workspace path; MSVC uses
  winresource.
- `Icon.ExtractAssociatedIcon` on the local release build returned the blue disc/white check icon
  at 32x32, confirming the EXE carries the icon resource rather than only the tray/window icon.

## v0.3.5 multi-profile and unified icon validation

- Legacy single-profile settings were loaded into a temporary profile directory; the GUI migrated
  them to one profile named 默认配置 and kept host/port/username/pin values.
- Clicking "+ 新建配置" created a second profile and persisted `profiles=2, active=1`; clicking the
  first tab persisted `active=0`; clicking "删除当前" returned to `profiles=1, active=0`.
  Restarting the GUI loaded the multi-profile JSON and showed both tabs.
- Password storage is now keyed by profile id: the migrated profile keeps the legacy
  `SSLVPNLite/password` target, while new profiles use `SSLVPNLite/password/<id>`.
- The tray icon is now generated by resizing the same `assets/sslvpn-lite-256.png` artwork used for
  the window and EXE resource. The tray window class was present after launch.
