use crate::wide;
use eframe::egui;
use std::{
    ptr::{null, null_mut},
    sync::mpsc,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const CALLBACK: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 2;
pub fn reopen() -> bool {
    let name = wide("doen444.Tray");
    unsafe {
        let handle = FindWindowW(name.as_ptr(), name.as_ptr());
        !handle.is_null() && PostMessageW(handle, SHOW, 0, 0) != 0
    }
}
pub enum Action {
    Open,
    Exit,
}
struct Handler {
    ctx: egui::Context,
    tx: mpsc::Sender<Action>,
    taskbar_created: u32,
    icon: NOTIFYICONDATAW,
    available: std::cell::Cell<bool>,
}
pub struct Tray {
    handler: Box<Handler>,
    rx: mpsc::Receiver<Action>,
}
impl Tray {
    pub fn new(ctx: &egui::Context) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = wide("doen444.Tray");
            let window_class = WNDCLASSW {
                lpfnWndProc: Some(window),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&window_class) == 0 {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let data = &include_bytes!("../logo.ico")[22..];
            let hicon =
                CreateIconFromResourceEx(data.as_ptr(), data.len() as u32, 1, 0x30000, 24, 24, 0);
            let mut icon = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: CALLBACK,
                hIcon: hicon,
                ..Default::default()
            };
            let name = wide("doen444 • Open downloads");
            icon.szTip[..name.len()].copy_from_slice(&name);
            let mut handler = Box::new(Handler {
                ctx: ctx.clone(),
                tx,
                taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
                available: std::cell::Cell::new(false),
                icon,
            });
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&mut *handler as *mut Handler) as isize,
            );
            let tray = Self { handler, rx };
            tray.handler
                .available
                .set(!hicon.is_null() && Shell_NotifyIconW(NIM_ADD, &tray.handler.icon) != 0);
            Some(tray)
        }
    }
    pub fn available(&self) -> bool {
        self.handler.available.get()
    }
    pub fn next(&self) -> Option<Action> {
        self.rx.try_recv().ok()
    }
    pub fn update(&mut self, active: usize) {
        let text = if active == 0 {
            "doen444 • Open downloads".to_string()
        } else {
            format!("doen444 • {active} active downloads")
        };
        let tip = wide(&text);
        self.handler.icon.szTip.fill(0);
        self.handler.icon.szTip[..tip.len()].copy_from_slice(&tip);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &self.handler.icon);
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let icon = &self.handler.icon;
            Shell_NotifyIconW(NIM_DELETE, icon);
            SetWindowLongPtrW(icon.hWnd, GWLP_USERDATA, 0);
            DestroyWindow(icon.hWnd);
            if !icon.hIcon.is_null() {
                DestroyIcon(icon.hIcon);
            }
        }
    }
}
unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    let handler = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Handler;
    if let Some(handler) = handler.as_ref() {
        if msg == handler.taskbar_created && msg != 0 {
            handler
                .available
                .set(Shell_NotifyIconW(NIM_ADD, &handler.icon) != 0);
            if !handler.available.get() {
                let _ = handler.tx.send(Action::Open);
                handler.ctx.request_repaint();
            }
            return 0;
        }
        if msg == SHOW {
            let _ = handler.tx.send(Action::Open);
            handler.ctx.request_repaint();
            return 0;
        }
        if msg == CALLBACK {
            let action = match l as u32 {
                WM_LBUTTONUP => Some(Action::Open),
                WM_RBUTTONUP => menu(hwnd),
                _ => None,
            };
            if let Some(action) = action {
                let _ = handler.tx.send(action);
                handler.ctx.request_repaint();
            }
            return 0;
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}
unsafe fn menu(hwnd: HWND) -> Option<Action> {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return None;
    }
    AppendMenuW(menu, MF_STRING, 1, wide("Open doen444").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, 2, wide("Exit doen444").as_ptr());
    let mut point = POINT::default();
    GetCursorPos(&mut point);
    SetForegroundWindow(hwnd);
    let command = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
        point.x,
        point.y,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(menu);
    PostMessageW(hwnd, WM_NULL, 0, 0);
    match command {
        1 => Some(Action::Open),
        2 => Some(Action::Exit),
        _ => None,
    }
}
#[test]
fn tray_click_restores_window() {
    let ctx = egui::Context::default();
    let tray = Tray::new(&ctx).unwrap();
    let hwnd = tray.handler.icon.hWnd;
    unsafe {
        SendMessageW(hwnd, CALLBACK, 1, WM_LBUTTONUP as isize);
    }
    assert!(matches!(tray.next(), Some(Action::Open)));
    drop(tray);
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
}
