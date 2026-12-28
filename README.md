# doen444

![doen444](logo.png)

Windows x64 download manager written in Rust. Paste whitespace-separated HTTP or HTTPS links, choose a local IP or Windows default, choose an existing folder and click Review downloads, inspect the destination, free space and reported sizes, then confirm. Up to four transfers run in parallel. Identical links in a batch are deduplicated. Existing names, same-name links and earlier downloads in the current session prompt for a choice. Choose Yes to keep both, No to skip, or Cancel to change the destination. Files are grouped by URL extension and existing files are preserved.

Requires Windows 10 or 11 with system curl and a local fixed drive supporting NTFS alternate data streams. Redirect targets must use HTTPS. Use trusted links and folders. The app does not execute downloads. It uses standard user permissions, native adapter enumeration, and a private stdin pipe to pass links to system curl. Downloads carry ZoneId=3. HTTP links require confirmation. Clear empties the link editor, Stop cancels pending and active transfers. Up to four links are reviewed concurrently. Click a file row to see its details and saved path. System folders, network shares, and reparse points are excluded. Uninstall through Settings → Apps → doen444.

The built-in checks inspect file signatures, the first 64 KiB for selected active content, and ZIP directory entries. Executable formats, suspicious files and size mismatches are blocked. These checks are heuristic and cannot guarantee file safety. Unknown sizes are marked explicitly. The app does not invoke an external antivirus.

Build with cargo build --release and compile setup.iss with Inno Setup 6. Run cargo test for the local transfer test.



See [third-party components](THIRD_PARTY.md) for license information.
