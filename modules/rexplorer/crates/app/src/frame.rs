// Smooth Liquid. Added by Startupingarage on 2026-12-27. See ORIGIN.md.
//! A single glass title band. The tab strip takes its leading part and
//! returns HTTRANSPARENT over empty space. Windows still handles dragging,
//! system menus, double click, edge resizing and the maximize hot zone.
use crate::{tabs, theme};
use rexplorer_core::settings::{self, Theme};
use std::cell::Cell;
use std::mem::size_of;
use windows::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent},
        WindowsAndMessaging::*,
    },
};

thread_local! {
    static CUSTOM: Cell<bool> = const { Cell::new(true) };
    static HOT: Cell<u32> = const { Cell::new(0) };
    static HELD: Cell<u32> = const { Cell::new(0) };
}

pub fn use_system_caption(system: bool) {
    CUSTOM.set(!system);
}

unsafe fn custom(hwnd: HWND) -> bool {
    CUSTOM.get() && GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_CAPTION.0 as isize != 0
}

fn scale(px: i32, dpi: u32) -> i32 {
    (px * dpi.max(96) as i32 + 48) / 96
}

fn monitor_info(m: HMONITOR) -> Option<MONITORINFO> {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(m, &mut mi).as_bool().then_some(mi) }
}

pub unsafe fn launch_area() -> RECT {
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    monitor_info(MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY)).map(|m| m.rcWork).unwrap_or(RECT {
        left: 0,
        top: 0,
        right: GetSystemMetrics(SM_CXSCREEN),
        bottom: GetSystemMetrics(SM_CYSCREEN),
    })
}

fn minimum(area: RECT, dpi: u32) -> POINT {
    POINT { x: scale(840, dpi).min((area.right - area.left).max(1)), y: scale(520, dpi).min((area.bottom - area.top).max(1)) }
}

fn initial(work: RECT, dpi: u32) -> RECT {
    let (mw, mh) = ((work.right - work.left).max(1), (work.bottom - work.top).max(1));
    let min = minimum(work, dpi);
    let w = (mw * 68 / 100).clamp(scale(1140, dpi), scale(1780, dpi)).min((mw * 95 / 100).max(min.x));
    let h = (mh * 74 / 100).clamp(scale(718, dpi), scale(1150, dpi)).min((mh * 92 / 100).max(min.y));
    let x = work.left + (mw - w) / 2;
    let y = work.top + (mh - h) / 2;
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

// A different monitor (including a reconnected one) can have a different
// scale and taskbar. Store normalized offsets in workspace coordinates for
// each layout. Never import placement from a standalone copy or a test.
fn location(area: RECT, dpi: u32) -> std::path::PathBuf {
    settings::dir().join(format!("window-{}x{}-{}.txt", area.right - area.left, area.bottom - area.top, dpi))
}

fn decode(text: &str, area: RECT, dpi: u32) -> Option<(RECT, bool)> {
    let [x, y, w, h, max]: [i32; 5] = text.split_whitespace().map(str::parse).collect::<Result<Vec<_>, _>>().ok()?.try_into().ok()?;
    let min = minimum(area, dpi);
    let (mw, mh) = (area.right - area.left, area.bottom - area.top);
    if w < min.x || h < min.y || w > mw + scale(32, dpi) || h > mh + scale(32, dpi) || !(0..=1).contains(&max) {
        return None;
    }
    let (w, h) = (w.min(mw), h.min(mh));
    let (left, top) = (area.left + x.clamp(0, mw - w), area.top + y.clamp(0, mh - h));
    Some((RECT { left, top, right: left + w, bottom: top + h }, max == 1))
}

pub unsafe fn place(hwnd: HWND, work: RECT, extra: bool) {
    let dpi = GetDpiForWindow(hwnd).max(96);
    let saved = (!extra).then(|| std::fs::read_to_string(location(work, dpi)).ok()).flatten().and_then(|s| decode(&s, work, dpi));
    let (mut r, zoom) = saved.unwrap_or_else(|| (initial(work, dpi), false));
    if extra {
        let n = scale(26, dpi).min(work.bottom - r.bottom).min(work.right - r.right);
        r.left += n;
        r.top += n;
        r.right += n;
        r.bottom += n;
    }
    let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    let _ = ShowWindow(hwnd, if zoom { SW_SHOWMAXIMIZED } else { SW_SHOWDEFAULT });
}

pub unsafe fn save(hwnd: HWND, saved: Option<WINDOWPLACEMENT>) {
    let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    if let Some(value) = saved {
        wp = value
    } else if GetWindowPlacement(hwnd, &mut wp).is_err() {
        return;
    }
    let Some(mi) = monitor_info(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)) else { return };
    let dpi = GetDpiForWindow(hwnd).max(96);
    let r = wp.rcNormalPosition;
    // WINDOWPLACEMENT for a regular top-level window is relative to the work area.
    let x = r.left - mi.rcMonitor.left;
    let y = r.top - mi.rcMonitor.top;
    let zoom =
        wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 || (wp.showCmd == SW_SHOWMINIMIZED.0 as u32 && wp.flags.contains(WPF_RESTORETOMAXIMIZED));
    let text = format!("{x} {y} {} {} {}", r.right - r.left, r.bottom - r.top, u8::from(zoom));
    if decode(&text, mi.rcWork, dpi).is_some() {
        let _ = settings::write_atomic(&location(mi.rcWork, dpi), text);
    }
}

fn caption_size(dpi: u32) -> (i32, i32, i32) {
    let top = scale(5, dpi);
    (top + tabs::height(dpi) + scale(3, dpi), scale(44, dpi), top)
}

/// Returns the full band height and the tab child rectangle, leaving an
/// always-draggable gap between the last tab and the window controls.
pub unsafe fn band(hwnd: HWND, w: i32, dpi: u32, normal: i32) -> (i32, RECT) {
    if !custom(hwnd) {
        return (normal, RECT { left: 0, top: 0, right: w, bottom: normal });
    }
    let (height, button, top) = caption_size(dpi);
    let left = scale(8, dpi);
    let right = (w - 3 * button - scale(56, dpi)).max(left);
    (height, RECT { left, top, right, bottom: top + tabs::height(dpi) })
}

fn hit(w: i32, point: POINT, dpi: u32, zoom: bool) -> u32 {
    let (height, button, top) = caption_size(dpi);
    if point.y < 0 || point.x < 0 || point.x >= w || point.y >= height {
        return HTCLIENT;
    }
    if !zoom && point.y < top {
        return if point.x < top * 2 {
            HTTOPLEFT
        } else if point.x >= w - top * 2 {
            HTTOPRIGHT
        } else {
            HTTOP
        };
    }
    match (w - 1 - point.x) / button {
        0 => HTCLOSE,
        1 => HTMAXBUTTON,
        2 => HTMINBUTTON,
        _ => HTCAPTION,
    }
}
fn button(code: u32) -> bool {
    matches!(code, HTMINBUTTON | HTMAXBUTTON | HTCLOSE)
}

unsafe fn set_hot(hwnd: HWND, code: u32, force: bool) {
    if HOT.replace(code) != code || force {
        let mut r = RECT::default();
        if GetClientRect(hwnd, &mut r).is_ok() {
            let (height, bw, _) = caption_size(GetDpiForWindow(hwnd));
            r.left = r.right - bw * 3;
            r.bottom = height;
            let _ = InvalidateRect(Some(hwnd), Some(&r), false);
        }
    }
}

unsafe fn target(hwnd: HWND, point: POINT) -> u32 {
    let mut r = RECT::default();
    let _ = GetClientRect(hwnd, &mut r);
    hit(r.right, point, GetDpiForWindow(hwnd), IsZoomed(hwnd).as_bool())
}

pub unsafe fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    if msg == WM_GETMINMAXINFO {
        let info = monitor_info(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST))?;
        let mm = &mut *(lp.0 as *mut MINMAXINFO);
        mm.ptMinTrackSize = minimum(info.rcWork, GetDpiForWindow(hwnd));
        return Some(LRESULT(0));
    }
    if !custom(hwnd) {
        return None;
    }
    let point = || POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
    let code = wp.0 as u32;
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 && lp.0 != 0 => {
            // Keep the system's left, right and bottom resize borders. Do
            // not expose the invisible top resize margin when maximized.
            let r = lp.0 as *mut RECT;
            let y = (*r).top;
            DefWindowProcW(hwnd, msg, wp, lp);
            let d = GetDpiForWindow(hwnd);
            let extra = if IsZoomed(hwnd).as_bool() {
                GetSystemMetricsForDpi(SM_CYSIZEFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d)
            } else {
                0
            };
            (*r).top = (y + extra).min((*r).bottom);
            return Some(LRESULT(0));
        }
        WM_NCHITTEST => {
            let mut pt = point();
            if ScreenToClient(hwnd, &mut pt).as_bool() {
                let found = target(hwnd, pt);
                if found != HTCLIENT {
                    return Some(LRESULT(found as isize));
                }
                // The old system caption can occupy the first toolbar
                // pixels at high DPI. Only defer points outside our client.
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                if pt.x >= 0 && pt.x < rc.right && pt.y >= 0 && pt.y < rc.bottom {
                    return Some(LRESULT(HTCLIENT as isize));
                }
            }
        }
        WM_NCMOUSEMOVE => {
            if button(code) {
                if HOT.get() == 0 {
                    let mut e = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_NONCLIENT,
                        hwndTrack: hwnd,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut e);
                }
                set_hot(hwnd, code, false);
            } else {
                set_hot(hwnd, 0, false)
            }
        }
        WM_NCMOUSELEAVE => set_hot(hwnd, 0, false),
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if button(code) => {
            let _ = SetCapture(hwnd);
            HELD.set(code);
            set_hot(hwnd, code, true);
            return Some(LRESULT(0));
        }
        WM_MOUSEMOVE if HELD.get() != 0 => {
            let under = target(hwnd, point());
            set_hot(hwnd, if under == HELD.get() { under } else { 0 }, false);
            return Some(LRESULT(0));
        }
        WM_LBUTTONUP if HELD.get() != 0 => {
            let pressed = HELD.replace(0);
            let _ = ReleaseCapture();
            set_hot(hwnd, 0, true);
            if target(hwnd, point()) == pressed {
                let command = match pressed {
                    HTCLOSE => SC_CLOSE,
                    HTMINBUTTON => SC_MINIMIZE,
                    _ if IsZoomed(hwnd).as_bool() => SC_RESTORE,
                    _ => SC_MAXIMIZE,
                };
                let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0));
            }
            return Some(LRESULT(0));
        }
        WM_CAPTURECHANGED | WM_CANCELMODE if HELD.replace(0) != 0 => set_hot(hwnd, 0, true),
        _ => {}
    }
    None
}

pub unsafe fn paint(hwnd: HWND, dc: HDC, t: &Theme) {
    if !custom(hwnd) {
        return;
    }
    let mut rc = RECT::default();
    if GetClientRect(hwnd, &mut rc).is_err() {
        return;
    }
    let dpi = GetDpiForWindow(hwnd);
    let (height, bw, top) = caption_size(dpi);
    let font = theme::icon_font(dpi, 11);
    let old = SelectObject(dc, font.into());
    let prev = SetBkMode(dc, TRANSPARENT);
    let zoom = IsZoomed(hwnd).as_bool();
    for (index, (id, symbol)) in
        [(HTCLOSE, 0xe8bb), (HTMAXBUTTON, if zoom { 0xe923 } else { 0xe922 }), (HTMINBUTTON, 0xe921)].into_iter().enumerate()
    {
        let x = rc.right - (index as i32 + 1) * bw;
        let mut r =
            RECT { left: x + scale(3, dpi), top: top + scale(1, dpi), right: x + bw - scale(3, dpi), bottom: height - scale(5, dpi) };
        let hover = HOT.get() == id;
        if hover {
            let fill =
                if id == HTCLOSE { 0x3431c4 } else { theme::blend(t.background, t.text, if HELD.get() == id { 0.25 } else { 0.15 }) };
            theme::fill_round(dc, &r, fill, scale(7, dpi));
        }
        SetTextColor(dc, COLORREF(if id == HTCLOSE && hover { 0xffffff } else { t.text }));
        DrawTextW(dc, &mut [symbol], &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    }
    SetBkMode(dc, BACKGROUND_MODE(prev as u32));
    SelectObject(dc, old);
    let _ = DeleteObject(font.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_scale_and_origin_drive_the_first_window() {
        for (x, w, h, dpi) in
            [(0, 2560, 1440, 96), (-3840, 3840, 2160, 144), (0, 1280, 720, 120), (1920, 1920, 1080, 120), (-800, 800, 550, 192)]
        {
            let area = RECT { left: x, top: -71, right: x + w, bottom: h - 71 };
            let r = initial(area, dpi);
            assert!(r.left >= area.left && r.top >= area.top && r.bottom <= area.bottom && r.right <= area.right);
            assert!(r.right - r.left >= w * 65 / 100 && r.bottom - r.top >= h * 7 / 10);
            assert_eq!(decode("0 0 640 400 0", area, dpi), None);
            assert_eq!(decode("2 2 900 600 0 corrupt", area, dpi), None);
        }
    }
    #[test]
    fn saved_size_never_strands_the_titlebar() {
        let area = RECT { left: -2560, top: 10, right: 0, bottom: 1450 };
        let (r, max) = decode("-8000 10000 1400 850 1", area, 96).unwrap();
        assert_eq!((r.left, r.bottom, r.right - r.left, max), (-2560, 1450, 1400, true));
    }
    #[test]
    fn title_controls_do_not_take_clicks_from_the_toolbar() {
        assert_eq!(hit(1600, POINT { x: 1250, y: 18 }, 96, false), HTCAPTION);
        for (x, button) in [(1484, HTMINBUTTON), (1534, HTMAXBUTTON), (1570, HTCLOSE)] {
            assert_eq!(hit(1600, POINT { x, y: 18 }, 96, false), button);
            assert_eq!(hit(1600, POINT { x, y: 3 }, 96, false), HTTOP);
            assert_eq!(hit(1600, POINT { x, y: 47 }, 96, false), HTCLIENT);
        }
    }
}
