// Smooth Liquid. Modified by Startupingarage on 2026-12-28. See CHANGES.md.
//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const TILE: f32 = 50.0;
const HEADING: f32 = 44.0;
const RECENT: f32 = 42.0;
const SECTION: f32 = 34.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> &[String] {
    st.cfg.bar.start_pins.as_deref().unwrap_or_else(|| st.pins())
}
/// Keep the catalogue out of the paint and hit-test paths until requested.
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
pub fn expanded(st: &State) -> bool {
    st.start_all && !listed(st).is_empty()
}

fn columns(width: f32, all: bool) -> usize {
    if width < 360.0 {
        1
    } else if all || width < 540.0 {
        2
    } else {
        3
    }
}

fn overview_height(st: &State, width: f32) -> f32 {
    let rows = pinned(st).len().div_ceil(columns(width, false)).max(1);
    let recent_rows = recent(st).div_ceil(columns(width, true));
    rows as f32 * TILE + if recent_rows > 0 { SECTION + recent_rows as f32 * RECENT } else { 0.0 }
}

fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    // Reserve the same viewport for both sections so that the disclosure
    // stays under the pointer. The list alone scrolls, even at high DPI.
    let width = 664.0f32.min(ctx.w - 24.0);
    let list = overview_height(st, width - 2.0 * PAD).min(8.0 * TILE);
    // Round up the shared viewport so Recent's shorter rows don't leave
    // half a row of apps visible on first opening the catalogue.
    let list = if listed(st).is_empty() { list } else { (list / TILE).ceil().max(3.0) * TILE };
    (width, (PAD + 48.0 + 8.0 + HEADING + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    if searching(st) {
        a.cut_top(12.0);
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    a.cut_top(8.0);
    let mut head = a.cut_top(HEADING).inset(2.0, 5.0);
    let all = expanded(st);
    let labels = (tr("Pinned"), tr("All apps"));
    let (title, action) = if all { (labels.1, labels.0) } else { labels };
    if !listed(st).is_empty() {
        let w = ui.p.measure(labels.0, 12.5, 600).max(ui.p.measure(labels.1, 12.5, 600)) + 48.0;
        let mut b = head.cut_right(w.min(head.w * 0.6));
        ui.p.fill(b, 13.0, c.track);
        ui.spot(b, action, 13.0, Act::ToggleAllApps).role = Role::Toggle(all);
        b.cut_right(10.0);
        ui.p.icon(if all { g::UP } else { g::DOWN }, b.cut_right(18.0), 11.0, c.dim);
        b.cut_left(6.0);
        ui.center(action, b, 12.5, 600, c.text);
    }
    head.cut_left(4.0);
    let count = if all { listed(st).len() } else { pinned(st).len() };
    let title_w = ui.p.measure(title, 14.0, 600) + 10.0;
    ui.text(title, head.cut_left(title_w), 14.0, 600, c.text);
    if head.w > 40.0 {
        ui.text(&count.to_string(), head, 12.0, 400, c.dim);
    }
    let list = if all { listed(st).len().div_ceil(columns(a.w, true)) as f32 * TILE } else { overview_height(st, a.w) };
    ui.out.body = Some((a, list));

    let me = foot.cut_left((foot.w - 128.0).clamp(0.0, 260.0));
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str, name: &str, pinned: bool) {
    let q = r.inset(3.0, 3.0);
    let spot = ui.spot(q, name, 12.0, Act::Launch(id.into()));
    spot.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    if !ui.p.sees(q) {
        return;
    }
    if pinned {
        ui.p.fill(q, 12.0, ui.c.card);
    }
    let mut content = q.inset(10.0, 0.0);
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), content.cut_left(26.0).center(26.0, 26.0));
    content.cut_left(10.0);
    if ui.p.measure(name, 13.0, 400) > content.w {
        ui.out.spots.last_mut().unwrap().tip = Some(name.into());
    }
    ui.text(name, content, 13.0, 400, ui.c.text);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if searching(st) {
        return result_rows(ui, a);
    }
    let cols = columns(a.w, expanded(st));
    if expanded(st) {
        for row in listed(st).chunks(cols) {
            for (app, r) in row.iter().zip(a.cut_top(TILE).columns(cols, 0.0)) {
                tile(ui, r, &app.id, &app.name, false);
            }
        }
        return;
    }
    let pins = pinned(st);
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for row in pins.chunks(cols) {
        for (id, r) in row.iter().zip(a.cut_top(TILE).columns(cols, 0.0)) {
            tile(ui, r, id, &st.app_name(id), true);
        }
    }
    if recent(st) > 0 {
        let cols = columns(a.w, true);
        ui.text(tr("Recent"), a.cut_top(SECTION).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(cols) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(RECENT).columns(cols, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(26.0).center(24.0, 24.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = if a.h >= ROW * 3.0 + 32.0 { a.cut_bottom(20.0) } else { Rect::default() };
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let hint = ui.p.measure(what, 11.5, 400) + 18.0;
        if foot.w < w + hint + 7.0 {
            break;
        }
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        ui.text(what, foot.cut_left(hint), 11.5, 400, c.faint);
    }
    if foot.h > 0.0 {
        a.cut_bottom(12.0);
    }
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    let side = if a.w >= 510.0 && a.h >= CARD {
        let side = a.cut_right(a.w * 0.4);
        a.cut_right(14.0);
        Some(side)
    } else {
        None
    };
    let total = st.results.len().min(ROWS) as f32 * ROW;
    if total > a.h {
        ui.out.body = Some((a, total));
    } else {
        result_rows(ui, a);
    }
    let Some(mut side) = side else { return };
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}

fn result_rows(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for (i, h) in st.results.iter().take(ROWS).enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
}
