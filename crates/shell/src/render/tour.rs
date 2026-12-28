// Smooth Liquid. Modified by Startupingarage on 2026-12-28. See CHANGES.md.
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
const DURATION: u32 = 33;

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

// The first and last shots use the same camera pose at the loop point.
fn hero(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32, end: bool) -> Vec<u8> {
    let move_by = if end { 1. - unit(t / 3.) } else { unit(t / 3.) };
    s.stats.mem_used = 12 << 30;
    s.stats.cpu = 0.16 + 0.06 * (move_by * 10.).sin();
    let backdrop = background(g, wall, 0.12, 1. + 0.065 * move_by, false);
    let list = [Island::Pill, Island::Apps, Island::Memory, Island::Cpu, Island::Status];
    let length = list.iter().map(|&i| views::size(s, &g.shared, CTX, &What::Island(i)).0).sum::<f32>() + 4. * 10.;
    let scale = (1670. / length).min(2.15);
    let mut x = (W as f32 - length * scale) / 2.;
    let mut row = Vec::new();
    for i in list {
        let w = What::Island(i);
        let width = views::size(s, &g.shared, CTX, &w).0 * scale;
        row.push(Pane::new(g, s, w, x + width / 2., 702., scale));
        x += width + 10. * scale;
    }
    let panes = surface(g, &backdrop, &row, s);
    let photos: Vec<_> = row.iter().zip(panes).map(|(pane, lens)| pane.image(g, s, &lens, t)).collect();
    paint(g, &backdrop, |p| {
        let show = if end { appear(t) } else { 1. - appear(t - 2.73) };
        p.fill_gradient(p.area(), 0., &[(0., rgb(0x030f23).alpha(0.06)), (0.45, rgb(0x030f23).alpha(0.50)), (0.61, rgb(0x030f23).alpha(0.))], false);
        let title = "Smooth Liquid";
        let span = p.measure(title, 104., 650) + 140.;
        let left = (1920. - span) / 2.;
        let y = 305. + (1. - show) * 36.;
        let ui = Ui::new(p, s, CTX);
        if show > 0. {
            views::welcome::mark(&ui, rect(left, y + 24., 101., 101.));
        }
        ui.text(title, rect(left + 139., y, 1050., 142.), 104., 650, PAPER.alpha(show));
        let subtitle = if end && t < 2.58 { "Открытый код   ·   Windows 11 x64" } else { concat!("Windows 11   ·   Версия ", env!("CARGO_PKG_VERSION")) };
        let fade = if end && t < 2.58 {
            1. - appear(t - 2.31)
        } else if end {
            appear(t - 2.58)
        } else {
            1.
        };
        ui.center(subtitle, rect(0., y + 152., 1920., 74.), 42., 500, PAPER.alpha(0.94 * show * fade));
        for (i, (pane, (art, out))) in row.iter().zip(photos).enumerate() {
            let a = if end { appear(t - i as f32 * 0.055) } else { 1. };
            composite(p, pane, &art, a);
            if !end {
                for sprite in out.sprites.iter().filter(|x| x.key == "liquid:files") {
                    focus(p, t - 2.65, pane.bounds.x + sprite.r.cx() * scale, pane.bounds.y + sprite.r.cy() * scale, MINT);
                }
            }
        }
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
    p.stroke(area, radius, 1.3, PAPER.alpha(0.34 * a));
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
    let zoom = 0.95 + 0.05 * open + 0.036 * travel((t - 1.65) / 2.) - 0.036 * travel((t - 4.25) / 0.7);
    let area = rect(124., 204. + 28. * (1. - open), 1648., 805.).center(art.w as f32 * zoom, art.h as f32 * zoom);
    paint(g, &backdrop, |p| {
        window(p, art, area, 16., open);
        focus(p, t - select, area.x + 113. * zoom, area.y + 561. * zoom, MINT);
        let preview = appear(t - reveal) * (1. - appear(t - 7.06));
        if preview > 0. {
            p.fill(area, 16., Color::BLACK.alpha(0.59 * preview));
            let k = 0.94 + 0.06 * preview;
            let dest = area.center(1198. * k, 674. * k).offset(0., 18. * (1. - preview));
            window(p, &captures[3], dest, 15., preview);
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

fn settings(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    let backdrop = background(g, wall, 0.83, 1.08 + 0.06 * unit(t / 4.), true);
    s.cfg.modules.rustyfiles = true;
    s.cfg.modules.collapsed = false;
    s.cfg.modules.win_e = t >= 1.42;
    let pane = Pane::new(g, s, What::Settings(Page::Modules), 1248., 540., 1.34);
    let lens = surface(g, &backdrop, std::slice::from_ref(&pane), s).remove(0);
    let (photo, out) = pane.image(g, s, &lens, t);
    paint(g, &backdrop, |p| {
        copy_at(p, s, 90., 265., &[("RustyFiles", 38., 600, MINT), ("Быстрый", 78., 650, PAPER), ("доступ", 78., 650, PAPER)], t);
        let ui = Ui::new(p, s, CTX);
        let a = appear(t - 0.36);
        for (text, x, w) in [("Win", 92., 146.), ("E", 254., 96.)] {
            keycap(&ui, text, rect(x, 579., w, 88.), a, appear(t - 1.42));
        }
        composite(p, &pane, &photo, appear(t));
        if let Some(b) = out.spots.iter().find(|b| b.label == tr("Open with Win+E")) {
            focus(p, t - 1.42, pane.bounds.x + (b.r.right() - 35.) * pane.scale, pane.bounds.y + b.r.cy() * pane.scale, MINT);
        }
    })
}

fn memory(g: &Gfx, s: &mut State, wall: &Bitmap, t: f32) -> Vec<u8> {
    use crate::mem_review::Review;
    let paper = background(g, wall, 0.82, 1.14 - 0.09 * unit(t / 5.), true);
    s.top = ["Sketch view", "Photos", "Music", "Notes"]
        .iter()
        .enumerate()
        .map(|(i, name)| os::stats::Process { exe: format!(r"C:\Demo\{name}.exe"), cpu: 0.03, memory: (800 - i as u64 * 152) << 20 })
        .collect();
    let name = if t < 1.18 {
        "widget-memory"
    } else if (2.26..4.53).contains(&t) {
        "ram-confirm"
    } else {
        "ram-choose"
    };
    let what = pick(s, name).unwrap().remove(0);
    let examples = ["Альбом за май", "Северное сияние", "Избранное", "Идеи для поездки"];
    match &mut s.review {
        Review::Choose(v) => {
            for (item, title) in v.iter_mut().zip(examples) {
                item.window.title = title.into();
            }
        }
        Review::Confirm(v) => v.window.title = examples[0].into(),
        _ => {}
    }
    let pane = Pane::new(g, s, what, 1345., 540., 2.10);
    let lens = surface(g, &paper, std::slice::from_ref(&pane), s).remove(0);
    let (photo, out) = pane.image(g, s, &lens, t);
    paint(g, &paper, |p| {
        copy_at(p, s, 155., 282., &[("Память", 40., 650, rgb(0xbab5ff)), ("Вы решаете,", 88., 650, PAPER), ("что закрыть", 88., 650, PAPER)], t);
        let a = appear(t - 0.40);
        let ui = Ui::new(p, s, CTX);
        ui.text("Liquid запросит подтверждение", rect(156., 626., 815., 60.), 37., 450, PAPER.alpha(0.9 * a));
        ui.text("для каждого окна", rect(156., 673., 815., 60.), 37., 450, PAPER.alpha(0.9 * a));
        composite(p, &pane, &photo, appear(t));
        if let Some(b) = out.spots.iter().find(|b| matches!(&b.act, Act::Review(crate::mem_review::Action::Review))) {
            let time = if name == "widget-memory" { 1.18 } else { 4.53 };
            focus(p, t - time, pane.bounds.x + b.r.cx() * pane.scale, pane.bounds.y + b.r.cy() * pane.scale, PAPER);
        }
        focus(p, t - 2.26, pane.bounds.x + 242. * pane.scale, pane.bounds.y + 183. * pane.scale, PAPER);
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

// The same boundaries drive both scene selection and cross-fades.
const CUTS: [f32; 7] = [3., 10.5, 17., 20.5, 25.5, 28., 30.];

fn motion(g: &Gfx, art: &[Rc<Bitmap>], cover: &Rc<Bitmap>, native: &[Rc<Bitmap>], shot: usize, sec: f32) -> Vec<u8> {
    let light = shot == 6;
    let accent = match shot {
        4 => rgb(0xbab5ff),
        2 | 5 => rgb(0x8ddbf4),
        6 => rgb(0xd04368),
        _ => rgb(0x4ade80),
    };
    let mut st = scene(!light, accent, cover);
    let elapsed = |index: usize| sec - CUTS[index - 1];
    match shot {
        0 => hero(g, &mut st, &art[0], sec, false),
        1 => folder(g, &mut st, &art[1], native, elapsed(1)),
        2 => presets(g, &mut st, &art[0], elapsed(2)),
        3 => settings(g, &mut st, &art[2], elapsed(3)),
        4 => memory(g, &mut st, &art[3], elapsed(4)),
        5 | 6 => controls(g, &mut st, &art[if light { 4 } else { 0 }], elapsed(5)),
        _ => hero(g, &mut st, &art[0], elapsed(7), true),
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
    for frame in 0..(DURATION * fps) {
        let t = frame as f32 / fps as f32;
        let section = CUTS.iter().filter(|&&b| b <= t).count();
        if section != shot {
            blend = last.take();
            shot = section;
            start = t;
        }
        let mut pixels = motion(&g, &art, &cover, &native, shot, t);
        if preview {
            os::image::save_png(&dir.join(format!("frame-{frame:02}.png")), &Pixels { w: W, h: H, bgra: pixels }).unwrap();
            continue;
        }
        if let Some(b) = &blend {
            let v = travel((t - start) / 0.42);
            if v < 1. {
                let top = Bitmap::new(W, H, pixels);
                pixels = g
                    .offscreen(W, H, 1., |p| {
                        let a = p.area();
                        p.image(b, a, 0., 1.);
                        p.image(&top, a, 0., v);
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
