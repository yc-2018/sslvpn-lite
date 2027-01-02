# SSL VPN Lite

[![Release Windows build](https://github.com/yc-2018/sslvpn-lite/actions/workflows/release.yml/badge.svg)](https://github.com/yc-2018/sslvpn-lite/actions/workflows/release.yml)

一个面向 **FortiGate SSL-VPN（PPP over TLS）** 的极简 Windows 客户端：网关地址、端口、账号、密码四项就能连，带原生界面、系统托盘、自动重连和开机自启动。

> 这是一个独立互操作项目，不隶属 Fortinet，也不包含任何 FortiClient 代码。没有绕过证书校验或 MFA；网关要求什么，客户端就按协议走什么。

![SSL VPN Lite GUI — 演示数据](<screenshots/gui-connected.png>)

> 截图中的 `vpn.example.com`、`alice`、`10.0.0.5`、证书指纹和日志全部是**虚构演示数据**，不是真实连接信息。真实网关、账号、密码不会写进仓库。

## 功能

- 原生 Windows GUI（Rust + eframe/egui），中文正常显示，无控制台黑框
- 记住密码（默认勾选）：密码存 Windows 凭据管理器，不写明文到设置文件；点“连接”自动保存配置
- 多配置 Tab：可新增、命名、切换和删除多个网关配置；每个配置独立保存网关、账号、密码和证书指纹
- 网关地址、端口、账号支持选中后 Ctrl+C 复制到系统剪贴板
- 证书默认按 Windows 信任链校验；自签名网关首次连接会自动固定 SHA-256 指纹并重试一次
- 单实例：重复双击不会开多个窗口，而是激活已运行的窗口（隐藏到托盘时也会恢复）
- `sslvpn-lite.exe` 默认使用蓝色盾牌锁图标（资源管理器、任务栏、托盘和窗口统一），VPN 连接成功后自动切换为红色，断开后恢复蓝色
- 断线自动重连、手动断开 / 隐藏到托盘（关闭窗口不断线，点托盘图标恢复；右键托盘可退出）
- 开机自动启动（当前用户登录任务）
- 右上角版本号、问题反馈（GitHub Issues）、检测更新（GitHub Releases latest）
- 源码构建的 CLI + `--probe` 协议冒烟测试；Windows x64；IPv4；只支持 FortiGate SSL-VPN 的 PPP 路径

## 下载

到 [GitHub Releases](https://github.com/yc-2018/sslvpn-lite/releases) 直接下载 **`sslvpn-lite.exe`**（单文件，已内嵌 helper 和 wintun.dll，无需解压）。
发布页只有一个 `sslvpn-lite.exe`，不需要再下载或放置其他文件。Wintun 0.14.1 的许可在仓库 `licenses/wintun-LICENSE.txt`，`THIRD_PARTY_NOTICES.md` 说明 MIT 的 vpnconnect-helper 来源。

## 快速开始（GUI）

1. 双击下载的 `sslvpn-lite.exe`，允许管理员权限（完整 VPN 需要创建 Wintun 网卡/路由）
2. 填网关地址、端口、账号、密码，点“连接”
3. 保持勾选“记住密码”并点“连接”，会自动保存配置供下次直接连；“断线后自动重连”默认开
4. 网关地址、端口、账号可在输入框选中后按 Ctrl+C 复制到剪贴板
5. 遇到自签名证书无需手动填写指纹：首次连接自动固定并重试一次；“高级：服务器证书指纹”仅用于手动覆盖或证书更换确认
6. 点右上角 X 只是隐藏到托盘，连接继续；托盘图标单击/双击恢复窗口；右键托盘菜单可选择“显示主窗口”或“退出并断开连接”

可选：把 `default_profile.example.json` 复制为 `default_profile.json` 填自己的网关。

![SSL VPN Lite GUI](screenshots/gui-egui.png)

### 图形界面细节

- **记住密码**：默认勾选，点“连接”时自动保存全部配置（取消勾选会立即清除凭据管理器中已存的密码）。主机/端口/账号/指纹/选项写入
  `%APPDATA%\SSLVPNLite\settings.json`（**不含密码**）；密码进入 **Windows 凭据管理器**
  （`SSLVPNLite/password`，当前 Windows 用户、DPAPI 加密）。下次启动自动填回。
- **多配置 Tab**：配置栏可“+ 新建配置”，每个配置有自己的名称、网关、端口、账号、密码、证书指纹和选项；点击 Tab 切换，点“删除当前”后弹出二次确认窗口，确认后才删除当前配置并一并清除已保存密码（至少保留一个，取消或按 Esc 不删）。当前选中的 Tab 会被记住，自动连接会使用当前配置。旧版单配置会自动迁移成“默认配置”，原来的密码继续可用。
- **复制配置**：网关地址、端口、账号可在输入框选中后按 Ctrl+C 写入 Windows 系统剪贴板。
- **证书自动处理**：默认按 Windows 系统根证书 + 主机名校验。自签名网关首次连接失败并返回证书 SHA-256 时，程序会自动填入指纹、保存并立即重试一次，无需手动点第二次连接；“高级：服务器证书指纹”通常留空即可。
- **单实例**：重复双击 `sslvpn-lite.exe` 不会打开多个页面；新进程会把已运行窗口恢复到前台后退出（窗口隐藏到托盘时也会恢复）。
- **断线后自动重连**：默认开启。连接由 Helper 的 `auto_reconnect:true` 托管，网络变化/隧道掉线后会
  自动重连（界面显示“连接中断，正在自动重连…”）；手动点“断开连接”不会重连。
- **开机自动启动**：勾选会创建当前用户登录任务 `SSLVPNLiteAutostart`（RunLevel=Highest），
  登录 Windows 后以 `--autostart` 启动并自动连接（需要已经保存密码）；取消勾选会删除该任务。
- 界面已实测：见 [`screenshots/gui-connected.png`](screenshots/gui-connected.png)（演示截图，所有值均为虚构）。
- **托盘**：点右上角 X 或“隐藏到托盘”只隐藏窗口，连接和自动重连继续在后台运行；**单击/双击托盘图标**恢复窗口。
  **右键托盘图标**会弹出菜单：可显示主窗口、通过单选项切换连接状态（“断开连接”与各配置互斥打勾：未连接时勾“断开连接”，连上某配置时只勾该配置；点选配置立即连接或切换重连，缺网关/账号/密码的配置置灰并标注所缺字段，无需打开主窗口），以及“退出并断开连接”。界面里的“退出”和托盘退出会让窗口与托盘图标立即消失，断开 VPN 和恢复路由/网络由独立后台守护线程继续完成（超时强杀兜底，不依赖界面回调），完成后自动释放单实例锁并结束进程；若在后台清理尚未完成时再次双击启动，新窗口会显示“正在等待上一次退出完成”进度提示，拿到锁后自动进入主界面，无需反复重试。图标在连接成功后变为红色，断开或未连接时为蓝色。
- **没有黑色控制台窗口**：`vpnconnect-helper.exe` 是后台 VPN 引擎，由 GUI 用 `CREATE_NO_WINDOW` 隐藏启动；
  请不要单独运行或关闭它，它的生命周期由 GUI 管理。
- **版本 / 反馈 / 更新**：右上角显示当前版本（v0.4.1）；「检测更新」后台读取 GitHub Releases latest API，有新版本时可打开发行页；「问题反馈」打开 GitHub Issues 新建页。

### 命令行（兼容旧版）

**完整隧道需要管理员权限**（创建 Wintun 虚拟网卡、修改路由/DNS）。在源码构建的 `target\release` 目录打开管理员终端：

```powershell
.\target\release\sslvpn-lite.exe
```

从源码构建时可用 `cargo build --release -p sslvpn-lite` 生成命令行版（发布页不再附带 CLI）。它会依次询问网关地址 → 端口 → 账号 → 密码（输入时不回显）；连接成功显示隧道 IP；按 Enter 断开。

也可以一条命令四项：

```powershell
.\target\release\sslvpn-lite.exe --host vpn.example.com --port 10443 --user alice --check
```

密码会提示隐藏输入；也可先设 `$env:SSLVPN_LITE_PASSWORD` 环境变量，避免密码进入进程命令行。

### 没有管理员权限：只做协议冒烟测试

```powershell
.\sslvpn-lite.exe --host vpn.example.com --port 10443 --user alice --probe --check
```

`--probe` 会真实执行：TLS → `POST /remote/logincheck` → 门户/XML → `/remote/sslvpn-tunnel` → LCP → IPCP。
它只在最后跳过 Wintun 网卡、路由和 DNS（不会修改系统网络），用来确认账号、登录和 PPP 协商通过。看到
`[+] 登录与 PPP/IPCP 协商通过（--probe：未创建虚拟网卡）` 就表示协议层成功。

### 证书

默认按 Windows 系统根证书 + 主机名验证网关证书，不需要额外配置。如果网关证书不受系统信任，失败信息会打印服务器证书的 SHA-256，例如：

```text
如确认这是公司网关，可加 --pin <64位sha256> 重试。
```

确认指纹是公司网关后，加 `--pin <指纹>` 重试即可（只信任这张证书）。不建议 `--insecure`，它只用于调试。
本项目不提供客户端证书 / SAML / 一次性 OTP 输入——用户要求的四项模式就是用户名密码。

GUI 的“高级：服务器证书指纹”就是上述 `--pin`：它是证书固定（pinning），不是关闭 TLS 校验。通常留空：

- 首次连接遇到 Windows 不信任的证书时，GUI 自动填入 SHA-256 指纹并重试一次。
- 后续连接会校验证书指纹；如果网关证书变了，已有指纹不匹配时不会静默替换，需要人工确认。
- 如果同事的网关证书由公司域内根证书或公共 CA 签发，Windows 会直接信任，此时本来就不会自动填指纹，也不需要填。
- 如果同事看到的是密码错误、网络不可达或 TLS 协议错误而不是证书错误，指纹同样不会出现；请根据具体错误信息排查。

## 目录

```text
.
├── Cargo.toml                 工作区（vpnlite + vpnlite-gui + helper）
├── vpnlite/src/main.rs        极简前端：交互、命名管道、状态显示
├── vpnlite-gui/src/           原生 GUI：设置/凭据管理器/自动重连/开机自启动
├── helper/                    vpnconnect-helper 的 MIT 源码快照（见 THIRD_PARTY_NOTICES.md）
├── dist/                      唯一的单文件产物 sslvpn-lite.exe（构建生成）
├── build.ps1                  从源码构建
├── licenses/                  第三方许可原文（vpnconnect MIT、Wintun）
├── LICENSE                    本项目原创代码的许可协议（MIT + 禁止 Claude/Anthropic 使用条款）
├── screenshots/               README 用的演示截图
├── .github/workflows/         release.yml：推 v* tag 自动构建并发布
├── CHANGELOG.md
├── VALIDATION.md
├── THIRD_PARTY_NOTICES.md
└── protocol-research-report.md
```

## 协议与证据

本项目先对本机 FortiClient 7.4.3.6002 做只读静态检查：`FortiSSLVPNdaemon.exe`、
`sslvpnlib.dll`（WinHTTP/RAS/证书相关导入、SNI 等）及 SSL VPN 日志里实际出现的
`SSL_CTL=0x4746 SSL_PPP=0x5050` 帧标记和 `ret=330` 登录状态，与公开协议资料相互吻合。
随后采用 MIT 许可的 `walcew/vpnconnect` Rust 引擎作为实现基础（它是独立的 Windows 原生
Rust 实现，不使用任何 openfortivpn/OpenConnect 的 GPL 代码）。

流程：

1. TLS 到 `网关:端口`，验证系统根证书/主机名或 `--pin` 指纹；
2. `POST /remote/logincheck`（表单字段 `username/credential/realm`）→ 非空 `SVPNCOOKIE`；
3. `GET /remote/index`、`GET /remote/fortisslvpn`，新 TLS 连接读 `GET /remote/fortisslvpn_xml`；
4. 新 TLS 连接 `GET /remote/sslvpn-tunnel`，成功后流变成 6 字节头（总长 `u16be`、magic `0x5050`、PPP 长 `u16be`）的 PPP；
5. LCP（MRU/Magic）→ IPCP（地址/DNS）→ IPv4（`0x0021`）；没有 PPP 层 PAP/CHAP（登录已在 HTTPS 完成）；
6. IPCP 打开后创建 Wintun 网卡、设置路由与 DNS，成功后显示 `connected`；断开时恢复网络并 `GET /remote/logout`。

详细的双来源研究资料见 [protocol-research-report.md](protocol-research-report.md) 与上游的
https://github.com/walcew/vpnconnect/blob/main/docs/fortinet-protocol.md。本项目只实现 IPv4；协议不包含 Telnet/IAC。

## 从源码构建

在仓库根目录：

```powershell
# Rust stable，默认 host 为 x86_64-pc-windows-gnu；GCC 在 PATH（w64devkit）
.\build.ps1
```

`build.ps1` 会：编 `vpnconnect-helper.exe` → 下载并校验 Wintun 0.14.1 → 把它们用 `include_bytes!` 嵌进 GUI → 生成唯一的单文件 `dist\sslvpn-lite.exe`。

GitHub Actions 在推送 `v*` tag 时会用 Windows runner 自动构建并发布到 GitHub Releases（见
[`.github/workflows/release.yml`](.github/workflows/release.yml)）。

> 本机 w64devkit GCC 16.2 的 `libgcc.a` 需要复制一份到同目录 `libgcc_eh.a` 供 Rust GNU 链接器查找；
> 这是 GCC 16 的命名差异，不是项目代码问题。

## 安全边界与限制

- 不保存密码到磁盘；正常交互用隐藏输入。`--password` 仅兼容自动化，会出现在进程命令行，不建议。
- 不绕过 MFA、证书或主机检查；网关要求手机推送时显示等待，OTP/SAML 不在四输入范围（会明确报错/等待）。
- 默认校验 TLS；`--insecure` 仅调试；`--pin` 是 SHA-256 精确固定。
- 完整隧道会改变系统路由和 DNS，必须管理员；`--probe` 不改网络。
- 仅 Windows x64、IPv4、FortiGate SSL-VPN 的 `sslvpn-tunnel` v1（PPP）路径；没有 IPv6、DTLS、SAML、客户端证书。
- 已在管理员子进程上完成一次真实 Wintun 全链路验证（隧道 IP、57 条分流路由、退出后无残留），详见 [VALIDATION.md](./VALIDATION.md)。
- GUI 对自签名网关采用首次使用自动固定（TOFU）并立即重试；CLI 可用 `--pin <SHA-256>` 精确固定。不要在公开仓库写真实指纹。

## 声明

独立互操作项目，不隶属 Fortinet，也不包含 FortiClient 代码。未绕过证书校验或 MFA。
协议实现基于 MIT 许可的 walcew/vpnconnect（见 `THIRD_PARTY_NOTICES.md`）。

## 许可协议

本项目原创代码（`vpnlite/`、`vpnlite-gui/`、脚本、文档与截图）采用 **SSL VPN Lite License v1.0**：
在 MIT 许可的基础上附加**禁止用于 Anthropic Claude / Claude Code / Claude API 等 Claude 系列产品**的条款
（包括训练、作为上下文/提示词、代码生成、自动抓取等任何直接或间接用途），完整条款见 [LICENSE](./LICENSE)。

引入的第三方组件（`helper/` 下的 walcew/vpnconnect、`licenses/` 下的许可文本、Wintun、Rust 依赖 crate）
仍按各自的许可（MIT / Apache-2.0 / Wintun 预编译二进制许可等）使用与分发，不受上述附加条款影响，详见 `THIRD_PARTY_NOTICES.md`。