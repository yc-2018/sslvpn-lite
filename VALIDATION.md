# 验证记录（2026-12-27，Asia/Shanghai）

本公开副本里的所有网关/账号/凭据/隧道 IP 都已脱敏或替换为虚构占位值。README 截图只用演示数据。
这些运行中密码只通过 `SSLVPN_LITE_PASSWORD` 进程环境变量（或一次性写入提权子进程环境的本地命名管道）
提供，没有写入文件、argv 或日志。

## 环境

- 本机安装的 FortiClient 参考版本：7.4.3.6002（FortiSSLVPNdaemon.exe、sslvpnlib.dll、FortiVPN.exe）。
- 会话以普通用户令牌启动（`IsAdmin=False`）；UAC 策略允许为完整隧道测试提权启动子进程。提权之前，
  正常模式的 Helper 正确拒绝了普通用户（`Refused user … in Windows session 1`），且没有任何网络改动。
- Rust：rustc 1.101.0；目标 x86_64-pc-windows-gnu；w64devkit GCC 16.2.0。
- 网关 TCP 连通性：约 221 ms 内得到 `TCP_OK <gateway>:<port>`。

## 构建

- `cargo build --release --workspace` 成功完成，产物为 `sslvpn-lite 0.1.0` 和打过补丁的
  `vpnconnect-helper 1.1.0`。
- `sslvpn-lite.exe --help` 可运行并打印四项输入的用法。

## 协议探测（无需管理员、不创建 Wintun、不改网络）

1. `sslvpn-lite.exe --host <gateway> --port <port> --user <user> --probe --check --timeout 40`
   - 退出码 1，TLS 证书不受信任（UnknownIssuer）。
   - 实际输出：`untrusted gateway certificate (invalid peer certificate: UnknownIssuer), sha256 digest <redacted-demo-fingerprint>`。
   - 客户端打印了 `--pin` 提示，没有在 TLS 校验失败后继续发送任何凭据。
2. 同一命令加上
   `--pin <redacted-demo-fingerprint>`
   - 退出码 0：
     - `routes from the gateway: …`（57 条分流路由）
     - `[+] 登录与 PPP/IPCP 协商通过（--probe：未创建虚拟网卡）。`
     - `SSLVPN_LITE_PROBE_OK: login and PPP negotiation succeeded (ip 10.0.0.2, mtu 1354); TUN setup skipped`
     - `logged out`
   - TLS 登录 → SVPNCOOKIE → 门户 XML → /remote/sslvpn-tunnel → LCP → IPCP → IPv4 路径协商
     全部成功。随后 `--probe` 跳过 Wintun/路由/DNS 并登出。

## 完整隧道（已提权）

在提权子进程中运行
`sslvpn-lite.exe --host <gateway> --port <port> --user <user> --check --timeout 90 --pin <fingerprint>`
（密码只通过内存管道传递）：

- 退出码 **0**，stdout 结尾为：
  - `[+] 连接成功：隧道 IP 10.0.0.2，按网关下发的分流路由`
  - `[*] 已断开。`
- 连接期间观测到：Windows 网卡 **VPN Connect**，状态 **Up**，ifIndex 66；Wintun 网卡已创建；
  57 条分流路由（如 10.20.0.0/24 …），网关 /32 保留；带宽心跳显示 tx 字节持续增长
  （0 → 80 → 706 → 1160 → 1376 → 1706）；状态 `full_tunnel:false`。
  本次网关 XML 没有下发 DNS 服务器（`dns_servers:[]`），因此没有设置 DNS。
- `--check` 自动断开后：**无 VPN 网卡**、**0 条 VPN 路由**、index 66 上没有 DNS、
  没有 `sslvpn-lite`/`vpnconnect-helper` 残留进程。
- 日志显示隧道关闭后 `logout timed out`（断开后的可选登出请求 2 秒内没有应答）；本地清理完整，
  连接已报告成功。
- 修管道时序之前，第一次提权尝试卡在状态投递上；应用下面的修复后，上述提权运行成功完成。
- 代码路径：未改动的 vpnconnect v1.1.0 Windows helper 负责 Wintun/IP Helper 路由/NRPT DNS，
  加上 `UPSTREAM_CHANGES.md` 里的三处本地修改（probe 分支和管道时序等待）。

## 实测运行中的根因记录

- 如果客户端的第一批请求字节还没进入管道就调用 `ImpersonateNamedPipeClient`，会返回 Windows 错误
  1368（`ERROR_CANT_ACCESS_FILE`）。现在 helper 在对端检查前等待 30 ms，启动器打开管道后也等待
  30 ms。之后反复连接/断开以及完整的提权运行都不再出现该错误。
- `wintun.dll` 只从 helper 可执行文件所在目录加载（vpnconnect 的加载方式）；把 DLL 放在
  `vpnconnect-helper.exe` 旁边后完整运行成功也印证了这一点。
- 超时后我们只杀了父进程，曾短暂留下子进程。随后通过 helper 管道发送 `--disconnect`，确认网卡/路由/DNS
  都已消失，才停止残留进程。最终状态复查干净。已发布的 CLI 在成功或失败运行时都会正常结束子进程。

## GUI 更新验证（2026-12-27 傍晚）

新 crate `vpnlite-gui 0.2.0`（eframe 0.38.1，glow 渲染器）构建为 `dist/sslvpn-lite-gui.exe`（约 5.9 MB）。
它使用同一个 Wintun helper 和同样的 TLS 证书指纹逻辑。

- **中文渲染 / 布局**：egui 内部截图 `screenshots/gui-egui.png` 为 1680x1400（200% DPI）。所有中文标签
  渲染正常（不依赖 cmd 代码页）：网关地址、端口、账号、密码、保存账号和密码、断线后自动重连、
  开机自动启动、运行日志。输入框用已保存的配置预填，密码显示为圆点。全程不涉及控制台窗口代码页。
- **保存账号/密码**：用 `SSLVPN_LITE_PASSWORD` 设置后运行 `sslvpn-lite-gui.exe --credential-save`
  返回 0；`--credential-check` 返回 0。Windows 凭据管理器中列出
  `LegacyGeneric:target=SSLVPNLite/password`；`%APPDATA%\SSLVPNLite\settings.json` 里没有密码
  （只有 host/port/username/pin/flags）。
- **自动连接截图**：用 `--autostart` 启动 GUI，自动用凭据管理器里的密码完成连接。
  `screenshots/gui-connected.png` 显示绿色“已连接”、隧道 IP 10.0.0.2、分流路由模式、持续增长的字节
  计数器，以及日志“连接成功。”。提权执行 `sslvpn-lite --disconnect`（退出码 0）后：GUI 仍打开、
  Helper 退出、VPN 网卡消失、VPN 路由数为 0、index 66 无 DNS、外网 HTTP 200——干净。
- **自动重连**：复选框默认勾选，worker 向 helper 发送 `auto_reconnect:true`。上游的假网关测试本地
  运行全部通过：
  `dropped_tunnel_reopens_with_the_same_cookie_and_keeps_the_expiry`、
  `gateway_terminating_ppp_is_a_dropped_tunnel`、
  `drop_after_three_silent_logins_in_the_same_window_ends_tunnel_dropped`。
- **开机自启动**：提权执行 `sslvpn-lite-gui.exe --set-autostart-on` 退出码 0 → 计划任务
  `SSLVPNLiteAutostart` 存在，State=Ready，Principal.RunLevel=Highest，UserId=<user>，操作为
  `"D:\AllCode\ai code\SSL-VPN\sslvpn-lite\dist\sslvpn-lite-gui.exe" --autostart`。
  `--set-autostart-off` 退出码 0 → 任务已删除。最终状态：没有留下任务。
- **截图方式说明**：对 OpenGL/egui 窗口，GDI CopyFromScreen 会得到全黑。这里用的图片是应用内通过
  egui 自己的 `Context::request_screenshot` 生成的（`SSLVPN_LITE_SCREENSHOT` 测试钩子），是真实渲染的像素。

## 托盘 / 隐藏 helper 后续验证（2026-12-27 22:xx）

- **没有黑色控制台**：`worker.rs` 现在用 `CREATE_NO_WINDOW`（0x0800_0000）启动
  `vpnconnect-helper.exe`。带托盘的 GUI 用 `--autostart` 启动后，`sslvpn-lite-gui.exe`
  （PID 11916/3916）和 `vpnconnect-helper.exe` 都在运行，但 `vpnconnect-helper.exe` 的
  `MainWindowHandle=0` 且没有可见窗口——之前的黑色控制台框已消失。
- **关闭 = 隐藏到托盘，而非退出**：提权执行 `PostMessage(hwnd, WM_CLOSE, 0, 0)` 后
  （普通 PowerShell 因 UIPI 得到 `POSTED=False`，提权后 `POSTED=True`），主窗口
  `BEFORE_VISIBLE=True → AFTER_VISIBLE=False`，而 `sslvpn-lite-gui.exe` 仍存活，
  `vpnconnect-helper.exe` 仍存活，`VPN Connect` 网卡保持 `Up`，69 条 VPN 路由仍在。
  提权执行 `sslvpn-lite --disconnect` 退出码 0 后：网卡消失、VPN 路由数为 0；GUI 进程仍然存活（隐藏）。
  这就是要求的“关窗口不断线”行为。
- **托盘图标已注册且可点击**：枚举找到了 GUI 进程的托盘 crate 隐藏窗口 `tray_icon_app`（HWND 459358）。
  提权执行 `PostMessage(tray_hwnd, 6002, 0, WM_LBUTTONUP=0x0202)` 得到 `POSTED=True`，
  主窗口 `BEFORE_VISIBLE=False → AFTER_VISIBLE=True`——点击托盘图标能恢复窗口。
- GUI 有“隐藏到托盘”和“退出”按钮。`退出` 会置 quitting 并发送 Close → eframe 退出 →
  App::drop 发送 Stop 并 join worker（由它断开连接）；X 只隐藏。
- `logic()`（即使隐藏时 eframe 也会调用）轮询 worker/托盘事件并刷新托盘提示；`ui()` 负责绘制。
  eframe 0.38 把 `App::logic` 和 `App::ui` 拆开了。
- 新增依赖：tray 0.1.2（MIT）。重新构建的 GUI 大小为 5,967,360 字节。

## v0.3.0 GitHub 发布验证

- 公开仓库：https://github.com/yc-2018/sslvpn-lite（通过 `gh repo create yc-2018/sslvpn-lite --public` 创建）。
  初始提交 `ad9d1ee`；67 个被跟踪文件。提交前扫描暂存文件未发现真实的网关/账号/指纹/隧道 IP 值。
  仅本地存在的 `dist/`、`reference/`、`tools/`、`target/`、`default_profile.json`、`Connect.cmd`、
  `Probe.cmd` 都在 .gitignore 中。
- README 截图已用合成数据重新生成：`vpn.example.com`、端口 `443`、`alice`、演示 IP `10.0.0.5`、
  假的 64 位十六进制指纹和演示路由 `10.20.0.0/24` 等，右上角显示 `v0.3.0`、`检测更新` 和 `问题反馈`。
- GUI v0.3.0 右上角版本 `v0.3.0`；“问题反馈”打开
  `https://github.com/yc-2018/sslvpn-lite/issues/new`；“检测更新”在后台线程执行
  `curl.exe -sS -L --max-time 15 -H "User-Agent: ssl-vpn-lite/0.3.0" -H "Accept: application/vnd.github+json"
  https://api.github.com/repos/yc-2018/sslvpn-lite/releases/latest` 并比较 tag 的 semver。
  Release 建好后同一 API 返回 `tag_name=v0.3.0` 和
  `html_url=https://github.com/yc-2018/sslvpn-lite/releases/tag/v0.3.0`。
- GitHub Actions 工作流 `.github/workflows/release.yml`：推送 `v0.3.0` tag → 运行
  `52125044013` 在 4 分 40 秒内成功（全部 10 个 job step 成功）：MSVC 构建、Wintun 下载 +
  SHA-256 校验、打包 zip、上传 artifact、发布 GitHub Release。
- Release：https://github.com/yc-2018/sslvpn-lite/releases/tag/v0.3.0 附有
  `sslvpn-lite-v0.3.0-windows-x64.zip`（5,356,959 字节）和 `SHA256SUMS.txt`。
  下载 zip 的 SHA-256 `743a724c3ad1ade04a3c832432eb48a542b9abf5edc1daf7e6a1e5b9a7f63ba7`
  与发布文件一致；zip 内含 sslvpn-lite-gui.exe、sslvpn-lite.exe、vpnconnect-helper.exe、
  wintun.dll、wintun-LICENSE.txt、README、license 和演示用配置文件。

## v0.3.1 单 EXE 验证

- GUI 版本升到 0.3.1。`vpnlite-gui/build.rs` 读取 `SSLVPN_LITE_HELPER_BIN` / `SSLVPN_LITE_WINTUN_DLL`，
  用 `include_bytes!` 把它们都嵌进 `sslvpn-lite-gui.exe`；运行时一次性释放到
  `%LOCALAPPDATA%\SSLVPNLite\bin\0.3.1\`（helper 再从自己所在目录加载 wintun）。
- 测试：只把 `target/release/sslvpn-lite-gui.exe` 复制到一个空的临时目录并改名为
  `sslvpn-lite.exe`（10,131,968 字节；目录里没有其他文件）。提权 `--autostart`：本地内嵌目录事先
  不存在 → 之后里面出现 vpnconnect-helper.exe（3,702,784）和 wintun.dll（427,552），GUI + helper 运行，
  `VPN Connect` Up，69 条路由；断开退出码 0 → 网卡 0、路由 0；结束进程。没有使用任何同级文件。
- README 截图用 v0.3.1 重新生成（只有演示值：vpn.example.com/443/alice/10.0.0.5/假指纹/10.20.* 路由）。
- GitHub 工作流改为直接附 EXE：发布资产为 `sslvpn-lite.exe`（单文件 GUI）、`sslvpn-lite-cli.exe`
  （可选 CLI）、wintun-LICENSE.txt、README、THIRD_PARTY_NOTICES、SHA256SUMS。
  v0.3.1 不再产出 ZIP。

## v0.3.2 单 EXE / 自适应布局 / 托盘菜单验证

- 分发物现在严格只有一个文件：`dist/sslvpn-lite.exe`（10,132,480 字节），helper 和 Wintun 都内嵌其中。
  空目录测试：只把这一个 EXE 复制到临时目录；提权 `--autostart` 释放出
  `%LOCALAPPDATA%\SSLVPNLite\bin\0.3.2\{vpnconnect-helper.exe,wintun.dll}`，启动 helper，
  `VPN Connect` 网卡 Up；`--disconnect` 退出码 0，留下 0 个网卡。
- 多显示器 DPI 根因：egui-winit 在创建时把 `with_min_inner_size` 换算成该 DPI 下的物理尺寸；winit
  在 `WM_DPICHANGED` 时不会重算物理最小值，所以在 200% 下创建的窗口移到 100% 显示器后仍保持
  1560x1240 的最小尺寸。修复：不设 builder 最小值；创建完成后按 `LogicalSize(460, 360)` 设置最小值，
  winit 会在 DPI 变化时重新缩放。
- 本机实测（主屏 2880x1620 @200%，副屏 1920x1080 @100%）：
  `WM_GETMINMAXINFO.ptMinTrackSize` 在 192 DPI 为 946x791、96 DPI 为 476x399（外框），
  与 460x360 逻辑内尺寸相符，而不是固定的 1560x1240。
- 布局：默认 720x600 逻辑尺寸，最小 460x360；移除固定 760 px 内容宽度；输入框使用可用宽度；
  头部/按钮/状态自动换行；整页可滚动。在 100% 显示器上截取了 484x361 内尺寸的截图，所有输入项和
  密码显示开关都可见。
- 托盘：右键事件与左键点击已区分；观测到原生 Win32 弹出菜单（窗口类 `#32768`）打开，含“显示主窗口”
  和“退出并断开连接”。

## v0.3.3 剪贴板 / 自动证书处理验证

- `eframe` 现在启用 `clipboard` feature（从而启用 `egui-winit/clipboard` 和 Windows 的 `arboard` 后端）。
  之前应用只用了 egui-winit 私有的回退剪贴板，选中的内容和 Ctrl+C 无法粘贴到其他程序。
- 演示测试（只用合成的 `vpn.example.com` / `443` / `alice`）：选中网关输入框，按 Ctrl+A 和 Ctrl+C；
  从 Windows 剪贴板读回 `vpn.example.com`。
- 一键复制按钮也测过，随后按用户要求从界面移除；仍保留 Ctrl+C 作为复制方式。
- 自动固定证书：用清空了 `pin` 的临时 settings 副本测试（真实值从未打印或提交）。用 `--autostart` 启动
  GUI；第一次证书被拒后，指纹自动变成 64 位十六进制，连接自动重试一次，`VPN Connect` 网卡 Up，
  helper 释放到 `%LOCALAPPDATA%\SSLVPNLite\bin\0.3.3\`。断开退出码 0，留下 0 个网卡。
- 已保存的指纹与变更后的网关证书不匹配时仍不会自动替换，需要用户明确确认。
- 单实例测试：启动一个演示 GUI，再启动同一个 EXE 一次；进程数保持 1。用 `ShowWindow(SW_HIDE)` 隐藏
  窗口后再启动：仍是 1 个进程，且原窗口重新变可见。非提权的预检查在已有窗口为正常状态时直接退出；
  隐藏/最小化的窗口会走提权，让 Windows 允许原有的提权进程恢复自己的窗口。

## v0.3.4 可执行文件图标验证

- 新增 `vpnlite-gui/assets/sslvpn-lite.ico`（16/20/24/32/40/48/64/128/256 px）和
  `sslvpn-lite-256.png`（窗口图标）。
- 构建脚本把图标作为 Windows 资源嵌入。GNU `windres` 在无空格的临时目录里运行，因为 winresource
  未加引号的 `-I` 无法处理工作区路径；MSVC 工具链用 winresource。
- 对本地 release 构建调用 `Icon.ExtractAssociatedIcon` 得到 32x32 的蓝底白勾图标，确认 EXE 确实带有
  图标资源，而不只是托盘/窗口图标。

## v0.3.5 多配置与统一图标验证

- 把旧版单配置 settings 载入临时配置目录；GUI 将其迁移为名为“默认配置”的一个配置，并保留了
  host/port/username/pin 的值。
- 点击“+ 新建配置”创建第二个配置并持久化 `profiles=2, active=1`；点击第一个标签页持久化
  `active=0`；点击“删除当前”回到 `profiles=1, active=0`。重启 GUI 后读取多配置 JSON 并显示两个标签页。
- 密码存储改为按配置 id 区分：迁移过来的配置沿用旧的 `SSLVPNLite/password` 目标，新配置使用
  `SSLVPNLite/password/<id>`。
- 托盘图标改为用与窗口、EXE 资源相同的 `assets/sslvpn-lite-256.png` 缩放生成。启动后托盘窗口类存在。