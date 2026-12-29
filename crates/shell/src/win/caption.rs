// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! The Settings window keeps its normal Win32 behavior. The same rectangles
//! that Liquid paints and exposes to UI Automation define the caption hits.
use super::{push, Button, Ev};
use crate::state::{Act, What};
use crate::ui::Spot;
use smooth_core::Rect;
use smooth_platform::util::{hwnd, id};
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Minimize,
    Maximize,
    Restore,
    Close,
}

pub fn send(window: isize, command: Command) {
    let code = match command {
        Command::Minimize => SC_MINIMIZE,
        Command::Maximize => SC_MAXIMIZE,
        Command::Restore => SC_RESTORE,
        Command::Close => SC_CLOSE,
    };
    // Never enter a modal move loop while the app is borrowing its views.
    unsafe {
        let _ = PostMessageW(Some(hwnd(window)), WM_SYSCOMMAND, WPARAM(code as usize), LPARAM(0));
    }
}

#[derive(Clone, Copy)]
struct Header {
    window: isize,
    scale: f32,
    bottom: f32,
    controls: Rect,
    zoom: Rect,
    menu: Option<Rect>,
}

thread_local! {
    // At most one Settings window per UI thread. No pointers into the view tree.
    static HEADER: Cell<Option<Header>> = const { Cell::new(None) };
    static OVER_ZOOM: Cell<isize> = const { Cell::new(0) };
    // Only physical monitors that currently host Liquid. NCCALCSIZE can
    // arrive during a synchronous move, while the app is already borrowed.
    static AREAS: RefCell<Vec<(isize, Rect)>> = const { RefCell::new(Vec::new()) };
}

pub fn update(window: isize, scale: f32, spots: &[Spot], menu: Option<Rect>) {
    let mut bottom: f32 = 58.;
    let mut controls = Rect::default();
    let mut end = 0.;
    let mut zoom = Rect::default();
    for spot in spots {
        match spot.act {
            Act::Open(What::Settings(_)) => bottom = bottom.min(spot.r.y),
            Act::Caption(Command::Minimize) => controls = spot.r,
            Act::Caption(Command::Maximize | Command::Restore) => zoom = spot.r,
            Act::Caption(Command::Close) => end = spot.r.right(),
            _ => {}
        }
    }
    controls.w = end - controls.x;
    HEADER.set(Some(Header { window, scale, bottom, controls, zoom, menu }));
}

pub fn forget(window: isize) {
    if HEADER.get().is_some_and(|s| s.window == window) {
        HEADER.set(None);
        OVER_ZOOM.set(0);
    }
}

impl Header {
    fn hit(self, p: POINT) -> u32 {
        let (x, y) = (p.x as f32 / self.scale, p.y as f32 / self.scale);
        if self.menu.is_some_and(|r| r.contains(x, y)) {
            return HTCLIENT;
        }
        if self.zoom.contains(x, y) {
            return HTMAXBUTTON;
        }
        if y < self.bottom && !self.controls.contains(x, y) {
            HTCAPTION
        } else {
            HTCLIENT
        }
    }
}

/// Clip input and native decoration on Windows 10 and 11. Leave a small
/// margin outside the antialiased edge painted by the compositor.
pub fn shape(window: isize, width: i32, height: i32, radius: i32) -> bool {
    unsafe {
        if radius == 0 {
            return SetWindowRgn(hwnd(window), None, true) != 0;
        }
        let diameter = (radius - 2).max(1) * 2;
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
        if region.is_invalid() {
            return false;
        }
        // Ownership transfers to Windows only on success.
        if SetWindowRgn(hwnd(window), Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
            return false;
        }
        true
    }
}

fn edge(p: POINT, r: RECT, dx: i32, dy: i32) -> Option<u32> {
    // The usual tiny diagonal grips are mostly outside a rounded window.
    let near_x = p.x < 2 * dx || p.x >= r.right - 2 * dx;
    let near_y = p.y < 2 * dy || p.y >= r.bottom - 2 * dy;
    let (dx, dy) = if near_x && near_y { (2 * dx, 2 * dy) } else { (dx, dy) };
    let x = if p.x < dx {
        -1
    } else if p.x >= r.right - dx {
        1
    } else {
        0
    };
    let y = if p.y < dy {
        -1
    } else if p.y >= r.bottom - dy {
        1
    } else {
        0
    };
    Some(match (x, y) {
        (-1, -1) => HTTOPLEFT,
        (0, -1) => HTTOP,
        (1, -1) => HTTOPRIGHT,
        (-1, 0) => HTLEFT,
        (1, 0) => HTRIGHT,
        (-1, 1) => HTBOTTOMLEFT,
        (0, 1) => HTBOTTOM,
        (1, 1) => HTBOTTOMRIGHT,
        _ => return None,
    })
}

fn client(h: HWND, l: LPARAM) -> Option<POINT> {
    // Screen coordinates are signed on monitors to the left or above.
    let mut p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
    unsafe { ScreenToClient(h, &mut p).as_bool().then_some(p) }
}

pub fn hit(h: HWND, l: LPARAM) -> u32 {
    let Some(p) = client(h, l) else { return HTCLIENT };
    unsafe {
        let mut r = RECT::default();
        if GetClientRect(h, &mut r).is_err() {
            return HTCLIENT;
        }
        if !IsZoomed(h).as_bool() {
            let dpi = GetDpiForWindow(h).max(96);
            let pad = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            let dx = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + pad;
            let dy = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + pad;
            if let Some(border) = edge(p, r, dx, dy) {
                return border;
            }
        }
    }
    HEADER.get().filter(|s| s.window == id(h)).map_or(HTCLIENT, |s| s.hit(p))
}

// HTMAXBUTTON preserves the Windows 11 layout flyout. Its pointer messages
// arrive in screen pixels. Send the same app events as for our client buttons.
pub fn zoom_pointer(h: HWND, m: u32, l: LPARAM) {
    let Some(p) = client(h, l) else { return };
    let window = id(h);
    match m {
        WM_NCMOUSEMOVE => {
            if OVER_ZOOM.replace(window) != window {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: h, ..Default::default() };
                unsafe {
                    let _ = TrackMouseEvent(&mut t);
                }
            }
            push(Ev::Move(window, p.x, p.y));
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => push(Ev::Press(window, Button::Left, p.x, p.y)),
        WM_NCLBUTTONUP => push(Ev::Release(window, Button::Left, p.x, p.y)),
        _ => {}
    }
}

pub fn leave_zoom(h: HWND) {
    if OVER_ZOOM.get() == id(h) {
        OVER_ZOOM.set(0);
        push(Ev::Leave(id(h)));
    }
}

pub fn work_areas(screens: &crate::overlay::Screens, bar: &smooth_core::config::Bar) {
    let areas = screens
        .iter()
        .map(|s| {
            let m = &s.m;
            let full = smooth_core::rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32);
            (m.id, crate::snap::usable(m, s.scale, bar, full))
        })
        .collect::<Vec<_>>();
    let changed = AREAS.with(|last| {
        if *last.borrow() == areas {
            return false;
        }
        last.replace(areas);
        true
    });
    if let Some(window) = screens.preferences.as_ref().filter(|w| changed && super::preferences_maximized(w.input)) {
        unsafe {
            let _ = SetWindowPos(hwnd(window.input), None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        push(Ev::WindowLayout(window.input));
    }
}

pub fn room(monitor: isize, work: Rect) -> Rect {
    let limit = AREAS.with(|areas| areas.borrow().iter().find(|(id, _)| *id == monitor).map(|p| p.1));
    let Some(area) = limit else { return work };
    let top = work.y.max(area.y);
    let bottom = work.bottom().min(area.bottom());
    if bottom <= top {
        return work;
    }
    smooth_core::rect(work.x, top, work.w, bottom - top)
}

fn clip_to_work(r: &mut RECT, work: RECT) {
    let next = RECT { left: r.left.max(work.left), top: r.top.max(work.top), right: r.right.min(work.right), bottom: r.bottom.min(work.bottom) };
    if next.right > next.left && next.bottom > next.top {
        *r = next;
    }
}

pub fn client_area(h: HWND, r: &mut RECT) {
    // Maximized outer bounds include an invisible resize margin. Keep it
    // outside the client so the content never overlaps the taskbar.
    unsafe {
        if IsZoomed(h).as_bool() && !IsIconic(h).as_bool() {
            let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let id = MonitorFromRect(r, MONITOR_DEFAULTTONEAREST);
            if GetMonitorInfoW(id, &mut monitor).as_bool() {
                let mut work = monitor.rcWork;
                let visible = room(id.0 as isize, smooth_core::rect(work.left as f32, work.top as f32, (work.right - work.left) as f32, (work.bottom - work.top) as f32));
                work.top = visible.y as i32;
                work.bottom = visible.bottom() as i32;
                clip_to_work(r, work);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::rect;

    #[test]
    fn drag_controls_and_popup_do_not_overlap_at_fractional_scales() {
        for scale in [0.75, 1., 1.25, 1.5, 1.75, 2., 2.5] {
            let mut head = Header { window: 1, scale, bottom: 58., controls: rect(400., 20., 112., 34.), zoom: rect(439., 20., 34., 34.), menu: None };
            let at = |x: f32, y: f32| POINT { x: (x * scale).round() as i32, y: (y * scale).round() as i32 };
            assert_eq!(head.hit(at(256., 36.)), HTCAPTION);
            assert_eq!(head.hit(at(415., 36.)), HTCLIENT);
            assert_eq!(head.hit(at(456., 36.)), HTMAXBUTTON);
            assert_eq!(head.hit(at(496., 36.)), HTCLIENT);
            assert_eq!(head.hit(at(34., 66.)), HTCLIENT);
            head.menu = Some(rect(200., 10., 300., 120.));
            assert_eq!(head.hit(at(256., 36.)), HTCLIENT);
            assert_eq!(head.hit(at(456., 36.)), HTCLIENT);
        }
    }

    #[test]
    fn all_eight_resize_edges_and_interior() {
        let r = RECT { right: 900, bottom: 600, ..Default::default() };
        for (x, y, code) in [(0, 0, HTTOPLEFT), (88, 0, HTTOP), (899, 0, HTTOPRIGHT), (0, 128, HTLEFT), (899, 128, HTRIGHT), (0, 599, HTBOTTOMLEFT), (81, 599, HTBOTTOM), (899, 599, HTBOTTOMRIGHT)] {
            assert_eq!(edge(POINT { x, y }, r, 8, 10), Some(code));
        }
        assert_eq!(edge(POINT { x: 24, y: 10 }, r, 8, 10), None);
    }

    #[test]
    fn diagonals_can_be_grabbed_inside_the_curve() {
        for scale in [1, 2, 3] {
            let r = RECT { right: 900 * scale, bottom: 600 * scale, ..Default::default() };
            for (x, y, code) in [(12, 12, HTTOPLEFT), (888, 12, HTTOPRIGHT), (12, 588, HTBOTTOMLEFT), (888, 588, HTBOTTOMRIGHT)] {
                assert_eq!(edge(POINT { x: x * scale, y: y * scale }, r, 8 * scale, 8 * scale), Some(code));
            }
            assert_eq!(edge(POINT { x: 28 * scale, y: 12 * scale }, r, 8 * scale, 8 * scale), None);
        }
    }

    #[test]
    fn settings_excludes_each_bar_once_and_only_on_its_monitor() {
        let work = rect(-1920., -80., 1920., 1040.);
        let top = rect(-1920., -22., 1920., 982.);
        let bottom = rect(-1920., -80., 1920., 964.);
        AREAS.with(|areas| {
            let old = areas.replace(vec![(1, rect(-1920., -22., 1920., 1022.)), (2, bottom)]);
            assert_eq!(room(1, work), top);
            assert_eq!(room(1, top), top);
            assert_eq!(room(2, work), bottom);
            assert_eq!(room(3, work), work);
            areas.replace(old);
        });
    }

    #[test]
    fn maximize_respects_top_and_bottom_taskbars_on_secondary_screens() {
        for work in [RECT { left: -1920, top: 60, right: 0, bottom: 1080 }, RECT { left: -1920, top: 0, right: 0, bottom: 1020 }] {
            let mut r = RECT { left: -1932, top: -12, right: 12, bottom: 1092 };
            clip_to_work(&mut r, work);
            assert_eq!(r, work);
        }
    }
}
