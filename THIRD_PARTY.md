# Third-party components

doen444 uses egui and eframe for the interface, ureq and native-tls for HTTP and Windows TLS, socket2 and windows-sys for network bindings, sha2 for file fingerprints and ed25519-dalek for update verification. The exact dependency versions are listed in Cargo.lock. The interface and application code are independent of Free Download Manager.

The installer is built with Inno Setup by Jordan Russell and Martijn Laan. Its licensing terms are available at https://jrsoftware.org/files/is/license.txt.
