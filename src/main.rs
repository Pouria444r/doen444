#![windows_subsystem = "windows"]
mod dashboard;
mod index;
mod inspect;
mod network;
mod reserve;
mod review;
mod tray;
mod update_app;
use dashboard::{Progress, PREVIOUS};
use std::io::{Read, Write};
use std::os::windows::fs::MetadataExt;
use std::sync::Mutex;
static CANCEL: AtomicBool = AtomicBool::new(false);
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn valid_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
        && !host.contains('@')
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '\\')
        && url.len() <= 16384
}
fn safe_folder(path: &Path) -> bool {
    let Some(s) = path.to_str() else { return false };
    let bytes = s.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || s[2..].contains(':')
        || s.contains('/')
    {
        return false;
    }
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    let normalized = s.to_lowercase();
    if [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "APPDATA",
        "LOCALAPPDATA",
    ]
    .iter()
    .filter_map(std::env::var_os)
    .any(|p| Path::new(&normalized).starts_with(p.to_string_lossy().to_lowercase()))
    {
        return false;
    }
    if unsafe { GetDriveTypeW(wide(&s[..3]).as_ptr()) } != 3 {
        return false;
    }
    for part in path.ancestors() {
        if part
            .file_name()
            .is_some_and(|p| p.to_string_lossy().ends_with([' ', '.']))
        {
            return false;
        }
        let Ok(info) = fs::symlink_metadata(part) else {
            return false;
        };
        if !info.is_dir() || info.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

fn name(url: &str) -> String {
    let raw = url
        .split_once("://")
        .unwrap()
        .1
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .split_once('/')
        .map(|x| x.1)
        .unwrap_or("")
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("");
    let decoded = percent_encoding::percent_decode_str(raw).decode_utf8_lossy();
    let s: String = decoded
        .chars()
        .filter(|c| c.is_alphanumeric() || "-_. ()[]".contains(*c))
        .take(110)
        .collect();
    let s = s.trim_matches(['.', ' ']);
    let base = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "NUL" | "AUX")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit())
    {
        return format!("file_{s}");
    }
    if s.is_empty() {
        "download.bin".into()
    } else {
        s.into()
    }
}
fn category(n: &str) -> &'static str {
    match n
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "zip" | "7z" | "rar" | "gz" => "Archives",
        "mp4" | "mkv" | "avi" | "webm" | "mov" | "m4v" | "wmv" | "flv" | "ts" => "Video",
        "mp3" | "wav" | "flac" | "ogg" | "aac" | "m4a" => "Audio",
        "jpg" | "png" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "heic" | "tiff" => "Images",
        "pdf" | "docx" | "txt" | "xlsx" => "Documents",
        "exe" | "msi" => "Software",
        _ => "Other",
    }
}
fn download(
    url: String,
    dir: &Path,
    ip: Option<network::Adapter>,
    size: Option<u64>,
    progress: Option<&Progress>,
    keep_both: bool,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    if !valid_url(&url) || !safe_folder(dir) {
        return Err("Invalid URL or destination".into());
    }
    let n = name(&url);
    let folder = dir.join(category(&n));
    fs::create_dir_all(&folder)?;
    if !safe_folder(&folder) {
        return Err("Unsafe destination".into());
    }
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = folder.join(format!(
        ".doen444-{}-{}.part",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let f = fs::File::create_new(&tmp)?;
    let result = (|| -> std::io::Result<std::path::PathBuf> {
        let response = network::request(&url, ip, false).map_err(std::io::Error::other)?;
        if response.status() != 200 {
            return Err(std::io::Error::other(review::http_error(
                response.status().as_u16(),
            )));
        }
        if response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().starts_with("text/html"))
            && category(&n) != "Other"
        {
            return Err(std::io::Error::other(
                "The server returned a web page instead of the file",
            ));
        }
        let mut body = response.into_body().into_reader();
        let mut f = f;
        let mut bytes = 0u64;
        let mut buf = [0; 65536];
        if let Some(p) = progress {
            p.phase.store(1, Ordering::Relaxed);
        }
        loop {
            if CANCEL.load(Ordering::Acquire) {
                return Err(std::io::Error::other("Cancelled"));
            }
            let n = body.read(&mut buf)?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if size.is_some_and(|s| bytes > s) {
                return Err(std::io::Error::other("File exceeds reviewed size"));
            }
            f.write_all(&buf[..n])?;
            if let Some(p) = progress {
                p.bytes.store(bytes, Ordering::Relaxed);
            }
        }
        drop(f);
        if bytes == 0 {
            return Err(std::io::Error::other("Empty file"));
        }
        if size.is_some_and(|n| fs::metadata(&tmp).map(|m| m.len()).ok() != Some(n)) {
            return Err(std::io::Error::other("File size changed"));
        }
        if let Some(p) = progress {
            p.phase.store(2, Ordering::Relaxed);
        }
        inspect::inspect(&tmp, &n).map_err(std::io::Error::other)?;
        if CANCEL.load(Ordering::Acquire) {
            return Err(std::io::Error::other("Cancelled"));
        }
        let mut zone = tmp.as_os_str().to_os_string();
        zone.push(":Zone.Identifier");
        fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n")?;
        for i in 0..10000 {
            let dest = folder.join(if i == 0 {
                n.clone()
            } else {
                format!("{i}_{n}")
            });
            use std::os::windows::ffi::OsStrExt;
            let source: Vec<_> = tmp.as_os_str().encode_wide().chain([0]).collect();
            let target: Vec<_> = dest.as_os_str().encode_wide().chain([0]).collect();
            if unsafe { MoveFileW(source.as_ptr(), target.as_ptr()) } != 0 {
                return Ok(dest);
            }
            let e = std::io::Error::last_os_error();
            if !keep_both && e.kind() == std::io::ErrorKind::AlreadyExists {
                return Err(std::io::Error::other(
                    "File appeared during download. Review again to keep both.",
                ));
            }
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    Ok(result?)
}

fn resolve_conflicts(plan: &mut review::Plan, ask: impl Fn(&str) -> i32) -> bool {
    let mut accepted = Vec::new();
    let mut paths = std::collections::HashSet::new();
    for mut job in std::mem::take(&mut plan.jobs) {
        let file = name(&job.url);
        let path = plan.dir.join(category(&file)).join(&file);
        if job.keep_both {
            paths.insert(path.to_string_lossy().to_lowercase());
            accepted.push(job);
            continue;
        }
        let existing = match fs::symlink_metadata(&path) {
            Ok(info) => Some(format!(
                "A file already exists at {} ({}).",
                path.display(),
                review::size_label(info.len())
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => {
                ask("Cannot check this destination. Choose another folder.");
                return false;
            }
        };
        let key = path.to_string_lossy().to_lowercase();
        let same = PREVIOUS
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.state == 2 && r.url == job.url);
        let warning = existing
            .or_else(|| {
                index::candidate(&file).map(|p| {
                    format!(
                        "A file with this name was found at {}. Content may differ.",
                        p.display()
                    )
                })
            })
            .or_else(|| {
                paths
                    .contains(&key)
                    .then(|| format!("Another link in this batch uses the name {file}."))
            })
            .or_else(|| {
                same.then(|| format!("This link was downloaded earlier in this session: {file}."))
            });
        if let Some(reason) = warning {
            let prompt=format!("{reason}\n\nYes — download and keep both copies.\nNo — skip this file.\nCancel — return to links and choose another folder.");
            match ask(&prompt) {
                6 => job.keep_both = true,
                7 => continue,
                _ => return false,
            }
        }
        paths.insert(key);
        accepted.push(job);
    }
    plan.jobs = accepted;
    !plan.jobs.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn url_and_path_guards() {
        for value in [
            "file:///C:/test",
            "ftp://server/test",
            "https://user:pass@example.org",
            "https://site/\"",
            "https://site/\nnext",
            "https://site/\\file",
        ] {
            assert!(!valid_url(value));
        }
        assert!(!safe_folder(Path::new(r"\\server\share")));
        assert!(!safe_folder(Path::new(
            &std::env::var_os("SystemRoot").unwrap()
        )));
        assert_eq!(name("https://site/CON.pdf"), "file_CON.pdf");
        assert_eq!(name("https://site/Film%20One.mp4"), "Film One.mp4");
    }
    #[test]
    fn close_keeps_pending_work_and_results() {
        let ctx = egui::Context::default();
        let mut app = App::new();
        app.busy = true;
        app.active = 1;
        app.rows.push(Row::from_job(&review::Job {
            url: "https://example.org/a.pdf".into(),
            size: Some(1024),
            keep_both: false,
        }));
        app.rows[0].state = 1;
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let mut out = ctx.run_ui(input, |ui| app.background(ui.ctx()));
        out.textures_delta.clear();
        let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.contains(&egui::ViewportCommand::CancelClose));
        assert!(app.busy);
        app.tx
            .send(Event::Result(0, Ok(PathBuf::from("a.pdf"))))
            .unwrap();
        app.tx.send(Event::Finished).unwrap();
        app.poll(&ctx);
        assert_eq!(app.rows[0].state, 2);
        assert!(!app.busy);
    }
    #[test]
    fn mixed_review_skips_existing_and_reports_404() {
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("quick-check-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let folder = dir.join("Images");
        fs::create_dir(&folder).unwrap();
        let existing = folder.join("already.jpg");
        fs::write(&existing, b"previous").unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut client, _) = listener.accept().unwrap();
                let mut buf = [0; 1024];
                let n = client.read(&mut buf).unwrap();
                let text = String::from_utf8_lossy(&buf[..n]);
                assert!(text.starts_with("HEAD "));
                assert!(!text.contains("already.jpg"));
                let status = if text.contains("missing.jpg") {
                    "404 Not Found"
                } else {
                    "200 OK"
                };
                write!(
                    client,
                    "HTTP/1.1 {status}\r\nContent-Length: 42\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            }
        });
        let urls = ["already.jpg", "missing.jpg", "ready.jpg"]
            .map(|file| format!("http://{address}/{file}"))
            .to_vec();
        let results = Mutex::new(vec![None; 3]);
        let mut plan = review::review(urls.clone(), dir.clone(), None, |i, result| {
            results.lock().unwrap()[i] = Some(result)
        })
        .unwrap();
        server.join().unwrap();
        let outcomes = results.into_inner().unwrap();
        assert_eq!(outcomes[0], Some(Ok(review::Check::Existing)));
        assert!(outcomes[1]
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap_err()
            .contains("404"));
        assert!(matches!(
            outcomes[2],
            Some(Ok(review::Check::Ready {
                size: Some(42),
                code: 200,
                ..
            }))
        ));
        let mut app = App::new();
        app.rows = plan.jobs.iter().map(Row::from_job).collect();
        app.rows[0].state = 5;
        app.selected_jobs(&mut plan);
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(plan.jobs[0].url, urls[2]);
        assert_eq!(fs::read(&existing).unwrap(), b"previous");
        fs::remove_file(existing).unwrap();
        fs::remove_dir(folder).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn review_and_block() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("review-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let server = std::thread::spawn(move || {
            for (method, body) in [("HEAD", ""), ("GET", "MZhidden"), ("GET", "1234567")] {
                let mut socket = listener.accept().unwrap().0;
                let mut request = [0; 1024];
                let count = socket.read(&mut request).unwrap();
                assert!(request[..count].starts_with(method.as_bytes()));
                let len = if body.is_empty() { 8 } else { body.len() };
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}"
                )
                .unwrap();
            }
        });
        let url = format!("http://{addr}/photo.jpg?secret=value");
        let plan = review::review(vec![url.clone()], dir.clone(), None, |_, _| {}).unwrap();
        assert_eq!(plan.jobs[0].size, Some(8));
        assert!(!plan.report.contains("secret"));
        assert!(!dir.join("Images").exists());
        for expected in ["Executable content", "File size changed"] {
            let error = download(url.clone(), &dir, None, Some(8), None, false).unwrap_err();
            assert_eq!(error.to_string(), expected);
            assert_eq!(fs::read_dir(dir.join("Images")).unwrap().count(), 0);
        }
        server.join().unwrap();
        fs::remove_dir(dir.join("Images")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn duplicate_choices() {
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("conflict-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let folder = dir.join("Documents");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("file.pdf");
        fs::write(&path, "original").unwrap();
        for answer in [6, 7, 2] {
            let mut plan = review::Plan {
                jobs: vec![review::Job {
                    url: "https://example.org/file.pdf".into(),
                    size: Some(8),
                    keep_both: false,
                }],
                dir: dir.clone(),
                ip: None,
                report: String::new(),
                free: u64::MAX,
            };
            assert_eq!(
                resolve_conflicts(&mut plan, |prompt| {
                    assert!(prompt.contains("file.pdf"));
                    answer
                }),
                answer == 6
            );
            assert_eq!(
                plan.jobs.first().map(|j| j.keep_both),
                if answer == 6 { Some(true) } else { None }
            );
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        fs::remove_file(path).unwrap();
        fs::remove_dir(folder).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn batch() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("doen-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let server = std::thread::spawn(move || {
            use std::io::{Read, Write};
            for _ in 0..3 {
                let mut s = listener.accept().unwrap().0;
                let mut buf = [0; 1024];
                s.read(&mut buf).unwrap();
                s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\n%PDF-1.7",
                )
                .unwrap();
            }
        });
        std::thread::scope(|scope| {
            for i in 0..2 {
                let dir = &dir;
                std::thread::Builder::new()
                    .name(i.to_string())
                    .spawn_scoped(scope, move || {
                        download(
                            format!("http://{addr}/file.pdf?i={i}"),
                            dir,
                            None,
                            Some(8),
                            None,
                            true,
                        )
                        .unwrap()
                    })
                    .unwrap();
            }
        });
        let result = download(
            format!("http://{addr}/file.pdf"),
            &dir,
            None,
            Some(8),
            None,
            false,
        );
        assert!(result.is_err());
        assert_eq!(fs::read_dir(dir.join("Documents")).unwrap().count(), 2);
        server.join().unwrap();
        for name in ["file.pdf", "1_file.pdf"] {
            let path = dir.join("Documents").join(name);
            assert_eq!(fs::read(&path).unwrap(), b"%PDF-1.7");
            let mut zone = path.as_os_str().to_os_string();
            zone.push(":Zone.Identifier");
            assert!(fs::read_to_string(zone).unwrap().contains("ZoneId=3"));
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir.join("Documents")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
use dashboard::Row;
use eframe::egui;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::Duration;
#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(h: isize, t: *const u16, c: *const u16, f: u32) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn IsUserAnAdmin() -> i32;
    fn SHBrowseForFolderW(p: *mut usize) -> isize;
    fn SHGetPathFromIDListW(p: isize, s: *mut u16) -> i32;
}
#[link(name = "ole32")]
extern "system" {
    fn CoTaskMemFree(p: isize);
    fn CoInitialize(p: isize) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn SetDefaultDllDirectories(flags: u32) -> i32;
}
fn ask(title: &str, text: &str, flags: u32) -> i32 {
    unsafe {
        MessageBoxW(
            0,
            wide(text).as_ptr(),
            wide(title).as_ptr(),
            flags | 0x40000,
        )
    }
}
fn browse(path: &mut String) {
    let mut buffer = [0u16; 260];
    let mut label = [0u16; 260];
    let title = wide("Select a local folder");
    let mut info = [
        0,
        0,
        label.as_mut_ptr() as usize,
        title.as_ptr() as usize,
        0x41,
        0,
        0,
        0,
    ];
    unsafe {
        let item = SHBrowseForFolderW(info.as_mut_ptr());
        if item != 0 {
            if SHGetPathFromIDListW(item, buffer.as_mut_ptr()) != 0 {
                *path = String::from_utf16_lossy(
                    &buffer[..buffer.iter().position(|v| *v == 0).unwrap_or(260)],
                );
            }
            CoTaskMemFree(item);
        }
    }
}
fn links(input: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    input
        .split_whitespace()
        .filter(|s| valid_url(s) && seen.insert(*s))
        .map(str::to_owned)
        .collect()
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Add,
    Queue,
    Settings,
}
enum Event {
    Review(Result<review::Plan, String>),
    Checked(usize, Result<review::Check, String>),
    Rechecked(usize, Result<review::Check, String>),
    Result(usize, Result<PathBuf, String>),
    Finished,
    Scan(String),
    Update(Result<Option<PathBuf>, String>),
}
struct App {
    page: Page,
    details: Option<usize>,
    tray: Option<tray::Tray>,
    hidden: bool,
    exiting: bool,
    active_count: usize,
    input: String,
    dir: String,
    scan_dir: String,
    networks: Vec<(String, network::Adapter)>,
    selected: Option<network::Adapter>,
    missing: bool,
    direct: bool,
    reserve: bool,
    lease: Option<reserve::Reservation>,
    workers: usize,
    category: usize,
    filter: usize,
    status: String,
    report: String,
    busy: bool,
    plan: Option<review::Plan>,
    rows: Vec<Row>,
    active: usize,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
}
impl App {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let dir = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
            .join("Downloads")
            .to_string_lossy()
            .to_string();
        Self {
            page: Page::Add,
            details: None,
            tray: None,
            hidden: false,
            exiting: false,
            active_count: 0,
            input: String::new(),
            dir: dir.clone(),
            scan_dir: dir,
            networks: network::connections(),
            selected: None,
            missing: false,
            direct: false,
            reserve: false,
            lease: None,
            workers: 4,
            category: 0,
            filter: 0,
            status: "Paste one or more download links".into(),
            report: String::new(),
            busy: false,
            plan: None,
            rows: Vec::new(),
            active: 0,
            tx,
            rx,
        }
    }
    fn refresh(&mut self) {
        self.networks = network::connections();
        if self
            .selected
            .is_some_and(|adapter| !self.networks.iter().any(|(_, a)| *a == adapter))
        {
            self.missing = true;
            self.status = "Network disconnected. Choose a connection.".into();
        }
    }
    fn network(&mut self) -> Result<Option<network::Adapter>, String> {
        if self.missing {
            return Err("Select a connected adapter".into());
        }
        if (self.direct || self.reserve) && !self.selected.is_some_and(|a| a.physical) {
            return Err("Select a physical Wi-Fi or Ethernet adapter first".into());
        }
        let mut selected = self.selected;
        if let Some(adapter) = &mut selected {
            adapter.direct = self.direct;
            adapter.validate().map_err(|e| e.to_string())?;
        }
        Ok(selected)
    }
    fn begin(&mut self, status: &str) {
        CANCEL.store(false, Ordering::Release);
        self.busy = true;
        self.status = status.into();
    }
    fn finish(&mut self, status: String) {
        self.busy = false;
        self.lease = None;
        self.reserve = false;
        self.status = status;
    }
    fn paste_and_check(&mut self) {
        let Ok(text) = clipboard_win::get_clipboard_string() else {
            self.status = "Clipboard is unavailable. Paste a link manually.".into();
            return;
        };
        let urls = links(&text);
        if urls.is_empty() {
            self.status = "Copy an HTTP or HTTPS link first.".into();
            return;
        }
        if self.page != Page::Add {
            self.input.clear();
        }
        if !self.input.is_empty() {
            self.input.push('\n');
        }
        self.input.push_str(&urls.join("\n"));
        self.start();
    }
    fn start(&mut self) {
        let dir = PathBuf::from(&self.dir);
        let jobs = links(&self.input);
        if jobs.is_empty() {
            self.status = "Enter an HTTP or HTTPS link".into();
            return;
        }
        if !safe_folder(&dir) {
            self.status = "Choose an existing local folder using Browse".into();
            return;
        }
        let ip = match self.network() {
            Ok(v) => v,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        if self.reserve {
            if ask("Reserve network","Block other apps on this adapter until the batch ends? Their connections may be interrupted.",0x124)!=6{return;}
            match reserve::Reservation::begin(ip.unwrap()) {
                Ok(lease) => self.lease = Some(lease),
                Err(e) => {
                    self.status = e;
                    return;
                }
            }
        }
        self.details = None;
        self.begin("Checking links, destination and free space…");
        *PREVIOUS.lock().unwrap() = std::mem::take(&mut self.rows);
        self.rows = jobs
            .iter()
            .map(|url| {
                let mut row = Row::from_job(&review::Job {
                    url: url.clone(),
                    size: None,
                    keep_both: false,
                });
                row.state = 4;
                row
            })
            .collect();
        self.page = Page::Queue;
        self.category = 0;
        self.filter = 0;
        self.report.clear();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = review::review(jobs, dir, ip, |i, result| {
                let _ = tx.send(Event::Checked(i, result));
            });
            let _ = tx.send(Event::Review(result));
        });
    }
    fn stop(&mut self) {
        if self.plan.is_some() && self.rows.iter().any(|r| r.state == 4) {
            self.status = "Wait for the link check to finish".into();
            return;
        }
        self.details = None;
        if self.plan.take().is_some() {
            self.rows = std::mem::take(&mut *PREVIOUS.lock().unwrap());
            self.page = Page::Add;
            self.finish("Review cancelled".into());
        } else {
            CANCEL.store(true, Ordering::Release);
            self.status = "Stopping…".into();
        }
    }
    fn selected_jobs(&self, plan: &mut review::Plan) {
        let selected = self
            .rows
            .iter()
            .filter(|r| matches!(r.state, 0 | 6))
            .map(|r| (r.url.as_str(), r.state == 6))
            .collect::<std::collections::HashMap<_, _>>();
        plan.jobs.retain_mut(|job| {
            let Some(again) = selected.get(job.url.as_str()) else {
                return false;
            };
            job.keep_both = *again;
            true
        });
    }
    fn launch(&mut self) {
        self.details = None;
        let Some(mut plan) = self.plan.take() else {
            return;
        };
        self.selected_jobs(&mut plan);
        if !resolve_conflicts(&mut plan, |prompt| ask("Possible duplicate", prompt, 0x133)) {
            self.plan = Some(plan);
            self.stop();
            return;
        }
        let total = plan
            .jobs
            .iter()
            .filter_map(|j| j.size)
            .fold(0u64, u64::saturating_add);
        if total > plan.free {
            self.plan = Some(plan);
            self.stop();
            self.status = "Not enough disk space".into();
            return;
        }
        let unknown = plan.jobs.iter().filter(|j| j.size.is_none()).count();
        let http = plan
            .jobs
            .iter()
            .filter(|j| j.url.starts_with("http://"))
            .count();
        let prompt = format!(
            "Download {} files to {}?\n\nUnknown sizes: {unknown}\nUnencrypted links: {http}",
            plan.jobs.len(),
            plan.dir.display()
        );
        if ask("Confirm downloads", &prompt, 0x124) != 6 {
            self.plan = Some(plan);
            self.stop();
            return;
        }
        let mut checked = std::mem::take(&mut self.rows);
        let mut metadata = std::collections::HashMap::new();
        for row in &mut checked {
            metadata.insert(row.url.clone(), row.response.take());
        }
        let failed = checked
            .into_iter()
            .filter(|r| matches!(r.state, 3 | 5 | 7))
            .collect::<Vec<_>>();
        self.rows = plan
            .jobs
            .iter()
            .map(|job| {
                let mut row = Row::from_job(job);
                row.response = metadata.remove(&job.url).flatten();
                row
            })
            .collect();
        self.input.clear();
        let queue = plan
            .jobs
            .into_iter()
            .enumerate()
            .map(|(i, job)| {
                self.rows[i].state = 1;
                (i, job, self.rows[i].progress.clone())
            })
            .collect::<Vec<_>>();
        self.active = queue.len();
        self.rows.extend(failed);
        self.rows.append(&mut PREVIOUS.lock().unwrap());
        self.filter = 0;
        self.category = 0;
        self.status = "Downloading…".into();
        let queue = Arc::new(Mutex::new(queue.into_iter()));
        let tx = self.tx.clone();
        let count = self.workers.min(self.active);
        std::thread::spawn(move || {
            std::thread::scope(|scope| {
                for _ in 0..count {
                    scope.spawn(|| {
                        while !CANCEL.load(Ordering::Acquire) {
                            let Some((i, job, p)) = queue.lock().unwrap().next() else {
                                break;
                            };
                            let result = download(
                                job.url,
                                &plan.dir,
                                plan.ip,
                                job.size,
                                Some(&p),
                                job.keep_both,
                            )
                            .map_err(|e| e.to_string());
                            let _ = tx.send(Event::Result(i, result));
                        }
                    });
                }
            });
            let _ = tx.send(Event::Finished);
        });
    }
    fn exit(&mut self, ctx: &egui::Context) {
        if self.busy
            && ask(
                "Exit doen444",
                "Stop the current operation and exit? Unfinished downloads will be cancelled.",
                0x124,
            ) != 6
        {
            return;
        }
        self.exiting = true;
        CANCEL.store(true, Ordering::Release);
        if self.plan.is_some() {
            self.plan = None;
            self.finish("Review cancelled".into());
        }
        if !self.busy {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    fn background(&mut self, ctx: &egui::Context) {
        use egui::ViewportCommand as Command;
        if self.exiting {
            return;
        }
        if let Some(action) = self.tray.as_ref().and_then(tray::Tray::next) {
            match action {
                tray::Action::Open => {
                    self.hidden = false;
                    ctx.send_viewport_cmd(Command::Visible(true));
                    ctx.send_viewport_cmd(Command::Minimized(false));
                    ctx.send_viewport_cmd(Command::Focus);
                }
                tray::Action::Exit => {
                    self.exit(ctx);
                }
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.exiting {
            ctx.send_viewport_cmd(Command::CancelClose);
            if self.tray.as_ref().is_some_and(tray::Tray::available) {
                ctx.send_viewport_cmd(Command::Visible(false));
                self.hidden = true;
            } else {
                ctx.send_viewport_cmd(Command::Minimized(true));
                self.status = "Minimized to the taskbar. Use Settings to exit.".into();
            }
        }
        let count = self.rows.iter().filter(|row| row.state == 1).count();
        if self.active_count != count {
            self.active_count = count;
            if let Some(tray) = self.tray.as_mut() {
                tray.update(count);
            }
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Rechecked(i, result) => {
                    let Some(row) = self.rows.get_mut(i) else {
                        continue;
                    };
                    match result {
                        Ok(review::Check::Ready {
                            size,
                            source,
                            code,
                            mime,
                        }) => {
                            row.response = Some(format!(
                                "HTTP {code}  ·  {source}  ·  {}",
                                if mime.is_empty() {
                                    "Unknown type"
                                } else {
                                    &mime
                                }
                            ));
                            row.size = size;
                            let Some(job) = self
                                .plan
                                .as_mut()
                                .and_then(|p| p.jobs.iter_mut().find(|j| j.url == row.url))
                            else {
                                continue;
                            };
                            job.size = size;
                            if let Some(target) = row.http_target.take() {
                                job.url = target;
                                row.url = job.url.clone();
                                row.name = name(&row.url);
                                row.state = if review::existing(Path::new(&self.dir), &row.name) {
                                    5
                                } else {
                                    0
                                };
                                row.detail = format!(
                                    "HTTP · {} · Unencrypted connection approved",
                                    dashboard::host(&row.url)
                                );
                                self.details = None;
                            } else {
                                row.state = 6;
                                row.detail = "A new copy will be saved.".into();
                            }
                        }
                        Ok(review::Check::HttpRedirect { target, code }) => {
                            row.redirect(target, code)
                        }
                        Ok(review::Check::Existing) => row.state = 5,
                        Err(error) => {
                            row.state = 3;
                            row.detail = error;
                        }
                    }
                }
                Event::Checked(i, result) => {
                    let row = &mut self.rows[i];
                    match result {
                        Ok(review::Check::HttpRedirect { target, code }) => {
                            row.redirect(target, code)
                        }
                        Ok(review::Check::Existing) => {
                            row.state = 5;
                            row.detail = "Same name found. Skipped by default.".into();
                        }
                        Ok(review::Check::Ready {
                            size,
                            source,
                            code,
                            mime,
                        }) => {
                            row.response = Some(format!(
                                "HTTP {code}  ·  {source}  ·  {}",
                                if mime.is_empty() {
                                    "Unknown type"
                                } else {
                                    &mime
                                }
                            ));
                            row.size = size;
                            row.state = 0;
                            if PREVIOUS
                                .lock()
                                .unwrap()
                                .iter()
                                .any(|r| r.state == 2 && r.url == row.url)
                            {
                                row.state = 5;
                                row.detail = "Already downloaded. Skipped by default.".into();
                            }
                        }
                        Err(error) => {
                            row.detail = error;
                            row.state = 3;
                        }
                    }
                }
                Event::Review(Ok(plan)) if !CANCEL.load(Ordering::Acquire) => {
                    self.report = plan.report.clone();
                    if plan.jobs.is_empty() {
                        self.rows.append(&mut PREVIOUS.lock().unwrap());
                        self.finish("No available files. See the reason on each row.".into());
                    } else {
                        self.status = "Review the results and confirm available files.".into();
                        self.plan = Some(plan);
                    }
                }
                Event::Review(result) => {
                    self.rows = std::mem::take(&mut *PREVIOUS.lock().unwrap());
                    self.page = Page::Add;
                    self.finish(result.err().unwrap_or_else(|| "Review cancelled".into()));
                }
                Event::Result(i, result) => {
                    let row = &mut self.rows[i];
                    match result {
                        Ok(path) => {
                            row.name = path.file_name().unwrap().to_string_lossy().into_owned();
                            row.path = path;
                            row.state = 2;
                        }
                        Err(e) => {
                            row.detail = e;
                            row.state = 3;
                        }
                    }
                }
                Event::Finished => {
                    let mut saved = 0;
                    for row in &mut self.rows[..self.active] {
                        if row.state == 1 {
                            row.state = 3;
                            row.detail = "Stopped".into();
                        }
                        if row.state == 2 {
                            saved += 1;
                        }
                    }
                    let failed = self.active - saved;
                    self.finish(format!("{saved} saved   ·   {failed} blocked or stopped"));
                    if failed > 0 && !self.hidden && !CANCEL.load(Ordering::Acquire) {
                        ask(
                            "Download warning",
                            "Some files were blocked or failed. Select their rows for details.",
                            0x30,
                        );
                    }
                }
                Event::Scan(result) => {
                    self.finish(result.lines().next().unwrap_or("Scan finished").into());
                    self.report = result;
                }
                Event::Update(result) => {
                    self.finish("Update checked".into());
                    match result {
                        Ok(None) => self.status = "You have the latest version".into(),
                        Err(e) => self.status = e,
                        Ok(Some(path)) => {
                            if !CANCEL.load(Ordering::Acquire)
                                && ask(
                                    "Update doen444",
                                    "Install the verified update? The app will close and restart.",
                                    0x124,
                                ) == 6
                            {
                                if std::process::Command::new(&path)
                                    .args(["/SILENT", "/NORESTART", "/UPDATE"])
                                    .spawn()
                                    .is_ok()
                                {
                                    self.exiting = true;
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    return;
                                }
                                self.status = "Cannot launch installer".into();
                            } else {
                                self.status = "Update cancelled".into();
                            }
                            let _ = fs::remove_file(path);
                        }
                    }
                }
            }
        }
        if self.exiting && !self.busy {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.busy && (self.plan.is_none() || self.rows.iter().any(|r| r.state == 4)) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}
fn main() {
    unsafe {
        SetDefaultDllDirectories(0x800);
        CoInitialize(0);
        if IsUserAnAdmin() != 0 {
            ask("doen444", "Please use a standard Windows account.", 0x10);
            return;
        }
    }
    if tray::reopen() {
        return;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../logo.png"))
                    .unwrap_or_default(),
            )
            .with_inner_size([940., 635.])
            .with_min_inner_size([660., 460.]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "doen444",
        options,
        Box::new(|cc| {
            dashboard::theme(&cc.egui_ctx);
            let mut app = App::new();
            app.tray = tray::Tray::new(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    ) {
        ask("doen444", &format!("Cannot start the interface. {e}"), 0x10);
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn GetDriveTypeW(p: *const u16) -> u32;
    fn MoveFileW(a: *const u16, b: *const u16) -> i32;
}
