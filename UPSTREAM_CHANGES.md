# Changes to vendored vpnconnect-helper v1.1.0 (MIT)

Only two source files differ from the upstream vpnconnect helper snapshot in `reference/vpnconnect-main/rust/helper`:

1. `helper/src/session.rs` — immediately before `net::apply(...)` in `Session::serve`, if the
   `SSLVPN_LITE_PROBE` environment variable is set, log `SSLVPN_LITE_PROBE_OK` with IP/MTU and
   return after a clean PPP close instead of creating Wintun/routes/DNS. This branch is reached
   only after the real login + LCP + IPCP negotiation succeeded.
2. `helper/src/server.rs` — if `SSLVPN_LITE_PROBE` is set, use an allow-local authorizer for the
   short-lived smoke-test helper. The helper's normal authorizer relies on `WTSQueryUserToken`,
   which only works when the helper is a LocalSystem service; an ordinary-user `--probe` would
   otherwise be refused. The normal path calls `system::authorizer()` unchanged.
3. `helper/src/server.rs` — a 30 ms wait before `Connection::peer()` in `handle_connection`.
   Without it, `ImpersonateNamedPipeClient` could return Windows error 1368 before the client's
   first request bytes were in the pipe (observed in real tests). No protocol change; all clients
   send the request line immediately.

These flags are set only by `sslvpn-lite.exe --probe`. A normal connect does not set it.
Everything else (TLS verification, login, HTTP, PPP state machine, Wintun, routes, DNS) is
upstream vpnconnect-helper code.
