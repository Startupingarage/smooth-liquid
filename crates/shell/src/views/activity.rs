// Smooth Liquid. Added by Startupingarage on 2026-12-29.
//! Live modules below the Home list. The separate calendar belongs to the clock.
use super::bar::speed;
use crate::{state::*, ui::*};
use smooth_core::{config::Island, i18n::tr, rect, Rect};
use smooth_platform::{activity::Download, rtop::Volume, steam_activity::Stage};

const GAP: f32 = 6.;
const ROW: f32 = 56.;

#[derive(Default)]
pub(super) struct Grid {
    cols: usize,
    count: usize,
    step: f32,
}

impl Grid {
    pub fn fit(count: usize, room: f32) -> Self {
        if count == 0 {
            return Self::default();
        }
        let cols = if room >= (ROW + GAP) * count as f32 { 1 } else { 2.min(count) };
        let rows = count.div_ceil(cols);
        let step = (room / rows as f32).clamp(34., ROW + GAP);
        Self { cols, count, step }
    }
    pub fn height(&self) -> f32 {
        if self.count == 0 {
            return 0.;
        }
        (self.count.div_ceil(self.cols) as f32 * self.step) - GAP
    }
    fn slot(&self, a: Rect, n: usize) -> Rect {
        let span = (a.w + GAP) / self.cols as f32;
        let width = if n + 1 == self.count && n % self.cols == 0 { a.w } else { span - GAP };
        rect(a.x + (n % self.cols) as f32 * span, a.y + (n / self.cols) as f32 * self.step, width, self.step - GAP)
    }
}

pub(super) fn detail(v: &Volume) -> String {
    let metric = |x: Option<u64>, scale: f64| {
        x.map(|n| {
            let v = format!("{:.2}", n as f64 / scale);
            if smooth_core::i18n::russian() || smooth_core::i18n::polish() {
                v.replace('.', ",")
            } else {
                v
            }
        })
        .unwrap_or_else(|| "—".into())
    };
    format!("{} {} · {} {}", metric(v.latency_us, 1000.), tr("ms"), tr("Queue"), metric(v.queue_hundredths, 100.))
}

pub(super) fn rates(v: &Volume) -> String {
    format!("{} {}    {} {}", tr("Read"), speed(v.read as f64), tr("Write"), speed(v.write as f64))
}

struct Tile {
    title: &'static str,
    glyph: char,
    text: String,
    value: String,
    warning: bool,
    action: Act,
}
impl Tile {
    fn new(title: &'static str, glyph: char, action: Act) -> Self {
        Self { title, glyph, text: tr("Checking…").into(), value: String::new(), warning: false, action }
    }

    fn draw(self, ui: &mut Ui, r: Rect) {
        let c = ui.c;
        let compact = r.w < 294.;
        let single = r.h < 44.;
        let tone = if self.warning { c.warn } else { c.accent };
        ui.card(r);
        let mut line = r.inset(if compact { 9. } else { 12. }, 0.);
        let side = if single {
            22.
        } else if compact {
            28.
        } else {
            34.
        };
        let icon = line.cut_left(side).center(side, side);
        ui.p.fill(icon, (side * 0.32).min(11.), tone.alpha(0.13));
        ui.p.icon(self.glyph, icon, if single { 12. } else { 16. }, tone);
        line.cut_left(if compact { 8. } else { 11. });
        if !compact {
            ui.p.icon(g::RIGHT, line.cut_right(13.), 10., c.faint);
            line.cut_right(7.);
        }
        let mut title = if single { line } else { rect(line.x, line.cy() - 20., line.w, 20.) };
        let badge = ui.p.measure(&self.value, 11.5, 600) + 14.;
        if !self.value.is_empty() && title.w > badge + ui.p.measure(self.title, 13., 600) + 12. {
            let b = title.cut_right(badge).center(badge, 19.);
            ui.p.fill(b, 9.5, tone.alpha(0.12));
            ui.center(&self.value, b, 11.5, 600, if self.warning && c.dark { c.warn } else { c.text });
            title.cut_right(5.);
        }
        ui.text(self.title, title, 13., 600, c.text);
        if !single {
            ui.text(&self.text, rect(line.x, line.cy() + 1., line.w, 19.), 11.8, 400, c.dim);
        }
        let info = if self.value.is_empty() { self.text } else { format!("{} · {}", self.text, self.value) };
        let spot = ui.spot(r, self.title, 16., self.action);
        spot.detail = info.clone();
        spot.alt = Act::Open(What::Settings(Page::Modules));
        if compact || single {
            spot.tip = Some(info);
        }
    }
}

pub(super) fn draw(ui: &mut Ui, a: Rect, grid: &Grid) {
    let st = ui.st;
    let flags = &st.cfg.modules.activity;
    let data = &st.activity;
    let mut index = 0;
    let mut place = |tile: Tile| {
        tile.draw(ui, grid.slot(a, index));
        index += 1;
    };
    if flags.rtop {
        let mut tile = Tile::new(tr("Disk activity"), g::DISK, Act::Open(What::Widget(Island::Disk)));
        if let Some(v) = data.disks.as_ref().and_then(|d| d.busiest()) {
            tile.value = format!("{}:  {}", v.letter, detail(v));
            tile.text = rates(v);
        } else if data.disk_error {
            tile.text = tr("Disk counters unavailable").into();
        }
        place(tile);
    }
    if flags.steamlocate {
        let mut tile = Tile::new("Steam", g::PLAY, Act::Open(What::Settings(Page::Modules)));
        if let Some(s) = &data.steam {
            tile.action = Act::Url("steam://open/downloads".into());
            tile.text = if let Some((name, phase)) = &s.update {
                let action = match phase {
                    Stage::Download => tr("Downloading"),
                    Stage::Verify => tr("Verifying"),
                    Stage::Prepare => tr("Preparing files"),
                    Stage::Install => tr("Installing"),
                };
                format!("{action} · {name}")
            } else {
                tr("{} libraries · {} apps").replacen("{}", &s.libraries.to_string(), 1).replacen("{}", &s.apps.to_string(), 1)
            };
            if let Some(d) = &s.storage {
                let path = if d.redirected() { format!("{}: → {}:", d.library, d.target) } else { format!("{}:", d.target) };
                tile.value = format!("{path}  {} {}", bytes(d.free), tr("free"));
                tile.warning = d.low();
            }
        } else if data.steam_checked {
            tile.text = tr("Steam library not found").into();
        }
        place(tile);
    }
    if flags.notify {
        let mut tile = Tile::new(tr("Downloads"), g::DOWNLOAD, Act::Files(crate::files::Action::Downloads));
        tile.text = match &data.downloads {
            Download::Waiting => tr("Watching for changes").into(),
            Download::Unavailable => tr("Folder unavailable").into(),
            Download::Removed => tr("File removed").into(),
            Download::Changed(name) => name.clone(),
        };
        place(tile);
    }
    if flags.background_io {
        let mut tile = Tile::new(tr("Background tasks"), g::LEAF, Act::Open(What::Settings(Page::Modules)));
        tile.text = match data.background {
            Some(true) => tr("Lower priority for Liquid scans"),
            Some(false) => tr("Priority change unavailable"),
            None => tr("Checking…"),
        }
        .into();
        place(tile);
    }
    debug_assert_eq!(index, grid.count);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enabled_tiles_fill_the_grid_without_overlap() {
        for n in 0..=4 {
            for available in [68., 95., 124., 200., 300.] {
                let grid = Grid::fit(n, available);
                assert!(grid.height() <= available);
                let a = rect(18., 18., 420., grid.height());
                for i in 0..n {
                    let r = grid.slot(a, i);
                    assert!(r.x >= a.x && r.right() <= a.right() && r.bottom() <= a.bottom() + 0.01 && r.h >= 28.);
                    for j in 0..i {
                        let s = grid.slot(a, j);
                        assert!(r.x >= s.right() + GAP || r.y >= s.bottom() + GAP - 0.01);
                    }
                }
            }
        }
        assert_eq!(Grid::fit(0, 200.).height(), 0.);
    }
}
