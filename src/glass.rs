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
#[link(name = "gdi32")]
extern "system" {
    fn CreateRoundRectRgn(x: i32, y: i32, right: i32, bottom: i32, w: i32, h: i32) -> H;
    fn SelectClipRgn(dc: H, region: H) -> i32;
    fn CreateCompatibleDC(dc: H) -> H;
    fn CreateCompatibleBitmap(dc: H, w: i32, h: i32) -> H;
    fn DeleteDC(dc: H) -> i32;
    fn DeleteObject(o: H) -> i32;
    fn SaveDC(dc: H) -> i32;
    fn RestoreDC(dc: H, id: i32) -> i32;
}
#[link(name = "msimg32")]
extern "system" {
    fn AlphaBlend(
        dc: H,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: H,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        blend: u32,
    ) -> i32;
}
fn point(x: i32, y: i32, color: u32) -> Vertex {
    Vertex {
        x,
        y,
        r: ((color >> 16) as u16) << 8,
        g: ((color >> 8) as u16) << 8,
        b: (color as u16) << 8,
        a: 0,
    }
}
unsafe fn gradient(dc: H, w: i32, h: i32, top: u32, bottom: u32) {
    let points = [point(0, 0, top), point(w, h, bottom)];
    GradientFill(dc, points.as_ptr(), 2, [0, 1].as_ptr(), 1, 1);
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
        point(0, 0, 0xffd18c),
        point(r.right, 0, 0xff9876),
        point(0, r.bottom, 0xf6a383),
        point(r.right, r.bottom, 0xffdfb7),
        point(r.right / 2, r.bottom / 2, 0xffeed9),
    ];
    let triangles = [0, 1, 4, 1, 3, 4, 3, 2, 4, 2, 0, 4];
    GradientFill(dc, points.as_ptr(), 5, triangles.as_ptr(), 4, 2);
}
pub unsafe fn panel(dc: H, r: Rect, opacity: u32) {
    let w = r.right - r.left;
    let h = r.bottom - r.top;
    let buffer = CreateCompatibleDC(dc);
    let bitmap = CreateCompatibleBitmap(dc, w, h);
    let old = SelectObject(buffer, bitmap);
    gradient(buffer, w, h, 0xffffff, 0xfff0e5);
    let saved = SaveDC(dc);
    let region = CreateRoundRectRgn(r.left, r.top, r.right, r.bottom, 32, 32);
    if saved != 0 && region != 0 {
        SelectClipRgn(dc, region);
        AlphaBlend(dc, r.left, r.top, w, h, buffer, 0, 0, w, h, opacity << 16);
        RestoreDC(dc, saved);
    }
    DeleteObject(region);
    SelectObject(buffer, old);
    DeleteObject(bitmap);
    DeleteDC(buffer);
    let brush = SelectObject(dc, GetStockObject(5));
    let pen = SelectObject(dc, GetStockObject(6));
    RoundRect(dc, r.left, r.top, r.right, r.bottom, 32, 32);
    SelectObject(dc, pen);
    SelectObject(dc, brush);
}
