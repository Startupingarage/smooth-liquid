// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Gfx, GlassStyle, Thumbs};
use smooth_core::config::{Edge, Island};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// Panels anchored to a button rather than the whole island.
pub fn floats_above_bar(st: &State, w: &What) -> bool {
    matches!(w, What::Start | What::Files | What::Calendar) || (st.cfg.bar.floating_panels && panel_owner(w).is_some())
}

/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, w: &What) -> Option<Island> {
    if floats_above_bar(st, w) {
        None
    } else {
        panel_owner(w)
    }
}

/// The island that normally expands, even when the panel is set to float.
pub fn panel_owner(w: &What) -> Option<Island> {
    match w {
        What::Start | What::Files => Some(Island::Apps),
        What::Home | What::Code | What::Clips | What::Shot | What::Update => Some(Island::Pill),
        What::Quick(_) => Some(Island::Status),
        _ => None,
    }
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher)
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the pill, because it has something to say.
    Pill,
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news => Side::Pill,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill => i == Island::Pill,
            Side::Panel | Side::Gone => false,
        }
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    /// An island under the pointer while it is being dragged, and the pointer's place.
    pub held: Option<(Island, f32)>,
    pub cargo: Option<Cargo>,
}

impl Shown {
    pub fn needs_mouse_watch(&self, hands_off: bool) -> bool {
        !hands_off && (self.panel.as_ref().is_some_and(|p| p.monitor != PREFERENCES) || self.menu.is_some())
    }
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Sheet,
    Pop,
    Bar(Island),
}

/// A full-screen app can keep the edge while Win explicitly opens a panel.
/// No surface may depend on captured pixels while capture is paused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LensMode {
    All,
    PanelsOnly,
    Paused,
}

impl LensMode {
    fn select(enabled: bool, fullscreen: bool, front: crate::browser::Front, bar: &smooth_core::config::Bar) -> Self {
        if !enabled || (fullscreen && !front.can_reveal(bar, true)) {
            Self::Paused
        } else if front == crate::browser::Front::Browser {
            Self::PanelsOnly
        } else {
            Self::All
        }
    }

    fn matte(self, what: &What) -> bool {
        self == Self::Paused || (self == Self::PanelsOnly && matches!(what, What::Island(_)))
    }

    fn palette(self, mut p: smooth_core::color::Palette) -> smooth_core::color::Palette {
        if self == Self::Paused {
            // Keep a readable body even if the compositor cannot sample the game.
            p.tint.0.a = p.tint.0.a.max(0.85);
            p.tint.1.a = p.tint.1.a.max(0.88);
            p
        } else {
            crate::browser::matte(p)
        }
    }
}

/// Only physical screens reserve space, capture glass or get raised with the dock.
/// Input and accessibility include the independent settings window as the last layer.
pub const PREFERENCES: isize = isize::MIN;

#[derive(Default)]
pub struct Screens {
    pub physical: Vec<Overlay>,
    pub preferences: Option<Overlay>,
}
impl Screens {
    pub fn all(&self) -> impl Iterator<Item = &Overlay> {
        self.physical.iter().chain(self.preferences.iter())
    }
    pub fn all_mut(&mut self) -> impl Iterator<Item = &mut Overlay> {
        self.physical.iter_mut().chain(self.preferences.iter_mut())
    }
    pub fn is_preferences(&self, h: isize) -> bool {
        self.preferences.as_ref().is_some_and(|s| s.input == h)
    }
}
impl std::ops::Deref for Screens {
    type Target = [Overlay];
    fn deref(&self) -> &[Overlay] { &self.physical }
}
impl std::ops::DerefMut for Screens {
    fn deref_mut(&mut self) -> &mut [Overlay] { &mut self.physical }
}
impl std::ops::Index<usize> for Screens {
    type Output = Overlay;
    fn index(&self, index: usize) -> &Overlay {
        if index == self.physical.len() { self.preferences.as_ref().expect("settings input") } else { &self.physical[index] }
    }
}
impl std::ops::IndexMut<usize> for Screens {
    fn index_mut(&mut self, index: usize) -> &mut Overlay {
        if index == self.physical.len() { self.preferences.as_mut().expect("settings input") } else { &mut self.physical[index] }
    }
}
impl<'a> IntoIterator for &'a Screens {
    type Item = &'a Overlay;
    type IntoIter = std::slice::Iter<'a, Overlay>;
    fn into_iter(self) -> Self::IntoIter { self.physical.iter() }
}
impl<'a> IntoIterator for &'a mut Screens {
    type Item = &'a mut Overlay;
    type IntoIter = std::slice::IterMut<'a, Overlay>;
    fn into_iter(self) -> Self::IntoIter { self.physical.iter_mut() }
}

pub struct Overlay {
    pub native_page: Option<What>,
    pub minimized: bool,
    window_shape: Option<(i32, i32, i32)>,
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    pub input: isize,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    host_bounds: (i32, i32),
    dock_bounds: (i32, i32),
    /// The islands, and what opens above them.
    bars: ContainerVisual,
    panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    lens_mode: LensMode,
    live: Option<smooth_compose::live::Live>,
    previous: Vec<smooth_compose::Shape>,
    diagnostics: Option<(Instant, Instant)>,
    report_lens: bool,
    lens: Lens,
    thumbs: Thumbs,
    thumbs_at: Option<Instant>,
    dock_motion: Option<(Instant, smooth_compose::thumbs::Flight)>,
    strip: Option<Strip>,
    pub bar: Vec<(Island, Surface)>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    sheet: Option<Surface>,
    menu: Option<Surface>,
    tip: Option<Surface>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    /// Classify the front window independently on each screen.
    pub front: crate::browser::Front,
    /// When hidden, leave the last row of pixels clickable by the app below.
    pub passive_edge: bool,
    /// Only the pill is showing while the other islands are hidden.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    hide_at: Option<Instant>,
}

impl Overlay {
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, show, input).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let (bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let glow = st.pal.accent;
        let touch = Touch::new(gfx, (620.0 * scale, 150.0 * scale), glow.alpha(0.55))?;
        root.Children()?.InsertAtTop(&touch.visual)?;
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            native_page: None,
            minimized: false,
            window_shape: None,
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            input,
            gfx: gfx.clone(),
            _target: target,
            root,
            host_bounds: (0, m.h),
            dock_bounds: dock_bounds(m.h, scale, st.cfg.bar.edge),
            bars,
            panels,
            touch,
            live: None,
            previous: Vec::new(),
            diagnostics: std::env::var_os("SMOOTH_GPU_CHECK").map(|_| (Instant::now(), Instant::now())),
            report_lens: std::env::var_os("SMOOTH_LENS_CHECK").is_some(),
            style: GlassStyle::new(Backdrop::Solid, scale),
            lens_mode: LensMode::All,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            thumbs_at: None,
            dock_motion: None,
            strip: None,
            bar: vec![],
            carriers: vec![],
            pop: None,
            sheet: None,
            menu: None,
            tip: None,
            cargo: None,
            target: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: Side::Here,
            front: crate::browser::Front::Normal,
            passive_edge: false,
            alone: false,
            unseen: false,
            kept_off: false,
            hide_at: None,
        };
        if show != input {
            win::visible(show, true);
            win::visible(input, true);
        }
        Ok(o)
    }
    pub fn preferences(gfx: &Rc<Gfx>, st: &State, motion: Motion, m: &Monitor, what: What, solid: bool) -> Result<Self> {
        let handle = win::preferences(m, m.scale * st.cfg.general.size.factor(), st.pal.dark)?;
        let mut area = m.clone();
        area.id = PREFERENCES;
        let mut s = Self::inside(gfx, st, &area, handle, handle).inspect_err(|_| win::destroy(handle))?;
        s.native_page = Some(what);
        s.position(st);
        s.restyle(st, motion, solid, None)?;
        Ok(s)
    }

    /// Keep client pixels and screen coordinates separate when the window changes monitors.
    pub fn position(&mut self, st: &State) -> bool {
        let Some((x, y, w, h, dpi)) = win::preferences_frame(self.input) else {
            self.minimized = true;
            return false;
        };
        let scale = (dpi * st.cfg.general.size.factor()).min(w as f32 / 540.0).min(h as f32 / 395.0).max(0.25);
        let changed = self.minimized || self.scale != scale || (self.m.w, self.m.h) != (w, h);
        self.minimized = false;
        (self.m.x, self.m.y, self.m.w, self.m.h, self.m.scale) = (x, y, w, h, dpi);
        self.scale = scale;
        (self.ctx.w, self.ctx.h) = self.point(w, h);
        self.host_bounds = (0, h);
        self.dock_bounds = self.host_bounds;
        if let Some(what) = &self.native_page {
            let radius = if st.settings_maximized { 0 } else { (views::radius(what, self.ctx.h) * scale).round() as i32 };
            let shape = (w, h, radius);
            if self.window_shape != Some(shape) && win::caption::shape(self.input, w, h, radius) {
                self.window_shape = Some(shape);
            }
        }
        changed
    }

    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }

    /// Glass made of a lens over the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&(Rc<Bitmap>, Rc<Bitmap>)>) -> Result<()> {
        let host = smooth_platform::util::win11();
        if self.native_page.is_some() {
            win::style_preferences(self.input, st.pal.dark);
            self.position(st);
        }
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some((b, soft)) => Backdrop::Wallpaper(b.clone(), soft.clone(), !motion.reduced),
            None if host => Backdrop::Live,
            None => Backdrop::Solid,
        };
        self.previous.clear();
        self.live = match &backdrop {
            Backdrop::Wallpaper(base, _, _) if std::env::var_os("SMOOTH_NO_GPU").is_none() => {
                let look = &st.cfg.look;
                let widgets = (look.glass == smooth_core::config::Glass::Widgets).then_some((look.tint, look.edge_lens));
                let policy = smooth_compose::live::CapturePolicy::for_display(host, look.request_borderless);
                match smooth_compose::live::Live::new(&self.gfx, base.clone(), widgets, policy) {
                    Ok(l) => Some(l),
                    Err(e) => {
                        if self.diagnostics.is_some() {
                            let _ = std::fs::write(self.gpu_path(), format!("init {:?}", e.code()));
                        }
                        None
                    }
                }
            }
            _ => None,
        };
        self.style = GlassStyle::new(backdrop, self.scale);
        self.style.gpu = self.live.is_some();
        self.style.host_backdrop = host;
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten()) {
            s.redo(&cx, &self.style)?;
        }
        self.target = None;
        Ok(())
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.strip = None;
            return;
        }
        let height = (layout::STRIP * self.scale).round() as i32;
        self.strip.get_or_insert_with(|| Strip::new(self.show, win::STRIP)).set(&self.m, st.cfg.bar.edge == Edge::Top, height);
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let (m, h) = (&self.m, ((layout::STRIP + 4.0 - layout::MARGIN) * self.scale).round() as i32);
        match st.cfg.bar.edge {
            Edge::Bottom => (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h),
            Edge::Top => (m.x, m.y, m.x + m.w, m.y + h),
        }
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        // The tip layer is glass without an input region. Windows retains the drag.
        if self.minimized { return Ok(()); }
        let native = self.native_page.is_some();
        let panel = self.native_page.clone().map(|what| Panel { what, monitor: self.m.id, from: Rect::default() }).or_else(|| mine(&shown.panel));
        let menu = mine(&shown.menu);
        let zones = st.zones.filter(|p| p.monitor == self.m.id).map(|p| Panel { what: What::Zones, monitor: p.monitor, from: p.bounds });
        let tip = zones.or_else(|| mine(&shown.picker)).or_else(|| mine(&shown.tip));
        let grown = panel.as_ref().and_then(|p| Some((grows_from(st, &p.what)?, views::size(st, &sh, self.ctx, &p.what))));
        let mut places = if native { vec![] } else { layout::islands(st, &sh, &mut self.ctx, grown) };
        // Adding a pin changes the width of the whole bar. Keep the switches under the pointer.
        if matches!(panel.as_ref().map(|p| &p.what), Some(What::Quick(Quick::Tray))) {
            let old = self.surface(Slot::Bar(Island::Status)).filter(|s| s.what == What::Quick(Quick::Tray));
            if let (Some(old), Some((_, new))) = (old, places.iter().find(|p| p.0 == Island::Status)) {
                let dx = old.rect.x - new.x;
                places.retain_mut(|(i, r)| {
                    r.x += dx;
                    *i == Island::Status || (r.x >= layout::MARGIN && r.right() <= self.ctx.w - layout::MARGIN)
                });
            }
        }
        if let Some((i, x)) = shown.held {
            if let Some(p) = places.iter_mut().find(|p| p.0 == i) {
                p.1.x = x - p.1.w / 2.0;
            }
        }
        let bottom = st.cfg.bar.edge == Edge::Bottom;
        let edge = if bottom { (0.5, 1.0) } else { (0.5, 0.0) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = !native && self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        let mut old = std::mem::take(&mut self.bar);
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown.is_some_and(|(owner, _)| owner == *i)).cloned().unwrap_or(What::Island(*i));
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = shown.held.is_some_and(|h| h.0 == *i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    let folds = !matches!(s.what, What::Island(_)) && matches!(what, What::Island(_));
                    let spring = match panel {
                        _ if held || unseen => None,
                        _ if opens => motion.unfold(),
                        _ if folds => motion.retreat(),
                        None if r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    s.update(&cx, &what, *r, dirty, spring)?;
                    if opens || held {
                        s.glass.lift(0.0, motion.feedback())?;
                        // Panels lie above the other islands.
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    if *i == Island::Apps {
                        s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                    }
                    self.bar.push((*i, s));
                }
                None => {
                    let s = Surface::new(&cx, &self.style, size, &what, *r, edge)?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    self.bars.Children()?.InsertAtTop(&c.visual)?;
                    if first || !self.side.shows(*i) {
                        c.stow()?;
                        s.glass.show()?;
                    } else {
                        s.glass.pop_in(px(*r, self.scale).center_point(), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    self.bar.push((*i, s));
                }
            }
        }
        // Windows 10 has no host backdrop brush. Let DWM composite the real
        // windows below the bar without starting a capture or another timer.
        if !smooth_platform::util::win11() {
            let percent = if st.look.transparency && st.cfg.look.glass != smooth_core::config::Glass::Solid {
                st.cfg.bar.transparency_percent()
            } else {
                0
            };
            for (_, surface) in &self.bar {
                let closed = matches!(surface.what, What::Island(_));
                surface.glass.set_transmission(if closed { percent } else { 0 })?;
            }
        }
        // A zone picker borrows space from the dock. Hide only intersecting
        // islands and keep their original layout for an immediate return.
        if st.zones.is_some() || self.tip.as_ref().is_some_and(|s| s.what == What::Zones) {
            let picker = st.zones.filter(|p| p.monitor == self.m.id);
            for (i, c) in &self.carriers {
                let hide = picker.is_some_and(|p| self.island(*i).is_some_and(|r| p.covers(r)));
                if c.visual.IsVisible()? == hide {
                    c.visual.SetIsVisible(!hide)?;
                }
            }
        }
        if self.report_lens && !self.bar.is_empty() && self.bar.iter().all(|(_, s)| s.glass.lens_ready()) {
            use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
            let native = smooth_platform::taskbar::explorer_bars().iter().any(|h| unsafe { IsWindowVisible(*h).as_bool() });
            let screen = unsafe { IsWindowVisible(smooth_platform::util::hwnd(self.show)).as_bool() };
            let report = format!("{}x{} lenses={} motion={} overlay={} explorer={}", self.m.w, self.m.h, self.bar.len(), !motion.reduced, screen, native);
            let name = format!("lens-{}-{}.txt", std::process::id(), self.m.id);
            let _ = std::fs::write(smooth_platform::util::data_dir().join(name), report);
            self.report_lens = false;
        }
        for (i, s) in old {
            s.glass.pop_out(motion.popover())?;
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            self.leaving.push((s, c));
        }

        if first {
            self.carry(st, motion, None, |i| self.side.shows(i).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(&p.what) == sheet);
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify).map(|i| i.1);
        let rect_of = |p: &Panel| {
            let s = views::size(st, &sh, cx.ctx, &p.what);
            match &p.what {
                What::Settings(_) if native => rect(0., 0., cx.ctx.w, cx.ctx.h),
                What::Zones => p.from,
                What::Start => layout::start(st, cx.ctx, s),
                w if in_the_middle(w) => layout::middle(cx.ctx, s),
                What::Menu(_) => layout::at(st, cx.ctx, p.from.x, p.from.y, s),
                // Magnified apps reach above the bar.
                What::Tip(_) => layout::above(st, cx.ctx, p.from, s, if apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy())) { 19.0 } else { 9.0 }),
                What::Calendar => layout::above(st, cx.ctx, p.from, s, 10.0),
                What::Files if views::files::wide(st, cx.ctx) => {
                    let mut r = layout::middle(cx.ctx, s);
                    let limit = layout::popover(st, cx.ctx, p.from, s);
                    r.h = limit.h;
                    r.y = if bottom { r.y.min(limit.y) } else { r.y.max(limit.y) };
                    r
                }
                w if floats_above_bar(st, w) => layout::popover(st, cx.ctx, p.from, s),
                _ => layout::above(st, cx.ctx, p.from, s, 10.0),
            }
        };
        let tip_edge = if tip.as_ref().is_some_and(|p| p.what == What::Zones) { (0.5, 0.0) } else { edge };
        let slots = [(&mut self.pop, floating(&panel, false), edge), (&mut self.sheet, floating(&panel, true), (0.5, 0.5)), (&mut self.menu, menu, (0.0, 0.0)), (&mut self.tip, tip, tip_edge)];
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    let jump = (matches!(p.what, What::Menu(_)) || p.what == What::Zones || s.what == What::Zones) && s.what != p.what;
                    if native && s.rect != r {
                        s.glass.resize_overlay(size.0, size.1)?;
                    }
                    s.update(&cx, &p.what, r, dirty, if jump || native { None } else { motion.follow().filter(|_| s.what == p.what).or(motion.panel()) })?;
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    let s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                    self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                    let at = match &p.what {
                        What::Zones => (r.cx(), r.y),
                        What::Menu(_) => (p.from.x, p.from.y),
                        What::Start => (r.cx(), if bottom { r.bottom() } else { r.y }),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        _ => (p.from.cx(), if bottom { r.bottom() } else { r.y }),
                    };
                    let time = if p.what == What::Switcher { motion.popover().mul_f32(0.6) } else { motion.popover() };
                    if native {
                        s.glass.show()?;
                    } else {
                        s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), time)?;
                    }
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    if s.what == What::Zones {
                        // Never fade the picker over the returning app icons.
                        self.panels.Children()?.Remove(&s.glass.root)?;
                    } else {
                        s.glass.pop_out(motion.popover().mul_f32(0.8))?;
                        self.leaving.push((s, None));
                    }
                }
                (None, None) => {}
            }
        }
        if native {
            if let Some(sheet) = &self.sheet {
                win::caption::update(self.input, self.scale, &sheet.page.out.spots, self.menu.as_ref().map(|m| m.rect));
            }
            return Ok(());
        }
        self.haul(st, motion, shown.cargo.as_ref(), dirty)?;
        if self.cargo.is_none() {
            self.pictures(motion);
        }
        self.mask(st);
        Ok(())
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        let zone = st.zones.filter(|p| p.monitor == self.m.id).and_then(|p| p.preview);
        if cargo.is_none() && self.cargo.is_none() && zone.is_none() && self.target.as_ref().is_none_or(|t| t[0].at().is_none()) {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.card(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.cargo = Some(s);
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                s.glass.pop_out(motion.popover())?;
                self.leaving.push((s, None));
                self.thumbs.clear();
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.thumbs_at = None;
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale);
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen).or(zone).map(|r| r.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, st: &State) -> Option<Rect> {
        let r = self.pop.as_ref()?.rect;
        let r = if st.cfg.bar.edge == Edge::Bottom { rect(r.x, r.y, r.w, self.ctx.h - r.y) } else { rect(r.x, 0.0, r.w, r.bottom()) };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand.
    fn pictures(&mut self, motion: Motion) {
        let list = self.wanted_pictures();
        if list.is_empty() {
            self.thumbs.clear();
            self.thumbs_at = None;
        } else {
            self.thumbs_at = Some(Instant::now() + if self.sheet.is_some() { motion.content_out() / 2 } else { motion.popover() });
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    // Window pickers may enumerate top-level rectangles without checking
    // hit-testing or regions. Keep both HWNDs in a thin strip at rest.
    fn fit_host(&mut self, bounds: (i32, i32)) -> Result<()> {
        if self.host_bounds == bounds {
            return Ok(());
        }
        let (top, height) = bounds;
        let m = &self.m;
        let place = |id, (t, h)| win::fit_window(id, m.x, m.y, m.w, t, h);
        place(self.show, bounds)?;
        let offset = |y: i32| windows_numerics::Vector3 { X: 0., Y: -(y as f32), Z: 0. };
        if let Err(e) = self.root.SetOffset(offset(top)).and_then(|_| place(self.input, bounds)) {
            let _ = self.root.SetOffset(offset(self.host_bounds.0));
            let _ = place(self.show, self.host_bounds);
            return Err(e);
        }
        self.host_bounds = (top, height);
        win::region(self.input, &self.region);
        Ok(())
    }

    fn fit_content(&mut self) {
        let expanded = self.pop.is_some()
            || self.sheet.is_some()
            || self.menu.is_some()
            || self.cargo.is_some()
            || self.held.is_some()
            || self.target.as_ref().is_some_and(|t| t[0].at().is_some())
            || self.tip.as_ref().is_some_and(|s| s.what == What::Zones)
            || self.shot_flight.is_some()
            || self.dock_motion.is_some()
            || !self.fading_drags.is_empty()
            // The input mask can shrink immediately, but the display HWND
            // must still fit a folding panel until its compositor spring ends.
            || self.bar.iter().any(|(_, s)| !matches!(s.what, What::Island(_)) || s.glass.morphing());
        if expanded {
            let _ = self.fit_host((0, self.m.h));
        } else {
            // A tooltip can be a little taller than the strip. Keep the rest
            // of the desktop available to window pickers even during hover.
            let mut bounds = self.dock_bounds;
            if let Some(tip) = &self.tip {
                bounds = include_tip(bounds, tip.rect, self.scale, self.m.h);
            }
            if !self.leaving.is_empty() {
                // Never clip a departing panel in the middle of its animation.
                let top = bounds.0.min(self.host_bounds.0);
                bounds = (top, (bounds.0 + bounds.1).max(self.host_bounds.0 + self.host_bounds.1) - top);
            }
            let _ = self.fit_host(bounds);
        }
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        self.dock_bounds = dock_bounds(self.m.h, self.scale, st.cfg.bar.edge);
        self.fit_content();
        if st.zones.is_some_and(|p| p.monitor == self.m.id) {
            if !self.region.is_empty() {
                self.region.clear();
                win::region(self.input, &self.region);
            }
            return;
        }
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if self.side != Side::Here && !self.passive_edge {
            // A thread at the edge brings the bar back.
            let strip = (2.0 * k).round().max(2.0) as i32;
            let y = if st.cfg.bar.edge == Edge::Bottom { self.m.h - strip } else { 0 };
            v.push((0, y, self.m.w, y + strip, 0));
        }
        let resting: Vec<Rect> = self.bar.iter().filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_))).map(|b| b.1.rect).collect();
        for r in resting {
            let r = px(self.to_the_edge(st, r), k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).map(|b| &b.1).chain([&self.pop, &self.sheet, &self.menu].into_iter().flatten()) {
            let r = px(s.rect, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(&s.what, s.rect.h) * k) as i32));
        }
        if v != self.region {
            win::region(self.input, &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar.
    fn to_the_edge(&self, st: &State, r: Rect) -> Rect {
        match st.cfg.bar.edge {
            Edge::Bottom => rect(r.x, r.cy(), r.w, self.ctx.h - r.cy()),
            Edge::Top => rect(r.x, 0.0, r.w, r.cy()),
        }
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    #[cfg(test)]
    pub fn check_zone_surfaces(&self, st: &State, shown: bool) {
        if shown {
            assert!(self.region.is_empty());
            assert_eq!(self.tip.as_ref().unwrap().rect.y, 0.0);
        }
        for (i, c) in &self.carriers {
            let r = self.island(*i).unwrap();
            let covered = st.zones.is_some_and(|p| p.monitor == self.m.id && p.covers(r));
            assert_eq!(c.visual.IsVisible().unwrap(), !covered);
        }
        assert_eq!(self.tip.as_ref().is_some_and(|s| s.what == What::Zones), shown);
        assert_eq!(self.target.as_ref().is_some_and(|frames| frames.iter().all(|f| f.at().is_some())), shown);
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        Some(f(&cx, surface))
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        if st.zones.is_some_and(|p| p.monitor == self.m.id) {
            return None;
        }
        let mut slots = vec![Slot::Menu, Slot::Sheet, Slot::Pop];
        // An open panel covers its neighbours.
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.side.shows(b.0)).partition(|b| !matches!(b.1.what, What::Island(_)));
        slots.extend(open.into_iter().chain(rest).map(|b| Slot::Bar(b.0)));
        slots.into_iter().find_map(|s| {
            let f = self.surface(s)?;
            let below = || matches!(f.what, What::Island(_)).then(|| self.to_the_edge(st, f.rect)).filter(|e| e.contains(x, y)).map(|_| (x - f.rect.x, f.rect.h / 2.0));
            let (lx, ly) = f.local(x, y).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        let _ = match x {
            Some(x) => {
                let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
                self.lens.follow((x - left) * self.scale)
            }
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.side.shows(b.0) && b.1.page.has_wave())
    }

    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let x = from.unwrap_or(self.ctx.w / 2.0);
        let dy = if st.cfg.bar.edge == Edge::Bottom { 76.0 } else { -76.0 } * self.scale;
        // The pill alone comes out from below itself.
        let far = |r: Rect| if self.alone { 0.0 } else { (r.x - x).max(x - r.right()).max(0.0) };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            let f = far(s.rect);
            // Gathered under the pointer, from where they spread out.
            let pull = if self.alone { 0.0 } else { ((x - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let _ = if on {
                let after = motion.wave(f - first);
                if i == Island::Apps {
                    let _ = s.page.emerge(&cx, x - s.rect.x, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                let near = (1.0 - f / 600.0).max(0.0);
                c.enter(Away { x: pull, y: dy, scale: 0.66 - 0.36 * near }, motion.emerge(near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = motion.wave((last - f) * 0.4);
                longest = longest.max(after);
                c.leave(Away { x: pull * 0.6, y: dy, scale: 0.72 }, motion.sink(), after, motion.popover())
            };
        }
        longest + motion.popover()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        if side.shows(Island::Pill) {
            let alone = side == Side::Pill;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        let time = self.carry(st, motion, from, |i| Some(side.shows(i)).filter(|on| *on != was.shows(i)));
        if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.passive_edge {
                win::raise(self.input);
            }
        } else if was == Side::Gone {
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        win::visible(self.show, true);
        win::raise(self.show);
        win::raise(self.input);
    }
    // A shell restart can hide one HWND while the internal Side is unchanged.
    // Never reveal an intentionally hidden bar, including during a game.
    pub fn reconcile(&mut self, game: bool) -> bool {
        use smooth_platform::util::hwnd;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible};
        let valid = |h| unsafe { IsWindow(Some(hwnd(h))).as_bool() };
        if !valid(self.show) || !valid(self.input) || self.bar.is_empty() {
            return false;
        }
        let visible = |h| unsafe { IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool() };
        if !game {
            if !visible(self.input) {
                win::visible(self.input, true);
            }
            if self.side != Side::Gone && !visible(self.show) {
                self.wake();
            }
            return visible(self.input) && (self.side == Side::Gone || visible(self.show));
        }
        true
    }

    /// Also rebuild the input region when switching between two hidden modes.
    pub fn keep_off(&mut self, st: &State, on: bool) {
        let passive = on || self.front.hides(&st.cfg.bar);
        if self.kept_off != on || self.passive_edge != passive {
            self.kept_off = on;
            self.passive_edge = passive;
            self.mask(st);
        }
    }
    /// The pointer touches the edge where the bar is hidden: answer at once.
    pub fn touched(&mut self, st: &State, motion: Motion, x: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side == Side::Here {
            return;
        }
        if self.side == Side::Gone {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let _ = self.touch.at(x * self.scale, if st.cfg.bar.edge == Edge::Bottom { self.m.h as f32 } else { 0.0 }, time);
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, st: &State, i: Island, up: bool, motion: Motion) {
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && (!up || matches!(s.what, What::Island(_)))) else { return };
        let dy = if st.cfg.bar.edge == Edge::Bottom { -3.0 } else { 3.0 } * self.scale;
        let _ = s.glass.lift(if up && !motion.reduced { dy.round() } else { 0.0 }, motion.follow());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            self.fit_host((0, self.m.h))?;
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// Reuse the click-through compositor host. The input mask never grows.
    /// No polling: the UI only wakes once to release the DWM visual.
    pub fn dock_motion(&mut self, st: &State, target: &smooth_platform::wins::Win, anchor: Rect, restoring: bool) {
        use smooth_core::config::{MotionSpeed, WindowMotion};
        let cfg = &st.cfg.look;
        if cfg.windows == WindowMotion::System || self.side != Side::Here || !st.look.animations { return; }
        let Some(frame) = smooth_platform::wins::dock_frame(target, self.m.id, restoring) else {return};
        let size = st.cfg.bar.icon_size;
        let icon = px(anchor.center(size, size), self.scale);
        let duration = Duration::from_millis(match cfg.speed { MotionSpeed::Snappy=>137, MotionSpeed::Normal=>180, MotionSpeed::Relaxed=>235 });
        let route = smooth_compose::thumbs::Journey { frame, icon, restoring, bottom: st.cfg.bar.edge == Edge::Bottom, taper: cfg.windows == WindowMotion::ToIcon, duration };
        self.dock_motion = None;
        if self.fit_host((0, self.m.h)).is_ok() {
            if let Some(flight) = self.thumbs.flight(target.hwnd, route) {
                self.dock_motion = Some((Instant::now()+duration, flight));
            } else {
                self.fit_content();
            }
        }
    }

    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        if st.pill() != Pill::Shot {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.side.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let to = px(views::bar::shot_place(st)?.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        let _ = self.fit_host((0, self.m.h));
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.side.shows(i)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        win::visible(self.input, !gone);
    }

    /// Finish what was scheduled. Returns when to look again.
    fn gpu_path(&self) -> std::path::PathBuf {
        smooth_platform::util::data_dir().join(format!("gpu-{}-{}.txt", std::process::id(), self.m.id))
    }
    fn sync_materials(&mut self, st: &State, mode: LensMode) -> Result<()> {
        if !matches!(self.style.backdrop, Backdrop::Wallpaper(..)) {
            return Ok(());
        }
        let panels = [&self.pop, &self.sheet, &self.menu, &self.tip, &self.cargo].into_iter().flatten();
        for surface in self.bar.iter().map(|(_, s)| s).chain(panels) {
            let matte = mode.matte(&surface.what);
            let was_matte = !surface.glass.uses_lens();
            if matte && (!was_matte || mode != self.lens_mode) {
                let style = GlassStyle::new(if self.style.host_backdrop { Backdrop::Live } else { Backdrop::Solid }, self.scale);
                surface.glass.style(&style, &mode.palette(st.pal)).or_else(|_| surface.glass.style(&GlassStyle::new(Backdrop::Solid, self.scale), &st.pal))?;
            } else if !matte && was_matte {
                surface.glass.style(&self.style, &st.pal)?;
            }
        }
        self.lens_mode = mode;
        Ok(())
    }

    /// Describe the material currently used by the bar, independently of the preset.
    /// This reads only existing compositor state. It never requests capture.
    pub fn material_note(&self, st: &State) -> &'static str {
        use smooth_core::{config::Glass, i18n::tr};
        match &self.style.backdrop {
            _ if !st.look.transparency => tr("Glass effects are off in Windows"),
            Backdrop::Solid if st.cfg.look.glass == Glass::Solid => tr("Solid colour. No window capture."),
            Backdrop::Solid => tr("The desktop image is unavailable. Showing a solid colour."),
            Backdrop::Live if st.cfg.look.glass == Glass::Live => tr("Windows blur. No window capture."),
            Backdrop::Live => tr("Windows blur while the desktop image is unavailable."),
            Backdrop::Wallpaper(..) => match (self.lens_mode, &self.live) {
                (LensMode::Paused, _) => tr("Full screen or hidden bar. Glass is paused."),
                (LensMode::PanelsOnly, _) => tr("A browser is maximized. The bar uses matte glass."),
                (_, None) => tr("Wallpaper only. GPU glass is unavailable or disabled."),
                (_, Some(_)) if !self.style.host_backdrop => tr("Desktop glass without window capture"),
                (_, Some(l)) if !l.accepts_windows() => tr("Desktop only. Borderless capture is not available."),
                (_, Some(l)) if l.active() == 0 => tr("Desktop only. No window frames in use."),
                _ => tr("Live glass with window frames."),
            },
        }
    }

    pub fn uses_desktop(&self) -> bool {
        self.live.is_some()
    }

    pub fn set_desktop(&mut self, bitmap: Rc<Bitmap>, icons: bool) {
        if let Some(live) = self.live.as_mut() {
            live.set_desktop(bitmap, icons);
        }
    }

    pub fn gpu_tick(&mut self, st: &State, enabled: bool) -> bool {
        use smooth_compose::live::Source;
        use windows::Win32::{
            Foundation::RECT,
            Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
            UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsIconic, IsWindowVisible},
        };
        let mode = LensMode::select(enabled, self.kept_off, self.front, &st.cfg.bar);
        if self.sync_materials(st, mode).is_err() {
            if let Some(live) = &mut self.live {
                live.errors += 1;
            }
        }
        if self.live.as_ref().is_some_and(|l| l.generation != self.gfx.generation()) {
            self.live = None;
        }
        let path = self.diagnostics.map(|_| self.gpu_path());
        let Some(live) = self.live.as_mut() else { return false };
        let glasses: Vec<_> = if mode == LensMode::Paused {
            // An empty update drops capture sessions and invalidates the sampled area.
            Vec::new()
        } else {
            self.bar
                .iter()
                .filter(|b| self.side.shows(b.0))
                .map(|(_, s)| (&s.glass, matches!(s.what, What::Island(_))))
                .chain([&self.pop, &self.sheet, &self.menu, &self.tip, &self.cargo].into_iter().flatten().map(|s| (&s.glass, false)))
                .filter(|(g, _)| g.visible() && g.has_gpu_lens())
                .collect()
        };
        let shapes: Vec<_> = glasses.iter().map(|(g, _)| g.target()).collect();
        let mut sources: Vec<Source> = Vec::new();
        for w in &st.wins {
            if shapes.is_empty() || !live.accepts_windows() {
                break;
            }
            if w.minimized || w.pid == std::process::id() {
                continue;
            }
            let h = smooth_platform::util::hwnd(w.hwnd);
            let mut q = RECT::default();
            unsafe {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != w.pid
                    || !IsWindowVisible(h).as_bool()
                    || IsIconic(h).as_bool()
                    || DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&mut q as *mut RECT).cast(), std::mem::size_of::<RECT>() as u32).is_err()
                {
                    continue;
                }
            }
            let src = Source { hwnd: w.hwnd, x: q.left - self.m.x, y: q.top - self.m.y, w: q.right - q.left, h: q.bottom - q.top };
            if shapes.iter().any(|s| {
                let r = s.rect;
                let x = r.x.max(src.x as f32);
                let y = r.y.max(src.y as f32);
                let end = r.right().min((src.x + src.w) as f32);
                let bottom = (r.y + r.h).min((src.y + src.h) as f32);
                x < end && y < bottom && !sources.iter().any(|a| a.x as f32 <= x && a.y as f32 <= y && (a.x + a.w) as f32 >= end && (a.y + a.h) as f32 >= bottom)
            }) {
                sources.push(src);
            }
            if sources.len() == 3 {
                break;
            }
        }
        let changed = live.update(sources, &shapes, &self.previous, self.scale).unwrap_or_else(|_| {
            live.errors += 1;
            true
        });
        for (i, ((glass, dock), shape)) in glasses.iter().zip(&shapes).enumerate() {
            if shape.rect.w < 1. || shape.rect.h < 1. {
                continue;
            }
            if !glass.gpu_ready() || self.previous.get(i) != Some(shape) || (changed && live.affected(*shape, self.scale)) {
                if glass.live_draw(live, self.scale, *shape, st.pal.dark, *dock).is_err() {
                    live.errors += 1;
                }
            }
        }
        self.previous = shapes;
        if let Some((start, last)) = &mut self.diagnostics {
            if start.elapsed().as_secs() > 300 {
                self.diagnostics = None;
            } else if last.elapsed().as_millis() > 1000 {
                *last = Instant::now();
                let mut report = format!("{}x{} streams={} frames={} draws={} errors={}", self.m.w, self.m.h, live.active(), live.frames, live.draws, live.errors);
                let (consent, no_border) = live.border_status();
                report.push_str(&format!(" access={consent} borderless={no_border} desktop={} revisions={}", live.desktop, live.revisions));
                report.push_str(&format!(" copied_px={} skipped={}", live.copied_pixels, live.skipped_frames));
                let lenses = self.bar.iter().map(|(_, s)| s).chain([&self.pop, &self.sheet, &self.menu, &self.tip, &self.cargo].into_iter().flatten()).filter(|s| s.glass.uses_lens()).count();
                report.push_str(&format!(" mode={mode:?} lenses={lenses}"));
                let matte = self.bar.iter().filter(|(_, s)| matches!(s.what, What::Island(_)) && !s.glass.uses_lens()).count();
                report.push_str(&format!(
                    " browser={} matte={matte} side={:?} hover={} full={} front={:?} apps={} passive={}",
                    self.front == crate::browser::Front::Browser,
                    self.side,
                    st.cfg.bar.hide_in_browser,
                    self.kept_off,
                    self.front,
                    st.cfg.bar.hide_in_apps,
                    self.passive_edge
                ));
                report.push_str(&format!(" edge_lens={}", live.edge_lens()));
                for (i, s) in &self.bar {
                    let r = s.glass.target().rect;
                    report.push_str(&format!(" {:?}({:.0},{:.0},{:.0},{:.0})", i, r.x, r.y, r.w, r.h));
                }
                if let Some(pop) = &self.pop {
                    let r = pop.glass.target().rect;
                    let kind = if matches!(pop.what, What::Start) { "Start" } else { "Panel" };
                    report.push_str(&format!(" {kind}({:.0},{:.0},{:.0},{:.0})", r.x, r.y, r.w, r.h));
                }
                if let Some(menu) = &self.menu {
                    let r = menu.glass.target().rect;
                    report.push_str(&format!(" Menu({:.0},{:.0},{:.0},{:.0})", r.x, r.y, r.w, r.h));
                }
                if let Some(p) = path {
                    let _ = std::fs::write(p, report);
                }
            }
        }
        live.active() > 0
    }

    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten()) {
            soon(s.tick(now));
        }
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
                };
            }
            keep
        });
        if self.thumbs_at.is_some_and(|t| now >= t) {
            self.thumbs_at = None;
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale);
        }
        soon(self.thumbs_at);
        if self.dock_motion.as_ref().is_some_and(|(t, _)| now >= *t) {
            self.dock_motion = None;
        }
        soon(self.dock_motion.as_ref().map(|(t, _)| *t));
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            if self.side == Side::Gone {
                win::visible(self.show, false);
            }
        }
        soon(self.hide_at);
        if self.host_bounds != self.dock_bounds {
            self.fit_content();
        }
        next
    }
    pub fn raise(&self) {
        if self.side != Side::Gone {
            win::raise(self.show);
            win::raise(self.input);
        } else if !self.passive_edge {
            win::raise(self.input);
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.dock_motion = None;
        self.thumbs.clear();
        self.strip = None;
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        if self.show != self.input { win::destroy(self.show); }
    }
}

fn dock_bounds(height: i32, scale: f32, edge: Edge) -> (i32, i32) {
    // Allow room for the enlarged icon, tall music items and the reveal animation.
    let h = (112.0 * scale).ceil().max(1.0).min(height as f32) as i32;
    (if edge == Edge::Bottom { height - h } else { 0 }, h)
}

fn include_tip((y, h): (i32, i32), tip: Rect, scale: f32, screen: i32) -> (i32, i32) {
    let start = y.min(((tip.y - 12.) * scale).floor() as i32).max(0);
    let end = (y + h).max(((tip.bottom() + 12.) * scale).ceil() as i32).min(screen);
    (start, end - start)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paused_capture_covers_both_growing_and_detached_surfaces() {
        use crate::browser::Front;
        let mut bar = smooth_core::config::Config::default().bar;
        let surfaces =
            [What::Island(Island::Status), What::Quick(Quick::Main), What::Widget(Island::Cpu), What::Start, What::Home, What::Menu(Menu::Bar), What::Tip("tip".into()), What::Settings(Page::General)];
        for hide in [true, false] {
            bar.hide_in_apps = hide;
            bar.hide_in_browser = hide;
            for front in [Front::App, Front::Normal] {
                assert!(surfaces.iter().all(|w| LensMode::select(true, true, front, &bar).matte(w)));
                assert!(surfaces.iter().all(|w| !LensMode::select(true, false, front, &bar).matte(w)));
            }
            let browser = LensMode::select(true, false, Front::Browser, &bar);
            assert!(browser.matte(&surfaces[0]));
            assert!(surfaces[1..].iter().all(|w| !browser.matte(w)));
            assert_eq!(LensMode::select(true, true, Front::Browser, &bar).matte(&What::Start), !hide);
            assert!(surfaces.iter().all(|w| LensMode::select(false, false, Front::Browser, &bar).matte(w)));
        }
    }

    #[test]
    fn fullscreen_tint_keeps_labels_readable_on_extreme_frames() {
        use smooth_core::color::{Color, Palette};
        for dark in [false, true] {
            for strength in [0.32, 0.95] {
                let p = Palette::new(dark, Color::WHITE, strength).for_widgets();
                let matte = LensMode::Paused.palette(p);
                for (tint, original) in [(matte.tint.0, p.tint.0), (matte.tint.1, p.tint.1)] {
                    assert!(tint.a >= original.a);
                    for frame in [Color::BLACK, Color::WHITE] {
                        let body = frame.mix(tint, tint.a);
                        for label in [p.text, p.dim, p.faint] {
                            assert!(body.mix(label, label.a).contrast(body) >= 4.5);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn only_interactive_panels_and_menus_need_a_mouse_hook() {
        let surface = |what| Panel { what, monitor: 1, from: Rect::default() };
        let mut shown = Shown { tip: Some(surface(What::Tip("tip".into()))), ..Default::default() };
        assert!(!shown.needs_mouse_watch(false));
        shown.panel = Some(surface(What::Shot));
        assert!(shown.needs_mouse_watch(false));
        assert!(!shown.needs_mouse_watch(true));
        shown.menu = Some(surface(What::Menu(Menu::Bar)));
        shown.panel = None;
        assert!(shown.needs_mouse_watch(false));
        assert!(!shown.needs_mouse_watch(true));
        shown.menu = None;
        assert!(!shown.needs_mouse_watch(false));
    }

    #[test]
    fn idle_hosts_stay_clear_of_normal_window_interiors() {
        for (h, scale) in [(1440, 1.0), (2160, 1.5), (1080, 1.25), (2160, 2.0)] {
            let (y, strip) = dock_bounds(h, scale, Edge::Bottom);
            assert_eq!(y + strip, h);
            assert!(y > h * 3 / 4 && strip as f32 > layout::STRIP * scale);
            assert_eq!(dock_bounds(h, scale, Edge::Top), (0, strip));
        }
    }
    #[test]
    fn hovering_keeps_the_rest_of_the_screen_clear() {
        let tip = rect(420., 1320., 120., 40.);
        assert_eq!(include_tip((1992, 168), tip, 1.5, 2160), (1962, 198));
        let upper = rect(420., 80., 120., 40.);
        assert_eq!(include_tip((0, 168), upper, 1.5, 2160), (0, 198));
        let small = rect(180., 48., 180., 36.);
        assert_eq!(include_tip((0, 112), small, 1., 1440), (0, 112));
    }

    #[test]
    fn floating_panels_leave_their_islands_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            assert_eq!(panel_owner(&What::Start), Some(Island::Apps));
            assert!(floats_above_bar(&st, &What::Start));
            assert_eq!(grows_from(&st, &What::Start), None);
            for what in [What::Home, What::Clips, What::Code, What::Shot, What::Update] {
                assert_eq!(grows_from(&st, &what), (!floating).then_some(Island::Pill));
            }
            assert_eq!(grows_from(&st, &What::Quick(Quick::Main)), (!floating).then_some(Island::Status));
            assert_eq!(grows_from(&st, &What::Widget(Island::Github)), None);
        }
    }
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
    }
}
