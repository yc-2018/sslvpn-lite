# SSL VPN Lite

[![Release Windows build](https://github.com/yc-2018/sslvpn-lite/actions/workflows/release.yml/badge.svg)](https://github.com/yc-2018/sslvpn-lite/actions/workflows/release.yml)

一个面向 **FortiGate SSL-VPN（PPP over TLS）** 的极简 Windows 客户端：网关地址、端口、账号、密码四项就能连，带原生界面、系统托盘、自动重连和开机自启动。

![SSL VPN Lite GUI — 演示数据](<sslvpn-lite/screenshots/gui-connected.png>)

> 截图中的 `vpn.example.com`、`alice`、`10.0.0.5`、证书指纹和日志全部是**虚构演示数据**，不是真实连接信息。真实网关、账号、密码不会写进仓库。

## 功能

- 原生 Windows GUI（Rust + eframe/egui），中文正常显示，无控制台黑框
- 保存账号和密码：密码存 Windows 凭据管理器，不写明文到设置文件
- 多配置 Tab：可新增、命名、切换和删除多个网关配置；每个配置独立保存网关、账号、密码和证书指纹
- 网关地址、端口、账号支持选中后 Ctrl+C 复制到系统剪贴板
- 证书默认按 Windows 信任链校验；自签名网关首次连接会自动固定 SHA-256 指纹并重试一次
- 单实例：重复双击不会开多个窗口，而是激活已运行的窗口（隐藏到托盘时也会恢复）
- `sslvpn-lite.exe` 自带蓝底白勾应用图标（资源管理器、任务栏、托盘和窗口统一）
- 断线自动重连、手动断开 / 隐藏到托盘（关闭窗口不断线，点托盘图标恢复；右键托盘可退出）
- 开机自动启动（当前用户登录任务）
- 右上角版本号、问题反馈（GitHub Issues）、检测更新（GitHub Releases latest）
- 源码构建的 CLI + `--probe` 协议冒烟测试；Windows x64；IPv4；只支持 FortiGate SSL-VPN 的 PPP 路径

## 下载

到 [GitHub Releases](https://github.com/yc-2018/sslvpn-lite/releases) 直接下载 **`sslvpn-lite.exe`**（单文件，已内嵌 helper 和 wintun.dll，无需解压）。
发布页只有一个 `sslvpn-lite.exe`，不需要再下载或放置其他文件。

## 快速开始（GUI）

1. 双击下载的 `sslvpn-lite.exe`，允许管理员权限
2. 填网关地址、端口、账号、密码，点“连接”
3. 勾选“保存账号和密码”可下次直接连；“断线后自动重连”默认开
4. 网关地址、端口、账号可在输入框选中后按 Ctrl+C 复制到剪贴板
5. 遇到自签名证书无需手动填写指纹：首次连接自动固定并重试一次；“高级：服务器证书指纹”仅用于手动覆盖或证书更换确认
6. 点右上角 X 只是隐藏到托盘，连接继续；托盘图标单击/双击恢复窗口；右键托盘菜单可选择“显示主窗口”或“退出并断开连接”

详细说明见 [`sslvpn-lite/README.md`](sslvpn-lite/README.md)，
验证记录见 [`sslvpn-lite/VALIDATION.md`](sslvpn-lite/VALIDATION.md)。

## 从源码构建

```powershell
.\sslvpn-lite\build.ps1
```

`build.ps1` 会先编 helper、下载并校验官方 Wintun，再把二者嵌入并输出唯一的 `dist\sslvpn-lite.exe`。
GitHub Actions 在推送 `v*` tag 时会用 Windows runner 自动构建并发布到 GitHub Releases（见
[`.github/workflows/release.yml`](.github/workflows/release.yml)）。

## 声明

独立互操作项目，不隶属 Fortinet，也不包含 FortiClient 代码。未绕过证书校验或 MFA。
协议实现基于 MIT 许可的 walcew/vpnconnect（见 `sslvpn-lite/THIRD_PARTY_NOTICES.md`）。
