# Third-party notices

## vpnconnect (vpnconnect-helper)

This project vendors `rust/helper` from walcew/vpnconnect v1.1.0 (commit snapshot at the time of writing), licensed MIT.

Copyright (c) 2025 Wallacy Santos Ferreira

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

Source: https://github.com/walcew/vpnconnect
Full license copy: `licenses/vpnconnect-MIT.txt`

Local modifications are limited to `helper/src/session.rs` and `helper/src/server.rs`: opt-in
`SSLVPN_LITE_PROBE` branches (read only when the launcher sets that environment variable) that
let an ordinary user run a short-lived protocol smoke test: they accept the local pipe client
and skip only the Wintun/route/DNS step after a successful login + PPP/IPCP negotiation. The
default full-tunnel path is unchanged. See `README.md`.

## Wintun

The embedded `wintun.dll` is the unmodified signed 0.14.1 x64 DLL from https://www.wintun.net/
(SHA-256 07c256185d6ee3652e09fa55c0b673e2624b565e02c4b9091c79ca7d2f24ef51). It is embedded in
`sslvpn-lite.exe` at build time and used under the Wintun prebuilt-binaries license in
`licenses/wintun-LICENSE.txt`. Do not modify it.

## Rust crates

Built from the workspace `Cargo.lock`; transitive crates retain their own licenses (MIT/Apache-2.0,
BSD, ISC etc.). `cargo metadata`/`cargo license` can enumerate them for redistribution. No
openfortivpn/openfortivpn-rs (GPL-3.0) code is used.

The GUI uses eframe/egui 0.38.1 (MIT OR Apache-2.0), tray 0.1.2 (MIT), image 0.25 and the Rust
standard library.
