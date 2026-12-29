// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! The glass strip shown during a Windows title-bar drag.
//! Diagrams, hit testing and the drop preview use the same partitions.
use crate::layout::STRIP;
use crate::overlay::Overlay;
use crate::state::State;
use crate::ui::Ui;
use smooth_core::config::{Bar, Edge, Hide, SnapLayout as Layout, SnapMode};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::{util, wins};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};

pub struct Display {
    pub id: isize,
    pub key: String,
    pub width: i32,
    pub height: i32,
}

impl From<&util::Monitor> for Display {
    fn from(m: &util::Monitor) -> Self {
        Self { id: m.id, key: wins::display_key(&m.name), width: m.w, height: m.h }
    }
}

pub fn name(layout: Layout) -> &'static str {
    match layout {
        Layout::All => tr("All"),
        Layout::Halves => tr("Two halves"),
        Layout::WideFirst => tr("Wide first"),
        Layout::WideLast => tr("Wide last"),
        Layout::Thirds => tr("Three equal zones"),
        Layout::Main => tr("Main and two small zones"),
        Layout::Quarters => tr("Four quarters"),
    }
}

// Use shared boundaries. Round offsets before adding negative monitor origins.
fn tiles(layout: Layout, portrait: bool, area: Rect) -> impl Iterator<Item = Rect> {
    let parts: &[(u8, u8, u8, u8)] = match layout {
        Layout::All => &[],
        Layout::Halves => &[(0, 0, 3, 6), (3, 0, 6, 6)],
        Layout::WideFirst => &[(0, 0, 4, 6), (4, 0, 6, 6)],
        Layout::WideLast => &[(0, 0, 2, 6), (2, 0, 6, 6)],
        Layout::Thirds => &[(0, 0, 2, 6), (2, 0, 4, 6), (4, 0, 6, 6)],
        Layout::Main => &[(0, 0, 3, 6), (3, 0, 6, 3), (3, 3, 6, 6)],
        Layout::Quarters => &[(0, 0, 3, 3), (3, 0, 6, 3), (0, 3, 3, 6), (3, 3, 6, 6)],
    };
    parts.iter().map(move |&(l, t, r, b)| {
        let (l, t, r, b) = if portrait { (t, l, b, r) } else { (l, t, r, b) };
        let x = |n: u8| area.x + (area.w * n as f32 / 6.0).round();
        let y = |n: u8| area.y + (area.h * n as f32 / 6.0).round();
        rect(x(l), y(t), x(r) - x(l), y(b) - y(t))
    })
}

pub fn diagram(ui: &Ui, layout: Layout, portrait: bool, r: Rect, active: Option<usize>, small: bool) {
    let (pad, radius) = if small { (0.7, 1.5) } else { (1.5, 3.5) };
    for (n, cell) in tiles(layout, portrait, r).enumerate() {
        let hot = active == Some(n);
        let color = if hot {
            ui.c.accent
        } else if small {
            ui.c.text.alpha(0.65)
        } else {
            ui.c.text.alpha(0.19)
        };
        let cell = cell.inset(pad, pad);
        ui.p.fill(cell, radius, color);
        if !small && !hot {
            ui.p.stroke(cell.inset(0.5, 0.5), radius, 1.0, ui.c.text.alpha(0.24));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Zone(Layout, usize);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Picker {
    pub monitor: isize,
    /// Relative to the Liquid surface, in logical coordinates.
    pub bounds: Rect,
    /// Relative to the virtual desktop, in physical pixels.
    pub preview: Option<Rect>,
    layout: Layout,
    portrait: bool,
    choice: Option<Zone>,
}

impl Picker {
    fn new(m: &util::Monitor, scale: f32, layout: Layout) -> Self {
        let portrait = m.h > m.w;
        let width = m.w as f32 / scale;
        let count = if layout == Layout::All { Layout::ALL.len() - 1 } else { 1 };
        let step = if count == 1 {
            134.0
        } else if portrait {
            54.0
        } else {
            86.0
        };
        let w = (count as f32 * step + 14.0).min(width - 16.0);
        let h = if portrait || count == 1 { 88.0 } else { 68.0 };
        Self { monitor: m.id, bounds: rect((width - w) * 0.5, 0.0, w, h), layout, portrait, choice: None, preview: None }
    }

    pub fn covers(self, r: Rect) -> bool {
        let q = self.bounds;
        r.x < q.right() && q.x < r.right() && r.y < q.bottom() && q.y < r.bottom()
    }

    fn diagrams(self) -> impl Iterator<Item = (Layout, Rect)> {
        let filter = self.layout;
        let count = if filter == Layout::All { Layout::ALL.len() - 1 } else { 1 };
        let r = rect(7.0, 10.0, self.bounds.w - 14.0, self.bounds.h - 20.0);
        let step = r.w / count as f32;
        Layout::ALL.iter().copied().filter(move |&l| l != Layout::All && (filter == Layout::All || l == filter)).enumerate().map(move |(i, l)| {
            let w = (step - 9.0).min(if self.portrait { 48.0 } else { 120.0 });
            (l, rect(r.x + step * i as f32, r.y, step, r.h).center(w, r.h))
        })
    }

    fn hit(self, point: (f32, f32)) -> Option<Zone> {
        let (x, y) = (point.0 - self.bounds.x, point.1 - self.bounds.y);
        self.diagrams().find_map(|(l, r)| tiles(l, self.portrait, r).position(|c| c.contains(x, y)).map(|i| Zone(l, i)))
    }

    pub fn draw(self, ui: &Ui) {
        for (layout, r) in self.diagrams() {
            let active = self.choice.filter(|z| z.0 == layout).map(|z| z.1);
            diagram(ui, layout, self.portrait, r, active, false);
        }
    }

    fn choose(&mut self, point: (f32, f32), work: Rect) {
        self.choice = self.hit(point);
        self.preview = self.choice.and_then(|Zone(l, n)| tiles(l, self.portrait, work).nth(n));
    }
}

// rcWork can already exclude a reserved bar. Never subtract it twice.
pub(crate) fn usable(m: &util::Monitor, scale: f32, bar: &Bar, mut r: Rect) -> Rect {
    if bar.hide != Hide::Always {
        let strip = (STRIP * scale).round();
        match bar.edge {
            Edge::Top => {
                let top = r.y.max(m.y as f32 + strip);
                r.h -= top - r.y;
                r.y = top;
            }
            Edge::Bottom => r.h = r.h.min((m.y + m.h) as f32 - strip - r.y),
        }
    }
    r
}

// Windows uses the same event for resizing. A title drag translates both
// edges together. A resize keeps at least one edge fixed on each axis.
fn translated(prev: Rect, next: Rect) -> bool {
    prev.w == next.w && prev.h == next.h && (prev.x != next.x || prev.y != next.y)
}

const ARM: Duration = Duration::from_millis(85);

struct Intent {
    edge: Option<isize>,
    windows_bar: bool,
}

impl Intent {
    fn new(windows_bar: bool) -> Self {
        Self { edge: None, windows_bar }
    }

    fn reset(&mut self) {
        self.edge = None;
    }

    fn requires_shift(&self, mode: SnapMode) -> bool {
        mode == SnapMode::Shift || self.windows_bar
    }

    fn show(&mut self, picker: Picker, (x, y): (f32, f32), mode: SnapMode, shift: bool) -> bool {
        let r = picker.bounds;
        if mode == SnapMode::Off {
            self.reset();
            return false;
        }
        // Never compete with a Windows Snap bar that the user left enabled.
        if self.requires_shift(mode) {
            self.reset();
            return shift && (!self.windows_bar || y >= 24.0);
        }
        let in_corner = (x - r.cx()).abs() >= r.cx() - 32.0;
        if in_corner || y > r.bottom() + 8.0 || self.edge != Some(picker.monitor) {
            self.reset();
        }
        // Input is monitor-relative. Only physical row zero maps to exactly
        // zero at every DPI. Ordinary title-bar drags must never open the row.
        if y == 0.0 && !in_corner {
            self.edge = Some(picker.monitor);
        }
        self.edge == Some(picker.monitor)
    }
}

fn down(key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

fn primary() -> bool {
    down(if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON })
}

fn screen_at(screens: &[Overlay], (x, y): (i32, i32)) -> Option<&Overlay> {
    screens.iter().find(|s| x >= s.m.x && x < s.m.x + s.m.w && y >= s.m.y && y < s.m.y + s.m.h)
}

impl Picker {
    pub(crate) fn example(m: &util::Monitor, scale: f32, bar: &Bar) -> Self {
        let mut p = Self::new(m, scale, Layout::All);
        let work = usable(m, scale, bar, rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32));
        let (_, r) = p.diagrams().nth(1).unwrap();
        p.choose((p.bounds.x + r.x + r.w * 0.3, p.bounds.y + r.cy()), work);
        p
    }

    fn drop_target(self, id: isize, point: (f32, f32), age: Duration) -> Option<Rect> {
        (self.monitor == id && age >= ARM && self.hit(point) == self.choice).then_some(self.preview).flatten()
    }
}

pub struct Drag {
    pub window: wins::MoveWindow,
    first: Rect,
    last: Rect,
    moved: bool,
    intent: Intent,
    since: Instant,
    ended: Option<Instant>,
}

impl Drag {
    pub fn begin(h: isize) -> Option<Self> {
        if !primary() || down(VK_ESCAPE) {
            return None;
        }
        let window = wins::MoveWindow::begin(h)?;
        let first = window.bounds()?;
        Some(Self { window, first, last: first, moved: false, intent: Intent::new(wins::windows_snap_bar_enabled()), since: Instant::now(), ended: None })
    }

    /// Keep a short grace period for the out-of-context end event. Missing
    /// events may clear the preview but may never place a window.
    pub fn tick(&mut self, st: &State, screens: &[Overlay], covered: &[isize]) -> Result<Option<Picker>, ()> {
        let now = Instant::now();
        if down(VK_ESCAPE) {
            return Err(());
        }
        if !primary() || !self.window.in_move_loop() {
            let at = *self.ended.get_or_insert(now);
            return if now.duration_since(at) < Duration::from_millis(150) { Ok(st.zones) } else { Err(()) };
        }
        self.ended = None;
        let bounds = self.window.bounds().ok_or(())?;
        self.moved |= translated(self.last, bounds);
        self.last = bounds;
        if !self.moved {
            return Ok(None);
        }
        let pos = util::cursor();
        let Some(s) = screen_at(screens, pos).filter(|s| !covered.contains(&s.m.id)) else {
            self.intent.reset();
            return Ok(None);
        };
        let m = &s.m;
        let p = s.point(pos.0 - m.x, pos.1 - m.y);
        let bar = &st.cfg.bar;
        let layout = st.displays.iter().find(|d| d.id == m.id).and_then(|d| bar.snap_layouts.get(&d.key)).copied().unwrap_or_default();
        let mut picker = Picker::new(m, s.scale, layout);
        if !self.intent.show(picker, p, bar.snap, down(VK_SHIFT)) {
            return Ok(None);
        }
        let work = usable(m, s.scale, bar, wins::work_area(m.id).ok_or(())?);
        if work.w < 480.0 || work.h < 300.0 || picker.bounds.w < 180.0 && layout == Layout::All {
            return Ok(None);
        }
        picker.choose(p, work);
        if st.zones != Some(picker) {
            self.since = now;
        }
        Ok(Some(picker))
    }

    pub fn finish(self, st: &State, screens: &[Overlay], pos: (i32, i32)) {
        let Some(picker) = st.zones else { return };
        let Some(s) = screen_at(screens, pos) else { return };
        if primary() || down(VK_ESCAPE) || (self.intent.requires_shift(st.cfg.bar.snap) && !down(VK_SHIFT)) || self.window.bounds() == Some(self.first) {
            return;
        }
        let p = s.point(pos.0 - s.m.x, pos.1 - s.m.y);
        if let Some(target) = picker.drop_target(s.m.id, p, self.since.elapsed()) {
            self.window.place(s.m.id, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn monitor() -> util::Monitor {
        util::Monitor { id: 2, name: "test".into(), x: -2561, y: -250, w: 2561, h: 1441, scale: 1.5, primary: false }
    }

    #[test]
    fn every_diagram_maps_to_its_visible_tile_even_at_fractional_dpi() {
        for portrait in [false, true] {
            let mut m = monitor();
            if portrait {
                std::mem::swap(&mut m.w, &mut m.h);
            }
            let work = rect(m.x as f32, m.y as f32 + 58.0, m.w as f32, m.h as f32 - 58.0);
            for &layout in Layout::ALL {
                for scale in [1.0, 1.25, 1.5, 2.0, 2.5, 3.0] {
                    let p = Picker::new(&m, scale, layout);
                    assert!(p.bounds.x >= 0.0 && p.bounds.right() <= m.w as f32 / scale);
                    assert_eq!(p.diagrams().count(), if layout == Layout::All { 6 } else { 1 });
                    for (l, d) in p.diagrams() {
                        let mut total = 0.0;
                        let mut areas = Vec::new();
                        for (i, c) in tiles(l, portrait, d).enumerate() {
                            let mut active = p;
                            let point = (c.cx() + p.bounds.x, c.cy() + p.bounds.y);
                            active.choose(point, work);
                            assert_eq!(active.choice, Some(Zone(l, i)));
                            let r = active.drop_target(m.id, point, ARM).unwrap();
                            assert!(r.x >= work.x && r.right() <= work.right() && r.y >= work.y && r.bottom() <= work.bottom());
                            for other in &areas {
                                let other: &Rect = other;
                                assert!(other.right() <= r.x || r.right() <= other.x || other.bottom() <= r.y || r.bottom() <= other.y);
                            }
                            areas.push(r);
                            total += r.w * r.h;
                        }
                        assert_eq!(total, work.w * work.h);
                    }
                }
            }
        }
    }

    #[test]
    fn reserve_each_edge_once_and_keep_the_os_work_area() {
        let m = monitor();
        let mut bar = Bar { edge: Edge::Top, ..Bar::default() };
        let r = rect(-2561.0, -250.0, 2561.0, 1441.0);
        let h = (STRIP * m.scale).round();
        let top = usable(&m, m.scale, &bar, r);
        assert_eq!(top, rect(r.x, r.y + h, r.w, r.h - h));
        assert_eq!(usable(&m, m.scale, &bar, top), top);
        bar.edge = Edge::Bottom;
        let bottom = usable(&m, m.scale, &bar, r);
        assert_eq!(bottom, rect(r.x, r.y, r.w, r.h - h));
        assert_eq!(usable(&m, m.scale, &bar, bottom), bottom);
        bar.hide = Hide::Always;
        assert_eq!(usable(&m, m.scale, &bar, r), r);
    }

    #[test]
    fn snap_requires_the_same_highlight_on_the_same_screen() {
        let m = monitor();
        let mut p = Picker::new(&m, m.scale, Layout::Halves);
        let (x, y) = p.bounds.center_point();
        let work = rect(-2561.0, -250.0, 2561.0, 1441.0);
        p.choose((x - 20.0, y), work);
        assert_eq!(p.drop_target(m.id, (x - 20.0, y), ARM), Some(rect(-2561.0, -250.0, 1281.0, 1441.0)));
        assert_eq!(p.drop_target(1, (x - 20.0, y), ARM), None);
        assert_eq!(p.drop_target(m.id, (x - 20.0, y), Duration::ZERO), None);
        assert_eq!(p.drop_target(m.id, (x + 20.0, y), ARM), None);
        assert_eq!(p.drop_target(m.id, (x, 0.0), ARM), None);
        p.choose((x, 0.0), work);
        assert_eq!(p.preview, None);
    }

    #[test]
    fn only_a_real_top_pixel_contact_arms_the_picker() {
        let m = monitor();
        for scale in [1.0, 1.14, 1.25, 1.5, 1.71, 2.0, 2.5, 3.0] {
            let p = Picker::new(&m, scale, Layout::All);
            let mut i = Intent::new(false);
            assert_eq!(p.bounds.y, 0.0);
            let x = p.bounds.cx();
            // Passing through the former activation band, even for many
            // samples one physical pixel from the top, cannot open the row.
            for y in (1..=340).rev().chain(std::iter::repeat_n(1, 200)) {
                assert!(!i.show(p, (x, y as f32 / scale), SnapMode::Top, false));
            }
            assert!(i.show(p, (x, 0.0), SnapMode::Top, false));
            assert!(i.show(p, p.bounds.center_point(), SnapMode::Top, false));
            assert!(!i.show(p, (x, p.bounds.bottom() + 9.0), SnapMode::Top, false));
            assert!(!i.show(p, p.bounds.center_point(), SnapMode::Top, false));
        }
    }

    #[test]
    fn disabled_windows_bar_gives_liquid_the_top_edge_and_path_back_to_a_zone() {
        let m = monitor();
        for edge in [Edge::Top, Edge::Bottom] {
            for &layout in Layout::ALL {
                let bar = Bar { edge, ..Bar::default() };
                let mut p = Picker::new(&m, m.scale, layout);
                let mut i = Intent::new(false);
                assert!(i.show(p, (100.0, 0.0), SnapMode::Top, false));
                assert!(i.show(p, (200.0, 2.0), SnapMode::Top, false));
                assert_eq!(p.hit((p.bounds.cx(), 0.0)), None);
                let (l, diagram) = p.diagrams().next().unwrap();
                let c = tiles(l, false, diagram).next().unwrap();
                let point = (p.bounds.x + c.cx(), p.bounds.y + c.cy());
                assert!(i.show(p, point, SnapMode::Top, false));
                let work = usable(&m, m.scale, &bar, rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32));
                p.choose(point, work);
                assert_eq!(p.drop_target(m.id, point, ARM), tiles(l, false, work).next());
                assert!(!i.show(p, (point.0, p.bounds.bottom() + 24.0), SnapMode::Top, false));
                assert!(!i.show(p, point, SnapMode::Top, false));
            }
        }
    }

    #[test]
    fn edge_respects_corners_modifiers_and_display_changes() {
        let m = monitor();
        let mut p = Picker::new(&m, m.scale, Layout::All);
        let mut i = Intent::new(false);
        let middle = (p.bounds.cx(), 0.0);
        for x in [0.0, p.bounds.cx() * 2.0 - 1.0] {
            assert!(!i.show(p, (x, 0.0), SnapMode::Top, false));
        }
        assert!(!i.show(p, middle, SnapMode::Off, true));
        assert!(!i.show(p, middle, SnapMode::Shift, false));
        assert!(i.show(p, middle, SnapMode::Shift, true));
        assert!(!i.show(p, p.bounds.center_point(), SnapMode::Shift, false));
        assert!(i.show(p, middle, SnapMode::Top, false));
        p.monitor += 1;
        assert!(!i.show(p, p.bounds.center_point(), SnapMode::Top, false));
        assert!(i.show(p, middle, SnapMode::Top, false));
        i.reset();
        assert!(!i.show(p, p.bounds.center_point(), SnapMode::Top, false));
        let mut native = Intent::new(true);
        assert!(!native.show(p, middle, SnapMode::Top, true));
        assert!(!native.show(p, p.bounds.center_point(), SnapMode::Top, false));
        assert!(native.show(p, p.bounds.center_point(), SnapMode::Top, true));
    }

    #[test]
    fn a_resize_does_not_arm_the_picker() {
        let r = rect(100., 100., 640., 480.);
        assert!(!translated(r, r));
        assert!(!translated(r, rect(120., 120., 620., 460.)));
        assert!(!translated(r, rect(100., 80., 640., 500.)));
        assert!(translated(r, r.offset(0., -15.)));
        assert!(translated(r, r.offset(-175., 0.)));
    }
}
