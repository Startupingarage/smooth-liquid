// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! Windows and their messages. A window procedure only writes down what happened; the program
//! reads it later, so nothing is ever called back in the middle of something else.
use smooth_platform::util::{hwnd, id};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Extra,
}

/// What happened, in the order it happened. The first number is the window, points are its pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Move(isize, i32, i32),
    Leave(isize),
    /// A button went down anywhere, in physical desktop pixels.
    GlobalPress(i32, i32),
    Press(isize, Button, i32, i32),
    Release(isize, Button, i32, i32),
    /// The mouse was taken away in the middle of a drag.
    Lost,
    Wheel(isize, i32, i32, i32),
    Key { code: u16, ctrl: bool, shift: bool, alt: bool },
    Char(char),
    Active(isize, bool),
    WindowLayout(isize),
    WindowClose(isize),
    /// The shell hook: code and window.
    Shell(u32, isize),
    Clipboard,
    Settings(u32),
    Display,
    /// Woke up from sleep.
    Resumed,
    /// The screen went on or off, or the session was locked or unlocked.
    Visible(bool),
    Power,
    Explorer,
    /// The session ends; keep what must be kept.
    Ending,
    /// Another instance was started with this request.
    Call(Call),
    Folder(std::path::PathBuf),
    /// Files or text dragged over a window; `None` when it leaves.
    Drag(isize, Option<(i32, i32)>),
    Drop(isize, Vec<String>, Option<String>),
    /// A screen reader or another tool wants something from the place with this number.
    Ask(isize, usize, crate::uia::Ask),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Show = 1,
    Quit = 2,
    Restore = 3,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static TEXT_CURSOR: Cell<bool> = const { Cell::new(false) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    static CALLED: Cell<bool> = const { Cell::new(false) };
    static WATCHED: Cell<isize> = const { Cell::new(0) };
    static IDS: Cell<[u32; 3]> = const { Cell::new([0; 3]) };
}

pub const WAKE: u32 = WM_APP + 1;
/// Callback of the reserved strips.
pub const STRIP: u32 = WM_APP + 2;

pub fn push(e: Ev) {
    QUEUE.with_borrow_mut(|q| {
        if let (Ev::Move(a, ..), Some(Ev::Move(b, ..))) = (&e, q.back()) {
            if a == b {
                q.pop_back();
            }
        }
        if matches!(e, Ev::WindowLayout(_)) && q.back() == Some(&e) {
            return;
        }
        q.push_back(e);
    });
    // Many messages are sent, not posted, and `GetMessageW` handles those without returning. A
    // posted one makes it return, so that the event is not left until something else happens.
    if !CALLED.replace(true) {
        unsafe {
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn next() -> Option<Ev> {
    let e = QUEUE.with_borrow_mut(|q| q.pop_front());
    if e.is_none() {
        CALLED.set(false);
    }
    e
}
/// The hook runs on the message loop thread. Leave hit testing and closing to the queue.
unsafe extern "system" fn observe_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && matches!(w.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
            let at = (*(l.0 as *const MSLLHOOKSTRUCT)).pt;
            push(Ev::GlobalPress(at.x, at.y));
        }
        CallNextHookEx(None, code, w, l)
    }
}

pub struct MouseWatch(HHOOK);
impl MouseWatch {
    pub fn start() -> Result<Self> {
        unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(observe_mouse), None, 0).map(Self) }
    }
}
impl Drop for MouseWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
    }
}

/// Respect the actual rounded input region, including holes and windows above ours.
pub fn window_at(x: i32, y: i32) -> isize {
    unsafe { id(WindowFromPhysicalPoint(POINT { x, y })) }
}

/// A monitor change destroys and recreates the input windows. Forget the old
/// mouse-leave target and cursor shape, even if Windows reuses a window handle.
/// Never release another application's capture or change its cursor.
pub fn reset_pointer(mut inputs: impl Iterator<Item = isize>) {
    WATCHED.set(0);
    TEXT_CURSOR.set(false);
    let owner = unsafe { id(GetCapture()) };
    if owner != 0 && inputs.any(|h| h == owner) {
        capture(None);
    }
}

/// The pointer over text: a text cursor.
pub fn text_cursor(on: bool) {
    if TEXT_CURSOR.replace(on) != on {
        unsafe {
            if let Ok(c) = LoadCursorW(None, if on { IDC_IBEAM } else { IDC_ARROW }) {
                SetCursor(Some(c));
            }
        }
    }
}

const FOLDER_TAG: usize = 0x4c465331;

thread_local! {
    static FOLDER_HOST: Cell<Option<isize>> = const { Cell::new(None) };
}

pub fn accept_folders(host: Option<isize>) {
    FOLDER_HOST.set(host);
}

pub fn send_folder(name: &str) -> bool {
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    if !crate::folder_default::local(name) || name.len() > 32767 {
        return false;
    }
    unsafe {
        let Ok(host) = FindWindowW(HOST, &home()) else { return false };
        let pid = smooth_platform::wins::pid(host);
        let Some(program) = smooth_platform::util::process_path(pid) else { return false };
        if !std::env::current_exe().is_ok_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&program)) {
            return false;
        }
        let _ = AllowSetForegroundWindow(pid);
        let data = COPYDATASTRUCT { dwData: FOLDER_TAG, cbData: name.len() as u32, lpData: name.as_ptr() as _ };
        let mut result = 0;
        let sent = SendMessageTimeoutW(host, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG | SMTO_BLOCK, 800, Some(&mut result));
        sent.0 != 0 && result == 1
    }
}

fn call_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("SmoothLiquidShellCall")) }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        let (x, raw_y) = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        // Store pointer events in monitor pixels at receipt time. The bar can
        // expand to a panel before queued events are processed.
        let y = if (WM_MOUSEMOVE..=WM_MBUTTONDBLCLK).contains(&m) || matches!(m, WM_XBUTTONDOWN | WM_XBUTTONDBLCLK) { raw_y + client_top(me) } else { raw_y };
        let [shell, explorer, call] = IDS.get();
        match m {
            WM_MOUSEMOVE => {
                if WATCHED.replace(me) != me {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                push(Ev::Move(me, x, y));
            }
            // WM_MOUSELEAVE
            0x02A3 => {
                WATCHED.set(0);
                push(Ev::Leave(me));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => push(Ev::Press(me, Button::Left, x, y)),
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => push(Ev::Press(me, Button::Right, x, y)),
            WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => push(Ev::Press(me, Button::Middle, x, y)),
            WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => push(Ev::Press(me, Button::Extra, x, y)),
            WM_LBUTTONUP => push(Ev::Release(me, Button::Left, x, y)),
            WM_RBUTTONUP => push(Ev::Release(me, Button::Right, x, y)),
            WM_MBUTTONUP => push(Ev::Release(me, Button::Middle, x, y)),
            WM_CAPTURECHANGED => push(Ev::Lost),
            WM_MOUSEWHEEL => {
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                push(Ev::Wheel(me, (w.0 >> 16) as i16 as i32, p.x, p.y + client_top(me)));
            }
            WM_SETCURSOR => {
                if let Ok(c) = LoadCursorW(None, if TEXT_CURSOR.get() { IDC_IBEAM } else { IDC_ARROW }) {
                    SetCursor(Some(c));
                }
                return LRESULT(1);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                // The app drains the Windows queue before consuming these events. A fast
                // chord can already be released by then, e.g. Ctrl+A before a new HEX value.
                push(Ev::Key { code: w.0 as u16, ctrl: held(VK_CONTROL), shift: held(VK_SHIFT), alt: held(VK_MENU) });
                // Alt+F4 must reach nobody, F10 must not open a menu.
                if m == WM_KEYDOWN {
                    return LRESULT(0);
                }
            }
            WM_SYSCOMMAND | WM_CLOSE => return LRESULT(0),
            WM_CHAR => {
                let u = w.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    HIGH.set(u);
                } else {
                    let pair = [HIGH.take(), u];
                    let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
                    if let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() {
                        if !c.is_control() && (!held(VK_CONTROL) || held(VK_MENU)) {
                            push(Ev::Char(c));
                        }
                    }
                }
            }
            WM_ACTIVATE => {
                push(Ev::Active(me, w.0 & 0xffff != WA_INACTIVE as usize));
                // This is what gives the window the keyboard.
                return DefWindowProcW(h, m, w, l);
            }
            WM_COPYDATA if l.0 != 0 && FOLDER_HOST.get() == Some(me) => {
                let info = &*(l.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT);
                if info.dwData != FOLDER_TAG || info.lpData.is_null() || !(1..=32767).contains(&info.cbData) {
                    return LRESULT(0);
                }
                let bytes = std::slice::from_raw_parts(info.lpData as *const u8, info.cbData as usize);
                let Ok(name) = std::str::from_utf8(bytes) else { return LRESULT(0) };
                if !crate::folder_default::local(name) {
                    return LRESULT(0);
                }
                push(Ev::Folder(name.into()));
                return LRESULT(1);
            }
            WM_CLIPBOARDUPDATE => push(Ev::Clipboard),
            WM_SETTINGCHANGE => push(Ev::Settings(w.0 as u32)),
            WM_DISPLAYCHANGE | WM_DPICHANGED => push(Ev::Display),
            WM_POWERBROADCAST => match w.0 as u32 {
                PBT_APMRESUMEAUTOMATIC => push(Ev::Resumed),
                PBT_POWERSETTINGCHANGE => {
                    let s = &*(l.0 as *const POWERBROADCAST_SETTING);
                    if s.PowerSetting == windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE {
                        push(Ev::Visible(s.Data[0] != 0));
                    }
                }
                _ => push(Ev::Power),
            },
            WM_WTSSESSION_CHANGE => match w.0 as u32 {
                WTS_SESSION_LOCK => push(Ev::Visible(false)),
                WTS_SESSION_UNLOCK => push(Ev::Visible(true)),
                _ => {}
            },
            WM_QUERYENDSESSION => {
                push(Ev::Ending);
                return LRESULT(1);
            }
            WM_ENDSESSION if w.0 != 0 => smooth_platform::taskbar::give_back(std::time::Duration::from_secs(2)),
            WM_GETOBJECT => {
                if let Some(r) = crate::uia::answer(h, w, l) {
                    return r;
                }
                return DefWindowProcW(h, m, w, l);
            }
            // ABN_FULLSCREENAPP and friends: look at the windows again.
            STRIP => push(Ev::Shell(4, 0)),
            _ if m == shell && shell != 0 => push(Ev::Shell(w.0 as u32, l.0)),
            _ if m == explorer && explorer != 0 => push(Ev::Explorer),
            _ if m == call && call != 0 => push(Ev::Call(match w.0 {
                x if x == Call::Quit as usize => Call::Quit,
                x if x == Call::Restore as usize => Call::Restore,
                _ => Call::Show,
            })),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

const PREFERENCES: PCWSTR = w!("SmoothLiquidSettings");

pub mod caption;

pub fn preferences_maximized(window: isize) -> bool {
    unsafe { IsZoomed(hwnd(window)).as_bool() }
}

// Keep the overlapped style for Alt+Tab, the system menu and native drags.
// Liquid paints the controls in the page header instead of a second title bar.
unsafe extern "system" fn prefs_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    unsafe {
        match m {
            WM_NCCALCSIZE if l.0 != 0 => {
                // Both RECT and NCCALCSIZE_PARAMS start with the proposed bounds.
                caption::client_area(h, &mut *(l.0 as *mut RECT));
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(caption::hit(h, l) as isize),
            WM_NCPAINT => LRESULT(0),
            WM_NCACTIVATE => DefWindowProcW(h, m, w, LPARAM(-1)),
            WM_NCLBUTTONDBLCLK if w.0 == HTCAPTION as usize => {
                let cmd = if IsZoomed(h).as_bool() { caption::Command::Restore } else { caption::Command::Maximize };
                caption::send(id(h), cmd);
                LRESULT(0)
            }
            WM_NCMOUSEMOVE if w.0 == HTMAXBUTTON as usize => {
                caption::zoom_pointer(h, m, l);
                DefWindowProcW(h, m, w, l)
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP if w.0 == HTMAXBUTTON as usize => {
                caption::zoom_pointer(h, m, l);
                LRESULT(0)
            }
            WM_NCMOUSELEAVE | WM_NCMOUSEMOVE => {
                caption::leave_zoom(h);
                DefWindowProcW(h, m, w, l)
            }
            WM_MOUSEMOVE => {
                caption::leave_zoom(h);
                proc(h, m, w, l)
            }
            WM_NCDESTROY => {
                caption::forget(id(h));
                DefWindowProcW(h, m, w, l)
            }
            WM_CLOSE => {
                push(Ev::WindowClose(id(h)));
                LRESULT(0)
            }
            WM_DPICHANGED if l.0 != 0 => {
                let r = *(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                push(Ev::WindowLayout(id(h)));
                LRESULT(0)
            }
            WM_GETMINMAXINFO if l.0 != 0 => {
                let info = &mut *(l.0 as *mut MINMAXINFO);
                let dpi = GetDpiForWindow(h).max(96) as i32;
                info.ptMinTrackSize = POINT {
                    x: (dpi * 602 / 96).min(info.ptMaxTrackSize.x.max(540)),
                    y: (dpi * 474 / 96).min(info.ptMaxTrackSize.y.max(380)),
                };
                LRESULT(0)
            }
            WM_SIZE | WM_MOVE | WM_EXITSIZEMOVE => {
                push(Ev::WindowLayout(id(h)));
                DefWindowProcW(h, m, w, l)
            }
            // Let DefWindowProc route Alt+F4 and the caption controls to us.
            WM_SYSCOMMAND | WM_MOUSEACTIVATE | WM_SYSKEYDOWN | WM_SYSKEYUP => DefWindowProcW(h, m, w, l),
            WM_SETCURSOR if l.0 as u16 != HTCLIENT as u16 => DefWindowProcW(h, m, w, l),
            _ => proc(h, m, w, l),
        }
    }
}

pub fn preferences(m: &smooth_platform::util::Monitor, scale: f32, dark: bool) -> Result<isize> {
    use crate::views::settings;
    let r = smooth_platform::wins::work_area(m.id).unwrap_or_else(|| smooth_core::rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32));
    let r = caption::room(m.id, r);
    let width = (settings::W * scale).min(r.w * 0.96);
    let height = (settings::H * scale).min(r.h * 0.94);
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let h = CreateWindowExW(WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP, PREFERENCES, w!("Smooth Liquid"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, (r.cx() - width * 0.5).round() as i32, (r.cy() - height * 0.5).round() as i32,
            width.round() as i32, height.round() as i32, None, None, Some(hi.into()), None)?;
        style_preferences(id(h), dark);
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        Ok(id(h))
    }
}

pub fn style_preferences(h: isize, dark: bool) {
    use windows::Win32::Graphics::Dwm::*;
    unsafe {
        let label = HSTRING::from(format!("{} — {}", smooth_core::i18n::tr("Settings"), smooth_core::APP));
        let _ = SetWindowTextW(hwnd(h), &label);
        let mode = BOOL(dark as i32);
        let _ = DwmSetWindowAttribute(hwnd(h), DWMWA_USE_IMMERSIVE_DARK_MODE, &mode as *const _ as _, 4);
        if smooth_platform::util::win11() {
            let yes = BOOL(1);
            let _ = DwmSetWindowAttribute(hwnd(h), DWMWA_USE_HOSTBACKDROPBRUSH, &yes as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(hwnd(h), DWMWA_BORDER_COLOR, &DWMWA_COLOR_NONE as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(hwnd(h), DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, 4);
        }
    }
}

pub fn preferences_frame(h: isize) -> Option<(i32, i32, i32, i32, f32)> {
    unsafe {
        let handle = hwnd(h);
        let mut r = RECT::default();
        let mut origin = POINT::default();
        if IsIconic(handle).as_bool() || GetClientRect(handle, &mut r).is_err() || r.right <= 0 || r.bottom <= 0
            || !ClientToScreen(handle, &mut origin).as_bool() {
            return None;
        }
        let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(handle).max(96);
        Some((origin.x, origin.y, r.right, r.bottom, dpi as f32 / 96.0))
    }
}

pub fn show_preferences(h: isize, activate: bool) {
    unsafe {
        if IsIconic(hwnd(h)).as_bool() {
            let _ = ShowWindow(hwnd(h), SW_RESTORE);
        } else if !IsWindowVisible(hwnd(h)).as_bool() {
            let _ = ShowWindow(hwnd(h), SW_SHOWNOACTIVATE);
        }
    }
    if activate { focus(h); }
}

pub const CLASS: PCWSTR = w!("SmoothLiquidShell");
const HOST: PCWSTR = w!("SmoothLiquidShellHost");

pub fn register() -> Result<()> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        IDS.set([RegisterWindowMessageW(w!("SHELLHOOK")), RegisterWindowMessageW(w!("TaskbarCreated")), call_message()]);
        for name in [CLASS, HOST, PREFERENCES] {
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(if name == PREFERENCES { prefs_proc } else { proc }), hInstance: hi.into(), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&wc) == 0 {
                return Err(Error::from_thread());
            }
        }
        Ok(())
    }
}

/// Instances with different data are different programs.
fn home() -> HSTRING {
    smooth_platform::util::data_dir().as_os_str().into()
}
/// The window that hears about the system. Never shown.
pub fn host() -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, HOST, &home(), WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None)?;
        let _ = RegisterShellHookWindow(h);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        // Another instance may run without our rights, or with more.
        let _ = ChangeWindowMessageFilterEx(h, call_message(), MSGFLT_ALLOW, None);
        smooth_platform::clipboard::watch(id(h));
        Ok(id(h))
    }
}

/// A pair of windows covering one screen: one that shows things and lets every click through,
/// and one that is invisible and takes the clicks, but only where something is shown.
pub fn pair(x: i32, y: i32, w: i32, h: i32) -> Result<(isize, isize)> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let common = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let show = CreateWindowExW(common | WS_EX_TRANSPARENT | WS_EX_LAYERED, CLASS, w!(""), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None)?;
        let _ = SetLayeredWindowAttributes(show, COLORREF(0), 255, LWA_ALPHA);
        let input = CreateWindowExW(common, CLASS, &HSTRING::from(smooth_core::APP), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None).inspect_err(|_| destroy(id(show)))?;
        SetWindowRgn(input, Some(CreateRectRgn(0, 0, 0, 0)), false);
        for h in [show, input] {
            let on = BOOL(1);
            use windows::Win32::Graphics::Dwm::*;
            if smooth_platform::util::win11() {
                let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
            }
            // Neither shows up in Win+Tab, and "show desktop" leaves them alone.
            let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
        }
        Ok((id(show), id(input)))
    }
}
/// The HWND can be shorter than the monitor. Our layout always uses monitor pixels.
pub fn client_top(window: isize) -> i32 {
    unsafe { GetWindowLongPtrW(hwnd(window), GWLP_USERDATA) as i32 }
}

pub fn fit_window(window: isize, x: i32, y: i32, w: i32, top: i32, height: i32) -> Result<()> {
    unsafe {
        SetWindowPos(hwnd(window), None, x, y + top, w, height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOCOPYBITS)?;
        SetWindowLongPtrW(hwnd(window), GWLP_USERDATA, top as isize);
    }
    Ok(())
}

/// Let the window take clicks in these rounded boxes (`left, top, right, bottom, radius`) only.
pub fn region(input: isize, boxes: &[(i32, i32, i32, i32, i32)]) {
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        let top = client_top(input);
        for (l, t, r, b, q) in boxes {
            let one = CreateRoundRectRgn(*l, *t - top, *r + 1, *b - top + 1, *q * 2, *q * 2);
            CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
            let _ = DeleteObject(one.into());
        }
        SetWindowRgn(hwnd(input), Some(all), false);
    }
}
pub fn visible(h: isize, on: bool) {
    unsafe {
        let _ = ShowWindow(hwnd(h), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}
pub fn raise(h: isize) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}
pub fn destroy(h: isize) {
    unsafe {
        let _ = DestroyWindow(hwnd(h));
    }
}
/// Make the thread that owns a window look at the list of events.
pub fn nudge(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_NULL, WPARAM(0), LPARAM(0));
    }
}
/// Does one of our windows hold the mouse?
pub fn captured() -> bool {
    unsafe { !GetCapture().is_invalid() }
}
pub fn capture(h: Option<isize>) {
    unsafe {
        match h {
            Some(h) => {
                SetCapture(hwnd(h));
            }
            None => {
                let _ = ReleaseCapture();
            }
        }
    }
}
/// Take the keyboard.
pub fn focus(h: isize) {
    unsafe {
        smooth_platform::util::earn_foreground();
        let _ = SetForegroundWindow(hwnd(h));
        let _ = SetFocus(Some(hwnd(h)));
    }
}
pub fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}
/// Tell the input method where the caret is, so its window opens next to it.
pub fn caret(h: isize, x: i32, y: i32, height: i32) {
    use windows::Win32::UI::Input::Ime::*;
    let y = y - client_top(h);
    unsafe {
        let c = ImmGetContext(hwnd(h));
        if !c.is_invalid() {
            let p = POINT { x, y };
            let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: p, rcArea: Default::default() });
            let _ = ImmSetCandidateWindow(c, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: p, rcArea: RECT { left: x, top: y, right: x + 1, bottom: y + height } });
            let _ = ImmReleaseContext(hwnd(h), c);
        }
    }
}

/// Whether an instance is running and has come far enough to be spoken to.
pub fn there() -> bool {
    unsafe { FindWindowW(HOST, &home()).is_ok() }
}
/// Send a request to the instance that is already running.
pub fn call(c: Call) -> Option<u32> {
    unsafe {
        let h = FindWindowW(HOST, &home()).ok()?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        PostMessageW(Some(h), call_message(), WPARAM(c as usize), LPARAM(0)).ok().map(|_| pid)
    }
}
