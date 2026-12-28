//! Mouse, keyboard, timing and window helpers.

use crate::data::types::WindowInfo;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, ERROR_ACCESS_DENIED, FILETIME, HWND, LPARAM, LRESULT, POINT,
    RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, DeleteObject, ScreenToClient, SetWindowRgn,
};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::SetProcessWorkingSetSizeEx;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetSystemTimes,
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    ProcessPowerThrottling,
    SetProcessInformation, SetThreadPriority,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
    THREAD_PRIORITY_ABOVE_NORMAL,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
    MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, VK_CONTROL, VK_MENU,
    VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, EnumWindows, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, WindowFromPoint, HHOOK, MSG, MSLLHOOKSTRUCT, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WH_MOUSE_LL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_RBUTTONUP,
};

pub struct HighResTimerGuard;
impl HighResTimerGuard {
    pub fn new() -> Self {
        unsafe { timeBeginPeriod(1) };
        Self
    }
}
impl Drop for HighResTimerGuard {
    fn drop(&mut self) {
        unsafe { timeEndPeriod(1) };
    }
}

/// Hints Windows to trim cold initialization pages from the working set.
pub fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0);
    }
}

/// Sleeps for `dur` in ~2 ms check slices. Only the final ~1 ms is spun, so
/// stop latency stays at ~2-3 ms without burning a full core on short waits.
fn sleep_duration_interruptible(dur: Duration, stop: &AtomicBool) -> bool {
    if dur.is_zero() {
        return !stop.load(Ordering::Relaxed);
    }
    let Some(deadline) = Instant::now().checked_add(dur) else {
        return !stop.load(Ordering::Relaxed);
    };
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let now = Instant::now();
        let Some(rem) = deadline.checked_duration_since(now) else {
            return true;
        };
        if rem > Duration::from_millis(2) {
            std::thread::sleep(Duration::from_millis(2));
        } else if rem > Duration::from_millis(1) {
            std::thread::sleep(rem - Duration::from_millis(1));
        } else {
            std::thread::yield_now();
        }
    }
}

pub fn sleep_interruptible(ms: u64, stop: &AtomicBool) -> bool {
    if ms == 0 {
        return !stop.load(Ordering::Relaxed);
    }
    sleep_duration_interruptible(Duration::from_millis(ms), stop)
}

/// Returns true when `(cx, cy)` lies inside the virtual desktop's top-left failsafe corner.
#[inline]
pub fn is_in_failsafe_corner(cx: i32, cy: i32, vs: VirtualScreen) -> bool {
    cx >= vs.x && cx <= vs.x.saturating_add(4) && cy >= vs.y && cy <= vs.y.saturating_add(4)
}

/// Returns true when the cursor is parked in the top-left corner failsafe zone.
/// Returns false if `GetCursorPos` fails (e.g. locked or UAC desktop).
#[inline]
pub fn in_failsafe_corner() -> bool {
    let Some((cx, cy)) = get_cursor_pos_checked() else {
        return false;
    };
    is_in_failsafe_corner(cx, cy, VirtualScreen::current())
}

/// Paced interruptible sleep for macro waits. When `corner_failsafe` is on,
/// the cursor corner is checked at least every 25 ms and `stop` is set if the
/// failsafe trips, so long waits end immediately.
pub fn sleep_until_checked(deadline: Instant, stop: &AtomicBool, corner_failsafe: bool) -> bool {
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let now = Instant::now();
        let Some(rem) = deadline.checked_duration_since(now) else {
            return true;
        };
        if corner_failsafe && in_failsafe_corner() {
            stop.store(true, Ordering::SeqCst);
            return false;
        }
        let slice = if corner_failsafe {
            rem.min(Duration::from_millis(25))
        } else {
            rem
        };
        if !sleep_duration_interruptible(slice, stop) {
            return false;
        }
    }
}

pub fn sleep_interruptible_checked(ms: u64, stop: &AtomicBool, corner_failsafe: bool) -> bool {
    if ms == 0 {
        if corner_failsafe && in_failsafe_corner() {
            stop.store(true, Ordering::SeqCst);
            return false;
        }
        return !stop.load(Ordering::Relaxed);
    }
    match Instant::now().checked_add(Duration::from_millis(ms)) {
        Some(deadline) => sleep_until_checked(deadline, stop, corner_failsafe),
        None => !stop.load(Ordering::Relaxed),
    }
}

pub fn get_cursor_pos() -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut pt) };
    (pt.x, pt.y)
}

/// Returns `Some((x, y))` on success, or `None` when `GetCursorPos` fails.
pub fn get_cursor_pos_checked() -> Option<(i32, i32)> {
    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        return None;
    }
    Some((pt.x, pt.y))
}

/// Returns true if the screen point lies over a window belonging to this Relay process.
pub fn is_point_in_own_window(x: i32, y: i32) -> bool {
    unsafe {
        let hwnd = WindowFromPoint(POINT { x, y });
        if hwnd.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid != 0 && pid == GetCurrentProcessId()
    }
}

pub fn is_own_window_foreground() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid != 0 && pid == GetCurrentProcessId()
    }
}

pub fn is_vk_down(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

pub fn current_modifiers() -> u32 {
    let mut m = 0u32;
    if is_vk_down(VK_CONTROL as i32) {
        m |= 1;
    }
    if is_vk_down(VK_SHIFT as i32) {
        m |= 2;
    }
    if is_vk_down(VK_MENU as i32) {
        m |= 4;
    }
    m
}

/// Cached virtual-screen geometry. Normalizing coordinates with this avoids four
/// `GetSystemMetrics` calls per absolute mouse move inside the clicker hot loop.
#[derive(Clone, Copy, Debug)]
pub struct VirtualScreen {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl VirtualScreen {
    pub fn current() -> Self {
        unsafe {
            Self {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                w: GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                h: GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            }
        }
    }

    pub fn normalize(&self, x: i32, y: i32) -> (i32, i32) {
        // Pixel-center mapping avoids truncation landing 1px left/up on wide desktops.
        let nx = if self.w > 0 {
            let dx = (x as i64 - self.x as i64).clamp(0, (self.w - 1) as i64);
            (((dx * 2 + 1) * 65536) / (2 * self.w as i64)).clamp(0, 65535) as i32
        } else {
            0
        };
        let ny = if self.h > 0 {
            let dy = (y as i64 - self.y as i64).clamp(0, (self.h - 1) as i64);
            (((dy * 2 + 1) * 65536) / (2 * self.h as i64)).clamp(0, 65535) as i32
        } else {
            0
        };
        (nx, ny)
    }
}

pub fn empty_input() -> INPUT {
    // All-zero is a valid bit pattern for the Win32 INPUT union.
    unsafe { std::mem::zeroed() }
}

pub fn mouse_input(flags: u32, dx: i32, dy: i32, data: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Returns `(down_flags, up_flags, mouse_data)` for a button (0..=4).
/// Down and up are always distinct flags and are never combined in one INPUT.
pub fn mouse_button_flags(button: u8) -> (u32, u32, u32) {
    match button {
        1 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        2 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        3 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
        4 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
        _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
    }
}

pub fn mouse_down_input(button: u8) -> INPUT {
    let (down, _, data) = mouse_button_flags(button);
    mouse_input(down, 0, 0, data)
}

pub fn mouse_up_input(button: u8) -> INPUT {
    let (_, up, data) = mouse_button_flags(button);
    mouse_input(up, 0, 0, data)
}

/// Moves to an absolute point and presses the button in one mouse event.
/// The matching UP event is still always a separate INPUT entry.
pub fn mouse_move_down_input(nx: i32, ny: i32, button: u8) -> INPUT {
    let (down, _, data) = mouse_button_flags(button);
    mouse_input(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | down,
        nx,
        ny,
        data,
    )
}

/// Sends a pre-built INPUT batch in one syscall. Returns the count inserted by Windows.
pub fn send_inputs(buf: &[INPUT]) -> u32 {
    if buf.is_empty() {
        return 0;
    }
    unsafe { SendInput(buf.len() as u32, buf.as_ptr(), std::mem::size_of::<INPUT>() as i32) }
}

fn send_mouse(flags: u32, dx: i32, dy: i32, data: u32) -> u32 {
    send_inputs(&[mouse_input(flags, dx, dy, data)])
}

pub fn move_mouse_abs(x: i32, y: i32) {
    let vs = VirtualScreen::current();
    let (nx, ny) = vs.normalize(x, y);
    send_mouse(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        nx,
        ny,
        0,
    );
}

pub fn mouse_button_down(button: u8) {
    let (down, _, data) = mouse_button_flags(button);
    send_mouse(down, 0, 0, data);
}

/// Best-effort bounded retry for a button release. Used on stop and partial-send
/// recovery so a click can never stay logically pressed if the desktop briefly rejects input.
pub fn force_button_up(button: u8) {
    let (_, up, data) = mouse_button_flags(button);
    for attempt in 0..8 {
        if send_mouse(up, 0, 0, data) != 0 {
            return;
        }
        if attempt < 7 {
            if attempt < 2 {
                std::thread::yield_now();
            } else {
                // Give a briefly blocked desktop time to accept the release.
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

/// RAII mouse button hold. Drop always sends the matching UP event, even on early break/panic.
pub struct MouseButtonGuard {
    button: u8,
    released: bool,
}

impl MouseButtonGuard {
    pub fn down(button: u8) -> Self {
        mouse_button_down(button);
        Self {
            button,
            released: false,
        }
    }

    pub fn release(mut self) {
        self.send_up();
    }

    fn send_up(&mut self) {
        if !self.released {
            self.released = true;
            force_button_up(self.button);
        }
    }
}

impl Drop for MouseButtonGuard {
    fn drop(&mut self) {
        self.send_up();
    }
}

pub fn mouse_click_checked(button: u8, hold_ms: u32, stop: &AtomicBool, corner_failsafe: bool) {
    if hold_ms == 0 {
        // Single-syscall press/release pair (separate INPUT entries).
        let batch = [mouse_down_input(button), mouse_up_input(button)];
        if send_inputs(&batch) == 1 {
            // Partial send: only DOWN was inserted; release it immediately.
            force_button_up(button);
        }
        return;
    }
    let guard = MouseButtonGuard::down(button);
    let _ = sleep_interruptible_checked(hold_ms as u64, stop, corner_failsafe);
    guard.release();
}

const DRAG_STEP_MS: u32 = 10;
/// Shorter drags are often missed by apps that wait for a small move before starting one.
const MIN_DRAG_MS: u32 = 80;

/// Points from `from` to `to`, one per `DRAG_STEP_MS`, always ending exactly on `to`.
fn drag_path(from: (i32, i32), to: (i32, i32), hold_ms: u32) -> Vec<(i32, i32)> {
    let count = (hold_ms.max(MIN_DRAG_MS) / DRAG_STEP_MS) as i64;
    let at = |a: i32, b: i32, i: i64| (a as i64 + (b as i64 - a as i64) * i / count) as i32;
    (1..=count).map(|i| (at(from.0, to.0, i), at(from.1, to.1, i))).collect()
}

/// Holds `button` while moving from one screen point to another.
pub fn mouse_drag_checked(
    button: u8,
    from: (i32, i32),
    to: (i32, i32),
    hold_ms: u32,
    stop: &AtomicBool,
    corner_failsafe: bool,
) {
    move_mouse_abs(from.0, from.1);
    let guard = MouseButtonGuard::down(button);
    for (x, y) in drag_path(from, to, hold_ms) {
        if !sleep_interruptible_checked(DRAG_STEP_MS as u64, stop, corner_failsafe) {
            break;
        }
        move_mouse_abs(x, y);
    }
    guard.release();
}

/// Same as [`mouse_drag_checked`], for a background window.
pub fn post_bg_drag(hwnd: isize, button: u8, from: (i32, i32), to: (i32, i32), hold_ms: u32, stop: &AtomicBool) {
    let Some(mut guard) = BgMouseButtonGuard::down(hwnd, button, from.0, from.1) else {
        return;
    };
    let held = bg_button_messages(button).map_or(0, |(_, _, down, _)| down & 0xFFFF);
    for (x, y) in drag_path(from, to, hold_ms) {
        if !sleep_interruptible(DRAG_STEP_MS as u64, stop) {
            break;
        }
        let mut pt = POINT { x, y };
        if unsafe { ScreenToClient(hwnd as HWND, &mut pt) } == 0 {
            break;
        }
        let Some(lparam) = pack_client_lparam(pt.x, pt.y) else { break };
        guard.lparam = lparam;
        unsafe { PostMessageW(hwnd as HWND, WM_MOUSEMOVE, held, lparam) };
    }
    guard.release();
}

/// One turn of the mouse wheel.
#[derive(Clone, Copy, Debug)]
pub struct WheelTurn {
    pub delta: i32,
    pub x: i32,
    pub y: i32,
}

thread_local! {
    static WHEEL_TURNS: RefCell<Vec<WheelTurn>> = const { RefCell::new(Vec::new()) };
}

/// Listens to the mouse wheel, which unlike buttons cannot be polled. Belongs to one thread.
pub struct WheelListener(HHOOK);

impl WheelListener {
    pub fn new() -> Self {
        unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            if code >= 0 && wparam as u32 == WM_MOUSEWHEEL {
                let info = &*(lparam as *const MSLLHOOKSTRUCT);
                let turn = WheelTurn {
                    delta: (info.mouseData >> 16) as i16 as i32,
                    x: info.pt.x,
                    y: info.pt.y,
                };
                WHEEL_TURNS.with_borrow_mut(|turns| turns.push(turn));
            }
            CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
        }
        WHEEL_TURNS.with_borrow_mut(Vec::clear);
        Self(unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(std::ptr::null()), 0) })
    }

    /// Waits up to `ms` and returns the wheel turns since the last call. Must be called often:
    /// Windows holds back mouse events until this thread has seen them.
    pub fn wait(&self, ms: u32) -> Vec<WheelTurn> {
        let deadline = Instant::now() + Duration::from_millis(ms as u64);
        unsafe {
            loop {
                let left = deadline.saturating_duration_since(Instant::now()).as_millis() as u32;
                MsgWaitForMultipleObjectsEx(0, std::ptr::null(), left, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {}
                if left == 0 {
                    break;
                }
            }
        }
        WHEEL_TURNS.take()
    }
}

impl Drop for WheelListener {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { UnhookWindowsHookEx(self.0) };
        }
    }
}

/// `None` when the process no longer exists.
fn is_process_elevated(pid: u32) -> Option<bool> {
    unsafe {
        // Being refused access means the process has more rights than Relay.
        let refused = || (GetLastError() == ERROR_ACCESS_DENIED).then_some(true);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return refused();
        }
        let mut token = std::ptr::null_mut();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        let result = if opened == 0 {
            refused()
        } else {
            let mut info = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut len = 0;
            let size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
            let ok = GetTokenInformation(token, TokenElevation, &mut info as *mut _ as _, size, &mut len);
            CloseHandle(token);
            (ok != 0).then_some(info.TokenIsElevated != 0)
        };
        CloseHandle(process);
        result
    }
}

/// Whether Windows will ignore Relay's input for this window (or the active one when `None`),
/// because that app runs as administrator and Relay does not.
pub fn is_input_blocked_by_admin(target: Option<isize>) -> bool {
    unsafe {
        let hwnd = target.map_or_else(|| GetForegroundWindow(), |h| h as HWND);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid != 0
            && pid != GetCurrentProcessId()
            && is_process_elevated(pid) == Some(true)
            && is_process_elevated(GetCurrentProcessId()) == Some(false)
    }
}

static POWER_THROTTLING_INIT: Once = Once::new();

/// Opts this process out of Windows power throttling once per process.
/// Windows 11 accepts EXECUTION_SPEED | IGNORE_TIMER_RESOLUTION; Windows 10 1709+
/// rejects the Win11-only bit and falls back to EXECUTION_SPEED only; older Windows 10
/// builds reject both and are ignored cleanly.
pub fn disable_power_throttling_once() {
    POWER_THROTTLING_INIT.call_once(|| unsafe {
        let proc = GetCurrentProcess();
        let size = std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;
        let win11 = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            StateMask: 0,
        };
        let ok = SetProcessInformation(
            proc,
            ProcessPowerThrottling,
            &win11 as *const _ as *mut core::ffi::c_void,
            size,
        );
        if ok == 0 {
            let win10 = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: 0,
            };
            let _ = SetProcessInformation(
                proc,
                ProcessPowerThrottling,
                &win10 as *const _ as *mut core::ffi::c_void,
                size,
            );
        }
    });
}

/// Raises the calling worker thread slightly above normal priority. Kept below
/// HIGHEST/TIME_CRITICAL so the UI and desktop input threads never starve.
pub fn raise_thread_priority() {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}

pub fn mouse_scroll(delta: i32) {
    send_mouse(MOUSEEVENTF_WHEEL, 0, 0, delta as u32);
}

/// Virtual keys whose scan codes live in the extended (E0-prefixed) range.
/// Without `KEYEVENTF_EXTENDEDKEY` they are injected as their numpad twins.
#[inline]
fn is_extended_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x21..=0x28 // PgUp, PgDn, End, Home, arrows
            | 0x2D | 0x2E // Insert, Delete
            | 0x5B..=0x5D // LWin, RWin, Apps
            | 0x6F // Numpad /
            | 0x90 // NumLock
            | 0xA3 | 0xA5 // RCtrl, RAlt
    )
}

fn key_event_flags(vk: u16, down: bool) -> u32 {
    let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
    if is_extended_vk(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    flags
}

pub fn send_key_vk(vk: u16, down: bool) {
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
    let flags = key_event_flags(vk, down);
    let inp = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(1, &inp, std::mem::size_of::<INPUT>() as i32) };
}

pub fn force_key_up(vk: u16) {
    if vk == 0 {
        return;
    }
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
    let flags = key_event_flags(vk, false);
    let inp = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    for attempt in 0..8 {
        if unsafe { SendInput(1, &inp, std::mem::size_of::<INPUT>() as i32) } != 0 {
            return;
        }
        if attempt < 7 {
            if attempt < 2 {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

struct KeyComboGuard {
    vks: [u16; 4],
    len: usize,
}

impl KeyComboGuard {
    fn new() -> Self {
        Self { vks: [0; 4], len: 0 }
    }

    fn press(&mut self, vk: u16) {
        if vk == 0 || self.len >= self.vks.len() {
            return;
        }
        self.vks[self.len] = vk;
        self.len += 1;
        send_key_vk(vk, true);
    }
}

impl Drop for KeyComboGuard {
    fn drop(&mut self) {
        for i in (0..self.len).rev() {
            force_key_up(self.vks[i]);
        }
    }
}

pub fn press_key_combo_checked(
    vk: u32,
    mods: u32,
    hold_ms: u32,
    stop: &AtomicBool,
    corner_failsafe: bool,
) {
    let mut guard = KeyComboGuard::new();
    if (mods & 1) != 0 {
        guard.press(VK_CONTROL);
    }
    if (mods & 2) != 0 {
        guard.press(VK_SHIFT);
    }
    if (mods & 4) != 0 {
        guard.press(VK_MENU);
    }
    if vk != 0 {
        guard.press(vk as u16);
    }
    if hold_ms > 0 {
        let _ = sleep_interruptible_checked(hold_ms as u64, stop, corner_failsafe);
    }
    // guard drops here and releases key + modifiers in reverse order.
}

pub fn type_unicode_text(text: &str, stop: &AtomicBool) {
    for unit in text.encode_utf16() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let down = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let up = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let arr = [down, up];
        let sent = unsafe { SendInput(2, arr.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
        if sent == 1 {
            // Partial send: only DOWN was inserted; retry UP so the key cannot stick.
            for attempt in 0..8 {
                if unsafe { SendInput(1, &up, std::mem::size_of::<INPUT>() as i32) } != 0 {
                    break;
                }
                if attempt < 7 {
                    if attempt < 2 {
                        std::thread::yield_now();
                    } else {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            }
        }
    }
}

/// Packs signed 16-bit client coordinates into a Win32 mouse message `LPARAM`.
/// Returns `None` if either coordinate overflows `-32768..=32767`.
#[inline]
pub fn pack_client_lparam(x: i32, y: i32) -> Option<isize> {
    if !(-32768..=32767).contains(&x) || !(-32768..=32767).contains(&y) {
        return None;
    }
    Some(((y as isize & 0xFFFF) << 16) | (x as isize & 0xFFFF))
}

#[inline]
pub fn is_window_valid(hwnd: isize) -> bool {
    let h = hwnd as HWND;
    !h.is_null() && unsafe { IsWindow(h) != 0 }
}

fn bg_button_messages(button: u8) -> Option<(u32, u32, usize, usize)> {
    // WM_LBUTTON*/WM_RBUTTON*/WM_MBUTTON*; WM_XBUTTONDOWN=0x020B,
    // WM_XBUTTONUP=0x020C with XBUTTON1/2 in the high word and MK_XBUTTON* down.
    Some(match button {
        0 => (WM_LBUTTONDOWN, WM_LBUTTONUP, 0x0001usize, 0usize),
        1 => (WM_RBUTTONDOWN, WM_RBUTTONUP, 0x0002usize, 0usize),
        2 => (WM_MBUTTONDOWN, WM_MBUTTONUP, 0x0010usize, 0usize),
        3 => (0x020Bu32, 0x020Cu32, 0x0020usize | (1usize << 16), 1usize << 16),
        4 => (0x020Bu32, 0x020Cu32, 0x0040usize | (2usize << 16), 2usize << 16),
        _ => return None,
    })
}

fn post_bg_button_up_retry(h: HWND, up_msg: u32, wp_up: usize, lparam: isize) -> bool {
    for attempt in 0..8 {
        if unsafe { PostMessageW(h, up_msg, wp_up, lparam) != 0 } {
            return true;
        }
        if attempt < 7 {
            if attempt < 2 {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
    // WM_CANCELMODE (0x001F): ask the window to cancel any captured press.
    unsafe { PostMessageW(h, 0x001Fu32, 0, 0) };
    false
}

/// RAII background-window button hold. Drop always posts the matching UP message.
pub struct BgMouseButtonGuard {
    hwnd: isize,
    up_msg: u32,
    wp_up: usize,
    lparam: isize,
    released: bool,
}

impl BgMouseButtonGuard {
    pub fn down(hwnd: isize, button: u8, screen_x: i32, screen_y: i32) -> Option<Self> {
        let h = hwnd as HWND;
        if h.is_null() || unsafe { IsWindow(h) == 0 || IsIconic(h) != 0 } {
            return None;
        }
        let mut pt = POINT {
            x: screen_x,
            y: screen_y,
        };
        if unsafe { ScreenToClient(h, &mut pt) } == 0 {
            return None;
        }
        let lparam = pack_client_lparam(pt.x, pt.y)?;
        let (down_msg, up_msg, wp_down, wp_up) = bg_button_messages(button)?;
        if unsafe { PostMessageW(h, down_msg, wp_down, lparam) == 0 } {
            return None;
        }
        Some(Self {
            hwnd,
            up_msg,
            wp_up,
            lparam,
            released: false,
        })
    }

    pub fn release(mut self) {
        self.send_up();
    }

    fn send_up(&mut self) {
        if !self.released {
            self.released = true;
            let h = self.hwnd as HWND;
            if !h.is_null() && unsafe { IsWindow(h) != 0 } {
                let _ = post_bg_button_up_retry(h, self.up_msg, self.wp_up, self.lparam);
            }
        }
    }
}

impl Drop for BgMouseButtonGuard {
    fn drop(&mut self) {
        self.send_up();
    }
}

pub fn post_bg_click(hwnd: isize, button: u8, screen_x: i32, screen_y: i32) -> bool {
    let h = hwnd as HWND;
    if h.is_null() || unsafe { IsWindow(h) == 0 || IsIconic(h) != 0 } {
        return false;
    }
    let mut pt = POINT {
        x: screen_x,
        y: screen_y,
    };
    if unsafe { ScreenToClient(h, &mut pt) } == 0 {
        return false;
    }
    let Some(lparam) = pack_client_lparam(pt.x, pt.y) else {
        return false;
    };
    let Some((down_msg, up_msg, wp_down, wp_up)) = bg_button_messages(button) else {
        return false;
    };
    let down_ok = unsafe { PostMessageW(h, down_msg, wp_down, lparam) != 0 };
    if !down_ok {
        return false;
    }
    // DOWN was queued: retry UP so the target cannot stay logically pressed.
    post_bg_button_up_retry(h, up_msg, wp_up, lparam)
}

/// Posts a single WM_KEYDOWN or WM_KEYUP with a complete lParam: repeat count,
/// scan code (bits 16-23) and the extended-key bit (bit 24).
fn post_bg_key_event(hwnd: isize, vk: u32, down: bool) -> bool {
    let h = hwnd as HWND;
    if h.is_null() || unsafe { IsWindow(h) == 0 } {
        return false;
    }
    let vk16 = vk as u16;
    let scan = (unsafe { MapVirtualKeyW(vk16 as u32, MAPVK_VK_TO_VSC) } as isize) & 0xFF;
    let ext: isize = if is_extended_vk(vk16) { 1 } else { 0 };
    let mut lparam = 1 | (scan << 16) | (ext << 24);
    if !down {
        lparam |= (1isize << 30) | (1isize << 31);
    }
    let msg = if down { WM_KEYDOWN } else { WM_KEYUP };
    unsafe { PostMessageW(h, msg, vk as usize, lparam) != 0 }
}

pub fn post_bg_key(hwnd: isize, vk: u32) -> bool {
    let down = post_bg_key_event(hwnd, vk, true);
    let up = post_bg_key_event(hwnd, vk, false);
    down && up
}

/// Posts a key with Ctrl/Shift/Alt (bits 0/1/2) held around it to a background window.
pub fn post_bg_key_combo(hwnd: isize, vk: u32, mods: u32) -> bool {
    let mut held = [0u32; 3];
    let mut held_len = 0usize;
    let mut ok = true;
    for (bit, mod_vk) in [(1u32, VK_CONTROL), (2, VK_SHIFT), (4, VK_MENU)] {
        if (mods & bit) != 0 {
            let m = mod_vk as u32;
            held[held_len] = m;
            held_len += 1;
            if !post_bg_key_event(hwnd, m, true) {
                ok = false;
                break;
            }
        }
    }
    if ok {
        ok = post_bg_key(hwnd, vk);
    }
    for i in (0..held_len).rev() {
        if !post_bg_key_event(hwnd, held[i], false) {
            ok = false;
        }
    }
    ok
}

/// Types text into a background window by posting one WM_CHAR per UTF-16 unit.
pub fn post_bg_text(hwnd: isize, text: &str, stop: &AtomicBool) -> bool {
    let h = hwnd as HWND;
    if h.is_null() || unsafe { IsWindow(h) == 0 } {
        return false;
    }
    let mut ok = true;
    for unit in text.encode_utf16() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if unsafe { PostMessageW(h, WM_CHAR, unit as usize, 1) } == 0 {
            ok = false;
            break;
        }
    }
    ok
}

/// Posts a mouse-wheel event to a background window (WM_MOUSEWHEEL uses screen coordinates).
pub fn post_bg_scroll(hwnd: isize, delta: i32, screen_x: i32, screen_y: i32) -> bool {
    let h = hwnd as HWND;
    if h.is_null() || unsafe { IsWindow(h) == 0 } {
        return false;
    }
    let wparam = ((delta as i16 as u16) as usize) << 16;
    let lparam = ((screen_y as isize & 0xFFFF) << 16) | (screen_x as isize & 0xFFFF);
    unsafe { PostMessageW(h, WM_MOUSEWHEEL, wparam, lparam) != 0 }
}

pub fn enumerate_windows(self_hwnd: isize) -> Vec<WindowInfo> {
    struct Ctx {
        self_hwnd: isize,
        out: Vec<WindowInfo>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut Ctx);
        if hwnd as isize == ctx.self_hwnd || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if got > 0 {
            let title = String::from_utf16_lossy(&buf[..got as usize]);
            if !title.trim().is_empty() && title != "Program Manager" {
                ctx.out.push(WindowInfo {
                    hwnd: hwnd as isize,
                    title,
                });
            }
        }
        1
    }
    let mut ctx = Ctx {
        self_hwnd,
        out: Vec::new(),
    };
    unsafe { EnumWindows(Some(cb), &mut ctx as *mut Ctx as LPARAM) };
    ctx.out
}

/// Returns `(idle_ticks, total_ticks)` from Win32 `GetSystemTimes` (100ns units).
/// Note: Windows `kernel_time` already includes `idle_time`, so `total = kernel + user`.
pub fn system_cpu_times() -> Option<(u64, u64)> {
    let mut idle = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut kernel = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut user = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    if ok == 0 {
        return None;
    }
    let to_u64 = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    let i = to_u64(idle);
    let k = to_u64(kernel);
    let u = to_u64(user);
    Some((i, k.saturating_add(u)))
}

/// Applies Fluent-spec rounded corners to all visible top-level windows owned by this process:
/// - Windows 11: native DWM `DWMWCP_ROUND` (8px, hardware anti-aliased + native drop shadow).
/// - Windows 10 fallback (when DWM attribute 33 is unsupported): subtle 6px DPI-scaled `SetWindowRgn`.
pub fn apply_rounded_corners_to_own_windows() {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let my_pid = lparam as u32;
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == my_pid && IsWindowVisible(hwnd) != 0 {
            let pref = DWMWCP_ROUND;
            let hr = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &pref as *const _ as *const std::ffi::c_void,
                std::mem::size_of_val(&pref) as u32,
            );
            if hr == 0 {
                // Disable DWM outer rim (DWMWA_COLOR_NONE = 0xFFFFFFFE) so Slint draws one crisp border.
                let border_color: u32 = 0xFFFF_FFFE;
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_BORDER_COLOR as u32,
                    &border_color as *const _ as *const std::ffi::c_void,
                    std::mem::size_of_val(&border_color) as u32,
                );
            } else {
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if GetWindowRect(hwnd, &mut rc) != 0 {
                    let w = (rc.right - rc.left).max(1);
                    let h = (rc.bottom - rc.top).max(1);
                    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                    let diam = ((16 * dpi) + 48) / 96; // 8px logical radius matching Win11 DWMWCP_ROUND
                    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, diam, diam);
                    if !rgn.is_null() {
                        // SetWindowRgn owns the region only on success.
                        if SetWindowRgn(hwnd, rgn, 1) == 0 {
                            DeleteObject(rgn as _);
                        }
                    }
                }
            }
        }
        1
    }
    unsafe {
        let pid = GetCurrentProcessId();
        EnumWindows(Some(cb), pid as LPARAM);
    }
}

/// Disables or restores Windows DWM hide/show fade animations on Relay's top-level windows
/// so hiding Relay before freezing the screen leaves zero ghost frame.
pub fn set_own_windows_transitions_disabled(disabled: bool) {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let my_pid = (lparam & 0xFFFF_FFFF) as u32;
        let val: i32 = if (lparam >> 32) != 0 { 1 } else { 0 };
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == my_pid {
            const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                &val as *const i32 as *const std::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
        1
    }
    unsafe {
        let pid = GetCurrentProcessId() as isize;
        let param = pid | (if disabled { 1isize << 32 } else { 0 });
        EnumWindows(Some(cb), param);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_path_moves_steadily_and_ends_on_target() {
        let path = drag_path((100, 200), (-300, 40), 200);
        assert_eq!(path.last(), Some(&(-300, 40)));
        assert!(path.windows(2).all(|w| w[1].0 < w[0].0 && w[1].1 <= w[0].1));
        // A zero hold still takes long enough for apps to notice the drag.
        assert!(drag_path((0, 0), (10, 10), 0).len() > 1);
    }


    #[test]
    fn extended_keys_get_extended_flag() {
        for vk in [
            0x21u16, 0x25, 0x26, 0x28, 0x2D, 0x2E, 0x5B, 0x5C, 0x5D, 0x6F, 0x90, 0xA3, 0xA5,
        ] {
            assert!(is_extended_vk(vk), "vk {vk:#X} should be extended");
            assert_eq!(key_event_flags(vk, true), KEYEVENTF_EXTENDEDKEY);
            assert_eq!(
                key_event_flags(vk, false),
                KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
            );
        }
        for vk in [0x0Du16, 0x20, 0x41, 0x70, 0xA0, 0xA2, 0xA4] {
            assert!(!is_extended_vk(vk), "vk {vk:#X} should not be extended");
            assert_eq!(key_event_flags(vk, true), 0);
            assert_eq!(key_event_flags(vk, false), KEYEVENTF_KEYUP);
        }
    }

    #[test]
    fn interruptible_sleep_honors_stop_and_deadline() {
        let stop = AtomicBool::new(false);
        assert!(sleep_interruptible(0, &stop));
        let t0 = Instant::now();
        assert!(sleep_interruptible(5, &stop));
        assert!(t0.elapsed() >= Duration::from_millis(5));
        let stopped = AtomicBool::new(true);
        assert!(!sleep_interruptible(1000, &stopped));
    }

    #[test]
    fn failsafe_corner_uses_virtual_screen_origin() {
        let multi = VirtualScreen {
            x: -1920,
            y: -1080,
            w: 3840,
            h: 2160,
        };
        assert!(!is_in_failsafe_corner(-500, -200, multi));
        assert!(!is_in_failsafe_corner(0, 0, multi));
        assert!(is_in_failsafe_corner(-1920, -1080, multi));
        assert!(is_in_failsafe_corner(-1918, -1078, multi));
        assert!(!is_in_failsafe_corner(-1915, -1080, multi));

        let single = VirtualScreen {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        assert!(is_in_failsafe_corner(0, 0, single));
        assert!(is_in_failsafe_corner(4, 4, single));
        assert!(!is_in_failsafe_corner(5, 0, single));
    }

    #[test]
    fn pack_client_lparam_rejects_overflow() {
        assert_eq!(pack_client_lparam(0, 0), Some(0));
        assert_eq!(pack_client_lparam(10, 20), Some((20 << 16) | 10));
        assert_eq!(pack_client_lparam(-32768, 32767), Some((0x7FFF << 16) | 0x8000));
        assert_eq!(pack_client_lparam(32768, 0), None);
        assert_eq!(pack_client_lparam(0, -32769), None);
        assert!(!post_bg_click(0, 0, 10, 10));
    }

    #[test]
    fn virtual_screen_normalize_round_trips_pixels() {
        let cases = [
            VirtualScreen { x: 0, y: 0, w: 1920, h: 1080 },
            VirtualScreen { x: 0, y: 0, w: 3840, h: 1080 },
            VirtualScreen { x: -1920, y: -1080, w: 3840, h: 2160 },
        ];
        for vs in cases {
            for dx in (0..vs.w).step_by(7).chain(std::iter::once(vs.w - 1)) {
                for dy in [0, 1, vs.h / 2, vs.h - 1] {
                    let (nx, ny) = vs.normalize(vs.x + dx, vs.y + dy);
                    assert_eq!((nx as i64 * vs.w as i64) / 65536, dx as i64, "vs={vs:?} dx={dx}");
                    assert_eq!((ny as i64 * vs.h as i64) / 65536, dy as i64, "vs={vs:?} dy={dy}");
                }
            }
        }
        let empty = VirtualScreen { x: 0, y: 0, w: 0, h: 0 };
        assert_eq!(empty.normalize(10, 10), (0, 0));
    }
}
