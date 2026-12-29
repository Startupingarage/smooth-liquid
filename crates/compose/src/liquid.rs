// Smooth Liquid. Added by Startupingarage on 2026-12-26. See CHANGES.md.
//! Refraction of a monitor-local wallpaper through a rounded, polished bevel.
//! Positions and radii are physical pixels. Cache the result at rest, then let
//! Composition stretch the surface while its shape springs into place.
use crate::{Bitmap, Gfx, Layer, Shape};
use std::rc::Rc;
use windows::core::Result;

pub struct Lens {
    scene: Rc<Bitmap>,
    soft: Rc<Bitmap>,
    pub layer: Layer,
    pub(crate) output: crate::live::Target,
    pub gpu: bool,
    pub device_render: bool,
    pub(crate) last: Option<Shape>,
}

impl Lens {
    pub fn new(gfx: &Rc<Gfx>, scene: Rc<Bitmap>, soft: Rc<Bitmap>) -> Result<Self> {
        Ok(Self { scene, soft, layer: gfx.layer()?, output: None, device_render: false, gpu: false, last: None })
    }

    pub fn update(&mut self, shape: Shape) -> Result<()> {
        if self.last == Some(shape) && !self.layer.stale() {
            return Ok(());
        }
        let r = shape.rect;
        if r.w < 1.0 || r.h < 1.0 {
            return Ok(());
        }
        // Large menus have little curvature in the middle. Bound their upload cost.
        let k = (640000. / (r.w * r.h)).sqrt().min(1.0);
        let w = (r.w * k).ceil().clamp(1., 4096.) as u32;
        let h = (r.h * k).ceil().clamp(1., 4096.) as u32;
        let data = render(&self.scene, &self.soft, shape, w, h);
        self.layer.paint(w as f32, h as f32, 1., |p| p.raw(w, h, &data))?;
        self.layer.stretch()?;
        self.gpu = false;
        self.last = Some(shape);
        Ok(())
    }
}

fn sample(b: &Bitmap, x: f32, y: f32, ch: usize) -> f32 {
    let x = (x - 0.5).clamp(0., (b.w - 1) as f32);
    let y = (y - 0.5).clamp(0., (b.h - 1) as f32);
    let (i, j) = (x as u32, y as u32);
    let (u, v) = ((i + 1).min(b.w - 1), (j + 1).min(b.h - 1));
    let px = |a, bj| b.bgra[((bj * b.w + a) * 4u32) as usize + ch] as f32;
    let row = |a| px(i, a) + (px(u, a) - px(i, a)) * x.fract();
    row(j) + (row(v) - row(j)) * y.fract()
}

fn render(b: &Bitmap, soft: &Bitmap, s: Shape, w: u32, h: u32) -> Vec<u8> {
    let r = s.rect;
    let (a, d) = (r.w * 0.5, r.h * 0.5);
    let radius = s.radius.max(0.).min(a.min(d));
    let panel = ((r.h - 100.) / 160.).clamp(0., 1.);
    let bevel = (radius * (0.76 + 0.32 * panel)).clamp(2., 21. + 26. * panel).min(a.min(d));
    let sx = soft.w as f32 / b.w as f32;
    let sy = soft.h as f32 / b.h as f32;
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for j in 0..h {
        let y = (j as f32 + 0.5) * r.h / h as f32 - d;
        for i in 0..w {
            let x = (i as f32 + 0.5) * r.w / w as f32 - a;
            let (qx, qy) = (x.abs() - a + radius, y.abs() - d + radius);
            let (u, v) = (qx.max(0.), qy.max(0.));
            let len = (u * u + v * v).sqrt();
            let depth = (radius - len - qx.max(qy).min(0.)).max(0.);
            let (nx, ny) = if len > 0.0001 {
                (x.signum() * u / len, y.signum() * v / len)
            } else if qx > qy {
                (x.signum(), 0.)
            } else {
                (0., y.signum())
            };
            // Snell's law, air to glass. The slope flattens at the inner seam.
            let t = (1. - depth / bevel).max(0.);
            let sin_i = t * 0.975;
            let sin_r = sin_i / 1.49;
            let cos_i = (1. - sin_i * sin_i).sqrt();
            let cos_r = (1. - sin_r * sin_r).sqrt();
            let bend = bevel * 0.97 * (sin_i * cos_r - cos_i * sin_r) / (cos_i * cos_r + sin_i * sin_r);
            let light = -0.55 * nx - 0.835 * ny;
            let spec = light.max(0.).powi(5);
            let edge = (1. - depth / 2.1).max(0.);
            // A single reflection at the outer lip. Keep the two background
            // sources at a stable ratio across small islands, even on high contrast wallpaper.
            // The broad face is slightly convex. Vary magnification along the
            // tangent too, so a horizon curves at a vertical edge.
            let roll = t * t * (3. - 2. * t);
            let across = x * ny - y * nx;
            let arc = roll * across * (0.075 + 0.047 * panel) / (1. + across.abs() / 850.);
            let mx = x * 0.966 - ny * arc;
            let my = y * 0.966 + nx * arc;
            let glow = edge * (0.012 + 0.115 * spec) + t.powi(4) * 0.011 * spec;
            let clear = ((1. - depth / bevel) / 0.94).clamp(0., 1.);
            let diffuse = (1. - clear.powf(2.6 - 1.2 * panel)) * (0.78 + 0.16 * panel);
            let alpha = 0.46 + 0.07 * panel + 0.055 * t.powi(4) + 0.40 * panel * roll;
            for ch in 0..3 {
                let shift = bend * [1.052, 1., 0.948][ch];
                let (u, v) = (r.cx() + mx - nx * shift, r.cy() + my - ny * shift);
                let sharp = sample(b, u, v, ch);
                let value = sharp + diffuse * (sample(soft, u * sx, v * sy, ch) - sharp);
                let transmitted = value * (1. - 0.19 * t * (1. - spec));
                out.push(((transmitted + (255. - transmitted) * glow) * alpha).round() as u8);
            }
            out.push((255. * alpha).round() as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;
    #[test]
    fn bends_a_stripe_towards_the_left_rim() {
        let data = (0..100 * 50).flat_map(|i| if (10..16).contains(&(i % 100)) { [255, 255, 255, 255] } else { [0, 0, 0, 255] }).collect();
        let b = Bitmap::new(100, 50, data);
        let px = render(&b, &b, Shape { rect: rect(0., 0., 100., 50.), radius: 24. }, 100, 50);
        let stripe = &px[(25 * 100 + 2) * 4..];
        // Test the refracted colour independently of premultiplied opacity.
        assert!(u32::from(stripe[1]) * 255 > 170 * u32::from(stripe[3]));
        assert_eq!(px[(25 * 100 + 50) * 4], 0);
    }
    #[test]
    fn no_inner_opacity_band_on_small_islands() {
        let b = Bitmap::new(1, 1, vec![255; 4]);
        for h in [40, 60, 80] {
            let px = render(&b, &b, Shape { rect: rect(0., 0., 140., h as f32), radius: h as f32 / 2. }, 140, h);
            let alpha = |y: u32| px[((y * 140 + 70) * 4 + 3) as usize];
            for y in 4..h / 2 {
                assert!(alpha(y).abs_diff(alpha(h / 2)) <= 6);
                assert!(alpha(y).abs_diff(alpha(y + 1)) <= 2);
            }
        }
    }
    #[test]
    fn horizon_curves_at_both_sides_of_a_panel() {
        let data = (0..640 * 400).flat_map(|i| if i / 640 >= 320 { [255; 4] } else { [0, 0, 0, 255] }).collect();
        let b = Bitmap::new(640, 400, data);
        let px = render(&b, &b, Shape { rect: rect(0., 0., 640., 400.), radius: 34. }, 640, 400);
        let horizon = |x: usize| {
            (275..390)
                .find(|y| {
                    let at = (y * 640 + x) * 4;
                    px[at] > px[at + 3] / 2
                })
                .unwrap()
        };
        assert!(horizon(7) >= horizon(320) + 9);
        assert!(horizon(632) >= horizon(320) + 9);
    }
    #[test]
    fn diffusion_fades_out_at_the_lip() {
        let dark = Bitmap::new(1, 1, vec![0, 0, 0, 255]);
        let bright = Bitmap::new(1, 1, vec![255; 4]);
        let s = Shape { rect: rect(0., 0., 80., 40.), radius: 20. };
        let base = render(&dark, &dark, s, 80, 40);
        let glass = render(&dark, &bright, s, 80, 40);
        assert_eq!(base[40 * 4], glass[40 * 4]);
        assert!(glass[(20 * 80 + 40) * 4] > 75);
    }
    #[test]
    fn specular_edges_and_clamped_sampling() {
        let b = Bitmap::new(1, 1, vec![0, 0, 0, 255]);
        let px = render(&b, &b, Shape { rect: rect(-12., -8., 80., 40.), radius: 20. }, 80, 40);
        let centre = px[(80 * 20 + 40) * 4];
        let top = px[40 * 4];
        let bottom = px[(80 * 39 + 40) * 4];
        assert!((centre + 3..=centre + 14).contains(&top));
        assert!(bottom.abs_diff(centre) <= 3);
        assert!(px.chunks_exact(4).all(|p| p[..3].iter().all(|v| *v <= p[3])));
    }
}

#[cfg(test)]
#[test]
fn preview_on_calibration_grid() {
    use smooth_shapes::rect;
    let Some(path) = std::env::var_os("SMOOTH_GRID_PREVIEW") else { return };
    let mut scene = Vec::new();
    for y in 0..180 {
        for x in 0..600 {
            let b = if y % 24 < 2 || x % 24 < 2 {
                [220, 210, 210, 255]
            } else if (x + y) / 100 % 2 == 0 {
                [144, 78, 35, 255]
            } else {
                [84, 92, 190, 255]
            };
            scene.extend_from_slice(&b);
        }
    }
    let b = Bitmap::new(600, 180, scene);
    // Approximate the monitor's low-frequency layer for the synthetic grid.
    let mut low = b.bgra.clone();
    for _ in 0..3 {
        for step in [4usize, 2400] {
            let prev = low.clone();
            for i in step * 5..low.len() - step * 5 {
                low[i] = ((0..11).map(|k| prev[i + k * step - step * 5] as u32).sum::<u32>() / 11) as u8;
            }
        }
    }
    let soft = Bitmap::new(600, 180, low);
    let mut frame = b.bgra.clone();
    for (x, w) in [(25, 100), (139, 316), (469, 106)] {
        let s = Shape { rect: rect(x as f32, 42., w as f32, 96.), radius: 48. };
        let pixels = render(&b, &soft, s, w, 96);
        for j in 0..96 {
            for i in 0..w {
                let edge = (i.min(w - 1 - i) as f32 + 0.5 - 48.).min(0.);
                if edge * edge + (j as f32 - 47.5).powi(2) > 48. * 48. {
                    continue;
                }
                let at = ((j * w + i) * 4) as usize;
                let dst = (((j + 42) * 600 + i + x) * 4) as usize;
                for ch in 0..3 {
                    frame[dst + ch] = (pixels[at + ch] as f32 + frame[dst + ch] as f32 * (1. - pixels[at + 3] as f32 / 255.)) as u8;
                }
            }
        }
    }
    std::fs::write(path, frame).unwrap();
}
