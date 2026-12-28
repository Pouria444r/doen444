use super::*;
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: H, flags: u32) -> H;
    fn GetProcAddress(lib: H, name: *const u8) -> H;
}
#[link(name = "user32")]
extern "system" {
    fn GetClientRect(h: H, r: *mut Rect) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn DeleteObject(h: H) -> i32;
    fn RoundRect(h: H, x: i32, y: i32, w: i32, b: i32, rx: i32, ry: i32) -> i32;
    fn GetStockObject(i: i32) -> H;
}
#[repr(C)]
struct Vertex {
    x: i32,
    y: i32,
    r: u16,
    g: u16,
    b: u16,
    a: u16,
}
#[link(name = "msimg32")]
extern "system" {
    fn GradientFill(
        dc: H,
        points: *const Vertex,
        n: u32,
        mesh: *const u32,
        count: u32,
        mode: u32,
    ) -> i32;
}
pub unsafe fn apply(h: H) {
    let lib = LoadLibraryExW(wide("dwmapi.dll").as_ptr(), 0, 0x800);
    if lib == 0 {
        return;
    }
    let address = GetProcAddress(lib, b"DwmSetWindowAttribute\0".as_ptr());
    if address == 0 {
        return;
    }
    let set: unsafe extern "system" fn(H, u32, *const u32, u32) -> i32 =
        std::mem::transmute(address);
    for (key, value) in [(38, 3), (33, 2), (35, 0xd7e9ff), (36, 0x302143)] {
        set(h, key, &value, 4);
    }
}
pub unsafe fn button(dc: H, r: &Rect, brush: H) {
    let old = SelectObject(dc, brush);
    let pen = SelectObject(dc, GetStockObject(8));
    RoundRect(dc, r.left, r.top, r.right, r.bottom, 18, 18);
    SelectObject(dc, pen);
    SelectObject(dc, old);
}
pub unsafe fn paint(h: H, dc: H) {
    let mut r = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    GetClientRect(h, &mut r);
    let points = [
        Vertex {
            x: 0,
            y: 0,
            r: 0xff00,
            g: 0xe100,
            b: 0xc900,
            a: 0,
        },
        Vertex {
            x: r.right,
            y: r.bottom,
            r: 0xff00,
            g: 0xf100,
            b: 0xe500,
            a: 0,
        },
    ];
    GradientFill(dc, points.as_ptr(), 2, [0, 1].as_ptr(), 1, 1);
    let border = CreateSolidBrush(0xffffff);
    let panel = CreateSolidBrush(0xf4f8ff);
    for (top, bottom) in [(68, 244), (250, 401), (465, 694)] {
        button(
            dc,
            &Rect {
                left: 15,
                top,
                right: 728,
                bottom,
            },
            border,
        );
        button(
            dc,
            &Rect {
                left: 16,
                top: top + 1,
                right: 727,
                bottom: bottom - 1,
            },
            panel,
        );
        let highlight = [
            Vertex {
                x: 28,
                y: top + 2,
                r: 0xff00,
                g: 0xff00,
                b: 0xff00,
                a: 0,
            },
            Vertex {
                x: 714,
                y: bottom - 2,
                r: 0xff00,
                g: 0xf800,
                b: 0xf400,
                a: 0,
            },
        ];
        GradientFill(dc, highlight.as_ptr(), 2, [0, 1].as_ptr(), 1, 1);
    }
    DeleteObject(panel);
    DeleteObject(border);
}
