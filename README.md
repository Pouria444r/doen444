# doen444

![doen444](logo.png)

A Rust download manager for Windows x64. Copy a link and click Paste & check, or enter links and click Add & check. Each source shows its own status before confirmation. If the server refuses HEAD, a range request checks availability without saving a file. Downloads shows category and status filters. All files displays the complete list. Settings controls parallel downloads, folder scanning and signed updates.

## Background downloads

Closing the window keeps the current queue and transfers running. Reopen from the notification area or launch the shortcut again. If Windows cannot register the icon, the window minimizes to the taskbar. Use Settings → Exit doen444 or the tray menu to quit. Closing the window does not save the queue across a reboot.

## Link checks

The application checks the source itself. It never submits user URLs to third-party checking services. It resolves relative addresses and checks redirects, response codes, media types and file sizes. Details shows the source, response, destination and current status. An HTTP redirect is paused until the user chooses the exact destination in Review HTTP. A second confirmation is required to download. The updater accepts only HTTPS redirects.

Reference specifications used by the checker and local tests

- [HTTP methods, redirects and ranges](https://www.rfc-editor.org/rfc/rfc9110.html)
- [Relative URI references](https://www.rfc-editor.org/rfc/rfc3986.html)
- [Rate-limit responses](https://www.rfc-editor.org/rfc/rfc6585.html)

## Networking

Automatic uses the Windows route. A selected adapter binds each socket to its source address and interface index and scopes DNS queries to that interface. Selection errors stop the request. NoVPN requires a physical adapter. VPN drivers, routing policies and kill switches can still block or intercept traffic. Reserve requests a dynamic Windows Filtering Platform session to block other apps' connections on the selected interface during the batch. Windows may require additional permissions. A denied request stops the batch. The app does not elevate itself or change system routing. Dynamic filters expire at session close. This is not a guarantee of exclusive access to all OS traffic.

## Files

Scan folder indexes names and groups numbered parts for the current session. No file contents are read for indexing. Existing names are skipped before contacting the source. Select Download again to check that link and keep both copies. Downloads use a local fixed drive with NTFS alternate data streams. The built-in checks inspect file signatures, selected active content in the first 64 KiB and ZIP directory entries. These checks are heuristic. The app does not run downloads or invoke external antivirus software.

## Installation and updates

Use the per-user Windows installer. Settings → Update checks for the latest signed release, verifies the Ed25519 signature and installer SHA-256 and asks before installing. The installer replaces the previous executable in the same folder and restarts the app. Uninstall via Windows Settings → Apps.

Build with cargo build --locked --release and compile setup.iss using Inno Setup 6. Run cargo test --locked for tests. Release maintainers must sign the installer with the matching private key using node scripts/sign-update.mjs VERSION PATH_TO_INSTALLER PATH_TO_PRIVATE_KEY. Attach the generated doen444-update.bin alongside doen444-Setup.exe. Keep signing keys outside the repository. See [third-party components](THIRD_PARTY.md).
