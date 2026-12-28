// Smooth Liquid. Added by Startupingarage on 2026-12-27. See ORIGIN.md.
//! The real explorer paints its native controls into memory DCs. Composite
//! only the palette's two base fills. Glyphs, selection and file icons stay
//! crisp. A replace-latest mailbox keeps the UI independent from D3D / WGC.
use rexplorer_core::settings::Theme;
use smooth_compose::{
    Bitmap, Shape,
    live::{Material, Source},
};
use smooth_platform::{
    desktop,
    util::{self, hwnd, id},
    wins,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::*,
    },
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

pub const READY: u32 = WM_APP + 0x580;
pub const THEME: u32 = WM_APP + 0x581;
pub const WATCH: usize = 0x58A;
struct Frame {
    pos: RECT,
    w: usize,
    pixels: Vec<u32>,
}
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    invalid: AtomicBool,
    paused: AtomicBool,
    dark: AtomicBool,
    next: Mutex<Option<Frame>>,
}
struct View {
    window: HWND,
    job: Arc<Shared>,
    desktop: RefCell<desktop::Observer>,
    frame: RefCell<Option<Rc<Frame>>>,
    bg: Cell<u32>,
    surface: Cell<u32>,
}

// WindowFromPoint, GDI and window queries can dispatch messages synchronously.
// Keep the current view and frame alive, but never borrow the slot across Win32.
thread_local! { static VIEW: RefCell<Option<Rc<View>>> = const { RefCell::new(None) }; }

fn current() -> Option<Rc<View>> {
    VIEW.with_borrow(Clone::clone)
}

fn attach(window: HWND, job: Arc<Shared>, t: &Theme) {
    let old = VIEW.replace(Some(Rc::new(View { window, job, desktop: RefCell::default(), frame: RefCell::default(), bg: Cell::new(rgb(t.background)), surface: Cell::new(rgb(t.surface)) })));
    if let Some(old) = old {
        old.job.stop.store(true, Ordering::Release);
    }
}

fn rgb(c: u32) -> u32 {
    (c & 255) << 16 | c & 0xFF00 | (c >> 16) & 255
}

pub fn start(window: HWND, t: &Theme) {
    let owner = id(window);
    let job = Arc::new(Shared::default());
    job.dark.store(t.dark, Ordering::Relaxed);
    job.paused.store(!t.mica || t.contrast.is_some(), Ordering::Relaxed);
    attach(window, job.clone(), t);
    if std::thread::Builder::new().name("rexplorer-glass".into()).spawn(move || worker(owner, &job)).is_err() {
        VIEW.set(None);
        return;
    }
    unsafe {
        SetTimer(Some(window), WATCH, 180, None);
    }
}
pub fn stop(window: HWND) {
    unsafe {
        let _ = KillTimer(Some(window), WATCH);
    }
    if let Some(view) = VIEW.take() {
        view.job.stop.store(true, Ordering::Release);
    }
}
pub fn invalidate() {
    VIEW.with_borrow(|slot| {
        if let Some(v) = slot {
            v.job.invalid.store(true, Ordering::Release);
        }
    });
}
pub fn observe(t: &Theme) {
    observe_with(t, desktop::Observer::poll);
}

fn observe_with(t: &Theme, poll: impl FnOnce(&mut desktop::Observer, bool) -> bool) {
    let Some(v) = current() else { return };
    // Only the observer is exclusive. A nested timer can wait until the next tick.
    let Ok(mut desktop) = v.desktop.try_borrow_mut() else { return };
    v.bg.set(rgb(t.background));
    v.surface.set(rgb(t.surface));
    v.job.dark.store(t.dark, Ordering::Release);
    let pause = !t.mica || t.contrast.is_some() || unsafe { IsIconic(v.window).as_bool() };
    v.job.paused.store(pause, Ordering::Release);
    if pause {
        v.frame.take();
    }
    if poll(&mut desktop, !pause) {
        v.job.invalid.store(true, Ordering::Release);
    }
}
/// Render the title and address row to one off-screen surface. The rest of
/// the frame is a single background copy, clipped around the controls.
/// Double-buffering a ListView's parent tree would overpaint its native header.
pub unsafe fn paint_band(target: HDC, rc: RECT, end: i32, paint: impl FnOnce(HDC)) -> bool {
    let bottom = end.min(rc.bottom);
    let (w, h) = (rc.right - rc.left, bottom - rc.top);
    if w <= 0 || h <= 0 || w as i64 * h as i64 > 4_000_000 {
        return false;
    }
    let mem = CreateCompatibleDC(Some(target));
    if mem.is_invalid() {
        return false;
    }
    let bmp = CreateCompatibleBitmap(target, w, h);
    let old = SelectObject(mem, bmp.into());
    let mut done = false;
    if !old.is_invalid() {
        crate::rtl::match_dc(mem, target);
        if SetViewportOrgEx(mem, -rc.left, -rc.top, None).as_bool() {
            paint(mem);
            done = BitBlt(target, rc.left, rc.top, w, h, Some(mem), rc.left, rc.top, SRCCOPY).is_ok();
        }
        let _ = SelectObject(mem, old);
    }
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(mem);
    if done {
        ExcludeClipRect(target, rc.left, rc.top, rc.right, bottom);
    }
    done
}

unsafe fn invalidate_layers(window: HWND) {
    // The address and search edits contain native text/carets on opaque
    // backgrounds. Do not clear the caret on every video or animation frame.
    let flags = RDW_INVALIDATE | RDW_NOERASE;
    let _ = RedrawWindow(Some(window), None, None, flags | RDW_NOCHILDREN);
    let mut next = GetWindow(window, GW_CHILD);
    while let Ok(child) = next {
        next = GetWindow(child, GW_HWNDNEXT);
        if !matches!(GetDlgCtrlID(child) as usize, crate::ID_ADDR | crate::ID_SEARCH) && IsWindowVisible(child).as_bool() {
            let _ = RedrawWindow(Some(child), None, None, flags | RDW_ALLCHILDREN);
        }
    }
}

pub fn receive(window: HWND) {
    let Some(v) = current() else { return };
    if v.window != window || v.job.paused.load(Ordering::Acquire) {
        return;
    }
    {
        let Ok(mut pending) = v.job.next.try_lock() else { return };
        let Some(f) = pending.take() else { return };
        let mut frame = v.frame.borrow_mut();
        if let Some(old) = frame.as_ref()
            && old.pos == f.pos
            && old.pixels == f.pixels
        {
            return;
        }
        *frame = (!f.pixels.is_empty()).then(|| Rc::new(f));
    }
    unsafe {
        invalidate_layers(window);
    }
}

fn client_rect(win: HWND) -> Option<RECT> {
    let mut origin = POINT::default();
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(win, &mut rect).ok()?;
        if !ClientToScreen(win, &mut origin).as_bool() {
            return None;
        }
    }
    rect.left += origin.x;
    rect.right += origin.x;
    rect.top += origin.y;
    rect.bottom += origin.y;
    Some(rect)
}
fn intersects(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}
fn inside(outer: RECT, inner: RECT) -> bool {
    outer.left <= inner.left && outer.top <= inner.top && outer.right >= inner.right && outer.bottom >= inner.bottom
}
fn below(lister: &wins::Lister, owner: isize, rect: RECT, x: i32, y: i32) -> Vec<Source> {
    let mut sources = Vec::new();
    for win in lister.list().into_iter().skip_while(|w| w.hwnd != owner).skip(1) {
        if win.minimized || win.pid == std::process::id() {
            continue;
        }
        let mut r = RECT::default();
        let h = hwnd(win.hwnd);
        if wins::pid(h) != win.pid || unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, std::ptr::from_mut(&mut r).cast(), size_of::<RECT>() as u32) }.is_err() || !intersects(rect, r) {
            continue;
        }
        // Never start a capture for an exclusive game or pass through it.
        if wins::fullscreen(win.hwnd).is_some() && wins::listed_game(&win.exe) {
            break;
        }
        sources.push(Source { hwnd: win.hwnd, x: r.left - x, y: r.top - y, w: r.right - r.left, h: r.bottom - r.top });
        if inside(r, rect) || sources.len() == 3 {
            break;
        }
    }
    sources
}

fn publish(window: HWND, job: &Shared, frame: Frame) {
    if job.stop.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut next) = job.next.lock() {
        *next = Some(frame);
    }
    unsafe {
        let _ = PostMessageW(Some(window), READY, WPARAM(0), LPARAM(0));
    }
}
struct Scene {
    material: Material,
    area: RECT,
    shape: Vec<Shape>,
    dark: bool,
    sources: Vec<Source>,
    next_list: Instant,
}
fn canvas(rect: RECT) -> Option<RECT> {
    let mut area = None::<RECT>;
    for m in util::monitors() {
        let r = RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h };
        if !intersects(r, rect) {
            continue;
        }
        area = Some(area.map_or(r, |old| RECT { left: r.left.min(old.left), top: r.top.min(old.top), right: r.right.max(old.right), bottom: r.bottom.max(old.bottom) }));
    }
    area.filter(|a| i64::from(a.right - a.left) * i64::from(a.bottom - a.top) <= 24_000_000)
}
fn base(area: RECT, _dark: bool) -> std::rc::Rc<Bitmap> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if let Some((_, p)) = desktop::layers(&[(0, area.left, area.top, w, h)]).pop() {
        Bitmap::new(p.w, p.h, p.bgra)
    } else {
        // The shell can be starting, restarting, or on another desktop.
        use smooth_platform::wallpaper;
        let p = wallpaper::pixels(&wallpaper::current(area.left, area.top), w as u32, h as u32);
        Bitmap::new(p.w, p.h, p.bgra)
    }
}

fn worker(owner: isize, job: &Shared) {
    use windows::Win32::System::{
        Threading::*,
        WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    };
    unsafe {
        if RoInitialize(RO_INIT_MULTITHREADED).is_err() {
            return;
        }
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    run(owner, job);
    unsafe {
        RoUninitialize();
    }
}

fn run(owner: isize, job: &Shared) {
    let win = hwnd(owner);
    let list = wins::Lister::default();
    let mut scene = None::<Scene>;
    let mut layout = None;
    let mut next_wall = Instant::now();
    let mut prev = RECT::default();
    let mut interval = 80;
    let mut last_input = Instant::now();
    let mut settings = crate::liquid::options();
    let theme_file = rexplorer_core::settings::dir().join("themes/liquid.ini");
    let stamp = || std::fs::metadata(&theme_file).and_then(|m| m.modified()).ok();
    let mut loaded = stamp();
    while !job.stop.load(Ordering::Acquire) && wins::pid(win) == std::process::id() {
        std::thread::park_timeout(Duration::from_millis(interval));
        if job.stop.load(Ordering::Acquire) {
            break;
        }
        let Some(rect) = client_rect(win) else { break };
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let dark = job.dark.load(Ordering::Acquire);
        if last_input.elapsed() >= Duration::from_secs(2) {
            let new = crate::liquid::options();
            if new.tint != settings.tint || new.edge != settings.edge || new.live != settings.live {
                scene = None;
                layout = None;
            }
            let date = stamp();
            if loaded != date || new.hidden != settings.hidden {
                loaded = date;
                unsafe {
                    let _ = PostMessageW(Some(win), THEME, WPARAM(usize::from(new.hidden != settings.hidden)), LPARAM(0));
                }
            }
            settings = new;
            last_input = Instant::now();
        }
        let paused = job.paused.load(Ordering::Acquire)
            || unsafe { IsIconic(win).as_bool() || !IsWindowVisible(win).as_bool() }
            || w <= 0
            || h <= 0
            || i64::from(w) * i64::from(h) > 10_000_000
            || wins::cloaked(win)
            || wins::game_running();
        if paused {
            if scene.take().is_some() {
                publish(win, job, Frame { pos: rect, w: 0, pixels: vec![] });
            }
            layout = None;
            interval = 300;
            continue;
        }
        let now = Instant::now();
        let change = now >= next_wall && job.invalid.swap(false, Ordering::AcqRel);
        if rect != prev || layout.is_none() || change {
            layout = canvas(rect);
        }
        let Some(area) = layout else {
            interval = 500;
            continue;
        };
        interval = if w * h > 3_000_000 {
            155
        } else if wins::foreground() != owner {
            140
        } else {
            72
        };
        if scene.as_ref().is_none_or(|s| s.area != area) {
            let Ok(material) = Material::new(base(area, dark), settings.tint, settings.edge, settings.live) else {
                interval = 3000;
                continue;
            };
            scene = Some(Scene { material, area, shape: Vec::new(), dark, sources: Vec::new(), next_list: now });
            next_wall = now + Duration::from_secs(1);
        } else if change {
            if let Some(s) = &mut scene {
                s.material.scene.set_desktop(base(area, dark), true);
            }
            next_wall = now + Duration::from_millis(850);
        }
        let Some(s) = &mut scene else { continue };
        let scale = (unsafe { GetDpiForWindow(win) } as f32 / 96.).max(1.);
        let shape = Shape { rect: smooth_shapes::rect((rect.left - area.left) as f32, (rect.top - area.top) as f32, w as _, h as _), radius: 11. * scale };
        if settings.live && (s.next_list <= now || rect != prev) {
            s.sources = below(&list, owner, rect, area.left, area.top);
            s.next_list = now + Duration::from_millis(340);
        }
        prev = rect;
        let result = s.material.scene.update(s.sources.clone(), &[shape], &s.shape, scale);
        let Ok(changed) = result else {
            scene = None;
            interval = 1100;
            continue;
        };
        if !changed && s.dark == dark && s.shape == [shape] {
            continue;
        }
        match s.material.pixels(shape, scale, dark) {
            Ok(pixels) => {
                s.shape = vec![shape];
                s.dark = dark;
                publish(win, job, Frame { pos: rect, w: w as usize, pixels });
            }
            Err(_) => {
                scene = None;
                interval = 1100;
            }
        }
    }
}

fn info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    }
}
fn paper(hwnd: HWND, draw: impl FnOnce(&View, &Frame, i32, i32)) {
    let Some(rect) = client_rect(hwnd) else { return };
    let Some(v) = current() else { return };
    let Some(frame) = v.frame.borrow().clone() else { return };
    if v.job.paused.load(Ordering::Relaxed) || frame.w == 0 {
        return;
    }
    // Anchor the entire last complete frame to the window during a move.
    let Some(now) = client_rect(v.window) else { return };
    draw(&v, &frame, rect.left - now.left, rect.top - now.top)
}
pub fn active() -> bool {
    current().is_some_and(|v| v.frame.borrow().is_some())
}

pub fn backdrop(window: HWND, dc: HDC) -> bool {
    let mut ok = false;
    paper(window, |_, frame, _, _| {
        let (w, h) = (frame.w as i32, (frame.pixels.len() / frame.w) as i32);
        let mut r = RECT::default();
        unsafe {
            if GetClientRect(window, &mut r).is_ok() {
                let n = StretchDIBits(dc, 0, 0, r.right, r.bottom, 0, 0, w, h, Some(frame.pixels.as_ptr().cast()), &info(w, h), DIB_RGB_COLORS, SRCCOPY);
                ok = n != 0 && n != -1;
            }
        }
    });
    ok
}

// A top-down DIB replaces the original compatible bitmap only for custom
// controls. It still belongs to the calling paint routine.
pub struct Buffer {
    pub bmp: HBITMAP,
    bits: *mut u32,
    w: i32,
    h: i32,
}
impl Buffer {
    pub fn new(dc: HDC, w: i32, h: i32) -> Self {
        unsafe {
            let mut bits = std::ptr::null_mut();
            if w > 0 && h > 0 && i64::from(w) * i64::from(h) <= 12_000_000 {
                if let Ok(bmp) = CreateDIBSection(Some(dc), &info(w, h), DIB_RGB_COLORS, &mut bits, None, 0) {
                    return Self { bmp, bits: bits.cast(), w, h };
                }
            }
            Self { bmp: CreateCompatibleBitmap(dc, w, h), bits: std::ptr::null_mut(), w, h }
        }
    }
    /// Called only while bmp is still selected into the calling memory DC.
    pub unsafe fn finish(&self, hwnd: HWND) {
        if self.bits.is_null() || !GdiFlush().as_bool() {
            return;
        }
        paper(hwnd, |v, frame, x, y| {
            let w = self.w as usize;
            let surface = std::slice::from_raw_parts_mut(self.bits, w * self.h as usize);
            composite(surface, w, frame, x, y, v.bg.get(), v.surface.get());
        });
    }
}
fn composite(dst: &mut [u32], width: usize, f: &Frame, x: i32, y: i32, bg: u32, surface: u32) {
    let from = (-x).max(0) as usize;
    let to = width.min((f.w as i32 - x).max(0) as usize);
    if to <= from {
        return;
    }
    for (row, line) in dst.chunks_exact_mut(width).enumerate() {
        let yy = y + row as i32;
        if yy < 0 {
            continue;
        }
        let at = yy as usize * f.w + (from as i32 + x) as usize;
        let Some(src) = f.pixels.get(at..at + (to - from)) else { break };
        for (c, &s) in line[from..to].iter_mut().zip(src) {
            *c = Material::native_pixel(*c, s, bg, surface);
        }
    }
}

// The virtual list owns its own buffering and calls us on CDDS_POSTPAINT.
// Read from that control's DC only, then touch its invalidated clip.
pub unsafe fn list(hwnd: HWND, dc: HDC) {
    if !active() {
        return;
    }
    let mut r = RECT::default();
    if GetClientRect(hwnd, &mut r).is_err() || r.right <= 0 || r.bottom <= 0 || i64::from(r.right) * i64::from(r.bottom) > 10_000_000 {
        return;
    }
    let copy = CreateCompatibleDC(Some(dc));
    if copy.is_invalid() {
        return;
    }
    let buf = Buffer::new(dc, r.right, r.bottom);
    let old = SelectObject(copy, buf.bmp.into());
    if !old.is_invalid() {
        if !buf.bits.is_null() && BitBlt(copy, 0, 0, r.right, r.bottom, Some(dc), 0, 0, SRCCOPY).is_ok() {
            buf.finish(hwnd);
            let _ = BitBlt(dc, 0, 0, r.right, r.bottom, Some(copy), 0, 0, SRCCOPY);
        }
        let _ = SelectObject(copy, old);
    }
    let _ = DeleteObject(buf.bmp.into());
    let _ = DeleteDC(copy);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_hit_test_during_desktop_poll_can_read_the_glass_frame() {
        let job = Arc::new(Shared::default());
        let window = HWND::default();
        attach(window, job.clone(), &Theme::dark());
        current().unwrap().frame.replace(Some(Rc::new(Frame { pos: RECT::default(), w: 1, pixels: vec![0] })));
        observe_with(&Theme::dark(), |_, enabled| {
            assert!(enabled);
            // WindowFromPoint can synchronously re-enter the file list's subclass.
            unsafe { crate::theme::card_message(window, WM_NCHITTEST, 0) };
            assert!(active());
            observe_with(&Theme::dark(), |_, _| panic!("recursive desktop poll"));
            true
        });
        assert!(job.invalid.load(Ordering::Acquire));
        VIEW.take();
    }

    #[test]
    fn closing_and_reopening_during_poll_leaves_the_new_job_untouched() {
        let old = Arc::new(Shared::default());
        let next = Arc::new(Shared::default());
        attach(HWND::default(), old.clone(), &Theme::dark());
        observe_with(&Theme::dark(), |_, _| {
            attach(HWND::default(), next.clone(), &Theme::light());
            assert!(!active());
            true
        });
        assert!(old.stop.load(Ordering::Acquire));
        assert!(!next.invalid.load(Ordering::Acquire));
        assert!(Arc::ptr_eq(&VIEW.take().unwrap().job, &next));
    }

    #[test]
    fn native_text_icons_and_selection_stay_opaque_while_fill_follows_the_frame() {
        let f = Frame { pos: RECT::default(), w: 4, pixels: vec![0xff3f4852, 0xff445566, 0xffaabbcc, 0xff444444] };
        let mut d = [0x112233, 0x112233, 0x884433, 0x00ff00, 0x00ffffff, 0xabcdef];
        composite(&mut d, 6, &f, -1, 0, 0x112233, 0x884433);
        assert_eq!(d[0], 0x112233);
        assert_eq!(d[1], 0xff3f4852);
        assert_ne!(d[2], 0x884433);
        assert_eq!(d[3..], [0x00ff00, 0x00ffffff, 0xabcdef]);
    }
}
