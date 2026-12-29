// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! A picker is a draft. Dragging its controls never writes the profile or updates other processes.
use crate::app::App;
use crate::state::{Field, State};
use crate::views::topic;
use smooth_compose::Bitmap;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Glass, Theme};
use smooth_core::Rect;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    Accent,
    Panel,
}
#[derive(Clone, Copy)]
pub enum Action {
    Open(Target),
    Preset(&'static str),
    ResetPanel,
    Apply,
    Discard,
    Wheel,
}
pub const SWATCHES: [&str; 20] = [
    "", "windows", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf", "#ffffff", "#000000", "#4d6695", "#70608f", "#955a7b", "#9a505d", "#a26643", "#9c843e",
    "#468464", "#397d78",
];

/// Hue and saturation live on the disc. The value is applied by a separate black overlay.
pub struct Picker {
    pub target: Target,
    pub wheel: Rc<Bitmap>,
    pub valid: bool,
    pub preview: Option<Color>,
    h: f32,
    s: f32,
    pub value: f32,
}

fn hsv(h: f32, s: f32, v: f32) -> Color {
    let l = v * (1. - s * 0.5);
    let span = l.min(1. - l);
    let sat = if span < 1e-6 { 0. } else { ((v - l) / span).clamp(0., 1.) };
    Color::from_hsl(h, sat, l)
}
fn coords(dx: f32, dy: f32) -> (f32, f32) {
    (dy.atan2(dx).to_degrees().rem_euclid(360.), dx.hypot(dy).min(1.))
}
fn parse(input: &str) -> Option<Color> {
    let s = input.trim();
    if s.contains(',') {
        let mut i = s.split(',').map(|s| s.trim().parse::<u8>().ok());
        let [r, g, b] = [i.next()??, i.next()??, i.next()??];
        return i.next().is_none().then(|| rgb(u32::from_be_bytes([0, r, g, b])));
    }
    let h = s.strip_prefix('#').unwrap_or(s);
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        3 => Color::parse(&h.chars().flat_map(|x| [x, x]).collect::<String>()),
        6 => Color::parse(h),
        _ => None,
    }
}
fn wheel() -> Rc<Bitmap> {
    const N: u32 = 256;
    let mut px = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let norm = |p: u32| (p as f32 + 0.5) * 2. / N as f32 - 1.;
            let (h, s) = coords(norm(x), norm(y));
            let c = hsv(h, s, 1.);
            let byte = |v: f32| (v * 255.).round() as u8;
            px.extend_from_slice(&[byte(c.b), byte(c.g), byte(c.r), 255]);
        }
    }
    Bitmap::new(N, N, px)
}

impl Picker {
    pub fn new(target: Target, c: Color) -> Self {
        let mut picker = Self { target, wheel: wheel(), valid: true, preview: None, h: 0., s: 0., value: 1. };
        picker.from_color(c);
        picker
    }
    fn from_color(&mut self, c: Color) {
        self.h = c.hsl().0;
        self.value = c.r.max(c.g).max(c.b);
        self.s = if self.value > 0. { 1. - c.r.min(c.g).min(c.b) / self.value } else { 0. };
    }
    pub fn color(&self) -> Color {
        hsv(self.h, self.s, self.value)
    }
    pub fn brightest(&self) -> Color {
        hsv(self.h, self.s, 1.)
    }
    fn sample(&mut self) {
        // Match the exact 8-bit RGB that Apply will persist.
        let c = self.color();
        let byte = |v: f32| (v * 255.).round() / 255.;
        self.preview = Some(Color { r: byte(c.r), g: byte(c.g), b: byte(c.b), a: 1. });
    }
    pub fn position(&self, area: Rect) -> (f32, f32) {
        let t = self.h.to_radians();
        (area.cx() + area.w * 0.5 * t.cos() * self.s, area.cy() + area.h * 0.5 * t.sin() * self.s)
    }
    fn point(&mut self, r: Rect, x: f32, y: f32) {
        (self.h, self.s) = coords(2. * (x - r.cx()) / r.w.max(1.), 2. * (y - r.cy()) / r.h.max(1.));
        if self.value < 0.002 {
            self.value = 1.;
        }
    }
}

/// Keep the stored RGB unchanged while protecting icons, labels and focus rings on both themes.
pub fn legible(mut c: Color, against: Color, ratio: f32) -> Color {
    let towards = if Color::WHITE.contrast(against) > Color::BLACK.contrast(against) { Color::WHITE } else { Color::BLACK };
    for _ in 0..32 {
        if c.contrast(against) >= ratio {
            break;
        }
        c = c.mix(towards, 0.07);
    }
    c
}
pub fn palette(dark: bool, accent: Color, tint: f32, solid: Option<Color>) -> Palette {
    let mut p = Palette::new(dark, accent, tint);
    if let Some(raw) = solid {
        p.solid = legible(raw, p.text, 9.);
    }
    let safe = legible(p.accent, p.solid, 3.);
    if safe != p.accent {
        let background = p.solid;
        p = Palette::new(dark, safe, tint);
        p.solid = background;
    }
    p
}

impl State {
    /// Resolve the same colors for a draft and a committed profile. Other
    /// processes only receive the committed palette, even on a delayed sync.
    pub fn theme_colors(&self, draft: bool) -> Palette {
        let look = &self.cfg.look;
        let dark = match look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => self.look.dark,
        };
        let sample = self.color_picker.as_ref().filter(|_| draft).and_then(|p| Some((p.target, p.preview?)));
        let accent = match sample {
            Some((Target::Accent, color)) => color,
            _ if look.accent == "windows" => self.look.accent.map(|c| smooth_core::color::readable(rgb(c))).unwrap_or(self.accent),
            _ => Color::parse(&look.accent).unwrap_or(self.accent),
        };
        let solid = if self.look.transparency && look.glass != Glass::Solid {
            None
        } else if let Some((Target::Panel, color)) = sample {
            Some(color)
        } else {
            Color::parse(&look.panel_color)
        };
        let p = palette(dark, accent, look.tint, solid);
        if look.glass == Glass::Widgets {
            p.for_widgets()
        } else {
            p
        }
    }
}

impl App {
    pub fn drop_color_preview(&mut self) {
        if self.st.color_picker.take().is_some() {
            self.st.pal = self.st.theme_colors(false);
            self.dirty |= topic::VIEW;
        }
    }

    pub fn color_action(&mut self, action: Action) {
        self.set_field(None);
        match action {
            Action::Open(target) => {
                if self.st.color_picker.as_ref().is_some_and(|p| p.target == target) {
                    self.st.color_picker = None;
                } else {
                    let l = &self.st.cfg.look;
                    let raw = match target {
                        Target::Accent => Color::parse(&l.accent).unwrap_or(self.st.pal.accent),
                        Target::Panel => Color::parse(&l.panel_color).unwrap_or(self.st.pal.solid),
                    };
                    self.st.color_picker = Some(Picker::new(target, raw));
                    self.st.drafts.entry(Field::Hex).or_default().set(&raw.hex());
                }
            }
            Action::Wheel => return,
            Action::Preset(hex) => {
                self.st.color_picker = None;
                self.set(|c| c.look.accent = hex.into());
            }
            Action::ResetPanel => {
                self.st.color_picker = None;
                self.set(|c| c.look.panel_color.clear());
            }
            Action::Discard => self.st.color_picker = None,
            Action::Apply => {
                if !self.st.color_picker.as_ref().is_some_and(|p| p.valid) {
                    return;
                }
                let p = self.st.color_picker.take().unwrap();
                self.set(|c| match p.target {
                    Target::Accent => c.look.accent = p.color().hex(),
                    Target::Panel => c.look.panel_color = p.color().hex(),
                });
            }
        }
        self.st.pal = self.st.theme_colors(true);
        self.dirty |= topic::VIEW;
    }
    pub fn color_input(&mut self) {
        let c = parse(self.st.draft(Field::Hex));
        if let Some(p) = &mut self.st.color_picker {
            p.valid = c.is_some();
            if let Some(c) = c {
                p.from_color(c);
                p.preview = Some(c);
                self.st.pal = self.st.theme_colors(true);
            }
            self.dirty |= topic::EDIT;
        }
    }
    pub fn color_drag(&mut self, point: Option<(Rect, f32, f32)>, v: f32) {
        self.set_field(None);
        if let Some(p) = &mut self.st.color_picker {
            if let Some((r, x, y)) = point {
                p.point(r, x, y);
            } else {
                p.value = v.clamp(0., 1.);
            }
            p.valid = true;
            p.sample();
            self.st.drafts.entry(Field::Hex).or_default().set(&p.color().hex());
            self.st.pal = self.st.theme_colors(true);
            self.dirty |= topic::EDIT;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_roundtrips_neutrals_and_clamps_the_rim() {
        let mut p = Picker::new(Target::Accent, Color::BLACK);
        for hex in SWATCHES[2..].iter().chain(["#012345", "#123f42", "#131313", "#fffffe"].iter()) {
            p.from_color(parse(hex).unwrap());
            assert_eq!(p.color().hex(), *hex);
        }
        let r = smooth_core::rect(10., 10., 100., 100.);
        p.point(r, 210., 60.);
        assert_eq!(p.position(r), (110., 60.));
        p.point(r, 60., 60.);
        assert_eq!(p.s, 0.);
        assert_eq!(parse(" 255, 0, 204 "), parse("#f0C"));
        for s in ["##ffffff", "#ff", "12345z", "-1,2,3", "256,0,0", "1,2,3,4", "1,2", "йцу", ""] {
            assert_eq!(parse(s), None, "{s}")
        }
    }
    #[test]
    fn dragging_previews_the_same_accent_as_apply_without_touching_the_profile() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: Some(0x4466ee) };
        let mut st = State::new(Default::default(), look);
        for dark in [true, false] {
            st.look.dark = dark;
            st.cfg.look.theme = Theme::Auto;
            for saved in ["", "windows", "#4ade80"] {
                st.cfg.look.accent = saved.into();
                let original = st.cfg.clone();
                let base = st.theme_colors(false);
                st.color_picker = Some(Picker::new(Target::Accent, base.accent));
                assert_eq!(base, st.theme_colors(true));
                for (x, y, v) in [(97., 48., 1.), (50., 50., 0.), (22., 30., 0.9), (50., 50., 1.)] {
                    let p = st.color_picker.as_mut().unwrap();
                    p.point(smooth_core::rect(0., 0., 100., 100.), x, y);
                    p.value = v;
                    p.sample();
                    let hex = p.color().hex();
                    let preview = st.theme_colors(true);
                    assert_ne!(preview, base);
                    assert_eq!(base, st.theme_colors(false));
                    assert!(st.cfg == original);
                    st.cfg.look.accent = hex;
                    assert_eq!(preview, st.theme_colors(false));
                    st.cfg = original.clone();
                }
                st.color_picker = None;
                assert_eq!(base, st.theme_colors(true));
            }
        }
    }

    #[test]
    fn panel_color_preview_keeps_the_accent_and_restores_the_original() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.look.glass = Glass::Solid;
        st.cfg.look.accent = "#ffffff".into();
        st.cfg.look.panel_color = "#15161c".into();
        let base = st.theme_colors(false);
        let mut p = Picker::new(Target::Panel, parse("#232840").unwrap());
        p.sample();
        st.color_picker = Some(p);
        assert_eq!(st.theme_colors(true).solid.hex(), "#232840");
        assert_eq!(st.theme_colors(true).accent, base.accent);
        assert_eq!(st.theme_colors(false), base);
        st.color_picker = None;
        assert_eq!(st.theme_colors(true), base);
    }

    #[test]
    fn all_swatch_pairs_keep_controls_visible() {
        for dark in [false, true] {
            for x in &SWATCHES[2..] {
                for y in &SWATCHES[2..] {
                    let p = palette(dark, parse(x).unwrap(), 0.55, parse(y));
                    assert!(p.accent.contrast(p.solid) >= 3., "{dark} {x} {y}");
                    assert!(p.text.contrast(p.solid) >= 9.);
                }
            }
        }
    }
}
