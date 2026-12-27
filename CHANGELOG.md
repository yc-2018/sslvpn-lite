# Changelog

## v0.3.1

- Release is now a single portable `sslvpn-lite.exe`: vpnconnect-helper and wintun.dll are embedded and extracted on first run.
- GitHub Release attaches EXE files directly (no ZIP): `sslvpn-lite.exe`, optional `sslvpn-lite-cli.exe`, and SHA256SUMS.

## v0.3.0

- GUI: show version at top right; add "检测更新" (reads GitHub Releases latest API) and "问题反馈" (opens GitHub Issues).
- GUI: close button hides to tray without disconnecting; tray icon click restores; add "隐藏到托盘" and "退出".
- Start vpnconnect-helper with `CREATE_NO_WINDOW` so no black console window appears.
- Docs/screenshot: all README screenshots now use made-up demo data only.
- CI: tag-triggered Windows build uploads zip to GitHub Releases.

## v0.2.0

- Native Windows GUI with Chinese fonts, saved account/password via Windows Credential Manager.
- Optional auto-reconnect and logon auto-start task.

## v0.1.0

- Rust SSL VPN CLI + `--probe` diagnostic mode, pinned TLS certificate support, Wintun tunnel on Windows.
