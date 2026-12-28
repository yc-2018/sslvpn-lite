# FortiGate SSL-VPN（FortiClient 7.4.3）协议研究报告

日期：2026-12-27。未接触真实网关。可信度标记：**[src]** 读到 openfortivpn/OpenConnect 源码，
**[docs]** Fortinet 官方文档，**[obs]** 真实客户端/网关的公开 issue 日志，**[inf]** 推断（未证实）。

## 0. 结论摘要

- FortiGate 的“SSL-VPN tunnel mode”是 **HTTPS 控制面登录，然后在同一条 TLS 连接上跑 PPP**。
  它不是 HTTP Upgrade，不是 HTTP CONNECT 代理隧道，也不是通用的 L3-over-TLS 格式。
- 只做账号密码登录的客户端需要：TLS（校验证书 + 主机名；可选客户端证书）、向
  `POST /remote/logincheck` 发送字段 `username`、**`credential`**（不是 `password`）、`realm`、
  `ajax=1`；从 `Set-Cookie` 读 `SVPNCOOKIE`；可选地 `GET /remote/index` + `GET /remote/fortisslvpn`
  （openfortivpn 的 “allocation” 步骤）；`GET /remote/fortisslvpn_xml`；然后在新的一条 TLS 连接上
  `GET /remote/sslvpn-tunnel`；解析承载 PPP 的 6 字节 Fortinet 帧；依次跑 LCP → IPCP → IPv4。
- `/remote/sslvpn-tunnel` 成功时**没有 HTTP 响应**。最先收到的字节要么是 HTTP 错误（例如 403），
  要么是第一个 6 字节帧。读循环必须检查开头是不是 `HTTP/`。
- TLS 链路上**没有 HDLC**：6 字节帧头（`total_len` BE16、magic `0x5050`、`payload_len` BE16）
  + PPP 包，PPP 包的第一个字段是 16 位 PPP 协议号。`0x7e` / `0x7d ^ 0x20` 的 HDLC 转义只存在于
  openfortivpn 与它本地 `pppd` 之间。原生 Rust 实现应完全跳过 HDLC。
- PPP 认证（PAP/CHAP）**不使用**：认证完全在 HTTPS 层完成。openfortivpn 用 `noauth` 调 pppd；
  OpenConnect 从不做 PPP 认证，并拒绝认证类的 LCP 选项。PPP 阶段是 LCP → IPCP → 数据。
  IPv6CP 是可选的（只有带 `?dual_stack=1` 时）；最小 IPv4 客户端会拒绝/跳过 IPv6CP/CCP。
- 任何地方（openfortivpn、OpenConnect、三个原生重实现）都没有证据表明该协议里有 Telnet/IAC
  （`0xff 0xfd ...`）协商。应视为**不属于 v1 协议 / 未验证**。检索也没有发现这类字节或处理代码。
  不要实现 telnet 协商（可能是与 Telnet 终端服务器或无关抓包混淆了）。
- Windows 上可行性：**可行，但需要 TUN 驱动 + 提权 helper**。`avhn/fortix`（Go，Windows 10/11 x64）
  和 `walcew/vpnconnect`（Rust，Windows 11 x64/ARM64）都是已发布的原生实现，使用 Wintun；
  Wintun + NRPT（分流 DNS）+ 路由 API 都需要管理员/服务代码。纯 Rust 协议核心已被证明可行；
  crates.io 上没有开箱即用的 Windows Rust crate。

## 1. 端点地图

| 端点 | 方法 | Cookie | 用途 / 说明 |
|---|---:|---:|---|
| `/` | GET | 否 | 初始页；302 到 `/remote/login`，或在 FortiOS 7.4+ 上用 JS `top.location="/remote/login"` [src]。可选：用来发现带 `realm=` 的 URL 查询串。 |
| `/remote/login` | GET | 否 | 登录页。openfortivpn 只在用户名和密码都为空（纯证书路径）时用它 [src http.c:719-721]。旧代码会发 `cert=&nup=1`；密码登录不需要。 |
| `/remote/logincheck` | POST | 否 | 主要凭据提交入口；之后所有挑战（2FA、密码续期）都重新 POST 到这里。 |
| `/remote/index` | GET | SVPNCOOKIE | openfortivpn “VPN allocation” 第 1 步（丢弃响应体）[src http.c:887-895]。OpenConnect 跳过它也能工作 → 属于可选/兼容旧版。 |
| `/remote/fortisslvpn` | GET | SVPNCOOKIE | openfortivpn allocation 第 2 步 [src http.c:887-895]。不是配置；名字容易误导。OpenConnect 跳过。 |
| `/remote/fortisslvpn_xml` | GET | SVPNCOOKIE | 隧道配置 XML。OpenConnect 在需要 IPv6 时会加 `?dual_stack=1` [src fortinet.c:673]；openfortivpn 不带查询串。 |
| `/remote/sslvpn-tunnel` | GET | SVPNCOOKIE | 协议切换点。成功时没有 HTTP 响应，之后是 6 字节帧封装的 PPP 字节；失败时是正常的 HTTP 错误。要在新的 TLS 连接上发送；openfortivpn 用字面量 `Host: sslvpn` [src tunnel.c:1425-1429]，OpenConnect 用真实主机名（对虚拟主机网关更推荐）。 |
| `/remote/logout` | GET | SVPNCOOKIE | 登出，需在新的 TLS 连接上（隧道连接已不再是 HTTP）[src tunnel.c:1455-1460]。尽力而为即可。 |
| `/remote/info` | GET | 否 | FortiClient 登录前策略 XML。实际见到：`<info><api encmethod='0' salt='…' remoteauthtimeout='10' f='1f' /></info>`。Windows FortiClient 会用 `salt` 发送 `enc=<hex>` 的 logincheck 请求体而不是明文；把它拦掉会让 Windows 客户端回退到明文（有报告）[obs #774 comment]。最小客户端可选。SAML 相关的 `sso_port`、`remoteauthtimeout` 也在这里。 |
| `/remote/hostcheck_install` → `/remote/hostcheck_validate` | 先 GET 再 POST | SVPNTMPCOOKIE | 主机合规检查流程（取决于策略）：logincheck 的响应是 `ret=1,redir=/remote/hostcheck_install?...`，SVPNCOOKIE 为空，并带 `Set-Cookie: SVPNTMPCOOKIE=…; path=/remote/hostcheck_install`；然后向 `/remote/hostcheck_validate` POST 主机检查数据。openfortivpn 提供 `--hostcheck`/`--check-virtual-desktop`，把调用方提供的字符串发到 HTML 表单的 `action=` URL [obs #774, #1322]。不要伪造自己无法如实满足的策略检查。 |
| `/remote/saml/start?redirect=1` → `/remote/saml/auth_id?id=<id>` | GET | 否 | SAML/SSO，纯密码登录不需要。`/remote/saml/auth_id` 会返回 `Set-Cookie: SVPNCOOKIE` [src http.c:699]。 |
| `/remote/sslvpn-tunnel2?uuid=<hex>` | GET | SVPNCOOKIE | 官方 FortiClient 较新的重连/v2（“tun”）端点，出现在 FortiOS 7.2.8 服务端日志里；v2 是非 PPP 的裸 IP 协议，10 字节头（be16 total、`0x4144`、be16 total-6、be16 0、EtherType）[obs OpenConnect issue #297 comments]。openfortivpn/OpenConnect 未实现；请用 `/remote/sslvpn-tunnel`。 |

### 1.1 精确的登录请求（openfortivpn 密码路径）

`POST /remote/logincheck HTTP/1.1`，`Content-Type: application/x-www-form-urlencoded`，请求体：

```
username=<url-encoded username>&credential=<url-encoded password>&realm=<url-encoded realm>&ajax=1
```

[src http.c:727-734]。`credential` 才是密码字段名——不是 `password`。
openfortivpn 的 URL 编码保留 `A-Za-z0-9-_.~`，其余一律写成大写 `%XX`（空格是 `%20`，不是 `+`）。
realm 通常为空 → `realm=`。

密码为空时的变体：`username=<u>&realm=<r>&ajax=1&redir=%2Fremote%2Findex&just_logged_in=1`
[src http.c:723-726]。OpenConnect 总是在表单字段后加 `ajax=1&just_logged_in=1`
[src fortinet.c:98+]。两种形式在实践中都被接受。最小化建议：用上面的 openfortivpn 密码表单；
如果服务器报错，再加 `&just_logged_in=1`。

openfortivpn 每个请求都带的通用头 [src http.c:277-299]：
`Host: host:port`、`User-Agent: Mozilla/5.0 SV1`、`Accept: */*`、
`Accept-Encoding: identity`、`Pragma: no-cache`、
`Cache-Control: no-store, no-cache, must-revalidate`、
`If-Modified-Since: Sat, 1 Jan 2000 00:00:00 GMT`、
`Content-Type: application/x-www-form-urlencoded`、`Cookie: <cookie>`、
`Content-Length: <byte length>`。使用非默认端口时 Host 必须带端口。
FortiClient 自己的 UA 类似 `FortiSSLVPN (Windows NT; SV1 [SV{v=02.01; f=07;}])` /
`... (Mac OS X; ...)`；`Mozilla/5.0 SV1` 是 openfortivpn 用且能成功的。
有报告称部分网关在没有类浏览器 UA 时会直接关闭 logincheck。请发送一个固定、合理的 UA。

### 1.2 响应语义（什么才算成功）

成功标志是拿到非空 cookie：`Set-Cookie: SVPNCOOKIE=<token>; path=/; secure; httponly`
（冒号后可能有两个空格，也可能同时有 SVPNNETWORKCOOKIE/SVPNTMPCOOKIE 等其他 cookie）。
解析 `Set-Cookie` 行，找子串 `SVPNCOOKIE=`，取值到 CR/LF 或 `;` 为止。
保存并发送整个 `SVPNCOOKIE=<value>` 字符串。`SVPNCOOKIE=` 为空表示还没有会话。[src http.c:425-470]

响应体是逗号分隔的 key/value 字符串，不是 JSON 也不是 HTML，例如：

- `ret=1` —— 成功（但仍要检查 cookie；也留意 hostcheck 重定向）。
- `ret=0,redir=/remote/login?&err=sslvpn_login_password_expired&lang=en` 或
  `...err=sslvpn_login_permission_denied...` —— 失败 [obs #1322]。
- `ret=2,reqid=1025921749,polid=99-1-427a6aa2,grp=G_Nomades_xxx,portal=PORTAIL_xxx,magic=1-427a6aa2,tokeninfo=ftm_push,chal_msg=Enter token code or no code...` —— 2FA 挑战 [obs #1019]。较早的抓包用 `ret=4` 表示令牌 2FA [obs #24]。
- `ret=6,actionurl=/remote/logincheck,magic=...,reqid=0,grpid=1,pid=249,is_chal_rsp=1,pass_renew=1,allow_cancel=1,chal_msg=...` —— 密码到期/续期挑战；openfortivpn 把 ret 6 当作“不支持的挑战” [obs #1322 vs src http.c:752-755]。
- `ret=1,redir=/remote/hostcheck_install?auth_type=16&user=...&portal=...&rip=...&realm=` 且 SVPNCOOKIE 为空、带 SVPNTMPCOOKIE —— 需要主机检查 [obs #774]。

openfortivpn 会用 `&`、`,`、CR 或 LF 切分值，所以逗号形式 `ret=1,...` 和 `&` 连接的形式都能解析。
它只显式解释 `ret`：0 失败、1 成功、6 不支持；未知值只警告然后继续看 cookie
[src http.c:740-760]。因此：**不要只信 HTTP 200 或 `ret`；必须要求非空 SVPNCOOKIE。**
如果没有 cookie 也没有 `tokeninfo=` → 认证被拒。

2FA 挑战（必须配合，不能绕过）：把服务器下发的 opaque 值原样回填到第二次 POST
`/remote/logincheck`：
`username=<u>&realm=<r>&reqid=<v>&polid=<v>&grp=<v>&portal=<v>&peer=<v>&code=<OTP>&code2=&magic=<v>`
[src http.c:795-848; 样本 #1019]。`tokeninfo` 指明类型；`ftm_push` 表示 FortiToken Mobile 推送。
openfortivpn 的推送请求体用 `ftmpush=1` 代替 `code=...` [src http.c:809-839]。`chal_msg` 是提示语。
`portal` 是 opaque 字符串（不是 URL），在 2FA 时原样回传。`redir=` 是响应里的重定向路径
（hostcheck / 登录错误）；openfortivpn 会忽略它，改为在返回 401 HTML 表单挑战时扫描 HTML 的
`action="..."` [src http.c:762-769, 386+]。HTTP 401 响应是 *HTML 表单* 形式的 2FA 路径：
解析表单 action/隐藏字段/密码字段并重新 POST（openfortivpn 的 `try_otp_auth`，http.c ~470-650）。
`ajax=1` 的作用是让 logincheck 返回机器可读的 `ret=` 文本而不是 HTML 页面。

### 1.3 最小密码登录顺利路径（openfortivpn 顺序）

1. TLS 连接 gateway:port；校验证书链 + 主机名（或显式固定 SHA-256）。SNI = 网关主机名，除非单独指定 `sni`。
2. `POST /remote/logincheck` → 要求非空 SVPNCOOKIE → 复制它。
3. `GET /remote/index` → `GET /remote/fortisslvpn`（openfortivpn 的 allocation 对；响应体忽略）。
4. 关闭 TLS；新开一条 TLS 连接。
5. 带 cookie `GET /remote/fortisslvpn_xml` → 解析 XML。
6. 启动 pppd / 本地 PPP；带 cookie `GET /remote/sslvpn-tunnel`（用原始 HTTP/1.1 发送；没有响应就是成功）。
7. 跑 LCP/IPCP，并按 6 字节帧格式转发 IP 包。
8. 退出时：LCP Terminate；新开 TLS 连接；`GET /remote/logout`。
[src tunnel.c:1394-1459; io.c; http.c]

`GET /remote/index`/`/remote/fortisslvpn`、配置之前以及配置与隧道之间重连，都是 openfortivpn 的
特有习惯；OpenConnect 一个都不做也能工作 [src OpenConnect fortinet.c:645-835 comments]。
它们无害；最小客户端可以省略也可以照做。若要照做，每个阶段用一条全新的 TLS 连接。

## 2. TLS 隧道建立 + 帧格式

### 2.1 相当于伪 CONNECT

XML 请求之后，在一条 TLS 连接上发送：

```
GET /remote/sslvpn-tunnel HTTP/1.1\r\n
Host: <gateway-host>:<port>     (openfortivpn 用的是字面量 "Host: sslvpn")
User-Agent: Mozilla/5.0 SV1\r\n
Cookie: SVPNCOOKIE=<value>\r\n
\r\n
```

**没有** `101 Switching Protocols` 或 `200 Connection Established`；服务器直接停止说 HTTP，
开始发送帧。OpenConnect 的注释原话：“this connection request succeeds, no HTTP response appears …
however, if the request FAILS, it WILL send an HTTP response” [src fortinet.c:731-816]。
检测方法看头几个字节：`HTTP/` ⇒ 失败（不允许隧道模式/门户时通常是 `HTTP/1.1 403 Forbidden`）；
否则按帧解析。只在第一条连接的起始字节做这个判断（普通 HTTP 解析器会阻塞）。

### 2.2 Fortinet 6 字节帧头（v1 / PPP）

| 偏移 | 长度 | 字段 |
|---|---:|---|
| 0 | 2 | 总长度，BE16 = 载荷长度 + 6（不含 TLS） |
| 2 | 2 | magic `0x5050`（ASCII `PP`） |
| 4 | 2 | PPP 载荷长度，BE16 |
| 6 | n | PPP 包：16 位 PPP 协议号从第 0 字节开始（如 c0 21 = LCP，80 21 = IPCP，00 21 = IPv4，00 57 = IPv6） |

openfortivpn 的校验：`magic == 0x5050 && total >= 7 && total - 6 == size`
[src io.c:518-540]；OpenConnect：`magic==0x5050 && load_be16(eh)==payload_len+6`
[src ppp.c:1188-1200]。发送时两边都加同样的帧头 [src io.c:601-606; ppp.c:1480-1485]。
最大载荷 65529；一个帧可能被拆到多次 TLS 读取里，也可能多个帧共用一个 TLS record——要用缓冲区循环处理。
帧头不对时 openfortivpn 会停止隧道。

类比以太网：6 字节帧头之后就是 **PPP information field**。openfortivpn 的 pppd 路径只在 pty 一侧
加 4 字节 PPP 头：`hdlc_encode` 在协议号前输出 0xff 0x03（转义为 `ff 7d 23`）给 pppd。
`hdlc_decode` 之后，它的 6 字节帧载荷从协议字段开始（没有 0xff/0x03）。`fortix` 和 `openfortivpn-rs`
只发协议号；OpenConnect 会发传统的 0xff 0x03 前缀，其解析器显式兼容两种
[src ppp.c:1033-1045; ppp.c parser skips ff03]。建议：接收时接受可选的 `ff 03` 前缀；
发送时按 openfortivpn/fortix 不带前缀，或者按 OpenConnect 带前缀——两种都有可工作的实现。

### 2.3 HDLC 只是本地 pppd/PTY 的行协议

`src/hdlc.c`（RFC 1662）只是因为 pppd 通过 pty 连接才用到：
帧 = 可选 0x7e，地址 0xff，控制 0x03（转义为 `7d 23`），协议和数据中任何 `<0x20` 或低 7 位为
`0x7d`/`0x7e` 的字节替换为 0x7d、byte^0x20，再加 FCS-16（RFC 1662 表，初值 0xffff，
末异或 0xffff；好的残值 0xf0b8）小端转义，最后 0x7e。接收时丢弃 `<0x20` 的字节（ACCM），
接受可选的 ff03；FCS 必须校验。[src hdlc.c:27-35, 123-210, 241-297]。
**这些东西都不在 TLS 链路上。** 用户态 Rust PPP 实现直接在 6 字节帧里收发裸 PPP（openfortivpn-rs、
fortix 就是这样做）。如果自己写 TUN 路径，不需要 HDLC、不需要 FCS、不需要转义。

### 2.4 DTLS（可选，最小 v1 可跳过）

`<sslvpn-tunnel ... dtls="1">` 表示在标准 DTLS 1.2 握手之后，同一端口也提供 UDP DTLS。
Fortinet 用一段定制的握手后数据：BE16 长度 + `GFtype\0clthello\0SVPNCOOKIE\0<value>\0`；
服务器回 `GFtype\0svrhello\0handshake\0ok\0`。然后是在 DTLS 上完全相同的 6 字节帧 PPP。
[src OpenConnect fortinet.c clthello; ppp.c ppp_udp_mainloop]。TLS 始终可用/可回退；
最小客户端完全可以忽略 DTLS。

## 3. PPP 阶段（原生客户端需要实现的）

PPP 包（在 Fortinet 帧头之后）= PPP 协议号 BE16，对控制协议还有：code u8、id u8、
length BE16（包含这 4 字节）、数据。**没有 PPP 认证阶段**。openfortivpn 的 pppd 参数包括
`noauth`、`noaccomp`、`nopcomp`、`default-asyncmap`、`receive-all`、`noipdefault`、
`ipcp-accept-local`、`ipcp-accept-remote`（带 --pppd-accept-remote 时）、`nodefaultroute`、`nodetach`、
`lcp-max-configure 40`、`mru 1354` [src tunnel.c:287-303]。OpenConnect 对 FORTINET 设置
`out_lcp_opts = MRU|MAGIC`，并清掉 PFCOMP/ACCOMP [src ppp.c:269-273]。

### LCP — 协议 0xC021

1. 状态 INIT → 发 Configure-Request（code 1），带 ID 和选项：
   - Type 1 MRU，长度 4，值 1354（`01 04 05 4a`）——fortix/openfortivpn-rs 用的字节序列。
   - Type 5 Magic-Number，长度 6，4 个随机非零字节。
   （也可以先试 PFCOMP type 7 和 ACCOMP type 8；FortiGate 总会拒绝，省事起见直接不发。）
2. 收到对端 Configure-Request（code 1）时：对每个 TLV，**Ack** type 1（MRU）、type 2（Async-map）
   或 type 5（Magic），**Reject** 其他一切（尤其 type 3 PAP、type 4 CHAP、type 7 PFC、type 8 ACFC）。
   回复 Configure-Ack（2）原样回显被接受的选项；其余用 Configure-Reject（4）。
   对我们请求的 Configure-Nak（3）带替代值 → 采纳它（例如更小的 MRU）并用新 ID 重发 Configure-Request。
   对我们请求的 Reject → 去掉该选项。
3. 双向完成后链路才“open”：收到对我们请求的 Configure-Ack，并且已对对端请求发出 Configure-Ack。
   每 ~3 秒重传一次（同一 ID）；最多 40 次配置尝试（pppd `lcp-max-configure 40`）。
4. LCP Echo-Request code 9（数据 = 我们的 magic，4 字节）→ 回 Echo-Reply code 10（同一 id，自己的 magic）。
   Echo-Reply code 10 / Discard 11 忽略。Terminate-Request code 5 → Terminate-Ack 6 → 链路 down。
   Code-Reject 7 / Protocol-Reject 8。
5. LCP OPEN 之后 → 启动 IPCP。

### IPCP — 协议 0x8021

1. LCP OPEN 后发 Configure-Request，带选项 3 IP-Address（长度 6，值 0.0.0.0，请求地址）、
   选项 129 Primary-DNS 0.0.0.0、选项 131 Secondary-DNS 0.0.0.0（`129`、`131` 为 RFC 1877 DNS；
   130/132 是 NBNS）。
2. 服务器回 Configure-Nak 携带 IP/DNS；抄下这些值重发 Configure-Request；然后服务器 ACK。
   同时解析服务器发来的 Configure-Request：选项 3 是对端地址（保存）。Ack 它的合法选项；
   Reject 其他选项（如废弃类型、压缩）。
3. IPCP OPEN ⇒ 接口 up：本地地址 = 我们协商到的选项 3；对端 = 服务器地址（若缺省，openfortivpn-rs
   用 10.64.64.64）。DNS 来自选项 129/131；都没有就用 XML 的 `<dns ip=...>`。
   MTU = min(我们的 MRU 1354, 对端 MRU)。[src ppp.c 560-640; openfortivpn-rs ppp.rs]
4. OPEN 后数据包是 PPP 协议 `0x0021` + IPv4 载荷。`0x0057` IPv6 仅在协商了 IPv6 时使用。
   其他协议 → Protocol-Reject（LCP code 8），如 openfortivpn-rs 所做。正确忽略/回应（echo）。
5. IPv6CP `0x8057` 对 `dual_stack=1` 是可选的：选项 1 interface-id 长度 10。
   纯密码 IPv4 可跳过。CCP `0x80fd` 不需要：Reject。
6. 保活：每 10~30 秒发 LCP Echo-Request（openfortivpn 用 pppd 的默认值）；
   openfortivpn-rs 和 fortix 用 10 秒，连续丢 3 次就断开。Discard-Request code 11 是无应答保活。

### 地址 / DNS / 路由（IPCP 之后）

XML `<sslvpn-tunnel ver="2" dtls="1" patch="1">` 包含：`<fos platform=...
major=... minor=... patch=... build=...>`；`<auth-ses check-src-ip="1"
tun-connect-without-reauth="1" tun-user-ses-timeout="240">`（6.2.1+）；
`<tunnel-method value="ppp"/>`（通常还有 `<tunnel-method value="tun"/>`）；
`<ipv4><assigned-addr ipv4="..."/> <dns ip="..." domain="..."/> <split-tunnel-info>
<addr ip="..." mask="..."/>…</split-tunnel-info></ipv4>`；可选的 `<ipv6>`、
`<idle-timeout val="3600">`、`<auth-timeout val="18000">`、`<dtls-config ...>`。
[OpenConnect fortinet.c XML 样本；openfortivpn http.c:990-1040]。
`assigned-addr` 在 openfortivpn 里只当路由网关用；不要把它当本地 IP（以 IPCP 为准）。
没有 `<addr>` 条目 = 全隧道默认路由。
路由：把所有 `<split-tunnel-info><addr>` 路由都加上。安装默认路由之前，先用原始网关为网关本身加一条
/32 主机路由保护（openfortivpn 的 ipv4_protect_tunnel_route；否则会产生路由环）。
Windows 上：加路由需要管理员/helper；DNS 走 NRPT。DNS：XML 的 `<dns ip>` 主 + 备
（openfortivpn 取前两个，忽略 domain 变体），可选的 `<dns domain="...">` 后缀（`;`→空格）；
IPCP 129/131 是回退/替代来源。MTU 1354；openfortivpn 的 pppd 设置 `mru 1354`。

## 4. 版本差异（实践角度）

- **FortiOS 4.x**：只有旧的 `/remote/fortisslvpn` HTML 配置；已在 openfortivpn 1.19.0 中作为过时功能
  移除 [CHANGELOG 1.19.0]。不支持。
- **FortiOS 5.0+**：`/remote/fortisslvpn_xml` XML 配置 [OpenConnect comment]。
- **~5.4+**：XML 里的 DTLS 选项（`dtls="1"`）；可选。
- **~5.6.6+**：`<tunnel-method value="tun"/>` 和 `/remote/sslvpn-tunnel2?uuid=…`
  （v2 非 PPP，10 字节头：be16 total、`41 44`、be16 total-6、be16 0、EtherType）。
  公开客户端都忽略 v2，继续用 v1 PPP，因为 `ppp` 仍在通告中。v2 细节只来自一条 OpenConnect
  issue 评论——属于 [inf]，不可依赖。
- **6.2.1+**：`<auth-ses tun-connect-without-reauth="…" tun-user-ses-timeout="…"
  check-src-ip="…">` 重连策略。
- **7.0+ / 7.2.8 报告**：`/remote/info` + 带 `enc=` 加盐的登录在 logincheck 之前；
  `/remote/hostcheck_validate`；`reqclientcert enable` 会让用户名/密码被忽略（需要纯证书登录）
  [obs #1205]。
- **7.4+**：`/` 用 JS 重定向而不是 302（OpenConnect comment）。FortiClient 7.4.3 文档仍记录 SSL-VPN
  隧道模式及配置项 [DOC]。`/remote/saml/auth_id` 用于 SAML。
- **7.6.3+**：Fortinet 的 FortiClient 7.4.x 文档称 SSL VPN 隧道模式不再受支持（web 模式改名
  “agentless VPN”）；请规划迁移到 IPsec。FortiGate 7.6.0 发行说明已把它从 2GB 内存机型中移除。
- 较新的 FortiClient Windows 在服务端日志里的顺序是 `/remote/info`→`/remote/login`→
  `/remote/hostcheck_validate`→`/remote/fortisslvpn`→`/remote/fortisslvpn_xml`
  →`/remote/sslvpn-tunnel2?uuid=...` [obs #1205 comment]。
- 以上所有线上细节都是逆向得出的；**Fortinet 不发布官方协议规范**（文档只讲配置）。

## 5. Rust 生态与 Windows 可行性

- **liberodark/openfortivpn-rs** — https://github.com/liberodark/openfortivpn-rs
  — Rust workspace，原生 SSL VPN + IKEv2/IPsec。`crates/sslvpn`（`ofv-sslvpn`）：
  rustls 0.23、tokio、极简 HTTP、门户登录（OTP、2FA token、FortiToken push、
  SAML、客户端证书）、`crates/sslvpn/src/ppp.rs` 里的 sans-I/O PPP 自动机、
  `crates/sslvpn/src/tunnel.rs` 的隧道帧、经 tun-rs 的 TUN。不用 pppd、不用 OpenSSL。
  README：只支持 Linux、macOS、FreeBSD → **没有 Windows 移植**。许可证 GPL-3.0-only。
  不在 crates.io 上（`crates.io` 查 `fortivpn` = 0 条结果）。
- **Dylan-Bytes/forti-client** — https://github.com/Dylan-Bytes/forti-client — Rust CLI，
  tokio + rustls + tun-rs；`src/tunnel/codec.rs`（Fortinet 帧）、`src/ppp/{lcp,ipcp,codec}.rs`、
  docs/fortigate_sslvpn_wire_protocol.md。仅 macOS；README 写“TBD”许可；属于研究性质。
  还有 fork（zhangw/forti-client）。
- **walcew/vpnconnect** — https://github.com/walcew/vpnconnect — Rust 原生 Fortinet SSL-VPN +
  Check Point 客户端，macOS + **Windows 11 x64/ARM64**；引擎在
  `rust/helper/src/fortinet/{mod.rs,ppp.rs,saml.rs,xml.rs}`，Wintun 网卡 + NRPT 分流 DNS、
  Windows 服务 helper；MIT。原生 Rust Windows 实现的最强存在性证明。它的
  `docs/fortinet-protocol.md` 是一份有用的（葡萄牙语）实战指南；部分条目标了 `inf`（未证实）。
- **avhn/fortix** — https://github.com/avhn/fortix — Go 不是 Rust，但明确支持 Windows 10 22H2 /
  Windows 11 x64 的原生纯密码后端，使用固定版本的 Wintun DLL + LocalSystem helper 服务 + NRPT；
  docs/protocol.md 描述同样的帧/PPP。很好的架构参考。
- 找到的其他小项目：`maybk/tunnelkit`（Go 原生，Windows/macOS/Linux）、
  `elizandrodantas/openfortivpn-go`、`alessandro-grr/fortivpn-go`、
  `zlogic/pterodapter`（Rust）、`GarageDeveloper/omnitun`（Rust，macOS/Linux）。
  没有一个是 crates.io 上发布的开箱即用 SDK。

### Windows 构建指引（来自这些项目）

- 协议核心：async Rust + `rustls` 0.23 + `tokio-rustls` 0.26 + `tokio`；手写 HTTP/1.1 或 hyper
  （认证只有几个请求），然后用字节缓冲区处理 6 字节帧，再加一个小型 LCP/IPCP 状态机。
  `openfortivpn-rs` 和 `vpnconnect` 都证明这很实用。
- Windows 上没有 pppd。可选：用 **Wintun**（官方未签名的驱动 DLL；安装/需要管理员；经其 API 创建网卡）
  做真正的透明隧道；或者 MVP 阶段暴露本地 SOCKS5/HTTP 代理，完全避开管理员权限。工作区里的
  `tun-rs` 2.x 支持 Windows；vpnconnect/fortix 固定 wintun.dll，并运行提权的 Windows 服务/helper
  来配置网卡、路由、DNS NRPT。
- 权限面：默认路由/分流路由（IP Helper API），分流 DNS 用 NRPT 或全隧道用接口 DNS；退出时恢复；
  到网关的路由必须留在隧道之外。vpnconnect 不支持 Windows 10（只支持 11）；Fortix 说支持
  Win10 22H2 和 Win11 x64。
- 难度：协议本身约 800–1500 行 Rust；主要工作量在 PPP 状态机 + 网络配置。除标准 TLS 外无额外密码学。
- 尊重服务器策略：如果登录返回 tokeninfo/OTP 或 401 HTML 挑战 → 向用户要第二因素（正常流程）或中止；
  要求客户端证书时 rustls 需要客户端证书；绝不要关闭证书校验。如果要求 hostcheck/终端合规，
  你无法如实满足 → 就失败。这不是认证绕过。

### 最小伪代码

```
tls = tls_connect(host, port, verify=system_roots_or_pinned_sha256, sni=host)
cookie = none
r = http(tls, POST "/remote/logincheck",
         form("username", u, "credential", p, "realm", realm, "ajax", "1"))
for sc in r.set_cookies if sc.startswith("SVPNCOOKIE="): cookie = sc
if not cookie: handle ret/tokeninfo (2FA) or fail
http(tls, GET "/remote/index"); http(tls, GET "/remote/fortisslvpn")
tls = tls_connect(...); xml = http(tls, GET "/remote/fortisslvpn_xml", cookie)
parse assigned/dns/split-tunnel
tls = tls_connect(...)   # optional but openfortivpn-like
send raw "GET /remote/sslvpn-tunnel HTTP/1.1\r\nHost: host:port\r\nCookie: ...\r\n\r\n"
buf = tls.read()
if buf starts "HTTP/": error
loop: n=be16(buf[0..2]); if be16(buf[2..4])!=0x5050 or n-6!=be16(buf[4..6]) fail
      ppp=buf[6..n]; dispatch(ppp)
LCP: send CONFREQ(id=1,[MRU=1354,MAGIC=rand]); on peer CONFREQ: ACK good/reject rest
     on ACK ours: local_ack; both acked -> ipcp_start()
IPCP: send CONFREQ([IPADDR=0,DNS1=0,DNS2=0]); on CONFNAK adopt values & resend
      both acked -> up(local_ip,peer,dns)
data: proto 0x0021 + IPv4 ⇄ TUN
exit: LCP Terminate-Request; new TLS conn; GET /remote/logout cookie
```

## 6. 关键源码索引

openfortivpn master 快照 `aebaef1e1777b98ebe9913b54e6f9ce9ce73926e`
（https://github.com/adrienverge/openfortivpn）：
- `src/http.c` L277-318 请求模板；L433-470 cookie；L656-735 auth_log_in；
  L740-760 ret；L762-769 401 表单分支；L795-860 tokeninfo 2FA；L881-884 logout；
  L887-895 allocation；L981-990 config。
- `src/tunnel.c` L287-303 pppd 选项；L999+ ssl_connect；L1350-1460 run_tunnel；
  L1394-1439 编号流程；L1425-1429 隧道请求。
- `src/io.c` L489-580 ssl_read/parse；L588-630 ssl_write；L601-606 6 字节帧头；
  L418-432 packet_is_ip_plus_dns / end-negotiation。
- `src/hdlc.c` L27-35 ACCM 宏；L123-210 hdlc_encode；L241-297 hdlc_decode。
- `CHANGELOG.md` 1.19.0（移除 FortiOS4 HTML 配置）、1.23.0（FortiOS 7.4.4 证书登录补丁）等。

OpenConnect master（https://gitlab.com/openconnect/openconnect）：
- `fortinet.c` L45-56 请求头；L98+ cookie 登录；L645+ configure；L673+ XML；
  L727-815 隧道请求/无 HTTP 响应/check_http_response；L837+ DTLS hello；
  L874+ logout。
- `ppp.c` L269-273 FORTINET 封装重置（清 PFCOMP/ACCOMP）；L1033-1045
  add_ppp_header（输出 ff 03）；L1188-1200 解析；L1480-1485 构造；ppp.h L22-27、
  L66-85 协议/选项常量。

issue 日志：#1019（tokeninfo/2FA 线上格式）、#774（hostcheck 重定向）、#1322
（ret/redir 示例）、#1205（客户端证书交互、带 `/remote/info`、hostcheck、tunnel2 的官方客户端日志）、
#24（旧的 ret=4）、#801（tun method）；
OpenConnect issue #297（重连/tunnel2 讨论）。

Fortinet 文档：FortiClient 7.4.3 Administration Guide §Configuring an SSL VPN
connection（https://docs.fortinet.com/document/forticlient/7.4.3/administration-guide/205286/configuring-an-ssl-vpn-connection）；
FortiClient 7.4.3 EMS Admin Guide §SSL VPN
（https://docs.fortinet.com/document/forticlient/7.4.3/ems-administration-guide/029925/ssl-vpn）；
FortiOS 7.4.x Administration Guide §SSL VPN full tunnel
（https://docs.fortinet.com/document/fortigate/7.4.99/administration-guide/559546/ssl-vpn-full-tunnel-for-remote-user）；
FortiOS CLI reference `config vpn ssl settings`（dtls-tunnel、
tunnel-connect-without-reauth、tunnel-user-session-timeout）
（https://docs.fortinet.com/document/fortigate/6.4.9/cli-reference/354620）；
FortiOS best practices SSL VPN/agentless VPN（DTLS 描述）
（https://docs.fortinet.com/document/fortigate/7.6.0/best-practices/566002/ssl-vpn-and-agentless-vpn）。