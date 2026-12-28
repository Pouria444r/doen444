use super::*;
use std::sync::atomic::{AtomicU64, AtomicU8};
use std::sync::Arc;
pub struct Row {
    pub path: std::path::PathBuf,
    pub url: String,
    pub name: String,
    pub detail: String,
    pub size: Option<u64>,
    pub state: u8,
    pub progress: Arc<Progress>,
}
#[derive(Default)]
pub struct Progress {
    pub bytes: AtomicU64,
    pub phase: AtomicU8,
}
impl Row {
    pub fn from_job(job: &review::Job) -> Self {
        let name = name(&job.url);
        let source = job
            .url
            .split_once("://")
            .unwrap()
            .1
            .split(['/', '?', '#'])
            .next()
            .unwrap();
        let scheme = if job.url.starts_with("https://") {
            "HTTPS"
        } else {
            "HTTP • unencrypted"
        };
        Self {
            path: std::path::PathBuf::new(),
            url: job.url.clone(),
            name: name.clone(),
            detail: format!("{}   /   {source}   •   {scheme}", category(&name)),
            size: job.size,
            state: 0,
            progress: Arc::default(),
        }
    }
}
pub static PREVIOUS: Mutex<Vec<Row>> = Mutex::new(Vec::new());
pub static ROWS: Mutex<Vec<Row>> = Mutex::new(Vec::new());
pub static mut FILTER: usize = 0;
pub static mut OFFSET: usize = 0;
pub static mut EDITING: bool = false;
pub static mut REVIEW: bool = false;
pub static mut FRAME: H = 0;
pub static mut NAV: [H; 4] = [0; 4];
pub static mut PASTE: H = 0;
pub static mut NEW: H = 0;
pub static mut BACK: H = 0;
pub static mut BROWSE: H = 0;
pub static mut CLEAR: H = 0;
pub static mut REFRESH: H = 0;
pub static mut SCROLL: H = 0;
pub static mut BODY: H = 0;
pub static mut HEADING: H = 0;
pub static mut SMALL: H = 0;
pub static mut BOLD: H = 0;
pub static mut SYMBOL: H = 0;
pub static mut BRAND: H = 0;
pub static mut NOTICE: H = 0;
pub static mut MAIN: H = 0;
pub const W: i32 = 1000;
pub const HEIGHT: i32 = 640;
const INK: u32 = 0x2b2235;
const MUTED: u32 = 0x72626d;
const ORANGE: u32 = 0x2847bf;
const NAVS: [&str; 4] = ["All downloads", "Active", "Completed", "Blocked"];
const ICONS: [&str; 4] = ["\u{e8b7}", "\u{e896}", "\u{e73e}", "\u{e7ba}"];
#[link(name = "user32")]
extern "system" {
    pub fn ShowWindow(h: H, cmd: i32) -> i32;
    fn InvalidateRect(h: H, r: *const Rect, erase: i32) -> i32;
    fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, ht: i32, flags: u32) -> i32;
    fn SetFocus(h: H) -> H;
    fn GetCursorPos(point: *mut [i32; 2]) -> i32;
    fn ScreenToClient(h: H, point: *mut [i32; 2]) -> i32;
    fn SetTimer(h: H, id: usize, ms: u32, callback: usize) -> usize;
    fn KillTimer(h: H, id: usize) -> i32;
    fn SetScrollInfo(h: H, bar: i32, info: *const Scroll, redraw: i32) -> i32;
    fn GetScrollInfo(h: H, bar: i32, info: *mut Scroll) -> i32;
    fn FillRect(h: H, r: *const Rect, b: H) -> i32;
}
#[repr(C)]
struct Scroll {
    len: u32,
    mask: u32,
    min: i32,
    max: i32,
    page: u32,
    pos: i32,
    track: i32,
}
#[link(name = "gdi32")]
extern "system" {
    fn DeleteObject(o: H) -> i32;
    fn CreateCompatibleDC(dc: H) -> H;
    fn CreateCompatibleBitmap(dc: H, w: i32, h: i32) -> H;
    fn DeleteDC(dc: H) -> i32;
    fn BitBlt(dc: H, x: i32, y: i32, w: i32, h: i32, src: H, sx: i32, sy: i32, op: u32) -> i32;
}
pub unsafe fn font(size: i32, weight: i32, family: &str) -> H {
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
        wide(family).as_ptr(),
    )
}
fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}
unsafe fn text(
    dc: H,
    font: H,
    color: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    label: &str,
    align: u32,
) {
    let prev = SelectObject(dc, font);
    SetBkMode(dc, 1);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        wide(label).as_ptr(),
        -1,
        &mut rect(x, y, width, height),
        0x8824 | align,
    );
    SelectObject(dc, prev);
}
unsafe fn block(dc: H, r: Rect, color: u32, rounded: bool) {
    let b = CreateSolidBrush(color);
    if rounded {
        glass::button(dc, &r, b)
    } else {
        FillRect(dc, &r, b);
    }
    DeleteObject(b);
}
unsafe fn card(dc: H, x: i32, y: i32, width: i32, height: i32) {
    glass::panel(dc, rect(x, y, width, height), 213);
}
unsafe fn label(dc: H, x: i32, y: i32, width: i32, t: &str) {
    text(dc, BOLD, INK, x, y, width, 25, t, 0)
}
unsafe fn button(h: H, id: H, label: &str, x: i32, y: i32, w: i32, ht: i32) -> H {
    control(h, "BUTTON", label, id, x, y, w, ht, 0x1000b)
}
pub unsafe fn init(h: H) {
    MAIN = h;
    BODY = font(16, 400, "Segoe UI");
    BOLD = font(16, 600, "Segoe UI");
    SMALL = font(14, 400, "Segoe UI");
    HEADING = font(27, 650, "Segoe UI");
    BRAND = font(25, 700, "Segoe UI");
    SYMBOL = font(18, 400, "Segoe MDL2 Assets");
    FONT = BODY;
    FRAME = control(h, "STATIC", "", 7, 0, 0, W, HEIGHT, 0x10d);
    NEW = button(h, 8, "Add links", 801, 24, 174, 44);
    PASTE = button(h, 15, "Paste links", 637, 24, 150, 44);
    BACK = button(h, 9, "Back", 850, 24, 125, 44);
    for i in 0..4 {
        NAV[i] = button(h, 10 + i as H, NAVS[i], 25 + i as i32 * 240, 86, 230, 42);
    }
    LINKS = control(h, "EDIT", "", 6, 48, 158, 904, 141, 0x913044);
    SendMessageW(LINKS, 0xc5, 262144, 0);
    SendMessageW(LINKS, 0xd3, 3, 0x000b000b);
    CLEAR = button(h, 5, "Clear", 855, 112, 96, 33);
    NET = control(h, "COMBOBOX", "", 0, 48, 351, 752, 240, 0x210003);
    REFRESH = button(h, 3, "Refresh", 825, 350, 126, 32);
    let dir = Path::new(&std::env::var_os("USERPROFILE").unwrap()).join("Downloads");
    DIR = control(
        h,
        "EDIT",
        &dir.to_string_lossy(),
        0,
        48,
        435,
        752,
        35,
        0x810080,
    );
    SendMessageW(DIR, 0xd3, 3, 0x00090009);
    BROWSE = button(h, 2, "Browse…", 825, 434, 126, 35);
    START = button(h, 1, "Review downloads", 741, 552, 206, 45);
    STOP = button(h, 4, "Stop", 606, 552, 119, 45);
    SCROLL = control(h, "SCROLLBAR", "", 14, 953, 206, 16, 308, 1);
    NOTICE = control(h, "STATIC", "", 0, 0, 0, 1, 1, 0);
    STATUS = control(h, "STATIC", "Ready", 0, 0, 0, 1, 1, 0);
    COUNT = control(h, "STATIC", "0 unique links", 0, 0, 0, 1, 1, 0);
    LOG = control(h, "EDIT", "", 0, 0, 0, 1, 1, 0x802844);
    SendMessageW(LOG, 0xc5, 1048576, 0);
    for child in [STATUS, COUNT, LOG, NOTICE] {
        ShowWindow(child, 0);
    }
    SetWindowPos(FRAME, 1, 0, 0, 0, 0, 3);
    refresh();
    page(false);
}
pub unsafe fn page(edit: bool) {
    EDITING = edit;
    REVIEW = false;
    OFFSET = 0;
    for h in [LINKS, DIR, NET, CLEAR, REFRESH, BROWSE, BACK] {
        ShowWindow(h, if edit { 5 } else { 0 });
    }
    for h in NAV {
        ShowWindow(h, if edit { 0 } else { 5 });
    }
    ShowWindow(START, if edit { 5 } else { 0 });
    ShowWindow(
        NEW,
        if edit || BUSY.load(Ordering::Acquire) {
            0
        } else {
            5
        },
    );
    ShowWindow(
        PASTE,
        if edit || BUSY.load(Ordering::Acquire) {
            0
        } else {
            5
        },
    );
    ShowWindow(STOP, if BUSY.load(Ordering::Acquire) { 5 } else { 0 });
    if edit {
        SetFocus(LINKS);
    }
    update();
}
pub unsafe fn show_review() {
    page(false);
    REVIEW = true;
    ShowWindow(START, 5);
    ShowWindow(BACK, 0);
    update();
}
pub unsafe fn timer(run: bool) {
    if run {
        SetTimer(MAIN, 1, 300, 0);
    } else {
        KillTimer(MAIN, 1);
    }
}
pub fn visible(row: &Row, filter: usize) -> bool {
    filter == 0
        || filter == row.state as usize
        || (filter == 1 && row.state == 0 && !unsafe { REVIEW })
}
pub unsafe fn update() {
    let count = ROWS
        .lock()
        .unwrap()
        .iter()
        .filter(|r| visible(r, FILTER))
        .count();
    OFFSET = OFFSET.min(count.saturating_sub(6));
    let scroll = Scroll {
        len: 28,
        mask: 7,
        min: 0,
        max: count.saturating_sub(1) as i32,
        page: 6,
        pos: OFFSET as i32,
        track: 0,
    };
    SetScrollInfo(SCROLL, 2, &scroll, 1);
    ShowWindow(SCROLL, if !EDITING && count > 6 { 5 } else { 0 });
    InvalidateRect(FRAME, std::ptr::null(), 0);
    for h in NAV {
        InvalidateRect(h, std::ptr::null(), 0);
    }
}
pub unsafe fn scroll(command: u32) {
    let mut info = Scroll {
        len: 28,
        mask: 16,
        min: 0,
        max: 0,
        page: 0,
        pos: 0,
        track: 0,
    };
    GetScrollInfo(SCROLL, 2, &mut info);
    OFFSET = match command {
        0 => OFFSET.saturating_sub(1),
        1 => OFFSET + 1,
        2 => OFFSET.saturating_sub(6),
        3 => OFFSET + 6,
        4 | 5 => info.track as usize,
        6 => 0,
        7 => usize::MAX,
        _ => OFFSET,
    };
    update();
}
pub unsafe fn draw(item: &DrawItem) {
    let dc = item.dc;
    let id = item.id;
    if id == 7 {
        let mem = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, W, HEIGHT);
        let original = SelectObject(mem, bitmap);
        dashboard(mem);
        BitBlt(dc, 0, 0, W, HEIGHT, mem, 0, 0, 0xcc0020);
        SelectObject(mem, original);
        DeleteObject(bitmap);
        DeleteDC(mem);
        return;
    }
    let width = item.rect.right;
    let height = item.rect.bottom;
    let nav = (10..14).contains(&id);
    let active = nav && id as usize - 10 == FILTER;
    let enabled = item.state & 4 == 0;
    let primary = (id == 1 || id == 8) && enabled;
    let color = if primary {
        0x2448bb
    } else if active {
        0xf3f8ff
    } else if nav {
        0xe6ecff
    } else {
        0xf0f1f8
    };
    let ink = if primary {
        0xffffff
    } else if active {
        ORANGE
    } else if !enabled {
        0x988b87
    } else {
        INK
    };
    block(
        dc,
        rect(0, 0, width, height),
        if nav { 0xc3d1ff } else { 0xe4eeff },
        false,
    );
    if !nav || active || item.state & 1 != 0 {
        block(dc, rect(0, 0, width, height), color, true);
    }
    if nav {
        let i = id as usize - 10;
        text(dc, SYMBOL, ink, 13, 0, 25, height, ICONS[i], 0);
        text(dc, BODY, ink, 45, 0, width - 72, height, NAVS[i], 0);
        let count = ROWS
            .lock()
            .unwrap()
            .iter()
            .filter(|r| visible(r, i))
            .count();
        if count > 0 {
            text(
                dc,
                SMALL,
                ink,
                width - 35,
                0,
                23,
                height,
                &count.to_string(),
                2,
            );
        }
    } else {
        let mut x = 0;
        if id == 8 {
            text(dc, SYMBOL, ink, 30, 0, 22, height, "\u{e710}", 0);
            x = 22;
        }
        text(
            dc,
            BOLD,
            ink,
            x,
            0,
            width - x,
            height,
            &read(item.window),
            1,
        );
    }
    if item.state & 16 != 0 {
        DrawFocusRect(dc, &rect(3, 3, width - 6, height - 6));
    }
}
unsafe fn dashboard(dc: H) {
    glass::paint(MAIN, dc);
    glass::panel(dc, rect(14, 12, 972, 66), 185);
    DrawIconEx(dc, 30, 26, ICON, 36, 36, 0, 0, 3);
    text(dc, BRAND, INK, 77, 22, 145, 45, "doen444", 0);
    let title = if EDITING {
        "Add downloads"
    } else if REVIEW {
        "Review downloads"
    } else {
        "Downloads"
    };
    text(dc, HEADING, INK, 242, 22, 365, 45, title, 0);
    if EDITING {
        card(dc, 25, 92, 950, 434);
        label(dc, 48, 115, 300, "Download links");
        text(dc, SMALL, MUTED, 550, 115, 275, 25, &read(COUNT), 2);
        label(dc, 48, 315, 500, "Network connection");
        label(dc, 48, 399, 500, "Save to");
        text(
            dc,
            SMALL,
            MUTED,
            48,
            481,
            670,
            26,
            "Files are sorted into category folders automatically.",
            0,
        );
    } else {
        card(dc, 25, 142, 950, 384);
        let rows = ROWS.lock().unwrap();
        let list = rows
            .iter()
            .filter(|r| visible(r, FILTER))
            .collect::<Vec<_>>();
        if list.is_empty() {
            text(dc, SYMBOL, ORANGE, 25, 205, 950, 44, "\u{e896}", 1);
            text(
                dc,
                BOLD,
                INK,
                25,
                259,
                950,
                34,
                if FILTER == 0 {
                    "No downloads yet"
                } else {
                    "No matching downloads"
                },
                1,
            );
            text(
                dc,
                BODY,
                MUTED,
                25,
                297,
                950,
                34,
                if FILTER == 0 {
                    "Add links to review file sizes and destinations."
                } else {
                    "Choose All downloads to see every file."
                },
                1,
            );
        } else {
            for (x, w, t) in [(48, 480, "File"), (565, 135, "Size"), (727, 210, "Status")] {
                text(dc, SMALL, MUTED, x, 149, w, 30, t, 0);
            }
            for (i, row) in list.iter().skip(OFFSET).take(6).enumerate() {
                let y = 184 + i as i32 * 55;
                block(dc, rect(48, y, 898, 1), 0xe6e1ea, false);
                let phase = row.progress.phase.load(Ordering::Relaxed);
                let bytes = row.progress.bytes.load(Ordering::Relaxed);
                let state = match row.state {
                    2 => "Saved",
                    3 => "Blocked",
                    _ if REVIEW => "Ready",
                    _ if phase == 2 => "Checking",
                    _ if phase == 1 => "Downloading",
                    _ => "Queued",
                };
                let accent = match row.state {
                    2 => 0x4e6940,
                    3 => 0x3441b2,
                    _ => ORANGE,
                };
                text(dc, BOLD, INK, 48, y + 4, 494, 24, &row.name, 0);
                text(dc, SMALL, MUTED, 48, y + 27, 494, 22, &row.detail, 0);
                let size = row
                    .size
                    .map(review::size_label)
                    .unwrap_or_else(|| "Unknown".into());
                text(dc, BODY, INK, 565, y + 9, 142, 25, &size, 0);
                text(dc, BOLD, accent, 727, y + 4, 148, 25, state, 0);
                if phase != 1 || row.state != 1 {
                    text(dc, SMALL, MUTED, 856, y + 4, 88, 25, "Details  ›", 2);
                }
                if phase == 1 && row.state == 1 {
                    let amount = row
                        .size
                        .map(|n| format!("{}%", (bytes.saturating_mul(100) / n.max(1)).min(100)))
                        .unwrap_or_else(|| review::size_label(bytes));
                    text(dc, SMALL, MUTED, 727, y + 27, 140, 21, &amount, 0);
                    if let Some(total) = row.size {
                        let width = (bytes.saturating_mul(150) / total.max(1)).min(150) as i32;
                        block(dc, rect(795, y + 36, 150, 5), 0xd6d2e7, false);
                        block(dc, rect(795, y + 36, width, 5), ORANGE, false);
                    }
                }
            }
        }
    }
    glass::panel(dc, rect(14, 538, 972, 88), 185);
    let status = read(STATUS);
    text(
        dc,
        BOLD,
        INK,
        36,
        548,
        if BUSY.load(Ordering::Acquire) {
            555
        } else {
            680
        },
        27,
        &status,
        0,
    );
    let sub = if REVIEW {
        read(NOTICE)
    } else if EDITING {
        "Review sizes and destination before downloading.".into()
    } else {
        format!("{}   •   {}", read(NET), read(DIR))
    };
    text(
        dc,
        SMALL,
        MUTED,
        36,
        578,
        if BUSY.load(Ordering::Acquire) {
            555
        } else {
            680
        },
        25,
        &sub,
        0,
    );
}
pub unsafe fn details(h: H) {
    let mut point = [0, 0];
    if GetCursorPos(&mut point) == 0
        || ScreenToClient(h, &mut point) == 0
        || !(184..514).contains(&point[1])
        || EDITING
    {
        return;
    }
    let index = OFFSET + ((point[1] - 184) / 55) as usize;
    let message = ROWS
        .lock()
        .unwrap()
        .iter()
        .filter(|row| visible(row, FILTER))
        .nth(index)
        .map(|row| {
            let dest = if row.path.as_os_str().is_empty() {
                Path::new(&read(DIR))
                    .join(category(&row.name))
                    .join(&row.name)
            } else {
                row.path.clone()
            };
            format!(
                "{}\n\n{}\n\n{}\n{}",
                row.name,
                row.detail,
                dest.display(),
                row.size
                    .map(review::size_label)
                    .unwrap_or_else(|| "Unknown size".into())
            )
        });
    if let Some(message) = message {
        MessageBoxW(
            h,
            wide(&message).as_ptr(),
            wide("File details").as_ptr(),
            0x40,
        );
    }
}
