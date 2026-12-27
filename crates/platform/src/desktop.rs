// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Background of the GPU scene. Ask only Explorer's desktop host to paint
//! itself, including its icons. Never read a monitor DC or save pixels to disk.
use crate::image::Pixels;
use crate::util::{hwnd, id};
use std::cell::Cell;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// windows-rs groups this user32 entry point under Storage_Xps.
#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(window: HWND, dc: HDC, flags: u32) -> BOOL;
}
const PW_RENDERFULLCONTENT: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Host {
    root: isize,
    list: isize,
    thread: u32,
    pid: u32,
    visible: bool,
}

fn find() -> Option<Host> {
    unsafe {
        let shell = GetShellWindow();
        let mut pid = 0;
        if shell.is_invalid() || GetWindowThreadProcessId(shell, Some(&mut pid)) == 0 || pid == 0 {
            return None;
        }
        let mut worker = None;
        for index in 0..32 {
            let root = if index == 0 {
                let mut name = [0u16; 32];
                let len = GetClassNameW(shell, &mut name);
                if !matches!(String::from_utf16_lossy(&name[..len.max(0) as usize]).as_str(), "Progman" | "WorkerW") {
                    continue;
                }
                shell
            } else {
                let Ok(next) = FindWindowExW(None, worker, w!("WorkerW"), None) else { break };
                worker = Some(next);
                next
            };
            let Ok(view) = FindWindowExW(Some(root), None, w!("SHELLDLL_DefView"), None) else { continue };
            let Ok(list) = FindWindowExW(Some(view), None, w!("SysListView32"), w!("FolderView")) else { continue };
            let mut owner = 0;
            if [root, view, list].into_iter().any(|h| GetWindowThreadProcessId(h, Some(&mut owner)) == 0 || owner != pid) {
                continue;
            }
            return Some(Host { root: id(root), list: id(list), thread: GetWindowThreadProcessId(list, None), pid, visible: IsWindowVisible(list).as_bool() });
        }
        None
    }
}

// This out-of-context notification runs on the message-loop thread. Restrict
// it to the desktop list's own thread and never ask Explorer to draw here.
thread_local! {
    static LIST: Cell<isize> = const { Cell::new(0) };
    static DIRTY: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn changed(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if id(h) == LIST.get()
        && (object == OBJID_CLIENT.0 || object == OBJID_WINDOW.0)
        && matches!(event, EVENT_OBJECT_CREATE | EVENT_OBJECT_DESTROY | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_REORDER | EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_NAMECHANGE)
    {
        DIRTY.set(true);
    }
}

// Explorer can move an existing item without emitting an accessibility
// event for SysListView32. Observe the end of a desktop gesture on the
// existing optics timer. No global input hook or idle desktop capture.
#[derive(Default)]
struct DesktopGesture {
    armed: bool,
}
impl DesktopGesture {
    fn sample(&mut self, down: bool, on_desktop: bool) -> bool {
        if down {
            self.armed |= on_desktop;
            false
        } else {
            std::mem::take(&mut self.armed)
        }
    }
}

#[derive(Default)]
pub struct Observer {
    gesture: DesktopGesture,
    was_foreground: bool,
    host: Option<Host>,
    hook: Option<HWINEVENTHOOK>,
    last_check: Option<Instant>,
}

impl Observer {
    pub fn poll(&mut self, enabled: bool) -> bool {
        if enabled && self.last_check.is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
            self.last_check = Some(Instant::now());
            let host = find();
            if self.host != host {
                self.stop();
                self.host = host;
                if let Some(h) = host {
                    LIST.set(h.list);
                    let hook = unsafe { SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_NAMECHANGE, None, Some(changed), h.pid, h.thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
                    if !hook.is_invalid() {
                        self.hook = Some(hook);
                    }
                }
                DIRTY.set(true);
            }
        } else if !enabled && self.host.is_some() {
            self.stop();
            self.last_check = None;
        }
        let mut dirty = DIRTY.replace(false);
        if enabled {
            if let Some(host) = self.host {
                use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
                let foreground = unsafe { id(GetForegroundWindow()) == host.root };
                let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 };
                let mut pt = windows::Win32::Foundation::POINT::default();
                let over_list = down && unsafe { GetCursorPos(&mut pt).is_ok() && id(WindowFromPoint(pt)) == host.list };
                dirty |= self.gesture.sample(down, over_list || foreground);
                dirty |= self.was_foreground && !foreground;
                self.was_foreground = foreground;
            }
        }
        dirty && enabled
    }

    fn stop(&mut self) {
        if let Some(hook) = self.hook.take() {
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        self.gesture.armed = false;
        self.was_foreground = false;
        LIST.set(0);
        self.host = None;
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        self.stop();
    }
}

pub type Screen = (isize, i32, i32, i32, i32);
pub type Layers = Vec<(isize, Pixels)>;

fn slice_layer(bounds: RECT, bytes: &[u8], (_, x, y, w, h): Screen) -> Option<Pixels> {
    if w <= 0 || h <= 0 || x < bounds.left || y < bounds.top || x.checked_add(w)? > bounds.right || y.checked_add(h)? > bounds.bottom {
        return None;
    }
    let stride = (bounds.right - bounds.left) as usize * 4;
    let offset = (y - bounds.top) as usize * stride + (x - bounds.left) as usize * 4;
    let len = w as usize * 4;
    let mut bgra = Vec::with_capacity(len * h as usize);
    let mut painted = false;
    for row in 0..h as usize {
        let start = offset + row * stride;
        let src = bytes.get(start..start + len)?;
        painted |= !painted && src.as_chunks::<4>().0.iter().any(|p| p[0] | p[1] | p[2] != 0);
        bgra.extend_from_slice(src);
    }
    if !painted {
        return None;
    }
    for p in bgra.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
    Some(Pixels { w: w as u32, h: h as u32, bgra })
}

// Blocking GDI rendering stays off the shell thread. One bounded top-down
// DIB covers the virtual desktop, including negative monitor coordinates.
pub fn layers(screens: &[Screen]) -> Layers {
    let Some(host) = find().filter(|h| h.visible) else { return vec![] };
    let root = hwnd(host.root);
    let mut rect = RECT::default();
    if screens.is_empty() || unsafe { GetWindowRect(root, &mut rect) }.is_err() {
        return vec![];
    }
    let w = rect.right.saturating_sub(rect.left);
    let h = rect.bottom.saturating_sub(rect.top);
    if w < 1 || h < 1 || i64::from(w) * i64::from(h) > 24_000_000 {
        return vec![];
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    };
    let mut out = vec![];
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return out;
        }
        let mut bits = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let previous = SelectObject(dc, bitmap.into());
            if !previous.is_invalid() {
                let mut after = RECT::default();
                if !bits.is_null()
                    && find() == Some(host)
                    && PrintWindow(root, dc, PW_RENDERFULLCONTENT).as_bool()
                    && GdiFlush().as_bool()
                    && GetWindowRect(root, &mut after).is_ok()
                    && rect == after
                    && find() == Some(host)
                {
                    let bytes = std::slice::from_raw_parts(bits.cast::<u8>(), w as usize * h as usize * 4);
                    for &screen in screens {
                        if let Some(p) = slice_layer(rect, bytes, screen) {
                            out.push((screen.0, p));
                        }
                    }
                }
                let _ = SelectObject(dc, previous);
            }
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_an_icon_refreshes_once_even_without_a_list_notification() {
        let mut gesture = DesktopGesture::default();
        assert!(!gesture.sample(true, false));
        assert!(!gesture.sample(false, false)); // another application
        assert!(!gesture.sample(true, true));
        assert!(!gesture.sample(true, false)); // left the list before mouse-up
        assert!(gesture.sample(false, false));
        assert!(!gesture.sample(false, true)); // no continuous sampling
    }

    #[test]
    fn desktop_is_cropped_per_monitor_and_empty_surfaces_fall_back() {
        let rect = RECT { left: -2, top: -1, right: 2, bottom: 1 };
        let row: Vec<u8> = (0..8).flat_map(|i| [i, 1, 2, 0]).collect();
        let left = slice_layer(rect, &row, (1, -2, -1, 2, 2)).unwrap();
        assert_eq!(&left.bgra[8..12], &[4, 1, 2, 255]);
        let right = slice_layer(rect, &row, (2, 0, 0, 2, 1)).unwrap();
        assert_eq!(&right.bgra, &[6, 1, 2, 255, 7, 1, 2, 255]);
        assert!(slice_layer(rect, &row, (2, -3, 0, 2, 1)).is_none());
        assert!(slice_layer(rect, &[0; 32], (2, 0, 0, 2, 1)).is_none());
        assert!(slice_layer(rect, &row[..12], (2, 0, 0, 2, 1)).is_none());
    }

    #[test]
    #[ignore = "requires a visible Explorer desktop"]
    fn paints_only_the_desktop_in_memory() {
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let screens: Vec<_> = crate::util::monitors().into_iter().map(|m| (m.id, m.x, m.y, m.w, m.h)).collect();
        assert!(!screens.is_empty());
        let before = Instant::now();
        let result = layers(&screens);
        println!("{} desktop layers in {:?}", result.len(), before.elapsed());
        assert_eq!(screens.len(), result.len());
        for (id, p) in result {
            let m = screens.iter().find(|m| m.0 == id).unwrap();
            assert_eq!((p.w, p.h), (m.3 as u32, m.4 as u32));
            assert!(p.bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        }
    }
}
