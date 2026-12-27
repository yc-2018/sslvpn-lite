# Changelog

## v0.3.5

- Add multiple connection profiles shown as tabs: create, rename, switch and delete profiles, with the active profile remembered across restarts.
- Each profile stores its own gateway, port, username, certificate fingerprint, auto-reconnect setting and password (Windows Credential Manager entries are per-profile; the migrated first profile keeps the existing credential).
- Permanently migrate legacy single-profile `settings.json` into the multi-profile format without losing existing values.
- Use the same blue check-mark artwork for the EXE resource, window icon and tray icon.

## v0.3.4

- Embed a Windows icon resource into `sslvpn-lite.exe` so Explorer, the taskbar and shortcuts show the blue check-mark icon instead of a generic executable icon.
- Set the same icon for the GUI window.

## v0.3.3

- Enable the real Windows system clipboard: selected text in gateway/port/account fields can now be copied with Ctrl+C and pasted into other apps.
- Automatic first-use certificate pinning: when an untrusted gateway certificate is refused and no pin is saved, fill and save its SHA-256 digest and automatically retry once; existing mismatched pins are still not replaced silently.
- Clarify the advanced certificate field and why a trusted gateway certificate needs no manual fingerprint.
- Single-instance launch: a second double-click activates the existing window (including a hidden-to-tray window) and exits instead of opening another copy.

## v0.3.2

- GUI is now distributed as exactly one file: `dist/sslvpn-lite.exe`; helper and Wintun are embedded, and the GitHub Release attaches only that EXE.
- Window layout is responsive and scrollable: default 720x600, minimum 460x360, no more fixed 760px content width or oversized input fields.
- Fixed multi-monitor DPI resizing: minimum window size is now stored in logical points and recalculated when moving between 200% and 100% monitors; resizing from window edges no longer jumps to a huge minimum size.
- Tray right-click menu: "显示主窗口" / "退出并断开连接"; left-click still restores the window.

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
