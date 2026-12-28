#![windows_subsystem = "windows"]
use std::os::windows::process::CommandExt;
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
fn download(url: String, dir: &Path, ip: Option<IpAddr>) -> Result<(), Box<dyn std::error::Error>> {
    let n = name(&url);
    let folder = dir.join(category(&n));
    fs::create_dir_all(&folder)?;
    let mut cmd = std::process::Command::new(system("curl.exe"));
    cmd.creation_flags(0x08000000).args([
        "-q",
        "--globoff",
        "--fail",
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
        "--noproxy",
        "*",
    ]);
    if let Some(ip) = ip {
        cmd.args(["--interface", &ip.to_string()]);
    }
    let tmp = folder.join(format!(
        ".doen444-{}-{}.part",
        std::process::id(),
        std::thread::current().name().unwrap_or("worker")
    ));
    let f = fs::File::create_new(&tmp)?;
    let result = (|| -> std::io::Result<()> {
        let status = cmd
            .arg("--")
            .arg(url)
            .stdout(f.try_clone()?)
            .stderr(std::process::Stdio::null())
            .status()?;
        drop(f);
        if !status.success() {
            return Err(std::io::Error::other("Transfer failed"));
        }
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
            match Err::<(), _>(std::io::Error::last_os_error()) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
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
    fn MoveFileW(a: *const u16, b: *const u16) -> i32;
    fn GetModuleHandleW(p: H) -> H;
}
#[link(name = "gdi32")]
extern "system" {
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
    fn SHBrowseForFolderW(p: *mut usize) -> H;
    fn SHGetPathFromIDListW(p: H, s: *mut u16) -> i32;
}
#[link(name = "ole32")]
extern "system" {
    fn CoInitialize(p: H) -> H;
    fn CoTaskMemFree(p: H);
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
    let output=std::process::Command::new(system("WindowsPowerShell/v1.0/powershell.exe")).creation_flags(0x08000000).args(["-NoProfile","-NonInteractive","-Command",r"Get-NetIPAddress -AddressState Preferred | Where-Object {$_.IPAddress -notmatch '^(127\.|::1$|fe80:|169\.254\.)'} | ForEach-Object { $_.IPAddress+'|'+$_.InterfaceAlias }"]).output();
    if let Ok(o) = output {
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            if let Some((addr, label)) = line.split_once('|') {
                if let Ok(ip) = addr.parse() {
                    IPS.lock().unwrap().push(ip);
                    add(&format!("{label}   •   {addr}"));
                }
            }
        }
    }
    SendMessageW(NET, 0x14e, 0, 0);
}
unsafe fn start(h: H) {
    let dir = std::path::PathBuf::from(read(DIR));
    let mut seen = std::collections::HashSet::new();
    let jobs: Vec<_> = read(LINKS)
        .split(|c: char| c.is_whitespace())
        .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
        .filter(|s| seen.insert(s.to_string()))
        .map(String::from)
        .collect();
    if jobs.is_empty() || !dir.is_dir() {
        set(
            LOG,
            "Paste HTTP or HTTPS links and select an existing folder.",
        );
        return;
    }
    let idx = SendMessageW(NET, 0x147, 0, 0);
    let ip = if idx > 0 {
        Some(IPS.lock().unwrap()[(idx - 1) as usize])
    } else {
        None
    };
    BUSY.store(true, Ordering::SeqCst);
    EnableWindow(START, 0);
    set(LOG, "Downloading…");
    let queue = std::sync::Arc::new(std::sync::Mutex::new(jobs.into_iter()));
    for i in 0..4 {
        let q = queue.clone();
        let dir = dir.clone();
        std::thread::Builder::new()
            .name(i.to_string())
            .spawn(move || {
                loop {
                    let next = q.lock().unwrap().next();
                    let Some(url) = next else { break };
                    let n = name(&url);
                    let success = download(url, &dir, ip).is_ok();
                    let msg = format!(
                        "{}   /   {}   /   {}\r\n",
                        if success { "Saved" } else { "Failed" },
                        category(&n),
                        n
                    );
                    let ptr = Box::into_raw(Box::new(msg));
                    if PostMessageW(h, 0x8001, 0, ptr as H) == 0 {
                        drop(Box::from_raw(ptr));
                    }
                }
                PostMessageW(h, 0x8002, 0, 0);
            })
            .unwrap();
    }
}
unsafe extern "system" fn window(h: H, m: u32, w: usize, l: H) -> H {
    static mut DONE: u32 = 0;
    match m {
        0x138 => {
            SetBkMode(w as H, 1);
            SetTextColor(w as H, 0x563223);
            return BG;
        }
        0x133 => {
            SetTextColor(w as H, 0x473128);
        }
        0x111 => match w & 65535 {
            1 => {
                DONE = 0;
                start(h)
            }
            2 => {
                let mut buf = [0u16; 260];
                let title = wide("Choose download folder");
                let mut info = [
                    h as usize,
                    0,
                    buf.as_mut_ptr() as usize,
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
            3 => refresh(),
            _ => (),
        },
        0x8001 => {
            let msg = Box::from_raw(l as *mut String);
            if read(LOG) == "Downloading…" {
                set(LOG, "");
            }
            SendMessageW(LOG, 0xb1, usize::MAX, 0);
            let len = GetWindowTextLengthW(LOG);
            SendMessageW(LOG, 0xb1, len as usize, len as H);
            SendMessageW(LOG, 0xc2, 0, wide(&msg).as_ptr() as H);
        }
        0x8002 => {
            DONE += 1;
            if DONE == 4 {
                BUSY.store(false, Ordering::SeqCst);
                EnableWindow(START, 1);
            }
        }
        0x10 if BUSY.load(Ordering::SeqCst) => {
            set(LOG, "Please wait for active transfers to finish.");
            return 0;
        }
        2 => PostQuitMessage(0),
        _ => (),
    }
    DefWindowProcW(h, m, w, l)
}
fn main() {
    unsafe {
        CoInitialize(0);
        let instance = GetModuleHandleW(0);
        let class = wide("doen444");
        BG = CreateSolidBrush(0xfaf6f3);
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
            650,
            0,
            0,
            instance,
            0,
        );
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
        let logo = control(h, "STATIC", "", 0, 28, 21, 40, 40, 3);
        SendMessageW(logo, 0x170, 1, icon);
        control(h, "STATIC", "doen444", 0, 80, 16, 280, 48, 0);
        FONT = font(17, 500);
        control(
            h,
            "STATIC",
            "Download links   •   Paste one or more URLs",
            0,
            28,
            78,
            680,
            27,
            0,
        );
        LINKS = control(h, "EDIT", "", 0, 28, 109, 686, 127, 0x903044);
        control(h, "STATIC", "Network connection", 0, 28, 252, 400, 24, 0);
        NET = control(h, "COMBOBOX", "", 0, 28, 282, 550, 230, 0x210003);
        control(h, "BUTTON", "Refresh", 3, 590, 281, 124, 32, 0x10000);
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
        control(h, "BUTTON", "Browse…", 2, 590, 359, 124, 34, 0x10000);
        START = control(h, "BUTTON", "Download all", 1, 28, 411, 686, 43, 0x10001);
        LOG = control(
            h,
            "EDIT",
            "Files are grouped by type in your selected folder.",
            0,
            28,
            475,
            686,
            108,
            0x902844,
        );
        refresh();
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
                    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest",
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
                        )
                        .unwrap()
                    })
                    .unwrap();
            }
        });
        server.join().unwrap();
        for name in ["file.pdf", "1_file.pdf"] {
            let path = dir.join("Documents").join(name);
            assert_eq!(fs::read(&path).unwrap(), b"test");
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir.join("Documents")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
