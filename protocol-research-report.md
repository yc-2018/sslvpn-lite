# FortiGate SSL-VPN (FortiClient 7.4.3) — protocol research report

Date: 2026-12-27. No live gateway was contacted. Confidence labels: **[src]** read in
openfortivpn/OpenConnect source, **[docs]** Fortinet documentation, **[obs]** a public
issue-tracker log from a real client/gateway, **[inf]** inference (not proven).

## 0. Executive summary

- FortiGate "SSL-VPN tunnel mode" is **HTTPS control-plane login, then PPP over the
  same TLS connection**. It is not HTTP Upgrade, not an HTTP CONNECT proxy tunnel, and
  not a generic L3-over-TLS format.
- A password-only client needs: TLS (verify certificate + hostname; optional client
  cert), `POST /remote/logincheck` with fields `username`, **`credential`** (not
  `password`), `realm`, `ajax=1`; read `SVPNCOOKIE` from `Set-Cookie`; optionally
  `GET /remote/index` + `GET /remote/fortisslvpn` (openfortivpn "allocation" step);
  `GET /remote/fortisslvpn_xml`; then `GET /remote/sslvpn-tunnel` on a fresh TLS
  connection; parse 6-byte Fortinet frames carrying PPP; run LCP then IPCP then IPv4.
- On a successful `/remote/sslvpn-tunnel` there is **no HTTP response**. First bytes
  are either an HTTP error (e.g. 403) or the first 6-byte frame. A read loop must
  inspect first bytes for `HTTP/`.
- The TLS wire has NO HDLC: 6-byte header (`total_len BE16`, magic `0x5050`, `payload_len
  BE16`) + PPP packet whose first field is the 16-bit PPP protocol. The `0x7e` /
  `0x7d ^ 0x20` HDLC escaping exists only between openfortivpn and its local `pppd`.
  A native Rust implementation should skip HDLC entirely.
- PPP authentication (PAP/CHAP) is **not used**: authentication is entirely at the
  HTTPS layer. openfortivpn invokes pppd with `noauth`; OpenConnect never does PPP
  auth and rejects authentication LCP options. PPP phases are LCP → IPCP → data.
  IPv6CP is optional (only with `?dual_stack=1`); IPv6CP/CCP is rejected/skipped
  by a minimal IPv4 client.
- No evidence anywhere (openfortivpn, OpenConnect, three native reimplementations) of
  Telnet/IAC (`0xff 0xfd ...`) negotiation in this protocol. Treat that as **not part
  of the v1 protocol / unverified**. Search found no such bytes or handlers. Do not
  implement telnet negotiation. (Maybe confusion with a Telnet terminal server or an
  unrelated capture.)
- Feasibility on Windows: **yes, but it needs a TUN driver + elevated helper**.
  `avhn/fortix` (Go, Windows 10/11 x64) and `walcew/vpnconnect` (Rust, Windows 11
  x64/ARM64) are shipping native implementations using Wintun; Wintun + NRPT (split
  DNS) + route APIs all need admin/service code. A pure-Rust protocol core is proven;
  no turnkey Windows Rust crate exists on crates.io.

## 1. Endpoint map

| Endpoint | Method | Cookie | Purpose / notes |
|---|---:|---:|---|
| `/` | GET | no | Initial page; 302 to `/remote/login`, or a JavaScript `top.location="/remote/login"` on FortiOS 7.4+ [src]. Optional: use to discover a `realm=` URL query. |
| `/remote/login` | GET | no | Login page. openfortivpn uses it only when username & password are both empty (certificate-only path) [src http.c:719-721]. Older code sent `cert=&nup=1`; not needed for password login. |
| `/remote/logincheck` | POST | no | Primary credential submission; ALL further challenges (2FA, password renewal) re-POST here. |
| `/remote/index` | GET | SVPNCOOKIE | openfortivpn "VPN allocation" step #1 (discard body) [src http.c:887-895]. OpenConnect skips it and works → optional/legacy parity. |
| `/remote/fortisslvpn` | GET | SVPNCOOKIE | openfortivpn allocation step #2 [src http.c:887-895]. Not the config; name is confusing. Skipped by OpenConnect. |
| `/remote/fortisslvpn_xml` | GET | SVPNCOOKIE | Tunnel config XML. OpenConnect adds `?dual_stack=1` when IPv6 is wanted [src fortinet.c:673]; openfortivpn sends no query. |
| `/remote/sslvpn-tunnel` | GET | SVPNCOOKIE | Protocol switch point. On success no HTTP response, then 6-byte-framed PPP bytes. On failure normal HTTP error. Send on a fresh TLS connection; openfortivpn uses literal `Host: sslvpn` [src tunnel.c:1425-1429], OpenConnect uses the real host (recommended for vhost gateways). |
| `/remote/logout` | GET | SVPNCOOKIE | Logout, on a NEW TLS connection (the tunnel connection is no longer HTTP) [src tunnel.c:1455-1460]. Best effort. |
| `/remote/info` | GET | no | FortiClient prelogin policy XML. Seen: `<info><api encmethod='0' salt='…' remoteauthtimeout='10' f='1f' /></info>`. Windows FortiClient uses `salt` to send an `enc=<hex>` logincheck body instead of plaintext; blocking it makes a Windows client fall back to plaintext (reported) [obs #774 comment]. Optional for a minimal client. Also contains `sso_port`, `remoteauthtimeout` for SAML. |
| `/remote/hostcheck_install` → `/remote/hostcheck_validate` | GET then POST | SVPNTMPCOOKIE | Host-check flow (policy-dependent): response to logincheck is `ret=1,redir=/remote/hostcheck_install?...` with an empty SVPNCOOKIE and `Set-Cookie: SVPNTMPCOOKIE=…; path=/remote/hostcheck_install`; then POST host-check data to `/remote/hostcheck_validate`. openfortivpn exposes `--hostcheck`/`--check-virtual-desktop` to send caller-supplied strings to an HTML form `action=` URL [obs #774, #1322]. Do not fake a policy check you cannot honestly satisfy. |
| `/remote/saml/start?redirect=1` → `/remote/saml/auth_id?id=<id>` | GET | no | SAML/SSO, not needed for password-only. `/remote/saml/auth_id` returns `Set-Cookie: SVPNCOOKIE` [src http.c:699]. |
| `/remote/sslvpn-tunnel2?uuid=<hex>` | GET | SVPNCOOKIE | Official FortiClient's newer reconnect/v2 ("tun") endpoint seen in a FortiOS 7.2.8 server log; v2 is a non-PPP raw-IP protocol with a 10-byte header (be16 total, `0x4144`, be16 total-6, be16 0, EtherType) [obs OpenConnect issue #297 comments]. Not implemented by openfortivpn/OpenConnect; use `/remote/sslvpn-tunnel`. |

### 1.1 Exact login request (openfortivpn password path)

`POST /remote/logincheck HTTP/1.1` with
`Content-Type: application/x-www-form-urlencoded` and body:

```
username=<url-encoded username>&credential=<url-encoded password>&realm=<url-encoded realm>&ajax=1
```

[src http.c:727-734]. `credential` is the password field name — not `password`.
openfortivpn's URL encoder leaves `A-Za-z0-9-_.~` and writes `%XX` uppercase for
everything else (space is `%20`, not `+`). Realm is often empty -> `realm=`.

Variant when password is empty: `username=<u>&realm=<r>&ajax=1&redir=%2Fremote%2Findex&just_logged_in=1`
[src http.c:723-726]. OpenConnect always adds `ajax=1&just_logged_in=1` after its
form fields [src fortinet.c:98+]. Both forms are accepted in practice. Minimal
advice: use the openfortivpn password form above; if a server complains, add
`&just_logged_in=1`.

Common headers openfortivpn sends on every request [src http.c:277-299]:
`Host: host:port`, `User-Agent: Mozilla/5.0 SV1`, `Accept: */*`,
`Accept-Encoding: identity`, `Pragma: no-cache`,
`Cache-Control: no-store, no-cache, must-revalidate`,
`If-Modified-Since: Sat, 1 Jan 2000 00:00:00 GMT`,
`Content-Type: application/x-www-form-urlencoded`, `Cookie: <cookie>`,
`Content-Length: <byte length>`. Host must include the non-default port if used.
FortiClient's own UA strings are variants like
`FortiSSLVPN (Windows NT; SV1 [SV{v=02.01; f=07;}])` / `... (Mac OS X; ...)`;
`Mozilla/5.0 SV1` is what openfortivpn uses successfully. Some gateways are
reported to close logincheck without a browser-ish UA. Send a fixed plausible UA.

### 1.2 Response semantics (what actually tells you it worked)

Success is a non-empty cookie:
`Set-Cookie: SVPNCOOKIE=<token>; path=/; secure; httponly` (there may be two spaces
after the colon and other cookies such as SVPNNETWORKCOOKIE/SVPNTMPCOOKIE). Parse
the `Set-Cookie` line, find substring `SVPNCOOKIE=`, take through CR/LF or `;`.
Store/send the whole `SVPNCOOKIE=<value>` string. An empty `SVPNCOOKIE=` means no
session yet. [src http.c:425-470]

Body is a comma-separated key/value string, not JSON or HTML, e.g.:

- `ret=1` — success (but check cookie; also see hostcheck redirect).
- `ret=0,redir=/remote/login?&err=sslvpn_login_password_expired&lang=en` or
  `...err=sslvpn_login_permission_denied...` — failure [obs #1322].
- `ret=2,reqid=1025921749,polid=99-1-427a6aa2,grp=G_Nomades_xxx,portal=PORTAIL_xxx,magic=1-427a6aa2,tokeninfo=ftm_push,chal_msg=Enter token code or no code...` — 2FA challenge [obs #1019]. Older captures use `ret=4` for token 2FA [obs #24].
- `ret=6,actionurl=/remote/logincheck,magic=...,reqid=0,grpid=1,pid=249,is_chal_rsp=1,pass_renew=1,allow_cancel=1,chal_msg=...` — password-expiry/renewal challenge; openfortivpn treats ret 6 as "unsupported challenge" [obs #1322 vs src http.c:752-755].
- `ret=1,redir=/remote/hostcheck_install?auth_type=16&user=...&portal=...&rip=...&realm=` with empty SVPNCOOKIE + SVPNTMPCOOKIE — host-check required [obs #774].

openfortivpn splits values on `&`, `,`, CR or LF, so both `ret=1,...` comma form
and `&`-joined form parse. It only explicitly interprets `ret`: 0 fail, 1 success,
6 unsupported; unknown values only warn and continue to the cookie check
[src http.c:740-760]. Therefore: **do not trust HTTP 200 or `ret` alone; require a
non-empty SVPNCOOKIE.** If no cookie and no `tokeninfo=` → authentication rejected.

2FA challenge (must be honoured, not bypassed): echo the server's opaque values back
in a second POST to `/remote/logincheck`:
`username=<u>&realm=<r>&reqid=<v>&polid=<v>&grp=<v>&portal=<v>&peer=<v>&code=<OTP>&code2=&magic=<v>`
[src http.c:795-848; sample #1019]. `tokeninfo` names the kind; `ftm_push` means
FortiToken Mobile push. openfortivpn's push body uses `ftmpush=1` in place of
`code=...` [src http.c:809-839]. `chal_msg` is a prompt. `portal` is an opaque
string (not a URL) echoed in 2FA. `redir=` is a response redirect path (hostcheck /
login error); openfortivpn ignores it and instead scans HTML for `action="..."
` when a 401 HTML form challenge is returned [src http.c:762-769, 386+].
An HTTP 401 response is the *HTML-form* 2FA path: parse the form action/hidden
fields/password field and re-POST them (openfortivpn `try_otp_auth`, http.c ~470-650).
`ajax=1` is what makes logincheck return the machine-readable `ret=` text instead
of an HTML page.

### 1.3 The minimal password-only happy path (openfortivpn order)

1. TLS connect gateway:port; validate certificate chain + host name (or explicitly
   pinned SHA-256). SNI = gateway host unless separate `sni`.
2. `POST /remote/logincheck` → require non-empty SVPNCOOKIE → copy it.
3. `GET /remote/index` → `GET /remote/fortisslvpn` (openfortivpn allocation pair;
   bodies ignored).
4. Close TLS; open a new TLS connection.
5. `GET /remote/fortisslvpn_xml` with cookie → parse XML.
6. Spawn pppd / start local PPP; `GET /remote/sslvpn-tunnel` with cookie (send via
   raw HTTP/1.1; no response is success).
7. Run LCP/IPCP and forward IP packets using the 6-byte frame format.
8. On exit: LCP Terminate; open a new TLS connection; `GET /remote/logout`.
[src tunnel.c:1394-1459; io.c; http.c]

`GET /remote/index`/`/remote/fortisslvpn`, the re-connect before config and between
config/tunnel are openfortivpn idiosyncrasies; OpenConnect does none of them and
works [src OpenConnect fortinet.c:645-835 comments]. They are harmless; a minimal
client may omit or mimic. If you mimic, use one fresh TLS connection per phase.

## 2. TLS tunnel establishment + framing

### 2.1 It is a pseudo-CONNECT

After the XML request, send on a TLS connection:

```
GET /remote/sslvpn-tunnel HTTP/1.1\r\n
Host: <gateway-host>:<port>     (openfortivpn uses exactly "Host: sslvpn")
User-Agent: Mozilla/5.0 SV1\r\n
Cookie: SVPNCOOKIE=<value>\r\n
\r\n
```

There is **no** `101 Switching Protocols` or `200 Connection Established`; the
server simply stops speaking HTTP and starts sending frames. OpenConnect's comment:
“this connection request succeeds, no HTTP response appears … however, if the
request FAILS, it WILL send an HTTP response” [src fortinet.c:731-816]. Detect by
looking at the first bytes: `HTTP/` ⇒ failure (often `HTTP/1.1 403 Forbidden` when
tunnel mode/portal is not allowed); otherwise parse a frame. Do this only on the
first bytes of this connection (a normal HTTP parser would block).

### 2.2 Fortinet 6-byte frame header (v1 / PPP)

| offset | size | field |
|---|---:|---|
| 0 | 2 | total length, BE16 = payload length + 6 (NOT including TLS) |
| 2 | 2 | magic `0x5050` (ASCII `PP`) |
| 4 | 2 | PPP payload length, BE16 |
| 6 | n | PPP packet: 16-bit PPP protocol starts at byte 0 (e.g. c0 21 = LCP, 80 21 = IPCP, 00 21 = IPv4, 00 57 = IPv6) |

Validation in openfortivpn: `magic == 0x5050 && total >= 7 && total - 6 == size`
[src io.c:518-540]; OpenConnect: `magic==0x5050 && load_be16(eh)==payload_len+6`
[src ppp.c:1188-1200]. Both add the same header on send [src io.c:601-606;
ppp.c:1480-1485]. Max payload 65529; a frame may be split across TLS reads or many
frames may share a TLS record — use a buffer loop. On a bad header openfortivpn
stops the tunnel.

Ethernet analogy: after the 6-byte header you have the **PPP information field**.
openfortivpn's pppd path adds the four-byte PPP header only on the pty side:
`hdlc_encode` emits 0xff 0x03 (escaped as `ff 7d 23`) before the protocol for pppd.
After `hdlc_decode`, its 6-byte-framed payload starts at the protocol field (no
0xff/0x03). `fortix` and `openfortivpn-rs` send protocol-only; OpenConnect sends
the conventional 0xff 0x03 prefix and its parser explicitly accepts both [src
ppp.c:1033-1045; ppp.c parser skips ff03]. Recommended: accept optional `ff 03`
prefix on receive; send without prefix (exactly as openfortivpn/fortix) or with
prefix (OpenConnect) — both are used by working implementations.

### 2.3 HDLC is only the local pppd/PTY line protocol

`src/hdlc.c` (RFC 1662) is used solely because pppd is attached through a pty:
frame = optional 0x7e, address 0xff, control 0x03 escaped to `7d 23`, the protocol
and data with any byte `<0x20` or with low 7 bits `0x7d`/`0x7e` replaced by
0x7d, byte^0x20, then a FCS-16 (RFC 1662 table, init 0xffff, final xor 0xffff;
good residual 0xf0b8) little-endian escaped, then 0x7e. Receiving drops `<0x20`
bytes (ACCM), and accepts optional ff03; FCS must check. [src hdlc.c:27-35,
123-210, 241-297]. **None of this is on the TLS wire.** A user-space Rust PPP
implementation talks raw PPP in 6-byte frames directly (as openfortivpn-rs,
fortix do). If you write your own TUN path, no HDLC, no FCS, no escaping.

### 2.4 DTLS (optional, skip for v1 minimal)

`<sslvpn-tunnel ... dtls="1">` means UDP DTLS is offered on the same port after a
standard DTLS 1.2 handshake. Fortinet uses a bespoke post-handshake blob:
BE16 length then `GFtype\0clthello\0SVPNCOOKIE\0<value>\0`; server replies
`GFtype\0svrhello\0handshake\0ok\0`. Then identical 6-byte-framed PPP over DTLS.
[src OpenConnect fortinet.c clthello; ppp.c ppp_udp_mainloop]. TLS is always
available/fallback; a minimal client can ignore DTLS completely.

## 3. PPP phases (what a native client must implement)

PPP packet (after the Fortinet header) = PPP protocol BE16, then for control
protocols: code u8, id u8, length BE16 (includes those 4 bytes), data.
There is **no PPP authentication phase**. openfortivpn's pppd args include
`noauth`, `noaccomp`, `nopcomp`, `default-asyncmap`, `receive-all`, `noipdefault`,
`ipcp-accept-local`, `ipcp-accept-remote` (when --pppd-accept-remote), `nodefaultroute`, `nodetach`,
`lcp-max-configure 40`, `mru 1354` [src tunnel.c:287-303]. OpenConnect sets
`out_lcp_opts = MRU|MAGIC` for FORTINET and clears PFCOMP/ACCOMP
[src ppp.c:269-273].

### LCP — protocol 0xC021

1. State INIT → send Configure-Request (code 1) with ID, options:
   - Type 1 MRU, length 4, value 1354 (`01 04 05 4a`) — byte sequence used by
     fortix/openfortivpn-rs.
   - Type 5 Magic-Number, length 6, 4 random non-zero bytes.
   (Optionally try PFCOMP type 7 and ACCOMP type 8 first; FortiGate always
   rejects them — simpler to omit.)
2. On peer Configure-Request (code 1): for each TLV, **Ack** type 1 (MRU), type 2
   (Async-map) or type 5 (Magic), **Reject** everything else (esp. type 3 PAP,
   type 4 CHAP, type 7 PFC, type 8 ACFC). Reply Configure-Ack (2) echoing accepted
   options exactly; Configure-Reject (4) for the rest. A Configure-Nak (3) with a
   replacement value on our request → adopt it (e.g. smaller MRU) and resend
   Configure-Request with a fresh ID. Reject on our request → remove option.
3. The link is "open" after both directions: receive Configure-Ack for our
   request and have sent Configure-Ack for peer's request. Retransmit every ~3 s
   (same ID); up to 40 configure attempts (pppd `lcp-max-configure 40`).
4. LCP Echo-Request code 9 (data = our magic, 4 bytes) → reply Echo-Reply code 10
   (same id, own magic). Echo-Reply code 10 / Discard 11
   ignored. Terminate-Request code 5 → Terminate-Ack 6 → link down. Code-Reject 7
   / Protocol-Reject 8.
5. On LCP OPEN → start IPCP.

### IPCP — protocol 0x8021

1. After LCP OPEN send Configure-Request with option 3 IP-Address length 6 value
   0.0.0.0 (request an address), option 129 Primary-DNS 0.0.0.0, option 131
   Secondary-DNS 0.0.0.0 (`129`,`131` = RFC 1877 DNS; 130/132 = NBNS).
2. Server replies Configure-Nak carrying IP/DNS; copy those values and resend
   Configure-Request; then server ACKs. Also parse server's Configure-Request:
   option 3 is the peer's address (store). Ack its valid options; reject other
   options (e.g. deprecated types, compression).
3. IPCP OPEN ⇒ interface is up: local address = our negotiated option 3; peer =
   server address (if absent default 10.64.64.64 in openfortivpn-rs). DNS from
   options 129/131; if none, use XML `<dns ip=...>`. MTU = min(our MRU 1354,
   peer MRU). [src ppp.c 560-640; openfortivpn-rs ppp.rs]
4. On OPEN data packets are PPP protocol `0x0021` + IPv4 payload. `0x0057` IPv6
   only if IPv6 negotiated. Other protocol → Protocol-Reject (LCP code 8) as
   openfortivpn-rs does. Ignore/answer (echo) properly.
5. IPv6CP `0x8057` is optional for `dual_stack=1`: option 1 interface-id length
   10. Skip for password-only IPv4. CCP `0x80fd` is unwanted: reject.
6. Keepalives: LCP Echo-Request every 10-30 s (openfortivpn uses pppd default);
   openfortivpn-rs and fortix use 10 s and drop after 3 missed. Discard-Request
   code 11 is a no-response keepalive.

### Addresses / DNS / routes (after IPCP)

The XML `<sslvpn-tunnel ver="2" dtls="1" patch="1">` includes: `<fos platform=...
major=... minor=... patch=... build=...>`; `<auth-ses check-src-ip="1"
tun-connect-without-reauth="1" tun-user-ses-timeout="240">` (6.2.1+);
`<tunnel-method value="ppp"/>` (and often `<tunnel-method value="tun"/>`);
`<ipv4><assigned-addr ipv4="..."/> <dns ip="..." domain="..."/> <split-tunnel-info>
<addr ip="..." mask="..."/>…</split-tunnel-info></ipv4>`; optional `<ipv6>`,
`<idle-timeout val="3600">`, `<auth-timeout val="18000">`, `<dtls-config ...>`.
[OpenConnect fortinet.c XML sample; openfortivpn http.c:990-1040].
`assigned-addr` is only used by openfortivpn as route gateway; do not trust it as
local IP (IPCP is authoritative). No `<addr>` entries = full tunnel default route.
Routes: add all `<split-tunnel-info><addr>` routes. Protect route to the gateway
with a host route via the original gateway before installing a default route
(openfortivpn ipv4_protect_tunnel_route; otherwise routing loop). On Windows:
route addition requires admin/helper; DNS via NRPT. DNS: XML `<dns ip>` primary +
secondary (openfortivpn takes first two, ignores domain variants), optional
`<dns domain="...">` suffix (`;`→space); IPCP 129/131 is the fallback/alternative.
MTU 1354; openfortivpn pppd sets `mru 1354`.

## 4. Version differences (practical)

- **FortiOS 4.x**: only legacy `/remote/fortisslvpn` HTML config; removed from
  openfortivpn 1.19.0 as obsolete [CHANGELOG 1.19.0]. Do not support.
- **FortiOS 5.0+**: `/remote/fortisslvpn_xml` XML config [OpenConnect comment].
- **~5.4+**: DTLS option in XML (`dtls="1"`); optional.
- **~5.6.6+**: `<tunnel-method value="tun"/>` and `/remote/sslvpn-tunnel2?uuid=…`
  (v2 non-PPP, 10-byte header: be16 total, `41 44`, be16 total-6, be16 0,
  EtherType). Public clients ignore v2 and still use v1 PPP because `ppp` remains
  advertised. v2 details only from an OpenConnect issue comment — [inf], do not
  rely on it.
- **6.2.1+**: `<auth-ses tun-connect-without-reauth="…" tun-user-ses-timeout="…"
  check-src-ip="…">` reconnect policy.
- **7.0+ / 7.2.8 reports**: `/remote/info` + `enc=` salted login before
  logincheck; `/remote/hostcheck_validate`; `reqclientcert enable` makes
  username/password ignored (certificate-only login needed) [obs #1205].
- **7.4+**: `/` uses JS redirect instead of 302 (OpenConnect comment).
  FortiClient 7.4.3 docs still document SSL-VPN tunnel mode and config options
  [DOC]. `/remote/saml/auth_id` exists for SAML.
- **7.6.3+**: Fortinet's FortiClient 7.4.x docs say SSL VPN tunnel mode is no
  longer supported (web mode renamed "agentless VPN"); plan for migration to
  IPsec. FortiGate 7.6.0 release notes already removed it from 2GB-RAM models.
- Newer FortiClient Windows uses `/remote/info`→`/remote/login`→
  `/remote/hostcheck_validate`→`/remote/fortisslvpn`→`/remote/fortisslvpn_xml`
  →`/remote/sslvpn-tunnel2?uuid=...` in a server log [obs #1205 comment].
- All wire details above are reverse-engineered; **Fortinet publishes no official
  protocol specification** (docs cover configuration only).

## 5. Rust ecosystem and Windows feasibility

- **liberodark/openfortivpn-rs** — https://github.com/liberodark/openfortivpn-rs
  — Rust workspace, native SSL VPN + IKEv2/IPsec. `crates/sslvpn` (`ofv-sslvpn`):
  rustls 0.23, tokio, minimal HTTP, portal login (OTP, 2FA token, FortiToken push,
  SAML, client cert), sans-I/O PPP automaton in `crates/sslvpn/src/ppp.rs`,
  tunnel framing in `crates/sslvpn/src/tunnel.rs`, TUN via tun-rs. No pppd, no
  OpenSSL. README: Linux, macOS, FreeBSD only → **no Windows port**. License
  GPL-3.0-only. Not on crates.io (`crates.io` query `fortivpn` = 0 results).
- **Dylan-Bytes/forti-client** — https://github.com/Dylan-Bytes/forti-client — Rust
  CLI, tokio + rustls + tun-rs; `src/tunnel/codec.rs` (Fortinet frame),
  `src/ppp/{lcp,ipcp,codec}.rs`, docs/fortigate_sslvpn_wire_protocol.md. macOS
  only; README "TBD" license; research-grade. It also has forks (zhangw/forti-client).
- **walcew/vpnconnect** — https://github.com/walcew/vpnconnect — Rust native
  Fortinet SSL-VPN + Check Point client, macOS + **Windows 11 x64/ARM64**;
  native engine in `rust/helper/src/fortinet/{mod.rs,ppp.rs,saml.rs,xml.rs}`,
  Wintun adapter + NRPT split DNS, Windows service helper; MIT. The strongest
  existence proof for a native Rust Windows implementation. Its
  `docs/fortinet-protocol.md` is a useful (Portuguese) field guide; some notes
  are marked `inf` (unconfirmed).
- **avhn/fortix** — https://github.com/avhn/fortix — Go, not Rust, but explicit
  Windows 10 22H2 / Windows 11 x64 native password-only backend using a pinned
  Wintun DLL + LocalSystem helper service and NRPT; docs/protocol.md describes
  the same frame/PPP. Good architecture reference.
- Other small projects found: `maybk/tunnelkit` (Go native, Windows/macOS/Linux),
  `elizandrodantas/openfortivpn-go`, `alessandro-grr/fortivpn-go`,
  `zlogic/pterodapter` (Rust), `GarageDeveloper/omnitun` (Rust, macOS/Linux).
  None are crates.io-published turnkey SDKs.

### Windows build guidance (from those projects)

- Protocol core: async Rust with `rustls` 0.23 + `tokio-rustls` 0.26 +
  `tokio`; implement HTTP/1.1 by hand or hyper (auth is a handful of requests),
  then a byte buffer for 6-byte frames and a small state machine for LCP/IPCP.
  Both `openfortivpn-rs` and `vpnconnect` show this is practical.
- No pppd on Windows. Options: use **Wintun** (official unsigned driver DLL;
  install/admin; create adapter via its API) for a real transparent tunnel, or
  for an MVP expose a local SOCKS5/HTTP proxy and skip admin entirely. `tun-rs`
  2.x (in the workspace) has Windows support; vpnconnect/fortix pin wintun.dll
  and run a privileged Windows service/helper for adapter, routes, DNS NRPT.
- Admin surfaces: default route/split routes (IP Helper API), DNS via NRPT for
  split DNS or interface DNS for full tunnel; restore on exit; route to gateway
  must stay outside tunnel. Windows 10 is not supported by vpnconnect (only 11);
  Fortix says Win10 22H2 and Win11 x64.
- Difficulty: protocol itself ~800–1500 lines of Rust; main effort is the PPP
  state machine + network configuration. No crypto beyond standard TLS.
- Respect server policy: if login returns tokeninfo/OTP or 401 HTML challenge
  → ask for the second factor (legit flow) or abort; if client cert required
  rustls needs a client cert; never disable certificate verification. If a
  hostcheck/Endpoint compliance is required, you cannot truthfully satisfy it →
  fail. This is not authentication bypass.

### Minimal pseudo-code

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

## 6. Key source references

openfortivpn master snapshot `aebaef1e1777b98ebe9913b54e6f9ce9ce73926e`
(https://github.com/adrienverge/openfortivpn):
- `src/http.c` L277-318 request template; L433-470 cookie; L656-735 auth_log_in;
  L740-760 ret; L762-769 401-form branch; L795-860 tokeninfo 2FA; L881-884 logout;
  L887-895 allocation; L981-990 config.
- `src/tunnel.c` L287-303 pppd options; L999+ ssl_connect; L1350-1460 run_tunnel;
  L1394-1439 numbered flow; L1425-1429 tunnel request.
- `src/io.c` L489-580 ssl_read/parse; L588-630 ssl_write; L601-606 6-byte header;
  L418-432 packet_is_ip_plus_dns / end-negotiation.
- `src/hdlc.c` L27-35 ACCM macros; L123-210 hdlc_encode; L241-297 hdlc_decode.
- `CHANGELOG.md` 1.19.0 (removed FortiOS4 HTML config), 1.23.0 (FortiOS 7.4.4 cert
  login patch), etc.

OpenConnect master (https://gitlab.com/openconnect/openconnect):
- `fortinet.c` L45-56 headers; L98+ cookie login; L645+ configure; L673+ XML;
  L727-815 tunnel request/no HTTP response/check_http_response; L837+ DTLS hello;
  L874+ logout.
- `ppp.c` L269-273 FORTINET encap reset (clears PFCOMP/ACCOMP); L1033-1045
  add_ppp_header (emits ff 03); L1188-1200 parse; L1480-1485 build; ppp.h L22-27,
  L66-85 protocol/option constants.

Issue logs: #1019 (tokeninfo/2FA wire), #774 (hostcheck redirect), #1322
(ret/redir examples), #1205 (client-cert interactions, official-client log with
`/remote/info`, hostcheck, tunnel2), #24 (old ret=4), #801 (tun method);
OpenConnect issue #297 (reconnect/tunnel2 discussion).

Fortinet docs: FortiClient 7.4.3 Administration Guide §Configuring an SSL VPN
connection (https://docs.fortinet.com/document/forticlient/7.4.3/administration-guide/205286/configuring-an-ssl-vpn-connection);
FortiClient 7.4.3 EMS Admin Guide §SSL VPN
(https://docs.fortinet.com/document/forticlient/7.4.3/ems-administration-guide/029925/ssl-vpn);
FortiOS 7.4.x Administration Guide §SSL VPN full tunnel
(https://docs.fortinet.com/document/fortigate/7.4.99/administration-guide/559546/ssl-vpn-full-tunnel-for-remote-user);
FortiOS CLI reference `config vpn ssl settings` (dtls-tunnel,
tunnel-connect-without-reauth, tunnel-user-session-timeout)
(https://docs.fortinet.com/document/fortigate/6.4.9/cli-reference/354620);
FortiOS best practices SSL VPN/agentless VPN (DTLS description)
(https://docs.fortinet.com/document/fortigate/7.6.0/best-practices/566002/ssl-vpn-and-agentless-vpn).
