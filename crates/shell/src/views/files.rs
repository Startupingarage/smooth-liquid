// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! The Files button uses the same glass, scroll surface and keyboard model as Start.
use crate::files::{Action, Place, Row};
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::{plural, tr};
use smooth_core::{rect, Rect};

const ROW: f32 = 44.0;

pub fn can_expand(ctx: Ctx) -> bool {
    ctx.w >= 790. && ctx.h >= 510.
}

pub fn wide(st: &State, ctx: Ctx) -> bool {
    st.cfg.modules.wide && can_expand(ctx)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let (w, h) = if wide(st, ctx) { (936_f32, 610_f32) } else { (560., 545.) };
    (w.min(ctx.w - 24.), h.min(ctx.h - 88.))
}

fn action(a: Action) -> Act {
    Act::Files(a)
}

pub fn mark(p: &smooth_compose::Painter, c: &smooth_core::color::Palette, r: Rect) {
    let w = r.h * 0.91;
    let q = r.center(w, w * 0.76);
    let radius = w * 0.12;
    p.fill(rect(q.x, q.y, w * 0.49, w * 0.4), radius, c.accent);
    p.fill(rect(q.x, q.y + w * 0.12, w, w * 0.6), radius, c.accent);
    p.fill(rect(q.x + w * 0.08, q.y + w * 0.22, w * 0.84, w * 0.32), radius * 0.55, c.accent.mix(c.text, 0.82));
    p.fill(rect(q.x, q.y + w * 0.29, w, w * 0.47), radius, c.accent.mix(c.text, 0.21));
}

const PLACES: [Place; 4] = [Place::Downloads, Place::Desktop, Place::Documents, Place::Drives];
const ICONS: [char; 4] = [g::DOWNLOAD, g::SCREEN, g::FILE, g::DISK];

fn icon(ui: &mut Ui, r: Rect, glyph: char, label: &str, act: Act) {
    ui.icon_button(r, glyph, label, act).tip = Some(label.into());
}

fn resize(ui: &mut Ui, r: Rect, expanded: bool) {
    let (glyph, name) = if expanded { ('\u{E92C}', tr("Compact view")) } else { ('\u{E92D}', tr("Wide view")) };
    icon(ui, r, glyph, name, Act::Set(std::rc::Rc::new(|cfg| cfg.modules.wide ^= true)));
}

fn sidebar(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    ui.p.fill(a, 21., c.well);
    a = a.inset(10., 14.);
    let mut logo = a.cut_top(39.).inset(5., 0.);
    mark(ui.p, &c, logo.cut_left(32.).center(28., 28.));
    logo.cut_left(8.);
    ui.text(tr("Files"), logo, 19., 600, c.text);
    a.cut_top(23.);
    let label = a.cut_top(26.).inset(10., 0.);
    ui.text(tr("Quick access"), label, 12., 500, c.dim);
    for (place, glyph) in PLACES.into_iter().zip(ICONS) {
        let r = a.cut_top(44.).inset(0., 2.);
        let selected = ui.st.files.place == place;
        let title = place.title();
        if selected {
            ui.p.fill(r, 12., c.accent.alpha(if c.dark { 0.17 } else { 0.14 }));
        }
        let mut line = r.inset(10., 0.);
        ui.p.icon(glyph, line.cut_left(20.), 16., if selected { c.accent } else { c.dim });
        line.cut_left(10.);
        ui.text(&title, line, 13.5, if selected { 600 } else { 400 }, c.text);
        ui.spot(r, &title, 12., action(Action::Visit(place))).role = Role::Radio(selected);
    }
    let settings = a.cut_bottom(40.);
    ui.p.fill(a.cut_bottom(10.).inset(7., 4.5), 0.5, c.line);
    let mut line = settings.inset(10., 0.);
    ui.p.icon(g::SETTINGS, line.cut_left(20.), 16., c.dim);
    line.cut_left(10.);
    ui.p.icon(g::RIGHT, line.cut_right(16.), 11., c.faint);
    ui.text(tr("Modules"), line, 13.5, 500, c.text);
    ui.spot(settings, tr("Modules"), 12., Act::Open(What::Settings(Page::Modules)));
}

fn window_button(ui: &mut Ui, area: Rect, small: bool) {
    let label = if ui.st.cfg.modules.rexplorer { ui.st.cfg.modules.manager() } else { tr("File Explorer") };
    if small {
        icon(ui, area, g::WINDOW, label, action(Action::Window));
    } else {
        ui.button(area, Some(g::WINDOW), label, Kind::Normal, action(Action::Window));
    }
}

fn nav_button(ui: &mut Ui, area: Rect, forward: bool) {
    let (glyph, title) = if forward { (g::RIGHT, tr("Forward")) } else { (g::LEFT, tr("Back")) };
    if ui.st.files.can_go(forward) {
        icon(ui, area, glyph, title, action(Action::History(forward)));
    } else {
        ui.p.icon(glyph, area, 15., ui.c.faint.alpha(0.35));
    }
}

fn header(ui: &mut Ui, a: &mut Rect, expanded: bool) {
    let c = ui.c;
    let small = a.w < 480.;
    let mut nav = if expanded {
        a.cut_top(42.)
    } else {
        let mut head = a.cut_top(36.);
        icon(ui, head.cut_right(32.), g::CLOSE, tr("Close"), Act::Close);
        if can_expand(ui.ctx) {
            resize(ui, head.cut_right(32.), false);
        }
        icon(ui, head.cut_right(32.), g::SETTINGS, tr("Modules"), Act::Open(What::Settings(Page::Modules)));
        head.cut_right(6.);
        window_button(ui, head.cut_right(if small { 36. } else { 142. }), small);
        mark(ui.p, &c, head.cut_left(32.).center(26., 26.));
        head.cut_left(7.);
        ui.text(tr("Files"), head, 20., 600, c.text);
        if a.h < 214. && ui.st.files.selected.is_some() {
            a.cut_top(8.);
            a.cut_top(32.)
        } else {
            a.cut_top(13.);
            let shortcuts = a.cut_top(34.);
            if small {
                for (cell, (place, glyph)) in shortcuts.columns(4, 5.).into_iter().zip(PLACES.into_iter().zip(ICONS)) {
                    if place == ui.st.files.place {
                        ui.p.fill(cell, 11., c.track);
                    }
                    icon(ui, cell, glyph, &place.title(), action(Action::Visit(place)));
                }
            } else {
                let options: Vec<_> = PLACES.into_iter().map(|p| (p.title(), p == ui.st.files.place, action(Action::Visit(p)))).collect();
                ui.segments(shortcuts, &options);
            }
            a.cut_top(10.);
            a.cut_top(32.)
        }
    };
    if expanded {
        icon(ui, nav.cut_right(32.), g::CLOSE, tr("Close"), Act::Close);
        resize(ui, nav.cut_right(32.), true);
        nav.cut_right(7.);
        window_button(ui, nav.cut_right(142.), false);
        nav.cut_right(5.);
    }
    nav_button(ui, nav.cut_left(30.), false);
    nav_button(ui, nav.cut_left(30.), true);
    let d = &ui.st.files;
    if d.place != Place::Drives && !d.path.as_os_str().is_empty() {
        icon(ui, nav.cut_left(30.), g::UP, tr("Up one level"), action(Action::Up));
    }
    icon(ui, nav.cut_right(32.), g::RESTART, tr("Refresh"), action(Action::Refresh));
    let path = d.path.to_string_lossy();
    let title = d.place.title();
    let mut name = nav.inset(7., 0.);
    if expanded {
        if path.is_empty() {
            ui.text(&title, name, 18., 600, c.text);
        } else {
            ui.text(&title, name.cut_top(23.), 17., 600, c.text);
            ui.text(&path, name, 11.5, 400, c.dim);
        }
    } else {
        let shown = if path.is_empty() {
            title
        } else if ui.p.measure(&path, 12.5, 500) > name.w {
            format!("…\\{title}")
        } else {
            path.to_string()
        };
        ui.text(&shown, name, 12.5, 500, c.dim);
    }
    if !path.is_empty() {
        ui.spot(nav, tr("Copy the path"), 10., Act::Copy(path.to_string())).tip = Some(path.to_string());
    }
}

fn selection(ui: &mut Ui, area: Rect, path: &std::path::Path) {
    let c = ui.c;
    ui.p.fill(area, 14., c.card);
    let mut q = area.inset(8., 6.);
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    let full = path.to_string_lossy().to_string();
    let small = q.w < 480.;
    let primary = q.cut_right(if small { 38. } else { 100. });
    let open = ui.button(primary, Some(g::WINDOW), if small { "" } else { tr("Open") }, Kind::Primary, Act::Url(full.clone()));
    open.label = tr("Open").into();
    open.tip = Some(tr("Open").into());
    q.cut_right(5.);
    icon(ui, q.cut_right(33.), g::FOLDER, tr("Show in folder"), action(Action::Select(path.into())));
    icon(ui, q.cut_right(33.), g::COPY, tr("Copy the path"), Act::Copy(full));
    icon(ui, q.cut_left(30.), g::CLOSE, tr("Deselect file"), action(Action::Inspect(path.into())));
    q = q.inset(6., 0.);
    ui.text(&name, q, 13., 600, c.text);
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let d = &st.files;
    let expanded = wide(st, ui.ctx);
    let mut a = if expanded {
        let mut area = ui.p.area().inset(12., 12.);
        sidebar(ui, area.cut_left(198.));
        area.inset(18., 8.)
    } else {
        ui.p.area().inset(16., 16.)
    };
    let small = a.w < 480.;
    header(ui, &mut a, expanded);
    if d.place != Place::Drives {
        a.cut_top(if expanded { 10. } else { 6. });
        let mut tools = a.cut_top(38.);
        if d.path.parent().is_some() && st.cfg.modules.dust {
            let mode = tools.cut_right(if small { 44. } else { 126. });
            let title = if d.usage { tr("Back to files") } else { tr("Disk usage") };
            let glyph = if d.usage { g::BACK } else { g::DISK };
            let kind = if d.usage { Kind::Primary } else { Kind::Normal };
            let s = ui.button(mode, Some(glyph), if small { "" } else { title }, kind, action(Action::Usage));
            s.label = title.into();
            s.tip = Some(title.into());
            tools.cut_right(8.);
        }
        if d.usage {
            let text = d.listing.total.map_or_else(|| tr("Disk usage").to_string(), |v| format!("{} · {}", tr("Disk usage"), bytes(v)));
            ui.text(&text, tools.inset(5., 0.), 15., 600, c.text);
        } else {
            let hint = if st.cfg.modules.fd { tr("Search this folder and subfolders") } else { tr("Filter this folder") };
            ui.field(tools, Field::Filename, hint, Some(g::SEARCH), 13.5);
        }
    }
    a.cut_top(if expanded { 14. } else { 10. });
    if d.busy {
        ui.empty(a, if d.usage { g::DISK } else { g::FOLDER }, if d.usage { tr("Measuring folders…") } else { tr("Reading files…") }, "");
        return;
    }
    if let Some(err) = d.error {
        ui.empty(a, g::INFO, tr(err), tr("Open in a window or try again"));
        return;
    }
    let count = d.listing.rows.len();
    if count == 0 {
        ui.empty(a, g::SEARCH, if st.draft(Field::Filename).trim().is_empty() { tr("This folder is empty") } else { tr("Nothing found") }, "");
        return;
    }
    if let Some(file) = &d.selected {
        selection(ui, a.cut_bottom(46.), file);
        a.cut_bottom(5.);
    } else if a.h > ROW * 2. + 36. {
        let mut foot = a.cut_bottom(20.);
        a.cut_bottom(6.);
        let n = plural(count as u64, "item", "items", ["element", "elementy", "elementow"]);
        let text = if d.listing.limited { format!("{} {count}", tr("Showing first")) } else { n };
        ui.right(&text, foot.cut_right(114.), 11.5, 500, c.dim);
        let hint = if d.usage {
            tr("Largest first")
        } else if d.place == Place::Drives {
            tr("Local drives")
        } else {
            tr("Right-click for file actions")
        };
        ui.text(hint, foot.inset(5., 0.), 11.5, 400, c.dim);
    }
    ui.out.body = Some((a, count as f32 * ROW));
}

pub fn body(ui: &mut Ui) {
    let mut area = ui.p.area();
    let d = &ui.st.files;
    for row in &d.listing.rows {
        let cell = area.cut_top(ROW).inset(0., 1.);
        let mut text = cell.inset(8., 0.);
        let icon = text.cut_left(34.);
        text.cut_left(7.);
        let chevron = text.cut_right(22.);
        let count = text.cut_right(80.);
        let name = row.path.file_name().unwrap_or(row.path.as_os_str()).to_string_lossy();
        let act = row_action(row);
        let path = row.path.to_string_lossy();
        let s = ui.spot(cell, &path, 12., act);
        s.alt = Act::Open(What::Menu(Menu::File(path.to_string())));
        if !ui.p.sees(cell) {
            continue;
        }
        let c = ui.c;
        if d.selected.as_ref() == Some(&row.path) {
            ui.p.fill(cell, 12., c.accent.alpha(0.14));
        }
        let (glyph, ink) = if d.place == Place::Drives {
            (g::DISK, c.accent)
        } else if row.directory {
            (g::FOLDER, c.accent)
        } else {
            match row.path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
                "jpg" | "png" | "webp" | "jpeg" | "bmp" | "gif" => (g::PICTURE, c.text),
                "mp4" | "avi" | "mkv" | "mp3" | "flac" => (g::PLAY, c.text),
                "rs" | "toml" | "html" | "js" | "json" | "css" | "py" => (g::CODE, c.text),
                _ => (g::FILE, c.dim),
            }
        };
        let plate = icon.center(32., 32.);
        ui.p.fill(plate, 10., ink.alpha(if row.directory { 0.14 } else { 0.08 }));
        ui.p.icon(glyph, plate, 16., ink);
        ui.p.icon(if row.directory { g::RIGHT } else { g::WINDOW }, chevron, 11., c.faint);
        if let Some(v) = row.bytes {
            ui.right(&bytes(v), count.inset(4., 0.), 12., 500, c.dim);
        }
        if let Some(total) = d.listing.total {
            let line = rect(text.x, text.bottom() - 8., text.w, 3.);
            let share = row.bytes.unwrap_or(0) as f32 / total.max(1) as f32;
            ui.p.fill(line, 1.5, c.track);
            if share > 0. && line.w >= 1. {
                ui.p.fill(rect(line.x, line.y, (line.w * share).clamp(1., line.w), line.h), 1.5, c.accent);
            }
            text.cut_bottom(10.);
        } else if !ui.st.draft(Field::Filename).trim().is_empty() {
            let folder = row.path.parent().unwrap_or(&d.path);
            let short = folder.strip_prefix(&d.path).ok().filter(|v| !v.as_os_str().is_empty()).unwrap_or(folder);
            ui.text(&short.to_string_lossy(), text.cut_bottom(19.), 11.5, 400, c.dim);
            text.cut_top(3.);
        }
        ui.text(&name, text, 13.5, 500, c.text);
    }
}

pub fn row_action(row: &Row) -> Act {
    if row.directory {
        action(Action::Visit(Place::Folder(row.path.clone())))
    } else {
        action(Action::Inspect(row.path.clone()))
    }
}
