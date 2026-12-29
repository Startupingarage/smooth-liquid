// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Window behaviour is local to each monitor and never depends on window titles.
use smooth_core::color::{Color, Palette};
use smooth_core::config::Bar;
use smooth_platform::util::{hwnd, Monitor};
use smooth_platform::wins::Win;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONULL};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic, IsWindowVisible, IsZoomed};

fn browser(exe: &str) -> bool {
    // Chromium's window class is also used by editors and chat clients.
    let name = exe.rsplit(['\\', '/']).next().unwrap_or_default();
    [
        "browser.exe",
        "yandex.exe",
        "chrome.exe",
        "chromium.exe",
        "msedge.exe",
        "firefox.exe",
        "brave.exe",
        "opera.exe",
        "opera_gx.exe",
        "vivaldi.exe",
        "waterfox.exe",
        "librewolf.exe",
        "floorp.exe",
        "zen.exe",
        "arc.exe",
        "thorium.exe",
        "avastbrowser.exe",
        "coccoc.exe",
    ]
    .iter()
    .any(|candidate| name.eq_ignore_ascii_case(candidate))
}

fn fills(frame: RECT, screen: RECT) -> bool {
    // The DWM frame can land a pixel inside the display after a change of DPI.
    frame.left <= screen.left + 2 && frame.top <= screen.top + 2 && frame.right >= screen.right - 2 && frame.bottom >= screen.bottom - 2
}

fn first_on(windows: &[Win], monitor: isize, focused: isize, locate: impl Fn(&Win) -> isize) -> Option<&Win> {
    // A restore or Alt+Tab can precede the shell's new z-order and minimized flags.
    let ours = std::process::id();
    let on_screen = |w: &&Win| w.pid != ours && locate(w) == monitor;
    windows.iter().find(|w| w.hwnd == focused && on_screen(w)).or_else(|| windows.iter().find(|w| !w.minimized && on_screen(w)))
}

/// The z-order comes from the task list, but a keyboard shortcut can move a
/// maximised window to another display without a move/size-end event.
pub fn top(windows: &[Win], monitor: isize) -> Option<&Win> {
    first_on(windows, monitor, smooth_platform::wins::foreground(), |w| unsafe {
        let h = hwnd(w.hwnd);
        if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONULL).0 as isize == monitor && !smooth_platform::wins::cloaked(h) {
            monitor
        } else {
            0
        }
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Front {
    #[default]
    Normal,
    Browser,
    App,
}
impl Front {
    fn classify(w: &Win, expanded: bool) -> Self {
        if !expanded {
            Self::Normal
        } else if browser(&w.exe) {
            Self::Browser
        } else {
            Self::App
        }
    }

    pub fn hides(self, bar: &Bar) -> bool {
        match self {
            Self::Browser => bar.hide_in_browser,
            Self::App => bar.hide_in_apps,
            Self::Normal => false,
        }
    }

    /// The browser option includes F11. Games and other full-screen applications
    /// retain exclusive use of the edge, including when a setting changes.
    pub fn can_reveal(self, bar: &Bar, full: bool) -> bool {
        self.hides(bar) && (!full || self == Self::Browser)
    }
}

pub fn front(top: Option<&Win>, m: &Monitor) -> Front {
    let Some(w) = top else { return Front::Normal };
    Front::classify(w, expanded(w, m))
}

/// A floating utility may be in front of a maximized application.
/// Called only for an enabled video wallpaper when visibility changes.
pub fn desktop_covered(windows: &[Win], m: &Monitor) -> bool {
    windows.iter().any(|w| {
        if w.pid == std::process::id() || w.minimized || w.monitor != m.id {
            return false;
        }
        let h = hwnd(w.hwnd);
        unsafe {
            IsWindowVisible(h).as_bool()
                && !IsIconic(h).as_bool()
                && MonitorFromWindow(h, MONITOR_DEFAULTTONULL).0 as isize == m.id
                && !smooth_platform::wins::cloaked(h)
                && expanded(w, m)
        }
    })
}

fn expanded(w: &Win, m: &Monitor) -> bool {
    let h = hwnd(w.hwnd);
    unsafe {
        if IsZoomed(h).as_bool() {
            return true;
        }
        // Borderless applications can occupy the display without WS_MAXIMIZE.
        let mut r = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&mut r as *mut RECT).cast(), size_of::<RECT>() as u32).is_err() && GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        fills(r, RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h })
    }
}

/// No transparent input window sits over the last row of pixels. Confirm
/// stationary intent on one monitor using the existing compositor timer.
#[derive(Default)]
pub struct Dwell {
    start: Option<(isize, Instant)>,
    blocked: bool,
}
impl Dwell {
    pub fn pending(&self) -> bool {
        self.start.is_some() && !self.blocked
    }

    pub fn poll(&mut self, screen: Option<isize>, mouse_down: bool, now: Instant) -> Option<isize> {
        let Some(id) = screen else {
            *self = Self::default();
            return None;
        };
        if self.start.is_none_or(|(m, _)| m != id) {
            self.start = Some((id, now));
            self.blocked = false;
        }
        // A click or a drag on the bottom row belongs to the underlying app.
        // Require the pointer to leave this edge before starting another dwell.
        self.blocked |= mouse_down;
        if !self.blocked && self.start.is_some_and(|(_, t)| now.duration_since(t) >= Duration::from_millis(180)) {
            self.start = None;
            Some(id)
        } else {
            None
        }
    }
}

/// A neutral tint keeps labels legible over both black and white pages.
/// Use the compositor's live blur, with no displacement or extra capture.
pub fn matte(mut p: Palette) -> Palette {
    let (a, b) = p.tint;
    p.tint = if p.dark { (a.mix(Color::WHITE, 0.105).alpha(a.a.max(0.65)), b.mix(Color::WHITE, 0.06).alpha(b.a.max(0.71))) } else { (a.alpha(a.a.max(0.73)), b.alpha(b.a.max(0.78))) };
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(exe: &str, monitor: isize, minimized: bool) -> Win {
        Win { hwnd: 42, title: "Google Chrome".into(), aumid: String::new(), exe: exe.into(), pid: 0, minimized, monitor }
    }

    #[test]
    fn exact_executable_names_not_chromium_windows_or_titles() {
        for name in [r"C:\Apps\Yandex\Browser\Application\BROWSER.EXE", "msedge.exe", "firefox.exe", "Chrome.exe", "brave.exe", "vivaldi.exe", "opera.exe"] {
            assert!(browser(name), "{name}");
        }
        for name in ["", "Code.exe", "Discord.exe", "msedgewebview2.exe", "notbrowser.exe", "browser.exe.old"] {
            assert!(!browser(name), "{name}");
        }
    }

    #[test]
    fn monitor_local_z_order_skips_minimised_windows() {
        fn top_browser(list: &[Win], id: isize) -> Option<&Win> {
            first_on(list, id, 0, |w| w.monitor).filter(|w| browser(&w.exe))
        }
        let list = [win("browser.exe", 1, false), win("Code.exe", 2, false), win("msedge.exe", 2, false)];
        assert!(top_browser(&list, 1).is_some());
        assert!(top_browser(&list, 2).is_none());
        assert!(top_browser(&list, 3).is_none());
        assert!(top_browser(&[win("firefox.exe", 1, true)], 1).is_none());
        assert!(top_browser(&[win("notepad.exe", 1, true), win("browser.exe", 1, false)], 1).is_some());
    }

    #[test]
    fn transfer_uses_current_display_even_with_a_stale_task_list() {
        let list = [win("browser.exe", 1, false), win("Code.exe", 1, false)];
        let current = |w: &Win| if browser(&w.exe) { 2 } else { w.monitor };
        assert_eq!(first_on(&list, 1, 0, current).unwrap().exe, "Code.exe");
        assert_eq!(first_on(&list, 2, 0, current).unwrap().exe, "browser.exe");
    }

    #[test]
    fn restored_foreground_beats_stale_maximized_window_only_on_its_screen() {
        let mut restored = win("T3.exe", 1, true);
        restored.hwnd = 76;
        let list = [win("browser.exe", 1, false), win("msedge.exe", 2, false), restored];
        assert_eq!(first_on(&list, 1, 76, |w| w.monitor).unwrap().exe, "T3.exe");
        assert_eq!(first_on(&list, 2, 76, |w| w.monitor).unwrap().exe, "msedge.exe");
        assert_eq!(first_on(&list, 1, 76, |w| if w.hwnd == 76 { 0 } else { w.monitor }).unwrap().exe, "browser.exe");
    }

    #[test]
    fn separate_switches_for_browsers_and_native_apps() {
        let mut cfg = smooth_core::config::Config::default();
        for app in [false, true] {
            for web in [false, true] {
                cfg.bar.hide_in_apps = app;
                cfg.bar.hide_in_browser = web;
                for name in ["ChatGPT.exe", "Codex.exe", "Code.exe", "explorer.exe", "browser.exe"] {
                    let w = win(name, 1, false);
                    let front = Front::classify(&w, true);
                    let is_browser = name == "browser.exe";
                    assert_eq!(front.hides(&cfg.bar), if is_browser { web } else { app });
                    assert_eq!(front.can_reveal(&cfg.bar, true), is_browser && web);
                    assert!(!Front::classify(&w, false).hides(&cfg.bar));
                }
            }
        }
    }

    #[test]
    fn edge_needs_continuous_hover_on_one_display() {
        let t = Instant::now();
        let mut d = Dwell::default();
        let mut at = |screen, down, ms| d.poll(screen, down, t + Duration::from_millis(ms));
        assert_eq!(at(Some(1), false, 0), None);
        assert_eq!(at(Some(1), false, 170), None);
        assert_eq!(at(None, false, 175), None);
        assert_eq!(at(Some(1), false, 200), None);
        assert_eq!(at(Some(2), false, 380), None);
        assert_eq!(at(Some(2), false, 560), Some(2));
        assert!(!d.pending());
    }

    #[test]
    fn a_drag_or_click_blocks_reveal_until_the_pointer_leaves() {
        let t = Instant::now();
        let mut d = Dwell::default();
        assert_eq!(d.poll(Some(1), false, t), None);
        assert_eq!(d.poll(Some(1), true, t + Duration::from_millis(50)), None);
        assert!(!d.pending());
        assert_eq!(d.poll(Some(1), false, t + Duration::from_secs(2)), None);
        assert_eq!(d.poll(None, false, t + Duration::from_secs(3)), None);
        assert_eq!(d.poll(Some(1), false, t + Duration::from_secs(4)), None);
        assert_eq!(d.poll(Some(1), false, t + Duration::from_millis(4190)), Some(1));
    }

    #[test]
    fn snapping_or_crossing_the_seam_is_not_full_screen() {
        let m = RECT { left: -2560, top: -240, right: 0, bottom: 1200 };
        assert!(fills(m, m));
        assert!(fills(RECT { left: -2559, bottom: 1199, ..m }, m));
        assert!(!fills(RECT { right: -1280, ..m }, m));
        assert!(!fills(RECT { left: -8, right: 3848, ..m }, m));
        assert!(!fills(RECT { top: 0, ..m }, m));
    }

    #[test]
    fn matte_only_changes_the_tint_and_respects_stronger_settings() {
        for dark in [true, false] {
            for strength in [0.32, 0.95] {
                let p = Palette::new(dark, Color::WHITE, strength);
                let mut out = matte(p);
                assert!(out.tint.0.a >= p.tint.0.a.max(0.65) && out.tint.1.a >= p.tint.1.a.max(0.71));
                out.tint = p.tint;
                assert_eq!(out, p);
            }
        }
    }
}
