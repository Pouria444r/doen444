# doen444

![doen444](logo.png)

Windows x64 download manager written in Rust. Paste whitespace-separated HTTP or HTTPS links, choose a local IP or Windows default, choose an existing folder and click Download all. Up to four transfers run in parallel. Duplicate URLs are skipped. Files are grouped by URL extension and existing files are preserved.

Requires Windows 10 or 11 with system curl and Windows PowerShell. Direct connections bypass proxies. Redirect targets must use HTTPS. Use trusted links and folders. The app does not execute downloads. Uninstall through Settings → Apps → doen444.

Build with cargo build --release and compile setup.iss with Inno Setup 6. Run cargo test for the local transfer test.
