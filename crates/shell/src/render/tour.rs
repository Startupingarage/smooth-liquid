// Smooth Liquid. Modified by Startupingarage on 2026-12-30. See CHANGES.md.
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
const DURATION: u32 = 16;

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
    s.cfg.general.dismissed_news = env!("CARGO_PKG_VERSION").into();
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

// Match welcome::mark on the fully visible first and last frames.
fn mark(p: &Painter, s: &State, b: Rect, alpha: f32) {
    let u = b.w * 0.46;
    let c = &s.pal;
    let pale = c.accent.mix(c.text, 0.55);
    for (i, col) in [c.accent, pale, pale, c.accent].into_iter().enumerate() {
        let (x, y) = ((i % 2) as f32, (i / 2) as f32);
        p.fill(rect(b.x + x * (b.w - u), b.y + y * (b.w - u), u, u), u * 0.38, col.alpha(alpha));
    }
}

// Screen changes are on the 15 fps grid shared by the movie and its WebP.
const PILL_CHANGES: [f32; 3] = [35. / 15., 47. / 15., 59. / 15.];
const CUTS: [f32; 8] = [65. / 15., 88. / 15., 111. / 15., 131. / 15., 171. / 15., 196. / 15., 211. / 15., 228. / 15.];

// One uninterrupted move from an overview of the bar into the live capsule.
fn opening(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    let dive = travel((t - 20. / 15.) / 0.50);
    let arrive = travel((t - 3.86) / 0.39);
    let pos = lerp(960., 1358., arrive);
    let y = lerp(605., 154., arrive);
    let backdrop = background(g, wall, 0.35 + arrive * 0.06, 1. + dive * 0.14 + 0.025 * t, false);
    s.events.clear();
    s.stats.cpu = 0.22 + 0.043 * (t * 2.7).cos();
    s.stats.mem_used = 12 << 30;
    let mode = ["pill-music", "pill-volume", "pill-timer", "pill-idle"][PILL_CHANGES.iter().filter(|&&at| t >= at).count()];
    let w = pick(s, mode).unwrap().remove(0);
    if let Some(ref mut timer) = s.timer {
        timer.ends = Instant::now() + Duration::from_secs_f32(1440. - (t - PILL_CHANGES[1]));
    }
    s.sound.volume = 0.19 + 0.61 * travel((t - PILL_CHANGES[0] - 0.06) / 0.52);
    s.sound.muted = false;
    if let Some(ref mut track) = s.track {
        track.title = "Liquid".into();
        track.artist = "Студия".into();
    }
    let islands = [Island::Pill, Island::Apps, Island::Memory, Island::Cpu, Island::Status];
    let span = islands.iter().map(|&i| views::size(s, &g.shared, CTX, &What::Island(i)).0).sum::<f32>() + 48.;
    let resting = 1748. / span;
    let closed = views::size(s, &g.shared, CTX, &w).0;
    let k = lerp(lerp(resting, 4.14, dive), 2.29, arrive);
    let cx = lerp((1920. - resting * span) * 0.5 + resting * closed * 0.5, pos, dive);
    let cy = lerp(666., y, dive);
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
        mark(p, s, rect(left, top + 22., 110., 110.), show);
        let ui = Ui::new(p, s, CTX);
        ui.text(title, rect(left + 155., top, 1320., 148.), 112., 695, PAPER.alpha(show));
        ui.center("Панель задач для Windows 10 и 11", rect(0., top + 165., 1920., 76.), 46., 490, PAPER.alpha(0.94 * show));
        let cap = unit((dive - 0.44) * 2.) * (1. - appear(t - 3.84));
        ui.center("Музыка, громкость и таймер", rect(0., 267. + 14. * (1. - cap), 1920., 112.), 73., 640, PAPER.alpha(cap));
        for (i, (pane, photo)) in list.iter().zip(&photos).enumerate() {
            if i == 0 {
                p.image(photo, pane.bounds, pane.bounds.h * 0.5, 1.);
            } else {
                composite(p, pane, photo, 1. - unit((t - 20. / 15.) / 0.11));
            }
        }
        let a = appear(t - 3.91);
        pointer(p, lerp(1567., cx + 86., arrive), lerp(828., cy + 4., arrive), a, t - CUTS[0] + 0.07);
    })
}

// Reveal the actual Home pane from its header down, including text from the first frame.
fn activity(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    s.events.clear();
    let pane = pick(s, "activity-all").unwrap().remove(0);
    let bg = background(g, wall, 0.77, 1.29 - 0.23 * unit(t / 3.5), true);
    let (w, h) = views::size(s, &g.shared, CTX, &pane);
    let k = (923. / h).min(802. / w);
    let pane = Pane::new(g, s, pane, 1358., 540., k);
    let lens = surface(g, &bg, std::slice::from_ref(&pane), s).remove(0);
    s.todos[0].done = t >= 1.41;
    let (photo, out) = pane.image(g, s, &lens, t);
    paint(g, &bg, |p| {
        let open = appear(t);
        let r = pane.bounds;
        let reveal = rect(r.x, r.y, r.w, lerp(128., r.h, open));
        // Align the top of the original photo with the expanding card.
        p.clip(reveal);
        p.image(&photo, r, pane.shape().0.radius, 1.);
        p.unclip();
        pointer(p, 1444. + 56. * open, 158. + 62. * open, 1. - appear(t), t + 0.14);
        if let Some((list, _)) = out.body {
            let atx = pane.bounds.x + (list.x + 18.) * pane.scale;
            let aty = pane.bounds.y + (list.y + 18.) * pane.scale;
            let scroll = travel((t - 0.44) / 0.88);
            let d = std::f32::consts::PI * scroll;
            pointer(p, lerp(1500., atx, scroll) - 38. * d.sin(), lerp(218., aty, scroll), appear(t - 0.34) * (1. - appear(t - 1.75)), t - 1.41);
        }
        copy_at(p, s, 116., 348., &[("Главная панель", 50., 610, MINT)], t - 0.03);
        copy_at(p, s, 110., 434., &[("Задачи", 110., 685, PAPER), ("и таймер", 110., 685, PAPER)], t - 0.10);
    })
}

fn launcher(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    let paper = background(g, wall, 0.29, 1.17 - 0.11 * unit(t / 1.6), false);
    s.wins.retain(|win| win.hwnd != 61);
    s.selected = 0;
    let query = if t < 0.55 {
        ""
    } else if t < 0.69 {
        "P"
    } else if t < 0.81 {
        "Pa"
    } else if t < 0.93 {
        "Pai"
    } else if t < 1.05 {
        "Pain"
    } else {
        "Paint"
    };
    s.cfg.bar.start_pins = Some(s.tasks.iter().map(|item| item.id.clone()).collect());
    s.recent = vec![("Палитра.png".into(), r"C:\Liquid Demo\Палитра.png".into()), ("Бриф.txt".into(), r"C:\Liquid Demo\Бриф.txt".into())];
    s.field = Some(Field::Search);
    if !query.is_empty() {
        s.drafts.insert(Field::Search, TextBox::new(query));
        s.results = crate::search::results(s, query);
    }
    let pane = Pane::new(g, s, What::Start, 960., 615., 1.76);
    let lens = surface(g, &paper, std::slice::from_ref(&pane), s).remove(0);
    let (photo, _) = pane.image(g, s, &lens, t);
    paint(g, &paper, |p| {
        p.fill_gradient(p.area(), 0., &[(0., rgb(0x04081b).alpha(0.55)), (0.32, rgb(0x061124).alpha(0.))], false);
        let ui = Ui::new(p, s, CTX);
        ui.center("Пуск и поиск", rect(0., 62., 1920., 102.), 74., 655, PAPER.alpha(appear(t)));
        composite(p, &pane, &photo, appear(t));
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
        ui.center("Что нагружает компьютер?", rect(0., 62., 1920., 102.), 74., 655, PAPER.alpha(appear(t)));
        for (i, (pane, (photo, _))) in list.iter().zip(photos).enumerate() {
            composite(p, pane, &photo, appear(t - i as f32 * 0.08));
        }
    })
}

// Extend a blank scanline below the last file row as the window snaps.
// The title bar, icons, column divider and status bar retain their proportions.
fn resized_manager(dual: &Bitmap, area: Rect) -> Rc<Bitmap> {
    let stride = dual.w as usize * 4;
    let height = ((dual.w as f32 * area.h / area.w).round() as u32).max(dual.h);
    let insert = 704 * stride;
    let mut pixels = Vec::with_capacity(height as usize * stride);
    pixels.extend_from_slice(&dual.bgra[..insert]);
    for _ in dual.h..height {
        pixels.extend_from_slice(&dual.bgra[insert..insert + stride]);
    }
    pixels.extend_from_slice(&dual.bgra[insert..]);
    Bitmap::new(dual.w, height, pixels)
}

fn tiling(g: &Gfx, s: &mut State, wall: &Bitmap, dual: &Bitmap, t: f32) -> Vec<u8> {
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
    let width = 1198.;
    let from = rect(316. + (point - 896.) * slide, lerp(263., 0., slide), width, width * dual.h as f32 / dual.w as f32);
    let dest = target.inset(14., 14.);
    let area = motion_rect(from, dest, drop);
    let show = appear(t - 1.28) * (1. - appear(t - 2.25));
    paint(g, &bg, |p| {
        p.fill_gradient(rect(1280., 0., 640., 1080.), 0., &[(0., rgb(0x05102b).alpha(0.)), (0.36, rgb(0x05102b).alpha(0.79)), (1., rgb(0x05102b).alpha(0.87))], true);
        p.fill(dest, 22., MINT.alpha(0.19 * show));
        p.stroke(dest, 22., 3., MINT.alpha(0.90 * show));
        let manager = resized_manager(dual, area);
        window(p, &manager, area, 16., 1.);
        composite(p, &pane, &photo, show);
        let before = lerp(285.5, 3., slide);
        pointer(p, lerp(896., point, slide), before + 74. * travel((t - 1.50) / 0.46), 1. - appear(t - 2.62), t - 2.23);
        copy_at(p, s, 1370., 401., &[("Рабочие", 90., 675, PAPER), ("зоны", 90., 675, MINT)], t - 1.03);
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
    // Center the push so the close button and status bar keep a safe margin.
    let push = 0.067 * travel((t - 1.97) / 1.55) * (1. - travel((t - 4.08) / 0.85));
    let zoom = 0.95 + 0.05 * open + push;
    let area = rect(136., 204. + 28. * (1. - open), 1648., 805.).center(art.w as f32 * zoom, art.h as f32 * zoom);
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
        let preview = appear((t - reveal) * 0.82) * (1. - appear(t - 7.12));
        if preview > 0. {
            p.fill(area, 16., Color::BLACK.alpha(0.59 * preview));
            let small = rect(area.x + 43. * zoom, area.y + 522. * zoom, 144. * zoom, 81. * zoom);
            let final_frame = area.center(1198., 674.);
            let dest = motion_rect(small, final_frame, preview);
            window(p, &captures[3], dest, 15., preview);
            let seek = travel((t - 6.05) / 0.92);
            pointer(p, dest.x + lerp(905., 535., seek), dest.y + lerp(485., 16., seek), appear(t - 6.0) * preview, t - 7.12);
        }
        let ui = Ui::new(p, s, CTX);
        ui.text("RustyFiles", rect(124., 51., 480., 102.), 70., 650, MINT.alpha(open));
        let first = t < 3.43;
        let a = if first { open * (1. - appear(t - 3.16)) } else { appear(t - 3.43) };
        let label = if first { "Две папки рядом" } else { "Быстрый просмотр" };
        ui.right(label, rect(610., 52. + 12. * (1. - a), 1186., 102.), 51., 580, PAPER.alpha(a));
    })
}

fn controls(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32, title_alpha: f32) -> Vec<u8> {
    let light = !s.pal.dark;
    let paper = background(g, wall, if light { 0.01 } else { 0.06 }, 1. + 0.10 * unit(t / 5.), false);
    s.sound.volume = 0.25 + travel((t - 0.48) / 0.91) * 0.54;
    s.sound.muted = false;
    let scale = 1.28;
    let mut list = vec![Pane::new(g, s, What::Home, 563., 529., scale), Pane::new(g, s, What::Quick(Quick::Main), 1363., 638., scale)];
    let which = pick(s, "pill-volume").unwrap().remove(0);
    list.push(Pane::new(g, s, which, 1363., 259., 2.1));
    let plates = surface(g, &paper, &list, s);
    let photos: Vec<_> = list.iter().zip(plates).map(|(pane, lens)| pane.image(g, s, &lens, t)).collect();
    paint(g, &paper, |p| {
        let ui = Ui::new(p, s, CTX);
        let title = if light { "Светлая тема" } else { "Темная тема" };
        let color = if light { rgb(0x301b39) } else { PAPER };
        ui.center(title, rect(891., 65., 946., 104.), 62., 600, color.alpha(title_alpha));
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

fn motion(g: &Gfx, art: &[Rc<Bitmap>], cover: &Rc<Bitmap>, native: &[Rc<Bitmap>], shot: usize, sec: f32) -> Vec<u8> {
    let accent = match shot {
        2 | 3 | 6 => rgb(0x8ddbf4),
        7 => rgb(0xd04368),
        _ => rgb(0x4ade80),
    };
    let mut st = scene(shot != 7, accent, cover);
    let elapsed = |index: usize| sec - CUTS[index - 1];
    let span = |index: usize| elapsed(index) / (CUTS[index] - CUTS[index - 1]);
    match shot {
        0 => opening(g, &mut st, &art[2], sec),
        1 => activity(g, &mut st, &art[2], span(1) * 2.12),
        2 => launcher(g, &mut st, &art[0], span(2) * 1.68),
        3 => {
            let t = elapsed(3);
            let graph = performance(g, &mut st, &art[0], t * 1.50);
            magnify(g, graph, 0.036 * travel(span(3)), (960., 560.))
        }
        4 => folder(g, &mut st, &art[1], native, span(4) * 7.5),
        5 => tiling(g, &mut st, &art[1], &native[1], span(5) * 3.48),
        // Fade each title as a whole, outside the interval when the iris crosses it.
        6 => controls(g, &mut st, &art[0], elapsed(6) * 1.53, appear(elapsed(6)) * unit(-elapsed(7) / 0.14)),
        7 => {
            let t = elapsed(7);
            let mut pixels = controls(g, &mut st, &art[3], elapsed(6) * 1.53, appear(t - 0.20));
            if t < 0.36 {
                let other = motion(g, art, cover, native, 6, sec);
                iris(&other, &mut pixels, travel(t / 0.36));
            }
            pixels
        }
        _ => unreachable!(),
    }
}

#[test]
#[ignore = "renders the public tour offscreen with Direct3D, requires LIQUID_TOUR_DIR and FFmpeg"]
fn render_tour() {
    let dir = PathBuf::from(std::env::var_os("LIQUID_TOUR_DIR").expect("output directory"));
    let preview = std::env::var_os("LIQUID_TOUR_PROOFS").is_some();
    let fps = if preview { 3 } else { 60 };
    std::fs::create_dir_all(&dir).unwrap();
    let _dispatcher = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
    };
    smooth_core::i18n::set_language(false, true);
    crate::icons::SIZE.store(160, std::sync::atomic::Ordering::Relaxed);
    let g = Gfx::new().unwrap();
    let art = ["sea", "mint", "violet", "light"].map(artwork);
    let cover = artwork("coral");
    let native = manager_frames();
    // Reuse frame zero exactly at the loop boundary, including the waveform and counters.
    let first = Bitmap::new(W, H, motion(&g, &art, &cover, &native, 0, 0.));
    os::image::save_png(&dir.join("frame-start.png"), &Pixels { w: W, h: H, bgra: first.bgra.clone() }).unwrap();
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
                    "medium",
                    "-crf",
                    "18",
                    "-movflags",
                    "+faststart",
                ])
                .arg(dir.join("smooth-liquid.mp4"))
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
        let next_step = PILL_CHANGES.iter().filter(|&&b| b <= t).count() + usize::from(t >= CUTS[1] + 0.50);
        if section != shot || next_step != step {
            // The sparse storyboard skips sub-frame cuts, but includes the final dissolve.
            blend = if section == 7 || (preview && section != 8) { None } else { last.take() };
            shot = section;
            step = next_step;
            start = if section == 8 { CUTS[7] } else { t };
        }
        let mut pixels = if frame == 0 || shot == 8 { first.bgra.clone() } else { motion(&g, &art, &cover, &native, shot, t) };
        if let Some(b) = &blend {
            let duration = match shot {
                0 => 0.10,
                1 => 0.135,
                2 if t > CUTS[1] + 0.45 => 0.08,
                5 => 0.175,
                8 => 0.55,
                _ => 0.205,
            };
            let u = unit((t - start) / duration);
            let v = if shot == 8 { u * u * (3. - 2. * u) } else { travel(u) };
            if v < 1. {
                let top = Bitmap::new(W, H, pixels);
                pixels = g
                    .offscreen(W, H, 1., |p| {
                        let a = p.area();
                        // A short push carries attention to a new scene without moving shared controls.
                        let drift = if matches!(shot, 0 | 1 | 2 | 5 | 8) { 0. } else { 0.052 };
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
        if let Some(ff) = &mut encoder {
            ff.stdin.as_mut().unwrap().write_all(&pixels).unwrap();
        } else {
            os::image::save_png(&dir.join(format!("frame-{frame:02}.png")), &Pixels { w: W, h: H, bgra: pixels.clone() }).unwrap();
        }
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
