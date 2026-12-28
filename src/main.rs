#![windows_subsystem = "windows"]
mod glass;
mod inspect;
mod network;
mod review;
use std::io::Write;
use std::os::windows::{fs::MetadataExt, process::CommandExt};
use std::process::Stdio;
use std::sync::Mutex;
static PLAN: Mutex<Option<Result<review::Plan, String>>> = Mutex::new(None);
static RESULTS: Mutex<Vec<(bool, String)>> = Mutex::new(Vec::new());
static CANCEL: AtomicBool = AtomicBool::new(false);
static mut TOTAL: usize = 0;
static mut FINISHED: usize = 0;
static mut FAILED: usize = 0;
static mut STATUS: H = 0;
static mut PROGRESS: H = 0;
static mut STOP: H = 0;
static mut COUNT: H = 0;
static mut ACCENT: H = 0;

static mut HEADER: H = 0;
static mut TITLE: H = 0;
static mut ICON: H = 0;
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
    net::IpAddr,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
static BUSY: AtomicBool = AtomicBool::new(false);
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
    let s: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric() || "-_.".contains(*c))
        .take(110)
        .collect();
    let s = s.trim_matches('.');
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
        "mp4" | "mkv" | "avi" | "webm" => "Video",
        "mp3" | "wav" | "flac" => "Audio",
        "jpg" | "png" | "jpeg" | "gif" | "webp" => "Images",
        "pdf" | "docx" | "txt" | "xlsx" => "Documents",
        "exe" | "msi" => "Software",
        _ => "Other",
    }
}
fn transfer(ip: Option<IpAddr>) -> std::process::Command {
    let mut cmd = std::process::Command::new(system("curl.exe"));
    cmd.env_remove("SSLKEYLOGFILE")
        .env_remove("CURL_CA_BUNDLE")
        .env_remove("SSL_CERT_FILE")
        .env_remove("SSL_CERT_DIR")
        .current_dir(system(""));
    cmd.creation_flags(0x08000000).args([
        "-q",
        "--globoff",
        "--silent",
        "--show-error",
        "--proto",
        "=http,https",
        "--proto-redir",
        "=https",
        "--location",
        "--max-redirs",
        "5",
        "--connect-timeout",
        "20",
        "--max-time",
        "86400",
        "--config",
        "-",
    ]);
    if let Some(ip) = ip {
        cmd.args(["--interface", &ip.to_string()]);
    }
    cmd
}
fn download(
    url: String,
    dir: &Path,
    ip: Option<IpAddr>,
    size: Option<u64>,
) -> Result<(), Box<dyn std::error::Error>> {
    if !valid_url(&url) || !safe_folder(dir) {
        return Err("Invalid URL or destination".into());
    }
    let n = name(&url);
    let folder = dir.join(category(&n));
    fs::create_dir_all(&folder)?;
    if !safe_folder(&folder) {
        return Err("Unsafe destination".into());
    }
    let mut cmd = transfer(ip);
    cmd.arg("--fail");
    if let Some(n) = size {
        cmd.args(["--max-filesize", &n.to_string()]);
    }
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = folder.join(format!(
        ".doen444-{}-{}.part",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let f = fs::File::create_new(&tmp)?;
    let result = (|| -> std::io::Result<()> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(f.try_clone()?)
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let sent = write!(child.stdin.take().unwrap(), "url = \"{}\"\n", url);
        let status = loop {
            if CANCEL.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::other("Cancelled"));
            }
            if let Some(status) = child.try_wait()? {
                break status;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        };
        sent?;
        drop(f);
        if status.code() == Some(63) {
            return Err(std::io::Error::other("File exceeds reviewed size"));
        }
        if !status.success() {
            return Err(std::io::Error::other("Transfer failed"));
        }
        if size.is_some_and(|n| fs::metadata(&tmp).map(|m| m.len()).ok() != Some(n)) {
            return Err(std::io::Error::other("File size changed"));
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
                return Ok(());
            }
            let e = std::io::Error::last_os_error();
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result?;
    Ok(())
}

fn system(exe: &str) -> std::path::PathBuf {
    Path::new(&std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join(exe)
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
type H = isize;
#[repr(C)]
struct Class {
    style: u32,
    proc: unsafe extern "system" fn(H, u32, usize, H) -> H,
    extra: [i32; 2],
    instance: H,
    icon: H,
    cursor: H,
    brush: H,
    menu: H,
    name: *const u16,
}
#[link(name = "user32")]
extern "system" {
    fn DrawIconEx(
        dc: H,
        x: i32,
        y: i32,
        icon: H,
        w: i32,
        h: i32,
        step: u32,
        brush: H,
        flags: u32,
    ) -> i32;
    fn MessageBoxW(h: H, t: *const u16, c: *const u16, f: u32) -> i32;

    fn DrawTextW(h: H, s: *const u16, n: i32, r: *mut Rect, f: u32) -> i32;
    fn DrawFocusRect(h: H, r: *const Rect) -> i32;

    fn RegisterClassW(c: &Class) -> u16;
    fn CreateWindowExW(
        e: u32,
        c: *const u16,
        t: *const u16,
        s: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        p: H,
        m: H,
        i: H,
        d: H,
    ) -> H;
    fn DefWindowProcW(h: H, m: u32, w: usize, l: H) -> H;
    fn GetMessageW(msg: *mut usize, h: H, a: u32, b: u32) -> i32;
    fn TranslateMessage(msg: *mut usize) -> i32;
    fn DispatchMessageW(msg: *mut usize) -> H;
    fn PostQuitMessage(n: i32);
    fn SendMessageW(h: H, m: u32, w: usize, l: H) -> H;
    fn GetWindowTextW(h: H, s: *mut u16, n: i32) -> i32;
    fn GetWindowTextLengthW(h: H) -> i32;
    fn SetWindowTextW(h: H, s: *const u16) -> i32;
    fn LoadCursorW(h: H, n: H) -> H;

    fn CreateIconFromResourceEx(p: *const u8, n: u32, k: i32, v: u32, w: i32, h: i32, f: u32) -> H;
    fn EnableWindow(h: H, b: i32) -> i32;
    fn PostMessageW(h: H, m: u32, w: usize, l: H) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn SetDefaultDllDirectories(flags: u32) -> i32;
    fn GetDriveTypeW(p: *const u16) -> u32;
    fn MoveFileW(a: *const u16, b: *const u16) -> i32;
    fn GetModuleHandleW(p: H) -> H;
}
#[link(name = "gdi32")]
extern "system" {
    fn GetStockObject(i: i32) -> H;
    fn SelectObject(h: H, o: H) -> H;
    fn CreateSolidBrush(c: u32) -> H;
    fn CreateFontW(
        h: i32,
        w: i32,
        a: i32,
        b: i32,
        weight: i32,
        i: u32,
        u: u32,
        s: u32,
        c: u32,
        o: u32,
        k: u32,
        q: u32,
        p: u32,
        n: *const u16,
    ) -> H;
    fn SetTextColor(h: H, c: u32) -> u32;
    fn SetBkMode(h: H, m: i32) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn IsUserAnAdmin() -> i32;
    fn SHBrowseForFolderW(p: *mut usize) -> H;
    fn SHGetPathFromIDListW(p: H, s: *mut u16) -> i32;
}
#[link(name = "ole32")]
extern "system" {
    fn CoInitialize(p: H) -> H;
    fn CoTaskMemFree(p: H);
}
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
struct DrawItem {
    kind: u32,
    id: u32,
    item: u32,
    action: u32,
    state: u32,
    window: H,
    dc: H,
    rect: Rect,
    data: usize,
}
#[link(name = "comctl32")]
extern "system" {
    fn InitCommonControls();
}
static mut LINKS: H = 0;
static mut DIR: H = 0;
static mut NET: H = 0;
static mut LOG: H = 0;
static mut START: H = 0;
static mut BG: H = 0;
static mut FONT: H = 0;
static IPS: std::sync::Mutex<Vec<IpAddr>> = std::sync::Mutex::new(Vec::new());
unsafe fn control(
    parent: H,
    class: &str,
    label: &str,
    id: H,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    style: u32,
) -> H {
    let handle = CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(label).as_ptr(),
        0x50000000 | style,
        x,
        y,
        w,
        h,
        parent,
        id,
        0,
        0,
    );
    SendMessageW(handle, 48, FONT as usize, 1);
    handle
}
unsafe fn read(h: H) -> String {
    let mut v = vec![0; GetWindowTextLengthW(h) as usize + 1];
    let n = GetWindowTextW(h, v.as_mut_ptr(), v.len() as i32);
    String::from_utf16_lossy(&v[..n as usize])
}
unsafe fn set(h: H, s: &str) {
    SetWindowTextW(h, wide(s).as_ptr());
}
unsafe fn refresh() {
    SendMessageW(NET, 0x14b, 0, 0);
    IPS.lock().unwrap().clear();
    let add = |s: &str| {
        SendMessageW(NET, 0x143, 0, wide(s).as_ptr() as H);
    };
    add("Automatic • Windows default");
    for (label, ip) in network::connections() {
        IPS.lock().unwrap().push(ip);
        add(&format!("{label}   •   {ip}"));
    }
    SendMessageW(NET, 0x14e, 0, 0);
}
unsafe fn start(h: H) {
    let dir = std::path::PathBuf::from(read(DIR));
    let jobs = links();
    if jobs.is_empty() || !safe_folder(&dir) {
        set(
            STATUS,
            "Check your links and choose a local folder without shortcuts.",
        );
        return;
    }
    let idx = SendMessageW(NET, 0x147, 0, 0);
    let ip = if idx > 0 {
        IPS.lock().unwrap().get((idx - 1) as usize).copied()
    } else {
        None
    };
    if idx < 0 || (idx > 0 && ip.is_none()) {
        set(STATUS, "Select a network connection.");
        return;
    }
    BUSY.store(true, Ordering::SeqCst);
    CANCEL.store(false, Ordering::Release);
    EnableWindow(START, 0);
    EnableWindow(STOP, 1);
    EnableWindow(LINKS, 0);
    EnableWindow(DIR, 0);
    EnableWindow(NET, 0);
    set(LOG, "");
    set(STATUS, "Checking links, destination and file sizes…");
    SendMessageW(PROGRESS, 0x402, 0, 0);
    if std::thread::Builder::new()
        .spawn(move || {
            let result = review::review(jobs, dir, ip);
            *PLAN.lock().unwrap() = Some(result);
            PostMessageW(h, 0x8003, 0, 0);
        })
        .is_err()
    {
        reset("Could not start review");
    }
}
unsafe fn reset(status: &str) {
    BUSY.store(false, Ordering::Release);
    EnableWindow(START, 1);
    EnableWindow(STOP, 0);
    EnableWindow(LINKS, 1);
    EnableWindow(DIR, 1);
    EnableWindow(NET, 1);
    set(START, "Review downloads");
    set(STATUS, status);
}
unsafe fn launch(h: H, plan: review::Plan) {
    let review::Plan { jobs, dir, ip, .. } = plan;
    set(START, "Downloading…");
    EnableWindow(START, 0);
    CANCEL.store(false, Ordering::Release);
    TOTAL = jobs.len();
    FINISHED = 0;
    FAILED = 0;
    SendMessageW(PROGRESS, 0x406, 0, TOTAL as H);
    SendMessageW(PROGRESS, 0x402, 0, 0);
    EnableWindow(START, 0);
    EnableWindow(STOP, 1);
    EnableWindow(LINKS, 0);
    EnableWindow(DIR, 0);
    EnableWindow(NET, 0);
    set(LOG, "");
    set(
        STATUS,
        &format!("Downloading   •   0 of {}", TOTAL as usize),
    );
    let queue = std::sync::Arc::new(std::sync::Mutex::new(jobs.into_iter()));
    for i in 0..4 {
        let q = queue.clone();
        let dir = dir.clone();
        if std::thread::Builder::new()
            .name(i.to_string())
            .spawn(move || {
                loop {
                    if CANCEL.load(Ordering::Acquire) {
                        break;
                    }
                    let next = q.lock().unwrap().next();
                    let Some(review::Job { url, size }) = next else {
                        break;
                    };
                    let n = name(&url);
                    let result = download(url, &dir, ip, size);
                    let success = result.is_ok();
                    let msg = format!(
                        "{}      {}      {}    {}\r\n",
                        if success {
                            "Saved"
                        } else if CANCEL.load(Ordering::Acquire) {
                            "Stopped"
                        } else {
                            "Blocked"
                        },
                        category(&n),
                        n,
                        result.err().map(|e| e.to_string()).unwrap_or_default()
                    );
                    RESULTS.lock().unwrap().push((success, msg));
                    PostMessageW(h, 0x8001, 0, 0);
                }
                PostMessageW(h, 0x8002, 0, 0);
            })
            .is_err()
        {
            PostMessageW(h, 0x8002, 0, 0);
        }
    }
}
unsafe fn links() -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let input = read(LINKS);
    input
        .split(|c: char| c.is_whitespace())
        .filter(|s| valid_url(s))
        .filter(|s| seen.insert(*s))
        .map(String::from)
        .collect()
}
unsafe extern "system" fn window(h: H, m: u32, w: usize, l: H) -> H {
    static mut DONE: u32 = 0;
    match m {
        0x2b if l != 0 => {
            let item = &mut *(l as *mut DrawItem);
            let disabled = item.state & 4 != 0;
            if w == 7 {
                DrawIconEx(item.dc, 0, 0, ICON, 40, 40, 0, 0, 3);
                return 1;
            }
            let primary = w == 1 && !disabled;
            glass::button(item.dc, &item.rect, if primary { ACCENT } else { BG });
            SetBkMode(item.dc, 1);
            SetTextColor(
                item.dc,
                if primary {
                    0xffffff
                } else if disabled {
                    0x756960
                } else {
                    0x302143
                },
            );
            let prev = SelectObject(item.dc, FONT);
            DrawTextW(
                item.dc,
                wide(&read(item.window)).as_ptr(),
                -1,
                &mut item.rect,
                0x25,
            );
            SelectObject(item.dc, prev);
            if item.state & 16 != 0 {
                DrawFocusRect(item.dc, &item.rect);
            }
            return 1;
        }
        0x14 => {
            glass::paint(h, w as H);
            return 1;
        }
        0x138 => {
            SetBkMode(w as H, 1);
            SetTextColor(w as H, 0x302143);
            return if l == TITLE {
                HEADER
            } else {
                GetStockObject(5)
            };
        }
        0x133 => {
            SetTextColor(w as H, 0x342441);
        }
        0x111 => match w & 65535 {
            1 if BUSY.load(Ordering::Acquire) => {
                let plan = PLAN.lock().unwrap().take();
                if let Some(Ok(plan)) = plan {
                    let unknown = plan.jobs.iter().filter(|j| j.size.is_none()).count();
                    let http = plan
                        .jobs
                        .iter()
                        .filter(|j| j.url.starts_with("http://"))
                        .count();
                    let prompt=format!("Download {} files to {}?\n\nUnknown sizes: {unknown}\nUnencrypted links: {http}",plan.jobs.len(),plan.dir.display());
                    if MessageBoxW(
                        h,
                        wide(&prompt).as_ptr(),
                        wide("Confirm downloads").as_ptr(),
                        0x124,
                    ) == 6
                    {
                        DONE = 0;
                        launch(h, plan);
                    } else {
                        reset("Download cancelled");
                    }
                }
            }
            1 if !BUSY.load(Ordering::SeqCst) => {
                DONE = 0;
                start(h)
            }
            4 if BUSY.load(Ordering::Acquire) => {
                if PLAN.lock().unwrap().take().is_some() {
                    reset("Review cancelled");
                    return 0;
                }
                CANCEL.store(true, Ordering::Release);
                EnableWindow(STOP, 0);
                set(STATUS, "Stopping downloads…");
            }
            5 if !BUSY.load(Ordering::Acquire) => {
                set(LINKS, "");
                set(COUNT, "0 unique links");
                set(LOG, "");
                set(STATUS, "Ready");
                SendMessageW(PROGRESS, 0x402, 0, 0);
            }
            6 if w >> 16 == 0x300 => {
                let count = links().len();
                set(COUNT, &format!("{count} unique links"));
            }
            2 if !BUSY.load(Ordering::Acquire) => {
                let mut buf = [0u16; 260];
                let mut display = [0u16; 260];
                let title = wide("Choose download folder");
                let mut info = [
                    h as usize,
                    0,
                    display.as_mut_ptr() as usize,
                    title.as_ptr() as usize,
                    0x41,
                    0,
                    0,
                    0,
                ];
                let p = SHBrowseForFolderW(info.as_mut_ptr());
                if p != 0 {
                    if SHGetPathFromIDListW(p, buf.as_mut_ptr()) != 0 {
                        SetWindowTextW(DIR, buf.as_ptr());
                    }
                    CoTaskMemFree(p);
                }
            }
            3 if !BUSY.load(Ordering::Acquire) => refresh(),
            _ => (),
        },
        0x8003 => {
            let mut pending = PLAN.lock().unwrap();
            if CANCEL.load(Ordering::Acquire) {
                pending.take();
                reset("Review cancelled");
            } else if let Some(result) = pending.as_ref() {
                match result {
                    Ok(plan) => {
                        set(LOG, &plan.report);
                        set(STATUS, "Review the details below, then confirm to start.");
                        set(START, "Confirm download");
                        EnableWindow(START, 1);
                    }
                    Err(reason) => {
                        set(LOG, reason);
                        pending.take();
                        reset("Review failed");
                    }
                }
            }
        }
        0x8001 => {
            let Some((success, msg)) = RESULTS.lock().unwrap().pop() else {
                return 0;
            };
            FINISHED += 1;
            if !success {
                FAILED += 1;
            }
            SendMessageW(PROGRESS, 0x402, FINISHED, 0);
            set(
                STATUS,
                &format!(
                    "{} of {} processed   •   {} saved",
                    FINISHED as usize,
                    TOTAL as usize,
                    FINISHED - FAILED
                ),
            );
            SendMessageW(LOG, 0xb1, usize::MAX, 0);
            let len = GetWindowTextLengthW(LOG);
            SendMessageW(LOG, 0xb1, len as usize, len as H);
            SendMessageW(LOG, 0xc2, 0, wide(&msg).as_ptr() as H);
        }
        0x8002 => {
            DONE += 1;
            if DONE == 4 && BUSY.load(Ordering::SeqCst) {
                reset("Complete");

                set(
                    STATUS,
                    &format!(
                        "{}   •   {} saved   •   {} failed or stopped",
                        if CANCEL.load(Ordering::Acquire) {
                            "Stopped"
                        } else {
                            "Complete"
                        },
                        FINISHED - FAILED,
                        FAILED as usize
                    ),
                );
                if FAILED > 0 && !CANCEL.load(Ordering::Acquire) {
                    MessageBoxW(h,wide("One or more files were blocked or failed. Check the results for details.").as_ptr(),wide("Download warning").as_ptr(),0x30);
                }
            }
        }
        0x10 if BUSY.load(Ordering::SeqCst) => {
            set(STATUS, "Stop downloads before closing.");
            return 0;
        }
        2 => PostQuitMessage(0),
        _ => (),
    }
    DefWindowProcW(h, m, w, l)
}
fn main() {
    unsafe {
        SetDefaultDllDirectories(0x800);
        if IsUserAnAdmin() != 0 {
            MessageBoxW(
                0,
                wide("Run doen444 with a standard user account.").as_ptr(),
                wide("doen444").as_ptr(),
                0x10,
            );
            return;
        }
        InitCommonControls();
        CoInitialize(0);
        let instance = GetModuleHandleW(0);
        let class = wide("doen444");
        BG = CreateSolidBrush(0xd0e5ff);

        HEADER = CreateSolidBrush(0xc9e1ff);
        ACCENT = CreateSolidBrush(0x3046c2);
        let data = &include_bytes!("../logo.ico")[22..];
        let icon =
            CreateIconFromResourceEx(data.as_ptr(), data.len() as u32, 1, 0x30000, 40, 40, 0);
        RegisterClassW(&Class {
            style: 0,
            proc: window,
            extra: [0; 2],
            instance,
            icon,
            cursor: LoadCursorW(0, 32512),
            brush: BG,
            menu: 0,
            name: class.as_ptr(),
        });
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0x10ca0000,
            0x80000000u32 as i32,
            0,
            760,
            755,
            0,
            0,
            instance,
            0,
        );
        if h == 0 {
            return;
        }
        glass::apply(h);
        let font = |size, weight| {
            CreateFontW(
                -size,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            )
        };
        FONT = font(30, 700);
        ICON = icon;
        control(h, "STATIC", "", 7, 28, 21, 40, 40, 0xd);
        TITLE = control(h, "STATIC", "doen444", 0, 80, 16, 165, 42, 0);
        FONT = font(16, 600);
        COUNT = control(h, "STATIC", "0 unique links", 0, 408, 80, 172, 26, 2);
        control(h, "BUTTON", "Clear", 5, 594, 73, 120, 31, 0x1000b);
        control(h, "STATIC", "Paste download links", 0, 28, 78, 370, 27, 0);
        FONT = font(16, 400);
        LINKS = control(h, "EDIT", "", 6, 28, 109, 686, 127, 0x903044);
        SendMessageW(LINKS, 0xc5, 262144, 0);
        SendMessageW(LINKS, 0xd3, 3, 0x00090009);
        FONT = font(16, 600);
        control(h, "STATIC", "Network connection", 0, 28, 252, 400, 24, 0);
        NET = control(h, "COMBOBOX", "", 0, 28, 282, 550, 230, 0x210003);
        control(h, "BUTTON", "Refresh", 3, 590, 281, 124, 32, 0x1000b);
        control(h, "STATIC", "Save to", 0, 28, 330, 330, 24, 0);
        let dir = Path::new(&std::env::var_os("USERPROFILE").unwrap()).join("Downloads");
        DIR = control(
            h,
            "EDIT",
            &dir.to_string_lossy(),
            0,
            28,
            360,
            550,
            32,
            0x810080,
        );
        control(h, "BUTTON", "Browse…", 2, 590, 359, 124, 34, 0x1000b);
        START = control(
            h,
            "BUTTON",
            "Review downloads",
            1,
            28,
            411,
            550,
            43,
            0x1000b,
        );
        STOP = control(h, "BUTTON", "Stop", 4, 590, 411, 124, 43, 0x1000b);
        EnableWindow(STOP, 0);
        STATUS = control(h, "STATIC", "Ready", 0, 28, 477, 686, 25, 0);
        PROGRESS = control(h, "msctls_progress32", "", 0, 28, 507, 686, 9, 1);
        SendMessageW(PROGRESS, 0x409, 0, 0x3046c2);
        FONT = font(16, 400);
        LOG = control(
            h,
            "EDIT",
            "Review the source, destination and size before downloading.",
            0,
            28,
            534,
            686,
            145,
            0x902844,
        );
        SendMessageW(LOG, 0xc5, 1048576, 0);
        SendMessageW(LOG, 0xd3, 3, 0x00090009);
        refresh();
        #[cfg(test)]
        {
            assert_ne!(PROGRESS as H, 0);
            assert_eq!(read(START), "Review downloads");
            assert_ne!(LINKS as H, 0);
            assert_ne!(icon, 0);
            set(
                LINKS,
                "https://a.org/file.zip\r\nhttps://a.org/file.zip https://b.org/file.pdf",
            );
            assert_eq!(links().len(), 2);
            SendMessageW(LINKS, 0xb1, usize::MAX, 0);
            SendMessageW(LINKS, 0xc2, 1, wide(" ").as_ptr() as H);
            assert_eq!(read(COUNT), "2 unique links");
            SendMessageW(h, 0x111, 5, 0);
            assert_eq!(read(LINKS), "");
            assert_eq!(read(COUNT), "0 unique links");
            BUSY.store(true, Ordering::Release);
            *PLAN.lock().unwrap() = Some(Ok(review::Plan {
                jobs: vec![],
                dir: std::env::current_dir().unwrap(),
                ip: None,
                report: "Ready for review".into(),
            }));
            SendMessageW(h, 0x8003, 0, 0);
            assert_eq!(read(START), "Confirm download");
            assert_eq!(read(LOG), "Ready for review");
            SendMessageW(h, 0x111, 4, 0);
            assert_eq!(read(START), "Review downloads");
            assert!(!BUSY.load(Ordering::Acquire));
            set(LOG, "Files are grouped by type in your selected folder.");
            set(STATUS, "Ready");
            assert!(!read(DIR).is_empty());
            assert!(!read(NET).is_empty());
            PostMessageW(h, 0x10, 0, 0);
        }
        let mut msg = [0usize; 8];
        while GetMessageW(msg.as_mut_ptr(), 0, 0, 0) > 0 {
            TranslateMessage(msg.as_mut_ptr());
            DispatchMessageW(msg.as_mut_ptr());
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ui_smoke() {
        if unsafe { IsUserAnAdmin() } == 0 {
            main()
        }
    }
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
        let plan = review::review(vec![url.clone()], dir.clone(), Some(addr.ip())).unwrap();
        assert_eq!(plan.jobs[0].size, Some(8));
        assert!(!plan.report.contains("secret"));
        assert!(!dir.join("Images").exists());
        for expected in ["Executable content", "File size changed"] {
            let error = download(url.clone(), &dir, Some(addr.ip()), Some(8)).unwrap_err();
            assert_eq!(error.to_string(), expected);
            assert_eq!(fs::read_dir(dir.join("Images")).unwrap().count(), 0);
        }
        server.join().unwrap();
        fs::remove_dir(dir.join("Images")).unwrap();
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
            for _ in 0..2 {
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
                            Some(addr.ip()),
                            Some(8),
                        )
                        .unwrap()
                    })
                    .unwrap();
            }
        });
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
