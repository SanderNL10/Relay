//! Tray icon and its menu.

use crate::system::wide;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, ChangeWindowMessageFilterEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowExW, GetCursorPos, GetMessageW, GetWindowLongPtrW, LoadIconW, PostMessageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, TrackPopupMenu,
    TranslateMessage, ASFW_ANY, GWLP_USERDATA, HWND_MESSAGE, IDI_APPLICATION, MF_STRING, MSG, MSGFLT_ALLOW,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_APP, WM_CANCELMODE, WM_CLOSE, WM_DESTROY,
    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};

const TRAY_CLASS: &str = "RelaySlintTrayHost";
const WM_TRAY: u32 = WM_APP + 7;
const TRAY_UID: u32 = 201;
const CMD_OPEN: usize = 2001;
const CMD_TOGGLE: usize = 2002;
const CMD_HUD: usize = 2003;
const CMD_EXIT: usize = 2004;

static FLOATING_BAR_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_floating_bar_enabled(enabled: bool) {
    FLOATING_BAR_ENABLED.store(enabled, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug)]
pub enum TrayEvent {
    Open,
    ToggleClicker,
    ToggleHud,
    Exit,
}

pub struct TrayHandle {
    hwnd: isize,
    thread: Mutex<Option<JoinHandle<()>>>,
    pub rx: Receiver<TrayEvent>,
}

impl TrayHandle {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel();
        let (hwnd_tx, hwnd_rx) = mpsc::channel();

        let handle = std::thread::Builder::new()
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(ptr::null());
                let cls = wide(TRAY_CLASS);
                let wc = WNDCLASSW {
                    style: 0,
                    lpfnWndProc: Some(tray_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinst,
                    hIcon: ptr::null_mut(),
                    hCursor: ptr::null_mut(),
                    hbrBackground: ptr::null_mut(),
                    lpszMenuName: ptr::null(),
                    lpszClassName: cls.as_ptr(),
                };
                RegisterClassW(&wc);

                let hwnd = CreateWindowExW(
                    0,
                    cls.as_ptr(),
                    cls.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    ptr::null_mut(),
                    hinst,
                    ptr::null(),
                );
                let _ = hwnd_tx.send(hwnd as isize);
                if hwnd.is_null() {
                    return;
                }
                // Lets a normal copy wake this one when it runs as administrator.
                ChangeWindowMessageFilterEx(hwnd, WM_TRAY, MSGFLT_ALLOW, ptr::null_mut());

                let boxed = Box::new(tx);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(boxed) as isize);

                let icon = {
                    let i = LoadIconW(hinst, std::ptr::without_provenance::<u16>(1));
                    if !i.is_null() {
                        i
                    } else {
                        LoadIconW(ptr::null_mut(), IDI_APPLICATION)
                    }
                };
                let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = hwnd;
                nid.uID = TRAY_UID;
                nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
                nid.uCallbackMessage = WM_TRAY;
                nid.hIcon = icon;
                for (i, u) in crate::i18n::t("tray_tooltip")
                    .encode_utf16()
                    .take(127)
                    .enumerate()
                {
                    nid.szTip[i] = u;
                }
                Shell_NotifyIconW(NIM_ADD, &nid);

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .ok();

        let hwnd = hwnd_rx.recv().unwrap_or(0);
        Self {
            hwnd,
            thread: Mutex::new(handle),
            rx,
        }
    }

    pub fn shutdown(&self) {
        if self.hwnd != 0 {
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_CANCELMODE, 0, 0);
                PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
            }
        }
        if let Ok(mut guard) = self.thread.lock() {
            if let Some(h) = guard.take() {
                let _ = h.join();
            }
        }
    }
}

/// Shows the window of the Relay that is already running. False when there is none.
pub fn open_running() -> bool {
    unsafe {
        let cls = wide(TRAY_CLASS);
        let hwnd = FindWindowExW(HWND_MESSAGE, ptr::null_mut(), cls.as_ptr(), ptr::null());
        if hwnd.is_null() {
            return false;
        }
        AllowSetForegroundWindow(ASFW_ANY);
        PostMessageW(hwnd, WM_TRAY, 0, WM_LBUTTONUP as LPARAM);
        true
    }
}

unsafe extern "system" fn tray_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAY => {
            let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Sender<TrayEvent>;
            if p.is_null() {
                return 0;
            }
            let tx = &*p;
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                let _ = tx.send(TrayEvent::Open);
            } else if ev == WM_RBUTTONUP {
                let menu = CreatePopupMenu();
                if !menu.is_null() {
                    let s_open = wide(crate::i18n::t("tray_open"));
                    let s_tog = wide(crate::i18n::t("tray_toggle_clicker"));
                    let s_exit = wide(crate::i18n::t("tray_exit"));
                    AppendMenuW(menu, MF_STRING, CMD_OPEN, s_open.as_ptr());
                    AppendMenuW(menu, MF_STRING, CMD_TOGGLE, s_tog.as_ptr());
                    if FLOATING_BAR_ENABLED.load(Ordering::Relaxed) {
                        let s_hud = wide(crate::i18n::t("tray_toggle_hud"));
                        AppendMenuW(menu, MF_STRING, CMD_HUD, s_hud.as_ptr());
                    }
                    AppendMenuW(menu, MF_STRING, CMD_EXIT, s_exit.as_ptr());
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                        pt.x,
                        pt.y,
                        0,
                        hwnd,
                        ptr::null(),
                    ) as usize;
                    DestroyMenu(menu);
                    // Required by TrackPopupMenu docs so the menu dismisses reliably.
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                    match cmd {
                        CMD_OPEN => {
                            let _ = tx.send(TrayEvent::Open);
                        }
                        CMD_TOGGLE => {
                            let _ = tx.send(TrayEvent::ToggleClicker);
                        }
                        CMD_HUD => {
                            let _ = tx.send(TrayEvent::ToggleHud);
                        }
                        CMD_EXIT => {
                            let _ = tx.send(TrayEvent::Exit);
                        }
                        _ => {}
                    }
                }
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = TRAY_UID;
            Shell_NotifyIconW(NIM_DELETE, &nid);
            let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Sender<TrayEvent>;
            if !p.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(p));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
