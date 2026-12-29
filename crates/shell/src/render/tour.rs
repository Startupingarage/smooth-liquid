// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Offline feature tour. Only the test target links this renderer. All data
//! comes from demo(), supplied backgrounds and the isolated manager fixture.
//! The real shaders receive a synthetic backdrop, never the owner's desktop.
use super::*;
use smooth_compose::Shape;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const W: u32 = 1920;
const H: u32 = 1080;
const CTX: Ctx = Ctx { apps: 8, monitor: 1, w: 1440., h: 960. };
const MINT: Color = rgb(0x66f5ae);
const PAPER: Color = rgb(0xf8fcff);
const DURATION: u32 = 32;

fn unit(t: f32) -> f32 {
    t.clamp(0., 1.)
}

fn ease(t: f32, points: [f32; 4]) -> f32 {
    if t <= 0. || t >= 1. {
        return unit(t);
    }
    let point = |v: f32, a: f32, b: f32| 3. * v * (1. - v) * ((1. - v) * a + v * b) + v.powi(3);
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..15 {
        let v = (lo + hi) / 2.;
        if point(v, points[0], points[2]) < t {
            lo = v;
        } else {
            hi = v;
        }
    }
    point((lo + hi) / 2., points[1], points[3])
}

fn appear(t: f32) -> f32 {
    ease(t / 0.27, [0.23, 1., 0.32, 1.])
}
fn travel(t: f32) -> f32 {
    ease(t, [0.77, 0., 0.175, 1.])
}

fn focus(p: &Painter, t: f32, x: f32, y: f32, c: Color) {
    if !(-0.45..0.55).contains(&t) {
        return;
    }
    let a = appear(t + 0.45) * (1. - unit((t - 0.18) / 0.37));
    let r = 18. - 6. * appear(t + 0.16) + 22. * appear(t);
    p.circle(x, y, r, c.alpha(0.18 * a));
    p.stroke(rect(x - r, y - r, 2. * r, 2. * r), r, 3., c.alpha(0.94 * a));
    p.circle(x, y, 5., PAPER.alpha(a));
}

fn copy_at(p: &mut Painter, s: &State, x: f32, y: f32, lines: &[(&str, f32, u16, Color)], t: f32) {
    let ui = Ui::new(p, s, CTX);
    let mut at = y;
    for (i, &(text, size, weight, color)) in lines.iter().enumerate() {
        let a = appear(t - i as f32 * 0.06);
        ui.text(text, rect(x, at + (1. - a) * 20., 1020., size * 1.35), size, weight, color.alpha(color.a * a));
        at += size * 1.15;
    }
}

fn artwork(name: &str) -> Rc<Bitmap> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../artwork").join(format!("{name}.png"));
    let p = os::image::load(path.to_str().unwrap(), W).unwrap();
    Bitmap::new(p.w, p.h, p.bgra)
}

fn scene(dark: bool, accent: Color, cover: &Rc<Bitmap>) -> State {
    let mut s = demo(dark, None, Some(accent));
    s.cfg.look.tint = 0.32;
    s.pal = Palette::new(dark, accent, s.cfg.look.tint).for_widgets();
    s.cfg.bar.order = Config::default().bar.order;
    s.cfg.bar.files_button = true;
    s.cfg.general.name = "Ада".into();
    s.user = s.cfg.general.name.clone();
    s.code = None;
    s.tab = Tab::Todo;
    s.events.truncate(1);
    s.own.clear();
    s.accounts.clear();
    s.tasks.retain(|t| t.id != "Notes" && t.id != "MSEdge" && t.id != "Microsoft.Windows.Explorer");
    for (item, title) in s.todos.iter_mut().zip(["Собрать прототип", "Полить растения", "Купить билеты на поезд"]) {
        item.text = title.into();
    }
    s.events[0].title = "Обсуждение макетов".into();
    s.events[0].place = "Переговорная".into();
    s.sound.devices[0].name = "Наушники".into();
    s.net.devices[0].name = "Наушники".into();
    if let Some((_, art, tint)) = &mut s.cover {
        *art = cover.clone();
        *tint = Some(rgb(0xff726e));
    }
    s
}

struct Pane {
    what: What,
    bounds: Rect,
    scale: f32,
}

impl Pane {
    fn new(g: &Gfx, s: &State, what: What, x: f32, y: f32, scale: f32) -> Self {
        let (w, h) = views::size(s, &g.shared, CTX, &what);
        Self { what, bounds: rect((x - w * scale / 2.).round(), (y - h * scale / 2.).round(), (w * scale).round(), (h * scale).round()), scale }
    }
    fn shape(&self) -> (Shape, bool) {
        let radius = views::radius(&self.what, self.bounds.h / self.scale) * self.scale;
        (Shape { rect: self.bounds, radius }, matches!(self.what, What::Island(_)))
    }

    fn image(&self, g: &Gfx, s: &State, lens: &Bitmap, time: f32) -> (Rc<Bitmap>, Out) {
        let (w, h) = (self.bounds.w as u32, self.bounds.h as u32);
        let mut out = Out::default();
        for pass in 0..2 {
            let frame = g
                .offscreen(w, h, self.scale, |p| {
                    let r = p.area();
                    p.image(lens, r, views::radius(&self.what, r.h), 1.);
                    out = view_at(p, s, CTX, &self.what, r, Some(time));
                })
                .unwrap();
            let keys: Vec<_> = s.wanted.borrow_mut().drain().collect();
            if keys.is_empty() || pass > 0 {
                return (Bitmap::new(w, h, frame), out);
            }
            for key in keys {
                let icon = crate::icons::load(&key).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                s.icons.borrow_mut().insert(key, icon);
            }
        }
        unreachable!()
    }
}

fn surface(g: &Gfx, paper: &Bitmap, panes: &[Pane], s: &State) -> Vec<Rc<Bitmap>> {
    let shapes: Vec<_> = panes.iter().map(Pane::shape).collect();
    smooth_compose::live::preview(g, paper, &shapes, panes[0].scale, s.cfg.look.tint, s.pal.dark).unwrap()
}

fn composite(p: &Painter, pane: &Pane, image: &Bitmap, a: f32) {
    let r = pane.bounds;
    let k = 0.95 + 0.05 * a;
    let r = r.center(r.w * k, r.h * k).offset(0., r.h * 0.045 * (1. - a));
    let radius = pane.shape().0.radius * k;
    for i in 1..=12 {
        let d = i as f32;
        p.fill(r.inset(-d, -d).offset(0., d), radius + d, Color::BLACK.alpha(0.016 * a));
    }
    p.image(image, r, radius, a);
}

fn background(g: &Gfx, wall: &Bitmap, darkness: f32, zoom: f32, dim_left: bool) -> Rc<Bitmap> {
    let bg = g
        .offscreen(W, H, 1., |p| {
            let area = p.area();
            p.image(wall, area.center(area.w * zoom, area.h * zoom), 0., 1.);
            if dim_left {
                p.fill_gradient(area, 0., &[(0., rgb(0x060b1e).alpha(darkness)), (0.78, rgb(0x050b17).alpha(0.03))], true);
            } else {
                p.fill(area, 0., rgb(0x010914).alpha(darkness));
            }
        })
        .unwrap();
    Bitmap::new(W, H, bg)
}

fn paint(g: &Gfx, paper: &Bitmap, draw: impl FnOnce(&mut Painter)) -> Vec<u8> {
    g.offscreen(W, H, 1., |p| {
        p.image(paper, p.area(), 0., 1.);
        draw(p);
    })
    .unwrap()
}

// Camera and pointer are in movie pixels. UI hit rectangles are always read
// from the actual layout, in DIPs, before the camera move.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn motion_rect(a: Rect, b: Rect, t: f32) -> Rect {
    rect(lerp(a.x, b.x, t), lerp(a.y, b.y, t), lerp(a.w, b.w, t), lerp(a.h, b.h, t))
}

// Crisp white pointer with a short, expanding ring at the point of contact.
fn pointer(p: &Painter, x: f32, y: f32, alpha: f32, press: f32) {
    if alpha <= 0. {
        return;
    }
    let k = 1. - 0.16 * unit(1. - press.abs() / 0.14);
    if (0.0..0.38).contains(&press) {
        let v = appear(press);
        let r = 11. + v * 29.;
        p.stroke(rect(x - r, y - r, 2. * r, 2. * r), r, 4., MINT.alpha(alpha * (1. - unit(press / 0.38))));
    }
    thread_local! {
        static ARROW:Rc<Bitmap>={
            // A supersampled vector with one white contour around the arrow.
            let points=[(4.,4.),(34.,24.),(20.,26.),(12.,38.)];
            let mut px=Vec::with_capacity(120*132*4);
            for j in 0..132 {
                for i in 0..120 {
                    let x=(i as f32+0.5)/3.;
                    let y=(j as f32+0.5)/3.;
                    let mut inside=false;
                    let mut distance=f32::MAX;
                    for k in 0..4 {
                        let (ax,ay)=points[k];
                        let (bx,by)=points[(k+1)%4];
                        let (dx,dy)=(bx-ax,by-ay);
                        let q=unit(((x-ax)*dx+(y-ay)*dy)/(dx*dx+dy*dy));
                        distance=distance.min((x-ax-q*dx).hypot(y-ay-q*dy));
                        if (ay>y)!=(by>y) && x<ax+(y-ay)*dx/dy {inside=!inside;}
                    }
                    px.extend_from_slice(if distance<1.85 {&[255,255,255,255]} else if inside {&[42,24,10,255]} else if distance<3. {&[9,4,0,85]} else {&[0,0,0,0]});
                }
            }
            Bitmap::new(120,132,px)
        };
    }
    ARROW.with(|pic| p.image(pic, rect(x - 4. * k, y - 4. * k, 40. * k, 44. * k), 0., alpha));
}

// The four cells assemble in reading order. Their final sizes and colors
// match welcome::mark. This lives in the offline test renderer only.
fn assemble(p: &Painter, s: &State, b: Rect, t: f32, alpha: f32) {
    let u = b.w * 0.46;
    let c = &s.pal;
    let pale = c.accent.mix(c.text, 0.55);
    for (i, col) in [c.accent, pale, pale, c.accent].into_iter().enumerate() {
        let a = appear(t - i as f32 * 0.055);
        let (x, y) = ((i % 2) as f32, (i / 2) as f32);
        let tile = rect(b.x + x * (b.w - u), b.y + y * (b.w - u), u, u).offset((x - 0.5) * 55. * (1. - a), (y - 0.5) * 55. * (1. - a));
        let k = 0.93 + 0.07 * a;
        p.fill(tile.center(u * k, u * k), u * 0.38, col.alpha(alpha * a));
    }
}

// One uninterrupted move from an overview of the bar into the live capsule.
fn opening(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    let dive = travel((t - 1.42) / 0.96);
    let arrive = travel((t - 4.91) / 0.96);
    let pos = lerp(960., 1358., arrive);
    let y = lerp(636., 154., arrive);
    let backdrop = background(g, wall, 0.26 + arrive * 0.15, 1. + dive * 0.14 + 0.025 * t, false);
    s.events.clear();
    s.stats.cpu = 0.22 + 0.043 * (t * 2.7).cos();
    s.stats.mem_used = 12 << 30;
    let mode = if t < 2.89 {
        "pill-music"
    } else if t < 3.96 {
        "pill-volume"
    } else if t < 5.13 {
        "pill-timer"
    } else {
        "pill-idle"
    };
    let w = pick(s, mode).unwrap().remove(0);
    if let Some(ref mut timer) = s.timer {
        timer.ends = Instant::now() + Duration::from_secs_f32(1440. - (t - 3.96));
    }
    s.sound.volume = 0.19 + 0.61 * travel((t - 2.94) / 0.88);
    s.sound.muted = false;
    if let Some(ref mut track) = s.track {
        track.title = "Liquid".into();
        track.artist = "Студия".into();
    }
    let islands = [Island::Pill, Island::Apps, Island::Memory, Island::Cpu, Island::Status];
    let span = islands.iter().map(|&i| views::size(s, &g.shared, CTX, &What::Island(i)).0).sum::<f32>() + 48.;
    let resting = 1702. / span;
    let closed = views::size(s, &g.shared, CTX, &w).0;
    let k = lerp(lerp(resting, 4.14, dive), 2.29, arrive);
    let cx = lerp((1920. - resting * span) * 0.5 + resting * closed * 0.5, pos, dive);
    let cy = lerp(674., y, dive);
    let mut list = vec![Pane::new(g, s, w, cx, cy, k)];
    let mut x = cx + k * (closed * 0.5 + 12.);
    for &island in &islands[1..] {
        let what = What::Island(island);
        let width = views::size(s, &g.shared, CTX, &what).0 * k;
        if x > 1918. || arrive > 0.0 {
            break;
        }
        if x + width > 1919. {
            break;
        }
        list.push(Pane::new(g, s, what, x + width / 2., cy, k));
        x += width + 12. * k;
    }
    let plates = surface(g, &backdrop, &list, s);
    let photos: Vec<_> = list.iter().zip(plates).map(|(pane, lens)| pane.image(g, s, &lens, t).0).collect();
    paint(g, &backdrop, |p| {
        let show = 1. - unit(dive * 1.6);
        let title = "Smooth Liquid";
        let left = (1920. - p.measure(title, 112., 695) - 155.) / 2.;
        let top = 289. - 74. * dive;
        assemble(p, s, rect(left, top + 22., 110., 110.), t, show);
        let ui = Ui::new(p, s, CTX);
        ui.text(title, rect(left + 155., top + 26. * (1. - appear(t - 0.13)), 1320., 148.), 112., 695, PAPER.alpha(appear(t - 0.13) * show));
        ui.center("Панель для Windows 10 и 11", rect(0., top + 165., 1920., 76.), 46., 490, PAPER.alpha(0.94 * show * appear(t - 0.32)));
        let cap = unit((dive - 0.44) * 2.) * (1. - appear(t - 4.96));
        ui.center("Музыка, громкость и таймер", rect(0., 267. + 14. * (1. - cap), 1920., 112.), 73., 640, PAPER.alpha(cap));
        let change = [2.89, 3.96, 5.13].iter().map(|c| unit(1. - (t - c).abs() / 0.155)).fold(0., f32::max);
        for (i, (pane, photo)) in list.iter().zip(&photos).enumerate() {
            let alpha = appear(t - 0.19 - i as f32 * 0.063);
            if i == 0 {
                let b = pane.bounds;
                let k = 0.95 + 0.05 * alpha - 0.025 * change;
                p.image(photo, b.center(b.w * k, b.h * k), b.h * 0.5 * k, alpha * (1. - 0.42 * change));
            } else {
                composite(p, pane, photo, alpha * (1. - appear(t - 1.31)));
            }
        }
        let a = appear(t - 4.99);
        pointer(p, lerp(1567., cx + 86., arrive), lerp(828., cy + 4., arrive), a, t - 5.86);
    })
}

// The still for the README uses the four optional modules in one frame.
fn poster(g: &Gfx, s: &mut State, wall: &Bitmap) -> Vec<u8> {
    let drift: f32 = 0.;
    let home = pick(s, "activity-all").unwrap().remove(0);
    s.stats.mem_used = 12 << 30;
    s.stats.cpu = 0.19 + 0.065 * (drift * 10.).sin();
    let backdrop = background(g, wall, 0.76, 1.02 + 0.062 * drift, true);
    let list = [Island::Pill, Island::Apps, Island::Memory, Island::Cpu, Island::Status];
    let length = list.iter().map(|&i| views::size(s, &g.shared, CTX, &What::Island(i)).0).sum::<f32>() + 4. * 13.;
    let scale = (1712. / length).min(2.15);
    let mut x = (W as f32 - length * scale) / 2.;
    let mut row = Vec::new();
    for i in list {
        let w = What::Island(i);
        let width = views::size(s, &g.shared, CTX, &w).0 * scale;
        row.push(Pane::new(g, s, w, x + width / 2., 105., scale));
        x += width + 13. * scale;
    }
    let (hw, hh) = views::size(s, &g.shared, CTX, &home);
    let k = (839. / hh).min(730. / hw);
    row.push(Pane::new(g, s, home, 1400. + 24. * drift, 592. - 10. * drift, k));
    let plates = surface(g, &backdrop, &row, s);
    let photos: Vec<_> = row.iter().zip(plates).map(|(pane, lens)| pane.image(g, s, &lens, drift * 3.)).collect();
    paint(g, &backdrop, |p| {
        let ui = Ui::new(p, s, CTX);
        let x = 119. + 15. * drift;
        views::welcome::mark(&ui, rect(x, 281., 76., 76.));
        ui.text("Windows 10  /  11", rect(x + 103., 280., 670., 78.), 39., 550, PAPER.alpha(0.94));
        ui.text("Smooth", rect(x - 9., 364., 865., 211.), 166., 700, PAPER);
        ui.text("Liquid", rect(x - 8., 524., 855., 211.), 166., 700, MINT);
        ui.text("Панель, файлы и рабочие зоны", rect(x + 2., 780., 895., 76.), 46., 510, PAPER);
        ui.text(concat!("v", env!("CARGO_PKG_VERSION"), "    /    x64"), rect(x + 3., 859., 730., 67.), 33., 540, PAPER.alpha(0.8));
        for (pane, (art, _)) in row.iter().zip(photos) {
            let a = 1.;
            composite(p, pane, &art, a);
        }
    })
}

// The last motion of the capsule is the first motion of Home. Let the
// backdrop grow before the text comes in, so text never gets stretched.
fn activity(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    let delay = 1.55;
    let all = t >= delay;
    let pane = pick(s, if all { "activity-all" } else { "activity-download" }).unwrap().remove(0);
    let bg = background(g, wall, 0.80, 1.29 - 0.23 * unit(t / 3.5), true);
    let (w, h) = views::size(s, &g.shared, CTX, &pane);
    let k = (923. / h).min(802. / w);
    let pane = Pane::new(g, s, pane, 1358., 540., k);
    let lens = surface(g, &bg, std::slice::from_ref(&pane), s).remove(0);
    let (photo, out) = pane.image(g, s, &lens, t);
    paint(g, &bg, |p| {
        let open = appear(t / 1.26);
        let extension = motion_rect(rect(1122., 101., 472., 106.), pane.bounds, open);
        p.image(&lens, extension, lerp(53., pane.shape().0.radius, open), 1. - appear(t - 0.21));
        let lift = appear(t - 0.145);
        let settle = unit(1. - (t - delay).abs() / 0.18);
        let k = 1. - 0.02 * (1. - lift) - 0.011 * settle;
        let r = pane.bounds;
        p.image(&photo, r.center(r.w * k, r.h * k), pane.shape().0.radius, lift);
        pointer(p, 1444. + 56. * open, 158. + 62. * open, 1. - appear(t), t + 0.14);
        copy_at(p, s, 118., 240., &[("Главная панель", 39., 610, MINT)], t);
        let title = if all { ["Чтение", "и запись"] } else { ["Загрузки", "Steam"] };
        let caption = if all { "Добавьте активность дисков" } else { "Следите за обновлением игры" };
        let a = if all { appear(t - delay) } else { appear(t - 0.04) * (1. - appear(t - delay + 0.22)) };
        let ui = Ui::new(p, s, CTX);
        for (i, text) in title.iter().enumerate() {
            let show = if i == 0 {
                a
            } else if all {
                appear(t - delay - 0.065)
            } else {
                a
            };
            ui.text(text, rect(110., 330. + 123. * i as f32 + 20. * (1. - show), 864., 145.), 109., 660, PAPER.alpha(show));
        }
        ui.text(caption, rect(118., 655. + 10. * (1. - a), 855., 72.), 43., 490, PAPER.alpha(a));
        ui.text(if all { "Настройки  /  Модули" } else { "Включено по умолчанию" }, rect(118., 754., 875., 63.), 33., 585, MINT.alpha(a));
        if let Some(b) = out.spots.iter().find(|b| b.label == if all { tr("Disk activity") } else { "Steam" }) {
            let h = if all { t - delay } else { t };
            let r = b.r;
            let scale = pane.scale;
            let a = appear(h - 0.38) * (1. - appear(h - 1.19));
            let bounds = rect(pane.bounds.x + r.x * scale, pane.bounds.y + r.y * scale, r.w * scale, r.h * scale);
            p.stroke(bounds.inset(-3., -3.), 16. * scale, 3., MINT.alpha(0.82 * a));
        }
    })
}

fn performance(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    let paper = background(g, wall, 0.27, 1.02 + 0.056 * unit(t / 4.5), false);
    let freq = |x: f32| 0.19 + 0.15 * (x * 0.36).sin().abs() + 0.18 * (x * 0.12).cos().powi(8);
    let now = t * 7.;
    s.stats.cpu = freq(now + 59.);
    s.cpu = (0..60).map(|i| freq(now + i as f32)).collect();
    s.stats.mem_used = 14 << 30;
    let list = [Pane::new(g, s, What::Widget(Island::Cpu), 568., 621., 1.98), Pane::new(g, s, What::Widget(Island::Memory), 1352., 621., 1.98)];
    let plates = surface(g, &paper, &list, s);
    let photos: Vec<_> = list.iter().zip(plates).map(|(pane, lens)| pane.image(g, s, &lens, t)).collect();
    paint(g, &paper, |p| {
        p.fill_gradient(p.area(), 0., &[(0., rgb(0x04081b).alpha(0.63)), (0.34, rgb(0x061124).alpha(0.))], false);
        let ui = Ui::new(p, s, CTX);
        ui.center("Что нагружает компьютер?", rect(0., 35., 1920., 97.), 68., 645, PAPER.alpha(appear(t)));
        ui.center("Диспетчер задач открывается из обоих виджетов", rect(0., 135., 1920., 62.), 37., 500, PAPER.alpha(appear(t - 0.15)));
        let mut points = [(0., 0.); 2];
        for (i, (pane, (photo, out))) in list.iter().zip(photos).enumerate() {
            composite(p, pane, &photo, appear(t - i as f32 * 0.08));
            let spot = out.spots.iter().find(|b| matches!(&b.act,Act::Url(url) if url=="taskmgr.exe")).unwrap();
            let x = pane.bounds.x + spot.r.cx() * pane.scale;
            let y = pane.bounds.y + spot.r.cy() * pane.scale;
            let pulse = unit(1. - (t - 1.2 - i as f32 * 1.04).abs() / 0.83);
            p.stroke(rect(x - 32., y - 32., 64., 64.), 32., 3., rgb(0xb9f9ff).alpha(pulse));
            points[i] = (x, y);
        }
        let seek = travel((t - 1.30) / 0.88);
        let up = travel((t - 0.31) / 0.74);
        let [(x0, y0), (x1, y1)] = points;
        pointer(p, lerp(x0, x1, seek) + 116. * (1. - up), lerp(y0, y1, seek) + 226. * (1. - up) + 55. * (seek * std::f32::consts::PI).sin() + 6., appear(t - 0.27) * (1. - appear(t - 2.66)), 5.);
    })
}

fn tiling(g: &Gfx, s: &mut State, wall: &Bitmap, preview: &Bitmap, t: f32) -> Vec<u8> {
    let bg = background(g, wall, 0.18, 1.015 + 0.08 * unit(t / 3.75), false);
    let what = pick(s, "zones").unwrap().remove(0);
    let target = s.zones.as_ref().unwrap().preview.unwrap();
    let k = 1.98;
    let pane = Pane::new(g, s, what, 960., 74., k);
    let lens = surface(g, &bg, std::slice::from_ref(&pane), s).remove(0);
    let (photo, _) = pane.image(g, s, &lens, t);
    let slide = travel((t - 0.18) / 1.32);
    let drop = travel((t - 2.23) / 0.58);
    let point = pane.bounds.x + 119. * k;
    let from = rect(361. + (point - 896.) * slide, 269.5 - 285.5 * slide, 1198., 674.);
    let dest = target.inset(14., 14.);
    let area = motion_rect(from, dest, drop);
    let show = appear(t - 1.28) * (1. - appear(t - 2.25));
    paint(g, &bg, |p| {
        p.fill_gradient(rect(1280., 0., 640., 1080.), 0., &[(0., rgb(0x05102b).alpha(0.)), (0.36, rgb(0x05102b).alpha(0.79)), (1., rgb(0x05102b).alpha(0.87))], true);
        p.fill(dest, 22., MINT.alpha(0.19 * show));
        p.stroke(dest, 22., 3., MINT.alpha(0.90 * show));
        p.fill(area, 17., rgb(0x090c13));
        p.image(preview, area.center(area.w, area.w * 674. / 1198.), if drop < 0.03 { 16. } else { 0. }, 1.);
        p.stroke(area, 17., 1.7, PAPER.alpha(0.15));
        composite(p, &pane, &photo, show);
        let before = lerp(285.5, 0., slide);
        pointer(p, lerp(896., point, slide), before + 74. * travel((t - 1.50) / 0.46), 1. - appear(t - 2.62), t - 2.23);
        copy_at(p, s, 1410., 300., &[("Рабочие зоны", 39., 610, MINT)], t - 0.94);
        copy_at(p, s, 1406., 381., &[("Потяните", 66., 660, PAPER), ("окно вверх", 66., 660, PAPER)], t - 1.03);
        copy_at(p, s, 1410., 609., &[("Отпустите над", 39., 500, PAPER), ("нужной зоной", 39., 500, PAPER)], t - 1.43);
    })
}

// Real windows from the bundled RustyFiles, captured in acrylic mode with
// fixture folders. Keep the desktop and any live HyperGlass input out of Git.
fn manager_frames() -> Vec<Rc<Bitmap>> {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/tour");
    ["single", "dual", "selected", "preview"]
        .map(|state| {
            let p = os::image::load(source.join(format!("rf-{state}.png")).to_str().unwrap(), W).unwrap();
            let preview = state == "preview";
            assert_eq!((p.w, p.h), if preview { (1220, 690) } else { (1670, 818) });
            // Exclude the invisible Win32 resize border.
            let (w, h) = if preview { (1198, 674) } else { (1648, 805) };
            let mut pixels = Vec::with_capacity(w * h * 4);
            for row in p.bgra.chunks_exact(4 * p.w as usize).skip(if preview { 3 } else { 2 }).take(h) {
                pixels.extend_from_slice(&row[44..44 + w * 4]);
            }
            Bitmap::new(w as u32, h as u32, pixels)
        })
        .into()
}

fn window(p: &Painter, art: &Bitmap, area: Rect, radius: f32, a: f32) {
    for i in 1..=15 {
        let d = i as f32;
        p.fill(area.inset(-d, -d).offset(0., d), radius + d, Color::BLACK.alpha(0.017 * a));
    }
    p.image(art, area, radius, a);
    p.stroke(area, radius, 1.3, PAPER.alpha(0.16 * a));
}

fn keycap(ui: &Ui<'_, '_>, key: &str, r: Rect, a: f32, down: f32) {
    let r = r.center(r.w * (1. - 0.045 * down), r.h * (1. - 0.045 * down));
    ui.p.fill(r, 18., PAPER.mix(MINT, down).alpha(a * (0.13 + 0.83 * down)));
    ui.p.stroke(r, 18., 1.5, PAPER.alpha(0.4 * a));
    ui.center(key, r, 34., 630, PAPER.mix(rgb(0x062923), down).alpha(a));
}

fn folder(g: &Gfx, s: &mut State, wall: &Bitmap, captures: &[Rc<Bitmap>], t: f32) -> Vec<u8> {
    let backdrop = background(g, wall, 0.18, 1.15 - 0.135 * travel(t / 7.5), false);
    let open = appear(t);
    let split = 1.55;
    let select = 3.78;
    let reveal = 4.65;
    let step = if t < split {
        0
    } else if t < select {
        1
    } else {
        2
    };
    let art = &captures[step];
    // Move the viewport toward the selected file. Keep the shortcuts legible above it.
    let push = 0.32 * travel((t - 2.39) / 1.33) * (1. - travel((t - 3.98) / 0.76));
    let base = 0.95 + 0.05 * open + 0.036 * travel((t - 1.65) / 2.) - 0.036 * travel((t - 4.25) / 0.7);
    let frame = rect(136., 204. + 28. * (1. - open), 1648., 805.).center(art.w as f32 * base, art.h as f32 * base);
    let zoom = base * (1. + push);
    let area = rect(frame.x + (frame.x - 287.) * push, frame.y, frame.w * (1. + push), frame.h * (1. + push));
    paint(g, &backdrop, |p| {
        // Keep the address bar in place while the second pane slides out.
        window(p, art, area, 16., open);
        let hinge = appear(t - split);
        if step == 1 && hinge < 1. {
            let from = area.x + area.w * (1. - 0.50 * hinge);
            p.clip(rect(area.cx(), area.y + 200. * zoom, area.w * 0.5, area.h - 200. * zoom));
            p.image(&captures[0], area, 16., 1.);
            p.image(art, area.offset(from - area.cx(), 0.), 16., 1.);
            p.unclip();
        }
        let seek = travel((t - 2.27) / 1.44);
        let point = (area.x + zoom * lerp(945., 113., seek), area.y + zoom * lerp(460., 561., seek) - 48. * (seek * std::f32::consts::PI).sin());
        pointer(p, point.0, point.1, appear(t - 2.09) * (1. - appear(t - reveal)), t - select);
        let preview = appear((t - reveal) * 0.82);
        if preview > 0. {
            p.fill(area, 16., Color::BLACK.alpha(0.59 * preview));
            let small = rect(area.x + 43. * zoom, area.y + 522. * zoom, 144. * zoom, 81. * zoom);
            let final_frame = area.center(1198., 674.);
            let dest = motion_rect(small, final_frame, preview);
            window(p, &captures[3], dest, 15., preview);
            let seek = travel((t - 6.25) / 1.12);
            pointer(p, dest.x + lerp(905., 535., seek), dest.y + lerp(485., 16., seek), appear(t - 6.0), t - 7.5);
        }
        let ui = Ui::new(p, s, CTX);
        ui.text("RustyFiles", rect(124., 51., 480., 102.), 70., 650, MINT.alpha(open));
        let first = t < 3.43;
        let a = if first { open * (1. - appear(t - 3.16)) } else { appear(t - 3.43) };
        let (label, edge, when) = if first { ("Две папки рядом", 1360., split) } else { ("Быстрый просмотр", 1535., reveal) };
        ui.right(label, rect(610., 52. + 12. * (1. - a), edge - 610., 102.), 45., 550, PAPER.alpha(a));
        let down = appear(t - when + 0.17) * (1. - appear(t - when - 0.19));
        if first {
            for (key, x, w) in [("Ctrl", 1390., 125.), ("Shift", 1527., 156.), ("D", 1695., 101.)] {
                keycap(&ui, key, rect(x, 68., w, 75.), a, down);
            }
        } else {
            keycap(&ui, "Пробел", rect(1568., 68., 228., 75.), a, down);
        }
    })
}

// An offline Win32 target has no compositor backdrop. For the matte sample
// downsample the same demo wallpaper, blur it and use the panel's own tint.
fn preset_background(g: &Gfx, paper: &Bitmap, pane: &Pane, s: &State) -> Rc<Bitmap> {
    use smooth_core::config::Glass;
    let r = pane.bounds;
    let (w, h) = (r.w as u32, r.h as u32);
    let image = match s.cfg.look.glass {
        Glass::Solid => g.offscreen(w, h, 1., |p| p.fill(p.area(), 0., s.pal.solid)),
        Glass::Live => {
            let (pw, ph) = (w / 4, h / 4);
            let bgra = g.offscreen(pw, ph, 0.25, |p| p.image(paper, rect(-r.x, -r.y, W as f32, H as f32), 0., 1.)).unwrap();
            let mut px = Pixels { w: pw, h: ph, bgra };
            px.blur(8);
            let small = Bitmap::new(pw, ph, px.bgra);
            g.offscreen(w, h, 1., |p| {
                let area = p.area();
                p.image(&small, area, 0., 1.);
                p.fill_gradient(area, 0., &[(0., s.pal.tint.0), (1., s.pal.tint.1)], false);
            })
        }
        _ => return surface(g, paper, std::slice::from_ref(pane), s).remove(0),
    };
    Bitmap::new(w, h, image.unwrap())
}

fn presets(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    use smooth_core::config::GlassPreset::*;
    let choices = [
        (0., Economy, tr("Economy"), "Сплошной фон", "без размытия"),
        (1.55, Frosted, tr("Frosted"), "Мягкое размытие", "без преломления"),
        (3.15, Liquid, "Liquid", "Живое стекло", "с преломлением"),
        (4.95, Custom, tr("Custom"), "Ваши настройки", "стекла и тонировки"),
    ];
    let i = choices.iter().rposition(|c| t >= c.0).unwrap();
    let (since, kind, name, first, second) = choices[i];
    s.cfg.look.glass_preset = Custom;
    s.cfg.look.tint = 0.72;
    s.cfg.set_glass_preset(Economy);
    s.cfg.set_glass_preset(kind);
    s.pal = Palette::new(true, s.accent, s.cfg.look.tint).for_widgets();
    let bg = background(g, wall, 0.84, 1.14 - 0.12 * unit(t / 6.5), true);
    let pane = Pane::new(g, s, What::Settings(Page::Look), 1248., 540., 1.34);
    let lens = preset_background(g, &bg, &pane, s);
    let (photo, out) = pane.image(g, s, &lens, t);
    paint(g, &bg, |p| {
        let color = rgb(0xb3edff);
        copy_at(p, s, 91., 313., &[("Пресеты стекла", 42., 600, color)], t);
        copy_at(p, s, 87., 389., &[(name, 88., 650, PAPER)], t - since);
        copy_at(p, s, 92., 544., &[(first, 42., 470, PAPER), (second, 42., 470, PAPER)], t - since);
        composite(p, &pane, &photo, appear(t));
        for &(time, _, label, _, _) in &choices[1..] {
            if let Some(b) = out.spots.iter().find(|x| x.label == label && x.detail == tr("Glass presets")) {
                focus(p, t - time, pane.bounds.x + b.r.cx() * pane.scale, pane.bounds.y + (b.r.y + 21.) * pane.scale, color);
            }
        }
    })
}

fn controls(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    let light = !s.pal.dark;
    let paper = background(g, wall, if light { 0.01 } else { 0.06 }, 1. + 0.10 * unit(t / 5.), false);
    s.sound.volume = 0.25 + travel((t - 0.8) / 1.20) * 0.54;
    s.sound.muted = false;
    let scale = 1.28;
    let mut list = vec![Pane::new(g, s, What::Home, 563., 529., scale), Pane::new(g, s, What::Quick(Quick::Main), 1363., 638., scale)];
    let extra = if t < 0.7 {
        "pill-music"
    } else if t < 2.32 {
        "pill-volume"
    } else {
        "pill-timer"
    };
    let which = pick(s, extra).unwrap().remove(0);
    if let Some(timer) = s.timer.as_mut() {
        timer.ends = Instant::now() + Duration::from_secs_f32(1499.99 - (t - 2.32));
    }
    list.push(Pane::new(g, s, which, 1363., 259., 2.1));
    let plates = surface(g, &paper, &list, s);
    let photos: Vec<_> = list.iter().zip(plates).map(|(pane, lens)| pane.image(g, s, &lens, t)).collect();
    paint(g, &paper, |p| {
        let ui = Ui::new(p, s, CTX);
        let title = if light { "Светлая тема" } else { "Темная тема" };
        let color = if light { rgb(0x301b39) } else { PAPER };
        ui.center(title, rect(891., 65., 946., 104.), 62., 600, color.alpha(appear(t)));
        for (i, (pane, (art, _))) in list.iter().zip(photos).enumerate() {
            composite(p, pane, &art, appear(t - i as f32 * 0.06));
        }
    })
}

// One focus pull with a legible hold on the current control.
fn magnify(g: &Gfx, pixels: Vec<u8>, amount: f32, anchor: (f32, f32)) -> Vec<u8> {
    if amount < 0.0001 {
        return pixels;
    }
    let frame = Bitmap::new(W, H, pixels);
    g.offscreen(W, H, 1., |p| {
        p.image(&frame, rect(-amount * anchor.0, -amount * anchor.1, W as f32 * (1. + amount), H as f32 * (1. + amount)), 0., 1.);
    })
    .unwrap()
}

fn end_card(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    let paper = background(g, wall, 0.27, 1.10 - 0.09 * unit(t / 2.), false);
    paint(g, &paper, |p| {
        let join = travel((t - 0.12) / 0.67);
        let title = "Smooth Liquid";
        let left = (1920. - p.measure(title, 112., 695) - 155.) / 2.;
        let dim = lerp(150., 110., join);
        assemble(p, s, rect(lerp(885., left, join), lerp(460., 415., join), dim, dim), t + 0.12, 1.);
        let a = appear(t - 0.47);
        let ui = Ui::new(p, s, CTX);
        ui.text(title, rect(left + 155. + 49. * (1. - a), 393., 1320., 148.), 112., 695, PAPER.alpha(a));
        let b = appear(t - 0.66);
        ui.center("github.com/Startupingarage/smooth-liquid", rect(0., 580. + 18. * (1. - b), 1920., 79.), 42., 535, PAPER.alpha(b * 0.94));
    })
}

// Reveal the second desktop from a single point. Copy only whole scanlines
// and blend the two pixels along the boundary to keep type pin-sharp.
fn iris(under: &[u8], over: &mut [u8], progress: f32) {
    let cx = 1364.;
    let cy = 637.;
    let radius = 1510. * progress;
    let stride = W as usize * 4;
    for (j, (src, dst)) in under.chunks_exact(stride).zip(over.chunks_exact_mut(stride)).enumerate() {
        let dy = j as f32 - cy;
        if dy.abs() >= radius {
            dst.copy_from_slice(src);
            continue;
        }
        let half = (radius * radius - dy * dy).sqrt();
        let a = ((cx - half).floor() as usize).min(W as usize);
        let b = ((cx + half).ceil() as usize).min(W as usize);
        dst[..a * 4].copy_from_slice(&src[..a * 4]);
        dst[b * 4..].copy_from_slice(&src[b * 4..]);
        for x in [a, b.saturating_sub(1)] {
            if x >= W as usize {
                continue;
            }
            let amount = unit(radius - (x as f32 - cx).hypot(dy));
            for i in x * 4..x * 4 + 3 {
                dst[i] = lerp(src[i] as f32, dst[i] as f32, amount) as u8;
            }
        }
    }
}

const CUTS: [f32; 8] = [6., 9.5, 12.5, 18.75, 22.5, 26.5, 28.25, 30.];

fn motion(g: &Gfx, art: &[Rc<Bitmap>], cover: &Rc<Bitmap>, native: &[Rc<Bitmap>], shot: usize, sec: f32) -> Vec<u8> {
    let accent = match shot {
        2 | 5 | 6 => rgb(0x8ddbf4),
        7 => rgb(0xd04368),
        _ => rgb(0x4ade80),
    };
    let mut st = scene(shot != 7, accent, cover);
    let elapsed = |index: usize| sec - CUTS[index - 1];
    match shot {
        0 => opening(g, &mut st, &art[2], sec),
        1 => activity(g, &mut st, &art[2], elapsed(1)),
        2 => {
            let t = elapsed(2);
            let view = performance(g, &mut st, &art[0], t);
            let z = 0.16 * travel((t - 0.41) / 0.79) * (1. - travel((t - 2.36) / 0.59));
            magnify(g, view, z, (lerp(790., 1480., travel((t - 1.27) / 1.06)), 108.))
        }
        3 => folder(g, &mut st, &art[1], native, elapsed(3) * 1.2),
        4 => tiling(g, &mut st, &art[1], &native[3], elapsed(4)),
        5 => presets(g, &mut st, &art[0], elapsed(5) * 1.625),
        6 => controls(g, &mut st, &art[0], elapsed(6) * 1.4),
        7 => {
            let mut pixels = controls(g, &mut st, &art[4], elapsed(6) * 1.4);
            if elapsed(7) < 0.65 {
                let other = motion(g, art, cover, native, 6, sec);
                iris(&other, &mut pixels, travel(elapsed(7) / 0.65));
            }
            pixels
        }
        _ => end_card(g, &mut st, &art[2], elapsed(8)),
    }
}

#[test]
#[ignore = "renders the public tour offscreen with Direct3D, requires LIQUID_TOUR_DIR and FFmpeg"]
fn render_tour() {
    let dir = PathBuf::from(std::env::var_os("LIQUID_TOUR_DIR").expect("output directory"));
    let preview = std::env::var_os("LIQUID_TOUR_PROOFS").is_some();
    let fps = if preview { 2 } else { 60 };
    std::fs::create_dir_all(&dir).unwrap();
    let _dispatcher = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
    };
    smooth_core::i18n::set_language(false, true);
    crate::icons::SIZE.store(160, std::sync::atomic::Ordering::Relaxed);
    let g = Gfx::new().unwrap();
    let art = ["sea", "mint", "violet", "dusk", "light"].map(artwork);
    let cover = artwork("coral");
    let native = manager_frames();
    if !dir.join("cover.png").exists() {
        let mut st = scene(true, rgb(0x4ade80), &cover);
        let bgra = poster(&g, &mut st, &art[0]);
        os::image::save_png(&dir.join("cover.png"), &Pixels { w: W, h: H, bgra }).unwrap();
    }
    let started = Instant::now();
    let mut encoder = if preview {
        None
    } else {
        Some(
            Command::new("ffmpeg.exe")
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-nostdin",
                    "-n",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "bgra",
                    "-video_size",
                    "1920x1080",
                    "-framerate",
                    "60",
                    "-i",
                    "pipe:0",
                    "-an",
                    "-filter_threads",
                    "1",
                    "-vf",
                    "scale=out_color_matrix=bt709,format=yuv420p",
                    "-color_primaries",
                    "bt709",
                    "-colorspace",
                    "bt709",
                    "-color_trc",
                    "bt709",
                    "-c:v",
                    "libx264",
                    "-threads",
                    "2",
                    "-preset",
                    "fast",
                    "-crf",
                    "17",
                    "-movflags",
                    "+faststart",
                ])
                .arg(dir.join("Smooth-Liquid.mp4"))
                .stdin(Stdio::piped())
                .spawn()
                .unwrap(),
        )
    };
    let mut last = None;
    let mut blend: Option<Rc<Bitmap>> = None;
    let mut start = 0.;
    let mut shot = 0;
    let mut step = 0;
    for frame in 0..(DURATION * fps) {
        let t = frame as f32 / fps as f32;
        let section = CUTS.iter().filter(|&&b| b <= t).count();
        // The layout and the pill contents cut on different beats. The preview
        // stays in place as the browser gives way to the desktop behind it.
        let next_step = [2.89, 3.96, 5.13].iter().filter(|&&b| b <= t).count();
        if section != shot || next_step != step {
            blend = if section == 7 { None } else { last.take() };
            shot = section;
            step = next_step;
            start = t;
        }
        let mut pixels = motion(&g, &art, &cover, &native, shot, t);
        if preview {
            os::image::save_png(&dir.join(format!("frame-{frame:02}.png")), &Pixels { w: W, h: H, bgra: pixels }).unwrap();
            continue;
        }
        if let Some(b) = &blend {
            let v = travel(
                (t - start)
                    / match shot {
                        0 => 0.12,
                        1 => 0.16,
                        4 => 0.21,
                        _ => 0.29,
                    },
            );
            if v < 1. {
                let top = Bitmap::new(W, H, pixels);
                pixels = g
                    .offscreen(W, H, 1., |p| {
                        let a = p.area();
                        // A short push carries attention to a new scene without moving shared controls.
                        let drift = if matches!(shot, 0 | 1 | 4) { 0. } else { 0.076 };
                        let rate = drift * v;
                        p.image(b, a.center(a.w * (1. + rate), a.h * (1. + rate)), 0., 1.);
                        let zoom = 1. + drift * (1. - v);
                        p.image(&top, a.center(a.w * zoom, a.h * zoom), 0., v);
                    })
                    .unwrap();
            } else {
                blend = None;
            }
        }
        encoder.as_mut().unwrap().stdin.as_mut().unwrap().write_all(&pixels).unwrap();
        last = Some(Bitmap::new(W, H, pixels));
        if frame % 120 == 0 {
            println!("{} / {} frames in {:.1}s", frame, DURATION * fps, started.elapsed().as_secs_f32());
        }
    }
    if let Some(mut ff) = encoder {
        drop(ff.stdin.take());
        assert!(ff.wait().unwrap().success());
    }
    println!("Rendered {} frames in {:.1}s", DURATION * fps, started.elapsed().as_secs_f32());
}
