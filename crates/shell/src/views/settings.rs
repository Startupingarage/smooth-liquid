// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::*;
use smooth_core::date::minutes;
use smooth_core::i18n::{plural, tr};
use smooth_core::release::Version;
use smooth_core::usage::seats;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 880.0;
pub const H: f32 = 620.0;
mod studio;
mod processes;
const NAV: f32 = 216.0;
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 14.0;

fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::General => (g::SETTINGS, tr("General")),
        Page::Look => (g::BRUSH, tr("Appearance")),
        Page::Wall => (g::PICTURE, tr("Wallpaper")),
        Page::Processes => (g::SPEED, tr("Processes")),
        Page::Bar => (g::APPS, tr("Bar")),
        Page::Modules => (g::FOLDER, tr("Modules")),
        Page::Home => (g::HOME, tr("Home panel")),
        Page::Search => (g::SEARCH, tr("Start and search")),
        Page::Alerts => (g::BELL, tr("Notifications")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts")),
        Page::Ai => (g::BOLT, tr("AI limits")),
        Page::Feeds => (g::GLOBE, tr("Weather and accounts")),
        Page::Privacy => (g::SHIELD, tr("Privacy")),
        Page::Diagnostics => (g::FILE, tr("Diagnostics")),
        Page::Updates => (g::DOWNLOAD, tr("Updates")),
        Page::About => (g::INFO, tr("About")),
    }
}

pub fn draw(ui: &mut Ui, p: Page) {
    let c = ui.c;
    let mut a = ui.p.area();
    let rail = a.w < 700.;
    let mut nav = a.cut_left(if rail { 60. } else { NAV }).inset(if rail { 9. } else { 12. }, if a.h < 400. { 6. } else { 14. });
    let mut top = nav.cut_top(if a.h < 400. { 24. } else { 46. });
    top.cut_left(8.0);
    mark(ui, top.cut_left(22.0).center(20.0, 20.0));
    top.cut_left(10.0);
    if !rail {
        ui.text(smooth_core::APP, top, 14.0, 600, c.text);
    }
    nav.cut_top(6.0);
    let step = (nav.h / Page::ALL.len() as f32).min(40.0);
    for x in Page::ALL {
        let r = nav.cut_top(step).inset(0.0, 1.5);
        let on = x == p;
        let (gl, name) = page(x);
        if on {
            ui.out.ring = Some((r, 12.0));
        }
        let s = ui.spot(r, name, 12.0, Act::Open(What::Settings(x)));
        s.role = Role::Radio(on);
        if rail {
            s.tip = Some(name.into());
        }
        let mut q = r.inset(11.0, 0.0);
        ui.p.icon(gl, q.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
        q.cut_left(11.0);
        if !rail {
            ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
        }
        if x == Page::Updates && ui.st.update.newer().is_some() {
            ui.p.circle(r.right() - if rail { 5. } else { 14. }, r.cy(), 3.5, c.accent);
        }
    }
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut a = a.inset(if rail { 14. } else { 26. }, 16.0);
    let mut head = a.cut_top(42.0);
    if ui.ctx.monitor == crate::overlay::PREFERENCES {
        use crate::win::caption::Command::*;
        let zoom = if ui.st.settings_maximized {
            (Restore, tr("Restore window"), '\u{E923}')
        } else {
            (Maximize, tr("Maximize"), '\u{E922}')
        };
        let mut controls = head.cut_right(114.);
        head.cut_right(12.);
        for (command, label, glyph) in [(Minimize, tr("Minimize"), '\u{E921}'), zoom, (Close, tr("Close"), g::CLOSE)] {
            let r = controls.cut_left(38.).center(34., 34.);
            ui.p.fill(r.center(30., 30.), 15., c.card);
            ui.p.icon(glyph, r, 12., c.text);
            ui.spot(r, label, 17., Act::Caption(command)).tip = Some(label.into());
        }
    } else {
        ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    }
    ui.text(page(p).1, head, 20.0, 600, c.text);
    a.cut_top(8.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List { ui, a: rect(0.0, 0.0, a.w, 1e5), dry: true };
        rows(&mut l, p);
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    rows(&mut List { ui, a, dry: false }, p);
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
}

type Pick<'x> = (&'x str, bool, Change);

impl List<'_, '_, '_> {
    fn section(&mut self, s: &str) {
        self.a.cut_top(8.0);
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        let available = (self.a.w - 2.0 * ROW_PAD - ctl - 14.0).max(1.0);
        let lines = if sub.is_empty() { 0.0 } else { self.ui.p.shared().measure(sub, 12.0, 400, Some(available)).1 };
        let r = self.a.cut_top(if sub.is_empty() { 50.0 } else { (lines + 44.0).max(62.0) }).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.card);
        let q = r.inset(ROW_PAD, 0.0);
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 9.0, w, 20.0), 13.5, 400, c.text);
            self.ui.para(sub, rect(q.x, q.y + 29.0, w, lines + 1.0), 12.0, c.dim);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        let w = items.iter().map(|i| self.ui.p.measure(i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let w = (w * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * 0.62);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 17.0, w, 34.0);
        let v: Vec<_> = items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect();
        let from = self.ui.out.spots.len();
        self.ui.segments(r, &v);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Tray => tr("Tray icons"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Ai => tr("AI limits"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
    }
}

/// All entry points operate on the same live settings as the bar and Files.
fn modules(l: &mut List) {
    let cfg = &l.ui.st.cfg;
    let c = l.ui.c;
    let hero = l.a.cut_top(79.).inset(0., 3.);
    if !l.dry {
        l.ui.p.fill(hero, 18., c.accent.alpha(if c.dark { 0.12 } else { 0.16 }));
        let mut line = hero.inset(15., 0.);
        super::files::mark(l.ui.p, &c, line.cut_left(39.).center(34., 34.));
        line.cut_left(9.);
        let open = line.cut_right(100.);
        l.ui.button(open.center(100., 34.), None, tr("Open"), Kind::Primary, Act::Files(crate::files::Action::Launch));
        line.cut_right(8.);
        let label = tr("File manager settings");
        let s = l.ui.spot(line, label, 13., Act::Set(Rc::new(|cfg| cfg.modules.collapsed ^= true)));
        s.tip = Some(label.into());
        l.ui.p.icon(if cfg.modules.collapsed { g::DOWN } else { g::UP }, line.cut_right(28.), 13., c.dim);
        let description = tr("HyperGlass · Two panes · Ctrl+Shift+D");
        if l.ui.p.measure(description, 12., 400) <= line.w {
            line.cut_top(13.);
            l.ui.text("RustyFiles", line.cut_top(24.), 16., 600, c.text);
            l.ui.text(description, line.cut_top(21.), 12., 400, c.dim);
        } else {
            l.ui.text("RustyFiles", line, 16., 600, c.text);
        }
    }
    if !cfg.modules.collapsed {
        l.toggle(tr("Open with Win+E"), tr("While Liquid runs, Win+E opens RustyFiles"), cfg.modules.win_e, |c| c.modules.win_e ^= true);
        l.toggle(tr("Default for local folders"), tr("Open local folders in RustyFiles while Liquid is running. Special folders stay in Windows."), cfg.modules.folders, |c| c.modules.folders ^= true);
    }
    l.section(tr("Home modules"));
    l.note(tr("Open the greeting on the bar to see enabled modules below your notifications."));
    let flags = &cfg.modules.activity;
    module_option(l, g::DISK, tr("Disk activity"), tr("rtop · Read, write, latency and queue while visible"), flags.rtop, |c| c.modules.activity.rtop ^= true);
    module_option(l, g::PLAY, "Steam", tr("steamlocate · Libraries, updates and space for downloads"), flags.steamlocate, |c| c.modules.activity.steamlocate ^= true);
    module_option(l, g::DOWNLOAD, tr("Downloads"), tr("notify · Show the last change in Downloads without keeping a history"), flags.notify, |c| c.modules.activity.notify ^= true);
    module_option(l, g::LEAF, tr("Background tasks"), tr("windows-rs · Lower the priority of Liquid scans only"), flags.background_io, |c| c.modules.activity.background_io ^= true);
    if cfg.modules.collapsed {
        return;
    }
    l.section(tr("File manager settings"));
    l.toggle(tr("Files next to Start"), "", cfg.bar.files_button, |c| c.bar.files_button ^= true);
    l.section(tr("Shared appearance"));
    l.button(tr("Glass"), tr("Theme, accent, tint and font follow Liquid"), tr("Appearance"), Act::Open(What::Settings(Page::Look)));
    tint(l);
    edge_refraction(l);

    if smooth_platform::util::win11() {
        l.pick(
            tr("Window glass"),
            tr("Auto prefers matte with limited VRAM or high GPU load"),
            picks!(cfg.modules.file_glass, modules.file_glass;
            tr("Adaptive") => FileGlass::Auto, tr("Live glass") => FileGlass::Live, tr("Matte") => FileGlass::Matte),
        );
    } else {
        l.note(tr("Windows 10 uses matte or solid file windows without capture"));
    }
    l.section(tr("File options for the next launch"));
    l.toggle(tr("Space preview"), tr("Preview the selected file inside RustyFiles"), cfg.modules.directlook, |c| c.modules.directlook ^= true);
    l.toggle(tr("Browse archives as folders"), tr("Browse ZIP, RAR and 7z without unpacking first"), cfg.modules.browse_archives, |c| c.modules.browse_archives ^= true);

    l.section(tr("Folder contents"));
    l.toggle(tr("Show hidden files"), tr("Protected system files stay hidden"), cfg.modules.show_hidden, |c| c.modules.show_hidden ^= true);
    l.section(tr("Quick file panel"));
    for (glyph, name, sub, on, set) in [
        (g::SEARCH, tr("Search subfolders"), tr("fd searches by name as you type"), cfg.modules.fd, (|c: &mut Config| c.modules.fd ^= true) as fn(&mut Config)),
        (g::DISK, tr("Folder sizes"), tr("dust scans the current folder on request"), cfg.modules.dust, |c| c.modules.dust ^= true),
    ] {
        module_option(l, glyph, name, sub, on, set);
    }

    l.button(tr("Quick preview"), tr("A small panel for one folder"), tr("Show panel"), Act::Open(What::Files));
    l.pick(
        tr("File view"),
        "",
        picks!(cfg.modules.wide, modules.wide;
        tr("Compact view") => false, tr("Wide view") => true),
    );
    l.toggle(tr("Newest first"), tr("Downloads always shows recent files first"), cfg.modules.newest, |c| c.modules.newest ^= true);
    l.toggle(tr("Window from preview"), tr("Turn off to use Windows Explorer from the quick panel"), cfg.modules.preview_in_rustyfiles, |c| c.modules.preview_in_rustyfiles ^= true);
}

fn module_option(l: &mut List, glyph: char, name: &str, sub: &str, on: bool, set: fn(&mut Config)) {
    let c = l.ui.c;

    let w = (l.a.w - 136.).max(40.);
    let lines = l.ui.p.shared().measure(sub, 12., 400, Some(w)).1;
    let r = l.a.cut_top((lines + 47.).max(66.)).inset(0., 3.);
    if l.dry {
        return;
    }
    l.ui.p.fill(r, ROW_RADIUS, c.card);
    let mut q = r.inset(ROW_PAD, 0.);
    let plate = q.cut_left(34.).center(34., 34.);
    let ink = if on { c.accent } else { c.dim };
    l.ui.p.fill(plate, 11., ink.alpha(0.13));
    l.ui.p.icon(glyph, plate, 16., ink);
    q.cut_left(12.);
    q.cut_right(58.);
    q.cut_top(10.);
    l.ui.text(name, q.cut_top(20.), 13.5, 600, c.text);
    l.ui.para(sub, q, 12., c.dim);
    l.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, name, Act::Set(Rc::new(set)));
    if let Some(s) = l.ui.out.spots.last_mut() {
        s.detail = sub.into();
    }
}

fn launchers(l: &mut List) {
    use super::bar::{launcher, FILES, LINE, MONO, START};
    let c = l.ui.c;
    for (id, name) in [(START, tr("Start")), (FILES, "RustyFiles")] {
        let compact = l.a.w < 360.0;
        let mut r = l.a.cut_top(if compact { 85.0 } else { 58.0 }).inset(0., 3.);
        if l.dry { continue; }
        l.ui.p.fill(r, ROW_RADIUS, c.card);
        r = r.inset(12., 0.);
        let label = if compact { r.cut_top(30.) } else { r.cut_left(100.) };
        l.ui.text(name, label, 13.5, 500, c.text);
        let width = r.w.min(226.);
        let buttons = r.cut_right(width).columns(4, 4.);
        let stored = l.ui.st.cfg.bar.icons.get(id).map_or("", String::as_str);
        let custom = !matches!(stored, "" | LINE | MONO);
        for (i, (choice, title)) in [("", tr("Original icon")), (LINE, tr("Outline")), (MONO, tr("Monochrome")), (stored, tr("Choose a picture"))].into_iter().enumerate() {
            let from_file = i == 3;
            let on = if from_file { custom } else { stored == choice };
            let slot = buttons[i].inset(0., 5.);
            if on {
                l.ui.p.fill(slot, 10., c.track);
                l.ui.p.stroke(slot, 10., 1., c.accent);
            }
            if from_file && !custom {
                l.ui.p.icon(g::PICTURE, slot, 18., c.dim);
            } else {
                draw_sprite(l.ui.p, &c, &launcher(l.ui.st, id, choice), slot.center(26., 26.));
            }
            let act = if from_file {
                Act::ChooseIcon(id.into())
            } else if choice.is_empty() {
                Act::ResetIcon(id.into())
            } else {
                let key = choice.to_string();
                Act::Set(Rc::new(move |cfg| { cfg.bar.icons.insert(id.into(), key.clone()); }))
            };
            let spot = l.ui.spot(slot, title, 10., act);
            spot.detail = name.into();
            spot.role = Role::Radio(on);
            spot.tip = Some(title.into());
        }
    }
    l.note(tr("Choose an icon or load a picture. The first button restores the original."));
}

fn zones(l: &mut List) {
    use crate::snap;
    let st = l.ui.st;
    let bar = &st.cfg.bar;
    l.section(tr("Window zones"));
    l.pick(tr("Show zones"), "", picks!(bar.snap, bar.snap; tr("Near top") => SnapMode::Top, "Shift" => SnapMode::Shift, tr("Off") => SnapMode::Off));
    l.note(match bar.snap {
        SnapMode::Off => return,
        SnapMode::Top if st.windows_snap_bar => tr("Windows uses the top edge. Hold Shift while dragging to choose a Liquid zone."),
        SnapMode::Top => tr("Drag the pointer to the very top edge, then drop the window on a zone. Esc cancels."),
        SnapMode::Shift => tr("Hold Shift while dragging and drop on a zone. Esc cancels."),
    });
    for (i, d) in st.displays.iter().enumerate() {
        let current = bar.snap_layouts.get(&d.key).copied().unwrap_or_default();
        let title = format!("{} {}", tr("Display"), i + 1);
        let resolution = format!("{} × {}", d.width, d.height);
        let w = (l.a.w - 2.0 * ROW_PAD - 126.0).clamp(196.0, 350.0);
        let Some(q) = l.row(&title, &resolution, w) else { continue };
        let r = rect(q.right() - w, q.cy() - 20.0, w, 40.0);
        l.ui.p.fill(r, 12.0, l.ui.c.well);
        let portrait = d.height > d.width;
        let cells = r.inset(3.0, 3.0).columns(SnapLayout::ALL.len(), 2.0);
        for (&layout, cell) in SnapLayout::ALL.iter().zip(cells) {
            let on = layout == current;
            if on {
                l.ui.p.fill(cell, 9.0, l.ui.c.raised);
            }
            let label = snap::name(layout);
            if layout == SnapLayout::All {
                l.ui.center(label, cell, 12.0, 600, if on { l.ui.c.text } else { l.ui.c.dim });
            } else {
                let mini = if portrait { cell.center(16.0, 24.0) } else { cell.center((cell.w - 6.0).min(30.0), 19.0) };
                snap::diagram(l.ui, layout, portrait, mini, None, true);
            }
            let key = d.key.clone();
            let action = Act::Set(Rc::new(move |cfg| {
                if layout == SnapLayout::All {
                    cfg.bar.snap_layouts.remove(&key);
                } else {
                    cfg.bar.snap_layouts.insert(key.clone(), layout);
                }
            }));
            let s = l.ui.spot(cell, label, 9.0, action);
            s.role = Role::Radio(on);
            s.detail = format!("{title}, {resolution}");
            if layout != SnapLayout::All {
                s.tip = Some(label.into());
            }
        }
    }
}

/// Small swatches use only vector primitives. No extra capture or GPU
/// surfaces are needed while comparing materials, even in Economy.
fn glass_presets(l: &mut List) {
    use GlassPreset::*;
    let host = smooth_platform::util::win11();
    let choices = [
        (Economy, tr("Economy"), tr("Solid panels without blur or live capture")),
        (Frosted, tr("Frosted"), if host { tr("Soft system blur without refraction") } else { tr("Desktop glass without window capture") }),
        (Liquid, "Liquid", if host { tr("Live refraction and adaptive glass in RustyFiles") } else { tr("Desktop glass without window capture") }),
        (Custom, tr("Custom"), tr("Your last manual glass settings")),
    ];
    let current = l.ui.st.cfg.look.glass_preset;
    let c = l.ui.c;
    let cols = if l.a.w < 360. { 2 } else { 4 };
    let gap = 7.;
    let width = (l.a.w + gap) / cols as f32 - gap;
    l.section(tr("Glass presets"));
    let area = l.a.cut_top(79. * (choices.len() / cols) as f32);
    let mut hint = "";
    for (i, (kind, title, detail)) in choices.into_iter().enumerate() {
        let active = current == kind;
        if active {
            hint = detail;
        }
        if l.dry {
            continue;
        }
        let r = rect(area.x + (width + gap) * (i % cols) as f32, area.y + 3. + 79. * (i / cols) as f32, width, 72.);
        let spot = l.ui.spot(r, title, ROW_RADIUS, Act::Set(Rc::new(move |cfg| cfg.set_glass_preset(kind))));
        spot.detail = tr("Glass presets").into();
        spot.tip = Some(detail.into());
        spot.role = Role::Radio(active);
        let p = &*l.ui.p;
        p.fill(r, ROW_RADIUS, if active { c.accent.alpha(if c.dark { 0.15 } else { 0.21 }) } else { c.card });
        if active {
            p.stroke(r.inset(0.8, 0.8), ROW_RADIUS, 1.5, c.accent);
            p.icon(g::CHECK, rect(r.right() - 23., r.y + 5., 18., 18.), 11., c.accent);
        }
        let x = r.cx();
        let y = r.y + 26.;
        let (mode, tint, lens) = l.ui.st.cfg.glass_sample(kind);
        // Same motif for every option, including the last manual mix.
        p.circle(x - 10., y - 5., 10., c.accent);
        let tile = rect(x - 13., y - 8., 33., 21.);
        let opacity = match mode {
            Glass::Solid => 1.,
            Glass::Live => (tint + 0.21).min(0.94),
            _ => tint.clamp(0.25, 0.92),
        };
        let edge = lens && matches!(mode, Glass::Wallpaper | Glass::Widgets);
        p.fill(tile, 6., c.solid.mix(c.text, 0.22).alpha(opacity));
        p.stroke(tile, 6., 1., c.text.alpha(if edge { 0.72 } else { 0.34 }));
        if edge {
            p.fill(rect(tile.x + 5., tile.y + 3., 13., 1.5), 0.75, c.text.alpha(0.8));
        }
        l.ui.center(title, rect(r.x + 3., r.y + 44., r.w - 6., 20.), 12.5, if active { 600 } else { 400 }, c.text);
    }
    l.note(hint);
    if !l.ui.st.material.is_empty() {
        l.note(&format!("{} · {}", tr("Main display"), l.ui.st.material));
    }
}

fn bar_transparency(l: &mut List) {
    let label = tr("Bar transparency");
    let width = (l.a.w * 0.43).min(230.);
    if let Some(q) = l.row(label, tr("Show windows through the bar. Icons and text stay opaque."), width) {
        let value = l.ui.st.cfg.bar.transparency_percent();
        let slider = rect(q.right() - width + 6., q.cy() - 15., width - 49., 30.);
        l.ui.slider(slider, value as f32 / Bar::TRANSPARENCY_MAX as f32, None, label, Slide::BarTransparency);
        l.ui.right(&format!("{value}%"), rect(q.right() - 42., q.y, 42., q.h), 12.5, 500, l.ui.c.text);
    }
}

fn tint(l: &mut List) {
    let width = ((l.a.w - 2. * ROW_PAD) * 0.42).min(230.);
    if let Some(q) = l.row(tr("Tint"), tr("How strongly the glass is coloured"), width) {
        let r = rect(q.right() - width + 10., q.cy() - 15., width - 10., 30.);
        l.ui.slider(r, (l.ui.st.cfg.look.tint - 0.3) / 0.65, None, tr("Tint"), Slide::Tint);
    }
}

fn edge_refraction(l: &mut List) {
    if l.ui.st.cfg.look.glass == Glass::Widgets && std::env::var_os("SMOOTH_NO_GPU").is_none() {
        l.toggle(tr("Edge refraction"), tr("Curve the image at the edges of panels and pills"), l.ui.st.cfg.look.edge_lens, |c| c.look.edge_lens ^= true);
    }
}

fn diagnostics(l: &mut List) {
    use crate::diagnostics::{Action, Export, Period};
    let st = l.ui.st;
    let d = &st.diagnostics;
    let c = l.ui.c;
    let enabled = st.cfg.general.diagnostics;
    let busy = matches!(d.export, Export::Busy);
    l.toggle(tr("Keep a local log"), tr("Liquid keeps up to 1 MiB. New events replace the oldest ones when full."), enabled, |cfg| cfg.general.diagnostics ^= true);
    if enabled && crate::diagnostics::unavailable() {
        l.note(tr("Cannot write the log. Check free space and folder permissions."));
    } else if !enabled {
        l.note(tr("Recording is off. You can still export saved events."));
    }
    l.section(tr("Export logs"));
    let periods = [(tr("Last 7 days"), Period::Week), (tr("All history"), Period::All)];
    let width = periods.iter().map(|(name, _)| l.ui.p.measure(name, 12.5, 600)).fold(0., f32::max);
    let compact = l.a.w < 2. * (width + 34.) + 144.;
    let area = l.a.cut_top(if compact { 92. } else { 60. }).inset(0., 3.);
    if !l.dry {
        l.ui.p.fill(area, ROW_RADIUS, c.card);
        let mut line = area.inset(ROW_PAD, 0.);
        let picker = if compact {
            l.ui.text(tr("Period"), line.cut_top(34.), 13.5, 400, c.text);
            line.cut_top(36.)
        } else {
            let r = line.cut_right(2. * (width + 34.));
            l.ui.text(tr("Period"), line, 13.5, 400, c.text);
            r.center(r.w, 36.)
        };
        let buttons = periods.map(|(name, p)| (name.to_owned(), p == d.period, if busy { Act::None } else { Act::Diagnostics(Action::Period(p)) }));
        let from = l.ui.out.spots.len();
        l.ui.segments(picker, &buttons);
        for spot in &mut l.ui.out.spots[from..] {
            spot.detail = tr("Period").into();
        }
    }
    l.switch(tr("Include RustyFiles"), tr("Add error categories and rendering events from its own logs. The original messages stay on this PC."), d.rustyfiles,
        if busy { Act::None } else { Act::Diagnostics(Action::RustyFiles) });
    let label = if busy { tr("Saving…") } else { tr("Save logs") };
    let w = l.ui.p.measure(label, 13., 600) + 52.;
    let compact = l.a.w < w + 230.;
    let area = l.a.cut_top(if compact { 112. } else { 82. }).inset(0., 3.);
    if !l.dry {
        l.ui.p.fill(area, 18., c.accent.alpha(if c.dark { 0.12 } else { 0.16 }));
        let mut line = area.inset(ROW_PAD, 0.);
        let action = if compact {
            let r = line.cut_bottom(47.);
            rect(r.x, r.y, r.w, 35.)
        } else {
            let r = line.cut_right(w);
            line.cut_right(8.);
            r.center(r.w, 36.)
        };
        if line.w > 205. {
            l.ui.p.icon(g::FILE, line.cut_left(27.), 19., c.accent);
            line.cut_left(7.);
        }
        let mut block = line.center(line.w, 42.);
        l.ui.text(tr("One ZIP archive"), block.cut_top(23.), 14., 600, c.text);
        l.ui.text(if d.rustyfiles { "Liquid + RustyFiles" } else { "Liquid" }, block, 12., 400, c.dim);
        l.ui.button(action, Some(g::DOWNLOAD), label, if busy { Kind::Normal } else { Kind::Primary }, if busy { Act::None } else { Act::Diagnostics(Action::Save) })
            .detail = periods[usize::from(d.period == Period::All)].0.into();
    }
    match &d.export {
        Export::Saved(path, bytes) => {
            let filename = path.file_name().unwrap_or_default().to_string_lossy();
            let title = format!("{} · {} {}", tr("Logs saved"), bytes.div_ceil(1024), smooth_core::i18n::unit("KB"));
            l.button(&title, &filename, tr("Show in folder"), Act::Diagnostics(Action::Reveal));
        }
        Export::Failed => l.note(tr("Could not save logs. Check the folder and free space.")),
        Export::Exists => l.note(tr("This file already exists. Choose a different name.")),
        _ => {}
    }
    l.a.cut_top(8.);
    l.note(tr("The report contains event times, versions and error codes. It excludes paths, file names, notifications and clipboard contents. Nothing is sent automatically."));
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            l.section(tr("Basics"));
            l.pick(tr("Language"), "", picks!(cfg.general.language, general.language; tr("Automatic") => Lang::Auto, "English" => Lang::En, "Polski" => Lang::Pl, "Русский" => Lang::Ru));
            l.field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.pick(tr("Size"), "", picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger));
            l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, (if smooth_core::i18n::russian() {"24 ч"} else {"24 h"}) => Clock::H24, (if smooth_core::i18n::russian() {"12 ч"} else {"12 h"}) => Clock::H12));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.section("Windows");
            l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
            l.toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Step aside for games"), tr("Hides everything and lets go of the keyboard while a game is full screen"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
        }
        Page::Wall => studio::draw(l),
        Page::Processes => processes::draw(l),
        Page::Look => {
            accent(l);
            glass_presets(l);
            if !smooth_platform::util::win11() && st.look.transparency && cfg.look.glass != Glass::Solid {
                bar_transparency(l);
            }
            l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
            let host = smooth_platform::util::win11();
            let wallpaper_only = std::env::var_os("SMOOTH_NO_GPU").is_some();
            if host {
                l.pick(
                    tr("Background"),
                    if wallpaper_only { tr("Wallpaper only for this session") } else { tr("Dock and Widgets use live window frames") },
                    picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Dock") => Glass::Wallpaper, tr("Widgets") => Glass::Widgets, tr("Solid") => Glass::Solid),
                );
            } else {
                // Older profiles can contain Live. It resolves to the same desktop lens as Dock.
                let effective = if cfg.look.glass == Glass::Live { Glass::Wallpaper } else { cfg.look.glass };
                l.pick(
                    tr("Background"),
                    tr("Desktop glass without window capture"),
                    picks!(effective, look.glass; tr("Dock") => Glass::Wallpaper, tr("Widgets") => Glass::Widgets, tr("Solid") => Glass::Solid),
                );
            }
            edge_refraction(l);
            if host && matches!(cfg.look.glass, Glass::Wallpaper | Glass::Widgets) && !wallpaper_only {
                l.toggle(tr("Glass without capture borders"), tr("Windows decides whether to allow window capture without a border"), cfg.look.request_borderless, |c| {
                    c.look.request_borderless ^= true
                });
            }
            if cfg.look.glass == Glass::Solid || !st.look.transparency {
                solid_color(l);
            } else {
                tint(l);
            }
            l.button(tr("Wallpaper"), tr("Choose a picture for the Windows desktop"), tr("Choose"), Act::Open(What::Settings(Page::Wall)));
            l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
            l.section(tr("Minimize and restore"));
            let options = l.a.cut_top(42.).inset(0., 3.);
            if !l.dry {
                let set = |kind| Act::Set(Rc::new(move |cfg| cfg.look.windows = kind));
                l.ui.segments(options, &[(tr("System motion"), WindowMotion::System), (tr("Smooth motion"), WindowMotion::Smooth), (tr("To icon"), WindowMotion::ToIcon)]
                    .map(|(name, kind)| (name.to_string(), cfg.look.windows == kind, set(kind))));
            }
            l.note(tr("For clicks on the Liquid bar. Games and protected windows keep the system effect. Closing an app is unchanged."));
            l.section(tr("Motion"));
            l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
            l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, (if smooth_core::i18n::russian() {"Умеренно"} else {tr("Normal")}) => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
            l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
        }
        Page::Bar => {
            l.section(tr("Position"));
            l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top));
            l.pick(tr("Status indicators"), tr("Clock, language and widgets"), picks!(cfg.bar.status_left, bar.status_left; tr("Left") => true, tr("Right") => false));
            l.section(tr("Launcher icons"));
            launchers(l);
            zones(l);
            l.toggle(tr("On every screen"), "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
            if cfg.bar.all_screens {
                l.pick(
                    tr("Open apps"),
                    tr("On the bar of each screen"),
                    picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
                );
            }
            l.toggle(tr("Floating panels"), tr("Open panels without moving the icons on the bar"), cfg.bar.floating_panels, |c| c.bar.floating_panels ^= true);
            l.toggle(tr("Auto-hide in maximised browsers"), tr("Show at the screen edge, even in F11 mode"), cfg.bar.hide_in_browser, |c| c.bar.hide_in_browser ^= true);
            l.toggle(tr("Auto-hide in maximised apps"), tr("Keep app controls clear. Pause at the screen edge to show the bar."), cfg.bar.hide_in_apps, |c| c.bar.hide_in_apps ^= true);
            l.pick(
                if cfg.bar.hide_in_browser || cfg.bar.hide_in_apps { tr("Auto-hide elsewhere") } else { tr("Hide by itself") },
                tr("Touch the edge of the screen to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            match cfg.bar.hide {
                Hide::Never if cfg.bar.hide_in_browser || cfg.bar.hide_in_apps => l.note(tr("Windows can use the full screen while auto-hide is on.")),
                Hide::Never => l.toggle(tr("Keep space for the bar"), tr("Maximised windows end above it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true),
                Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
                Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
            }
            l.section(tr("Islands"));
            l.note(tr("Drag islands along the bar to arrange them."));
            l.button(tr("Tray icons"), "", tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
            for i in Island::ALL.iter().copied().filter(|i| !i.fixed() && *i != Island::Tray) {
                let on = cfg.bar.order.contains(&i);
                l.switch(island_name(i), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != i) } else { c.bar.order.push(i) })));
            }
            if cfg.bar.order.contains(&Island::Disk) {
                l.pick(tr("On the disk island"), "", picks!(cfg.bar.disk, bar.disk; tr("Free space") => DiskShows::Free, tr("Activity") => DiskShows::Activity));
            }
            l.section(tr("Apps"));
            l.button("RustyFiles", tr("Folders, file search and disk usage"), tr("Modules"), Act::Open(What::Settings(Page::Modules)));
            l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
            if let Some(q) = l.row(tr("App icon size"), "", 250.0) {
                let size = cfg.bar.icon_size;
                let slider = rect(q.right() - 198.0, q.cy() - 14.0, 132.0, 28.0);
                let range = Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN;
                l.ui.slider(slider, (size - Bar::ICON_SIZE_MIN) / range, None, tr("App icon size"), Slide::IconSize);
                let color = l.ui.c.text;
                l.ui.right(&format!("{} {}", size as u32, smooth_core::i18n::unit("px")), rect(q.right() - 58.0, q.y, 58.0, q.h), 12.5, 400, color);
            }
            l.toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Modules => modules(l),
        Page::Home => {
            l.section(tr("What the pill opens"));
            l.toggle(tr("Music"), "", cfg.home.media, |c| c.home.media ^= true);
            l.toggle(tr("Timer and focus"), "", cfg.home.timer, |c| c.home.timer ^= true);
            l.toggle(tr("Stash"), tr("Remembers what you copied"), cfg.home.stash, |c| c.home.stash ^= true);
            l.toggle(tr("To do"), "", cfg.home.todo, |c| c.home.todo ^= true);
            l.toggle(tr("Notifications"), "", cfg.home.notifications, |c| c.home.notifications ^= true);
            l.button(tr("Home modules"), tr("Choose what appears below your lists"), tr("Modules"), Act::Open(What::Settings(Page::Modules)));
            l.section(tr("Focus"));
            l.pick(tr("Length"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Search => {
            l.section(tr("Search"));
            l.pick(
                tr("Search the web with"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            l.section(tr("Start"));
            l.toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Good to know"));
            l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
        }
        Page::Alerts => {
            l.section(tr("Notifications"));
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show in the pill"), "", cfg.alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; (if smooth_core::i18n::russian() {"4 с"} else {"4 s"}) => 4, (if smooth_core::i18n::russian() {"6 с"} else {"6 s"}) => 6, (if smooth_core::i18n::russian() {"10 с"} else {"10 s"}) => 10, (if smooth_core::i18n::russian() {"20 с"} else {"20 s"}) => 20));
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
            l.toggle(tr("Screenshots"), tr("They wait in the pill for a moment, to be dragged where you need them"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
            l.section("T3 Code");
            l.pick(
                tr("Agents"),
                if st.found.t3.is_some() { tr("The pill tells, a click opens the thread") } else { tr("T3 Code is not on this computer") },
                picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
            );
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
        }
        Page::Keys => {
            l.section(tr("Taken over from Windows"));
            l.toggle(tr("Windows key"), tr("Start, Win+1–9, Win+A, Win+B, Win+S"), cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") },
                cfg.general.clips_key,
                |c| c.general.clips_key ^= true,
            );
            l.note(tr("These keys work while Liquid is running. Win+E is configured under Modules."));
            l.section(tr("All shortcuts"));
            for (k, t) in [
                ("Win", tr("Start and search")),
                ("Win + 1…9", tr("Open or switch to an app on the bar")),
                ("Win + Shift + 1…9", tr("New window of that app")),
                ("Win + E", tr("File manager")),
                ("Win + A", tr("Quick settings")),
                ("Win + B", tr("Apps in the background")),
                ("Win + V", tr("What you copied")),
                ("Alt + Tab", tr("Switch windows")),
                ("Ctrl + ↵", tr("Open a result as administrator")),
                ("Esc", tr("Close")),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    l.ui.p.fill(r, 8.0, l.ui.c.track);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Ai => {
            l.note(tr("This indicator shows the remaining usage allowance for your AI tools. It cannot change your subscription."));
            l.section(tr("Where the numbers come from"));
            match st.found.t3 {
                Some(_) if !cfg.ai.t3 => l.toggle("T3 Code", tr("Off"), false, |c| c.ai.t3 = true),
                Some(n) => {
                    let sub = format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits", ["konto z limitami", "konta z limitami", "kont z limitami"]));
                    l.toggle("T3 Code", &sub, cfg.ai.t3, |c| c.ai.t3 ^= true)
                }
                None => {
                    l.row("T3 Code", tr("Not on this PC. It knows the limits of all accounts you use in it"), 0.0);
                }
            }
            if st.claude_ready {
                l.row("Claude Code", tr("Connected: limits update while you use it"), 0.0);
            } else {
                l.button("Claude Code", tr("Reads your limits from its status line, never your account"), tr("Connect"), Act::ClaudeSetup);
            }
            l.toggle("Codex", tr("Reads what it writes down on this PC"), cfg.ai.codex, |c| c.ai.codex ^= true);
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { smooth_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => tr("No limits in there").to_string(),
                    Some(n) => plural(*n as u64, "account with limits", "accounts with limits", ["konto z limitami", "konta z limitami", "kont z limitami"]),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field(tr("Something else"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
            l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section(tr("Accounts"));
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).map_or(String::new(), |w| limit(&cfg.ai, w.used));
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.pick(&p.name, &sub, &[(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))));
                }
            }
            l.section(tr("On the bar"));
            l.pick(
                tr("How much to show"),
                tr("A click always shows everything"),
                picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
            );
            l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
            l.pick(tr("Which limit"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
            let on = cfg.bar.order.contains(&Island::Ai);
            l.switch(tr("Show this island"), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != Island::Ai) } else { c.bar.order.push(Island::Ai) })));
            l.section(tr("Notifications"));
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.section(tr("Calendars"));
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    tr("Refreshes every half hour"),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
        }
        Page::Diagnostics => diagnostics(l),
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("There is no account and no tracking. Notes, codes, clipboard and screen time live in one folder on this PC and are never sent anywhere."));
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            l.section(tr("What goes online"));
            l.note(tr("Update checks, weather, calendars and GitHub contributions use the network when enabled. Web searches open in your browser."));
            l.button(tr("Your data"), "", tr("Open folder"), Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()));
        }
        Page::Updates => {
            let story = l.a.cut_top(super::news::HEIGHT).inset(0., 4.);
            if !l.dry { super::news::card(l.ui, story, false); }
            let g = &cfg.general;
            let u = &st.update;
            let title = format!("{} {}", smooth_core::APP, Version::own());
            l.section(tr("Stable channel"));
            match &u.stage {
                Stage::Fetching(v) => drop(l.row(&title, &format!("{} · {:.0}%", tr("Fetching the new version"), v * 100.0), 0.0)),
                Stage::Waiting => drop(l.row(&title, tr("Verified. Close the panels to finish updating."), 0.0)),
                Stage::Installing | Stage::Ready => drop(l.row(&title, tr("Starting it"), 0.0)),
                Stage::Looking => drop(l.row(&title, tr("Looking for a new version…"), 0.0)),
                Stage::Failed(e) => l.button(&title, e, tr("Check now"), Act::LookForUpdate),
                Stage::Rest => {
                    let sub = match (u.newer(), u.looked) {
                        (Some(r), _) => tr("Smooth {} is here").replace("{}", &r.version.to_string()),
                        (_, Some(t)) => format!("{} · {} {}", tr("This is the newest version"), tr("looked at"), st.clock(minutes(t))),
                        _ => tr("Check for a newer stable release").into(),
                    };
                    l.button(&title, &sub, tr("Check now"), Act::LookForUpdate);
                }
            }
            if let Some(r) = u.newer().filter(|_| matches!(u.stage, Stage::Rest | Stage::Failed(_))) {
                l.button(&tr("Update to {}").replace("{}", &r.version.to_string()), "", tr("See what is new"), Act::Open(What::Update));
            }
            l.toggle(tr("Look for new versions"), tr("At startup and every six hours on GitHub Releases"), g.updates, |c| c.general.updates ^= true);
            l.toggle(tr("Automatic updates"), tr("Download, verify and restart after you close the panels. Excludes trial mode."), g.auto_install_updates, |c| {
                c.general.auto_install_updates ^= true;
                c.general.updates |= c.general.auto_install_updates;
            });
            l.section(tr("Source of updates"));
            let repo = smooth_core::release::REPO;
            l.button("GitHub Releases", repo, tr("Release history"), Act::Url(format!("https://github.com/{repo}/releases")));
            l.note(tr("Only stable releases with a matching size, SHA-256 and version are installed."));
        }
        Page::About => {
            l.section(smooth_core::APP);
            l.button(&format!("{} {}", tr("Version"), Version::own()), "", tr("Updates"), Act::Open(What::Settings(Page::Updates)));
            l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
            l.button(tr("Uninstall Smooth Liquid"), tr("Find Smooth Liquid in Windows apps. You can keep your profile during removal."), tr("Installed apps"), Act::Url("ms-settings:appsfeatures".into()));
            l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
        }
    }
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

fn accent(l: &mut List) {
    use crate::palette::{Action, Target, SWATCHES};
    use smooth_core::color::{rgb,Color};
    let st = l.ui.st;
    let sampled = st.color_picker.as_ref().filter(|p| p.target == Target::Accent).and_then(|p| p.preview).map(|c| c.hex());
    let cur = sampled.as_deref().unwrap_or(&st.cfg.look.accent);
    let c = l.ui.c;
    let cols = if l.a.w < 324. { 5 } else { 10 };
    let area = l.a.cut_top(62. + 33. * (SWATCHES.len() / cols) as f32).inset(0., 3.);
    if !l.dry {
        l.ui.card(area);
        let mut r = area.inset(ROW_PAD, 8.);
        let mut header = r.cut_top(36.);
        let custom = header.cut_right(36.).center(32., 32.);
        l.ui.p.fill(custom, 10., c.track);
        let spot = l.ui.icon_button(custom, g::ADD, tr("Custom color"), Act::Color(Action::Open(Target::Accent)));
        spot.tip = Some(tr("Custom color").into());
        let label = match cur {
            "" => tr("Automatic"),
            "windows" => tr("As in Windows"),
            v => v,
        };
        let w = (l.ui.p.measure(label, 12., 500)+34.).min(header.w*0.57);
        let mut right = header.cut_right(w);
        right.cut_right(9.);
        let dot = right.cut_left(18.);
        let raw = Color::parse(cur).unwrap_or(c.accent);
        l.ui.p.circle(dot.cx(),dot.cy(),6.,raw);
        l.ui.right(label,right,12.,500,c.dim);
        l.ui.text(tr("Accent"),header,14.,600,c.text);
        r.cut_top(4.);
        let step = r.w / cols as f32;
        for (i,hex) in SWATCHES.into_iter().enumerate() {
            let cell = rect(r.x + (i % cols) as f32 * step,r.y + (i / cols) as f32 * 33.,step,33.);
            let radius = (step*0.5-5.).clamp(7.,11.);
            let (col,letter,name) = match hex {
                "" => (st.accent,"A",tr("Automatic follows the wallpaper")),
                "windows" => (st.look.accent.map(rgb).unwrap_or(st.accent),"W",tr("As in Windows")),
                _ => (Color::parse(hex).unwrap(),"",hex)
            };
            let on = hex.eq_ignore_ascii_case(cur);
            let hit=cell.center(step.min(32.),32.);
            if on {
                l.ui.p.ring(cell.cx(),cell.cy(),radius+3.,1.7,1.,c.text,c.text);
            }
            l.ui.p.circle(cell.cx(),cell.cy(),radius+0.7,c.text.alpha(0.25));
            l.ui.p.circle(cell.cx(),cell.cy(),radius,col);
            if !letter.is_empty() {
                l.ui.center(letter,hit,11.,600,if col.luminance()>0.18 {Color::BLACK} else {Color::WHITE});
            }
            let s = l.ui.spot(hit,name,16.,Act::Color(Action::Preset(hex)));
            s.role=Role::Radio(on);
            s.tip=Some(name.into());
        }
    }
    picker(l,Target::Accent);
}
fn solid_color(l:&mut List) {
    use crate::palette::{Action,Target};
    let c=l.ui.c;
    let q=l.row(tr("Panel color"),tr("Used on solid surfaces. Contrast adjusts automatically."),106.);
    if let Some(mut q)=q {
        let r=q.cut_right(106.).center(106.,32.);
        l.ui.p.fill(r,10.,c.track);
        let dot=rect(r.x+6.,r.y+6.,20.,20.);
        l.ui.p.fill(dot,7.,c.solid);
        l.ui.p.stroke(dot,7.,1.,c.text.alpha(0.28));
        l.ui.center(&c.solid.hex(),rect(r.x+28.,r.y,74.,r.h),12.,500,c.text);
        l.ui.spot(r,tr("Panel color"),10.,Act::Color(Action::Open(Target::Panel)));
    }
    if !l.ui.st.cfg.look.panel_color.is_empty(){
        l.button(tr("Panel color"),"",tr("Reset"),Act::Color(Action::ResetPanel));
    }
    picker(l,Target::Panel);
}

fn picker(l:&mut List,target:crate::palette::Target){
    use crate::palette::Action;
    use smooth_core::color::Color;
    let Some(p) = l.ui.st.color_picker.as_ref().filter(|p|p.target==target) else{return};
    let narrow=l.a.w<390.;
    let area=l.a.cut_top(if narrow{374.}else{216.}).inset(0.,3.);
    if l.dry{return;}
    let c=l.ui.c;
    let ui=&mut l.ui;
    ui.card(area);
    let mut r=area.inset(ROW_PAD,12.);
    let wheel=if narrow{
        let d=r.w.min(146.);
        r.cut_top(156.).center(d,d)
    }else{
        let d=(r.w*0.43).min(162.);
        r.cut_left(d+14.).center(d,d)
    };
    let radius=wheel.w/2.;
    ui.p.image(&p.wheel,wheel,radius,1.);
    ui.p.circle(wheel.cx(),wheel.cy(),radius,Color::BLACK.alpha(1.-p.value));
    let (x,y)=p.position(wheel.inset(1.,1.));
    ui.p.circle(x,y,7.,Color::BLACK.alpha(0.72));
    ui.p.circle(x,y,6.,Color::WHITE);
    ui.p.circle(x,y,4.,p.color());
    ui.spot(wheel,tr("Color wheel"),radius,Act::Color(Action::Wheel)).glow=None;
    let mut line=r.cut_top(26.);
    let dot=line.cut_left(27.);
    ui.p.circle(dot.cx()-2.,dot.cy(),9.,p.color());
    ui.p.ring(dot.cx()-2.,dot.cy(),9.5,0.9,1.,c.text.alpha(0.3),c.text.alpha(0.3));
    let hex=p.color().hex();
    ui.right(&hex,line.cut_right(69.),12.,500,c.dim);
    ui.text(tr("Custom color"),line,13.,600,c.text);
    r.cut_top(6.);
    let q=r.cut_top(34.);
    ui.field(q,Field::Hex,"#4ade80",None,13.);
    let hint=if p.valid{tr("HEX or RGB, e.g. 74, 222, 128")}else{tr("Use #RRGGBB or R, G, B (0–255)")};
    ui.text(hint,r.cut_top(22.),11.5,400,if p.valid{c.dim}else{c.bad});
    let mut lbl=r.cut_top(20.);
    ui.right(&format!("{:.0}%",p.value*100.),lbl.cut_right(42.),12.,500,c.dim);
    ui.text(tr("Brightness"),lbl,12.,500,c.dim);
    let slider=r.cut_top(28.);
    // The full gradient and the marker share the slider's pointer geometry.
    let track = slider.inset(0., 4.);
    let pad = slider.h * 0.5;
    let stop = pad / slider.w;
    ui.p.fill_gradient(track, track.h * 0.5, &[(0., Color::BLACK), (stop, Color::BLACK), (1. - stop, p.brightest()), (1., p.brightest())], true);
    ui.p.stroke(track, track.h * 0.5, 0.8, c.text.alpha(0.18));
    let x = slider.x + pad + p.value * (slider.w - slider.h);
    ui.p.circle(x, slider.cy(), 11.5, Color::BLACK.alpha(0.64));
    ui.p.circle(x, slider.cy(), 10., Color::WHITE);
    ui.p.circle(x, slider.cy(), 7.5, p.color());
    let s = ui.spot(slider, tr("Brightness"), pad, Act::Slide(Slide::Value));
    s.role = Role::Slider;
    s.value = p.value;
    s.glow = None;
    r.cut_top(10.);
    let mut buttons=r.cut_top(32.);
    let each=(buttons.w-6.)/2.;
    let apply=buttons.cut_right(each);
    buttons.cut_right(6.);

    ui.button(buttons,None,tr("Cancel"),Kind::Normal,Act::Color(Action::Discard));
    if p.valid {
        ui.button(apply,None,tr("Apply"),Kind::Primary,Act::Color(Action::Apply));
    }else{
        ui.center(tr("Apply"),apply,13.,600,c.faint);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}
