# 第三方声明

## vpnconnect（vpnconnect-helper）

本项目引入了 walcew/vpnconnect v1.1.0 的 `rust/helper`（写作时的提交快照），其许可为 MIT。

Copyright (c) 2025 Wallacy Santos Ferreira

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

来源：https://github.com/walcew/vpnconnect
完整许可副本：`licenses/vpnconnect-MIT.txt`

本地修改仅限 `helper/src/session.rs` 和 `helper/src/server.rs`：可选的 `SSLVPN_LITE_PROBE`
分支（仅当启动器设置了该环境变量时才读取），让普通用户可以做一次短时的协议冒烟测试——接受本机管道
客户端，并在登录 + PPP/IPCP 协商成功后跳过 Wintun/路由/DNS 这一步。默认的完整隧道路径没有改动。
详情见 `UPSTREAM_CHANGES.md` 和 `README.md`。

## Wintun

内嵌的 `wintun.dll` 是来自 https://www.wintun.net/ 的未修改的已签名 0.14.1 x64 DLL
（SHA-256 `07c256185d6ee3652e09fa55c0b673e2624b565e02c4b9091c79ca7d2f24ef51`）。构建时嵌入
`sslvpn-lite.exe`，按 `licenses/wintun-LICENSE.txt` 中的 Wintun 预编译二进制许可使用。请勿修改它。

## Rust 依赖 crate

按工作区 `Cargo.lock` 构建；传递依赖各自保留自己的许可证（MIT/Apache-2.0、BSD、ISC 等）。
可以用 `cargo metadata` / `cargo license` 列出它们以便再分发时遵守。本项目未使用
openfortivpn/openfortivpn-rs（GPL-3.0）的任何代码。

GUI 使用 eframe/egui 0.38.1（MIT OR Apache-2.0）、tray 0.1.2（MIT）、image 0.25 以及 Rust 标准库。