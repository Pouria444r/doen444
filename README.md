# doen444

![doen444](logo.png)

A Rust download manager for Windows x64. Start with Add links, choose a network and destination, then review the source, size and free space before confirming. Downloads shows category and status filters. All files displays the complete list. Settings controls parallel downloads, folder scanning and signed updates.

## Networking

Automatic uses the Windows route. A selected adapter binds each socket to its source address and interface index and scopes DNS queries to that interface. Selection errors stop the request. NoVPN requires a physical adapter. VPN drivers, routing policies and kill switches can still block or intercept traffic. Reserve requests a dynamic Windows Filtering Platform session to block other apps' connections on the selected interface during the batch. Windows may require additional permissions. A denied request stops the batch. The app does not elevate itself or change system routing. Dynamic filters expire at session close. This is not a guarantee of exclusive access to all OS traffic.

## Files

Scan folder builds a session-only SHA-256 index and groups numbered parts. It does not modify existing files. When a matching Content-Digest is available, review can skip an identical file before downloading. Otherwise the app can warn about matching names and sizes and compare downloaded content before saving. Existing files are preserved. Downloads use a local fixed drive with NTFS alternate data streams. The built-in checks inspect file signatures, selected active content in the first 64 KiB and ZIP directory entries. These checks are heuristic. The app does not run downloads or invoke external antivirus software.

## Installation and updates

Use the per-user Windows installer. Settings → Update checks for the latest signed release, verifies the Ed25519 signature and installer SHA-256 and asks before installing. The installer replaces the previous executable in the same folder and restarts the app. Uninstall via Windows Settings → Apps.

Build with cargo build --locked --release and compile setup.iss using Inno Setup 6. Run cargo test --locked for tests. Release maintainers must sign the installer with the matching private key using node scripts/sign-update.mjs VERSION PATH_TO_INSTALLER PATH_TO_PRIVATE_KEY. Attach the generated doen444-update.bin alongside doen444-Setup.exe. Keep signing keys outside the repository. See [third-party components](THIRD_PARTY.md).
