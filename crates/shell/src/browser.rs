// Smooth Liquid. Added by Startupingarage on 2026-12-26. See CHANGES.md.
//! Browser behaviour is local to each monitor and never depends on the page title.
use smooth_core::color::{Color, Palette};
use smooth_platform::util::{hwnd, Monitor};
use smooth_platform::wins::Win;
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

fn first_on(windows: &[Win], monitor: isize, locate: impl Fn(&Win) -> isize) -> Option<&Win> {
    windows.iter().find(|w| !w.minimized && w.pid != std::process::id() && locate(w) == monitor)
}

/// The z-order comes from the task list, but a keyboard shortcut can move a
/// maximised window to another display without a move/size-end event.
pub fn top(windows: &[Win], monitor: isize) -> Option<&Win> {
    first_on(windows, monitor, |w| unsafe {
        let h = hwnd(w.hwnd);
        if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() {
            MonitorFromWindow(h, MONITOR_DEFAULTTONULL).0 as isize
        } else {
            0
        }
    })
}

pub fn maximised(top: Option<&Win>, m: &Monitor) -> bool {
    let Some(w) = top.filter(|w| browser(&w.exe)) else { return false };
    let h = hwnd(w.hwnd);
    unsafe {
        if IsZoomed(h).as_bool() {
            return true;
        }
        // Some browsers use a borderless window the size of the monitor.
        let mut r = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&mut r as *mut RECT).cast(), size_of::<RECT>() as u32).is_err() && GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        fills(r, RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h })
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
            first_on(list, id, |w| w.monitor).filter(|w| browser(&w.exe))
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
        assert_eq!(first_on(&list, 1, current).unwrap().exe, "Code.exe");
        assert_eq!(first_on(&list, 2, current).unwrap().exe, "browser.exe");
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
