# 对引入的 vpnconnect-helper v1.1.0（MIT）的改动

与上游 vpnconnect 的 helper 快照（`reference/vpnconnect-main/rust/helper`）相比，只有两个源文件不同：

1. `helper/src/session.rs` —— 在 `Session::serve` 里 `net::apply(...)` 之前，如果设置了环境变量
   `SSLVPN_LITE_PROBE`，则打印带 IP/MTU 的 `SSLVPN_LITE_PROBE_OK` 并在干净关闭 PPP 后返回，
   不创建 Wintun 网卡、路由和 DNS。该分支只有在真实的登录 + LCP + IPCP 协商成功之后才会走到。
2. `helper/src/server.rs` —— 设置了 `SSLVPN_LITE_PROBE` 时，为这个短命的冒烟测试 helper 使用
   允许本机用户的授权器。helper 的正常授权器依赖 `WTSQueryUserToken`，只有 helper 作为 LocalSystem
   服务运行时才可用；否则普通用户执行 `--probe` 会被拒绝。正常路径下仍原样调用 `system::authorizer()`。
3. `helper/src/server.rs` —— 在 `handle_connection` 中调用 `Connection::peer()` 之前等待 30 ms。
   没有这个等待时，客户端的第一批请求字节还没进入管道，`ImpersonateNamedPipeClient` 就会返回
   Windows 错误 1368（实测出现过）。这不改变协议；所有客户端都会立刻发送请求行。

这些开关只由 `sslvpn-lite.exe --probe` 设置，正常连接不会设置。
其余部分（TLS 校验、登录、HTTP、PPP 状态机、Wintun、路由、DNS）都是上游 vpnconnect-helper 代码。