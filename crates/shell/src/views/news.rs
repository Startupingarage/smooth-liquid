// Smooth Liquid. Modified by Startupingarage on 2026-12-30. See CHANGES.md.
//! Small local illustrations for the installed build and plain-text release notes.
//! No external files, new timers or additional release requests.
use crate::state::{Act, Page, State, What};
use crate::ui::{g, Ui};
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::tr;
use smooth_core::release::{Note, Version};
use smooth_core::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Color,
    Window,
    Landscape,
    Folder,
    Meter,
    Dock,
    Release,
}
#[derive(Clone, Copy)]
pub enum Action {
    Previous,
    Next,
    Dismiss,
}
pub const HEIGHT: f32 = 80.;
const COUNT: usize = 2;

fn local(i: usize) -> (Art, &'static str, Page) {
    match i % COUNT {
        0 => (Art::Dock, tr("Liquid can stay open after the terminal closes"), Page::Bar),
        _ => (Art::Window, tr("Windows keeps its taskbar if protection is unavailable"), Page::General),
    }
}
pub fn art(text: &str) -> Art {
    let t = text.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| t.contains(*w));
    if any(&["заголов", "title bar", "page title", "pasek tytu"]) {
        Art::Window
    } else if any(&["rustyfiles", "папк", "проводник", "folder", "file manager"]) {
        Art::Folder
    } else if any(&["обои", "обоев", "обоя", "wallpaper", "tapet"]) {
        Art::Landscape
    } else if any(&["палитр", "цвет", "color", "colour", "accent", "rgb", "kolor"]) {
        Art::Color
    } else if any(&["процесс", "температур", "cpu", "memory", "process"]) {
        Art::Meter
    } else if any(&["значк", "индикатор", "панел", "dock", "icon", "pasek", "toolbar"]) {
        Art::Dock
    } else if any(&["окн", "окош", "settings", "window", "ustawienia"]) {
        Art::Window
    } else {
        Art::Release
    }
}

pub fn paint(ui: &mut Ui, r: Rect, art: Art) {
    let u = r.w.min(r.h) / 48.;
    let box_at = |x: f32, y: f32, w: f32, h: f32| rect(r.cx() + (x - 24.) * u, r.cy() + (y - 24.) * u, w * u, h * u);
    let dot = |x: f32, y: f32| box_at(x, y, 0., 0.);
    let p = &ui.p;
    let (a, b) = match art {
        Art::Color => (0x33394c, 0x1d1b32),
        Art::Window => (0x567fc0, 0x242c56),
        Art::Landscape => (0x7d92ff, 0xeb9279),
        Art::Folder => (0x286a65, 0x132d36),
        Art::Dock => (0x563e86, 0x281f48),
        Art::Meter => (0x2d5a58, 0x16292e),
        Art::Release => (0x4089b5, 0x2c3257),
    };
    p.fill_gradient(box_at(0., 0., 48., 48.), 12. * u, &[(0., rgb(a)), (1., rgb(b))], false);
    let ink = Color::WHITE;
    match art {
        Art::Color => {
            for i in 0..18 {
                let t = i as f32 * std::f32::consts::TAU / 18.;
                let d = dot(24. + t.cos() * 12., 24. + t.sin() * 12.);
                p.circle(d.x, d.y, 4.6 * u, Color::from_hsl(t.to_degrees(), 0.85, 0.64));
            }
            p.circle(r.cx(), r.cy(), 5.3 * u, ui.c.accent);
            p.fill_gradient(box_at(9., 37., 30., 5.), 2.5 * u, &[(0., rgb(0x121321)), (1., ui.c.accent)], true);
            let d = dot(29., 39.5);
            p.circle(d.x, d.y, 3.5 * u, ink);
            p.circle(d.x, d.y, 2. * u, ui.c.accent);
        }
        Art::Window => {
            let accent = rgb(0x82f1ce);
            p.fill(box_at(5., 9., 38., 30.), 6. * u, rgb(0x14203c));
            p.fill(box_at(8., 12., 9., 24.), 3. * u, ink.alpha(0.10));
            p.fill(box_at(10., 15., 5., 2.), u, accent);
            p.fill(box_at(10., 20., 5., 2.), u, ink.alpha(0.42));
            p.fill(box_at(20., 15., 7., 2.), u, ink.alpha(0.88));
            for x in [30., 34., 38.] {
                let d = dot(x, 16.);
                p.circle(d.x, d.y, 1.35 * u, if x == 38. { accent } else { ink.alpha(0.72) });
            }
            p.fill(box_at(20., 21., 19., 6.), 2. * u, ink.alpha(0.14));
            p.fill(box_at(20., 29., 19., 5.), 2. * u, ink.alpha(0.14));
            p.fill(box_at(32., 23., 5., 2.), u, accent);
        }
        Art::Landscape => {
            let d = dot(32., 14.);
            p.circle(d.x, d.y, 5. * u, rgb(0xffe6bc));
            let d = dot(18., 26.);
            p.circle(d.x, d.y, 9. * u, rgb(0x534483));
            let d = dot(32., 29.);
            p.circle(d.x, d.y, 7. * u, rgb(0x373660));
            p.fill(box_at(6., 26., 36., 13.), 5. * u, rgb(0x2a3057));
            p.fill(box_at(9., 29., 18., 2.), u, rgb(0x75b9cd));
            p.fill(box_at(15., 33., 21., 2.), u, rgb(0x6786b6));
        }
        Art::Folder => {
            p.fill(box_at(7., 11., 16., 11.), 3. * u, rgb(0x65efad));
            p.fill(box_at(7., 15., 34., 22.), 4. * u, rgb(0x41b882));
            p.fill(box_at(10., 17., 28., 13.), 2. * u, ink);
            p.fill_gradient(box_at(7., 20., 34., 17.), 4. * u, &[(0., rgb(0x90f5b5)), (1., rgb(0x54d696))], false);
        }
        Art::Meter => {
            for (i, h) in [10., 17., 12., 22., 26., 16.].into_iter().enumerate() {
                p.fill(box_at(8. + i as f32 * 5.7, 36. - h, 3.8, h), 1.9 * u, if i == 4 { rgb(0xffce73) } else { rgb(0x63e5ab) });
            }
        }
        Art::Dock => {
            p.fill(box_at(3., 16., 42., 16.), 7. * u, rgb(0x1a1832));
            for (i, k) in [0x72e29a, 0x7ebfff, 0xf5c765, 0xe68897].into_iter().enumerate() {
                p.fill(box_at(7. + i as f32 * 9., 20., 7., 7.), 2. * u, rgb(k));
            }
            p.fill(box_at(17., 29., 5., 1.), 0.5 * u, ink);
        }
        Art::Release => p.icon(g::DOWNLOAD, box_at(9., 9., 30., 30.), 21. * u, ink),
    }
}
fn remote(st: &State) -> impl Iterator<Item = &str> {
    st.update
        .newer()
        .into_iter()
        .flat_map(|r| &r.notes)
        .filter_map(|n| match n {
            Note::Item(t) if !t.is_empty() => Some(t.as_str()),
            _ => None,
        })
        .take(24)
}
pub fn total(st: &State) -> usize {
    if st.update.newer().is_some() {
        remote(st).count().max(1)
    } else {
        COUNT
    }
}
pub fn version(st: &State) -> Version {
    st.update.newer().map_or_else(Version::own, |r| r.version)
}
pub fn visible(st: &State) -> bool {
    st.cfg.general.dismissed_news != version(st).to_string()
}
pub fn hero(st: &State) -> Art {
    if st.update.newer().is_some() {
        remote(st).next().map(art).unwrap_or(Art::Release)
    } else {
        local(st.update.story).0
    }
}
/// A single card, never a timer-driven carousel. On a small screen the tray can
/// still open the same cards from Settings > Updates.
pub fn card(ui: &mut Ui, area: Rect, home: bool) {
    let (st, c) = (ui.st, ui.c);
    let n = total(st);
    let i = st.update.story % n;
    let (art, title, open) = if st.update.newer().is_some() {
        let t = remote(st).nth(i).unwrap_or_else(|| tr("See what is new"));
        (self::art(t), t, What::Update)
    } else {
        let (art, title, page) = local(i);
        (art, title, What::Settings(page))
    };
    ui.card(area);
    let mut r = area.inset(10., 7.);
    let right = r.cut_right(if home { 64. } else { 62. });
    let nav = rect(right.x, right.bottom() - 29., right.w, 28.);
    ui.icon_button(rect(nav.x, nav.y, 29., nav.h), g::LEFT, tr("Previous"), Act::News(Action::Previous));
    ui.icon_button(rect(nav.right() - 29., nav.y, 29., nav.h), g::RIGHT, tr("Next"), Act::News(Action::Next));
    if home {
        ui.icon_button(rect(right.right() - 29., right.y, 29., 26.), g::CLOSE, tr("Dismiss"), Act::News(Action::Dismiss));
    }
    let spot = ui.spot(r, title, 10., Act::Open(open));
    spot.tip = Some(title.to_owned());
    let d = if r.w < 195. { 36. } else { 48. };
    let icon = r.cut_left(d).center(d, d);
    paint(ui, icon, art);
    r.cut_left(10.);
    let mut top = r.cut_top(18.);
    let label = if st.update.newer().is_some() { tr("Update") } else { tr("What's new") };
    ui.right(&format!("{} / {}", i + 1, n), top.cut_right(43.), 11., 500, c.dim);
    ui.text(&format!("{}  {}", label, version(st)), top, 11.5, 600, c.accent);
    r.cut_top(2.);
    ui.p.clip(r);
    ui.para(title, r, 13., c.text);
    ui.p.unclip();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_remote_art_or_past_news() {
        assert_eq!(art("Кнопки в заголовке окна"), Art::Window);
        assert_eq!(art("Цвет панели"), Art::Color);
        assert_eq!(art("RustyFiles — цвет"), Art::Folder);
        assert_eq!(art("https://example.org/1.png"), Art::Release);
        for i in 0..COUNT {
            assert!(!local(i).1.is_empty());
            assert_ne!(local(i).0, local(i + 1).0);
        }
    }
}
