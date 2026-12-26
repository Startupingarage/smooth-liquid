// Smooth Liquid. Added by Startupingarage on 2026-12-26. See CHANGES.md.
use super::{Shape, Source};
use windows::Graphics::RectInt32;
use windows::Win32::Graphics::Direct3D11::D3D11_BOX;

/// Half-open rectangle in physical pixels relative to one display.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub fn from_size(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { left: x, top: y, right: x.saturating_add(w), bottom: y.saturating_add(h) }
    }

    pub fn for_shape(shape: &Shape, scale: f32) -> Self {
        // Include the Gaussian kernel, lens travel, zoom and bilinear taps.
        // Large panels need more room than a 40 DIP bar.
        let r = shape.rect;
        let pad = (64.0 * scale + 0.05 * r.w.min(r.h) + 4.).ceil();
        Self { left: (r.x - pad).floor() as i32, top: (r.y - pad).floor() as i32, right: (r.right() + pad).ceil() as i32, bottom: (r.bottom() + pad).ceil() as i32 }
    }

    pub fn union(self, b: Self) -> Self {
        Self { left: self.left.min(b.left), top: self.top.min(b.top), right: self.right.max(b.right), bottom: self.bottom.max(b.bottom) }
    }

    pub fn clip(self, b: Self) -> Option<Self> {
        let a = Self { left: self.left.max(b.left), top: self.top.max(b.top), right: self.right.min(b.right), bottom: self.bottom.min(b.bottom) };
        (a.left < a.right && a.top < a.bottom).then_some(a)
    }

    pub fn relative_to(self, x: i32, y: i32) -> D3D11_BOX {
        D3D11_BOX { left: (self.left - x) as u32, top: (self.top - y) as u32, front: 0, right: (self.right - x) as u32, bottom: (self.bottom - y) as u32, back: 1 }
    }

    pub fn pixels(self) -> u64 {
        (self.right - self.left) as u64 * (self.bottom - self.top) as u64
    }
}

pub(super) fn update_damage(dirty: &mut Vec<Area>, shapes: &[Shape], previous: &[Shape], scale: f32) {
    dirty.retain(|d| shapes.iter().any(|s| d.clip(Area::for_shape(s, scale)).is_some()));

    // A window can stop animating in a gap before a pill expands into it.
    // Its latest frame still has the pixels that we skipped in that gap.
    // Only resample newly exposed glass, even if the outer view stayed put.
    for (index, shape) in shapes.iter().enumerate() {
        if previous.get(index) == Some(shape) {
            continue;
        }
        let next = Area::for_shape(shape, scale);
        if !previous.iter().any(|old| next.clip(Area::for_shape(old, scale)) == Some(next)) {
            dirty.push(next);
        }
    }
}

impl Source {
    pub(super) fn area(&self) -> Area {
        Area::from_size(self.x, self.y, self.w, self.h)
    }

    pub(super) fn damage(&self, delta: RectInt32) -> Option<Area> {
        Area::from_size(self.x.saturating_add(delta.X), self.y.saturating_add(delta.Y), delta.Width, delta.Height).clip(self.area())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;

    #[test]
    fn a_pill_can_expose_a_skipped_change_inside_a_stationary_dock() {
        let pill = |x, w| Shape { rect: rect(x, 950., w, 40.), radius: 20. };
        let old = [pill(20., 120.), pill(480., 160.), pill(1100., 120.)];
        let gap = Area::from_size(789, 960, 8, 8);
        let mut dirty = vec![gap];
        update_damage(&mut dirty, &old, &old, 1.);
        assert!(dirty.is_empty());
        for middle in [pill(480., 344.), pill(704., 160.)] {
            let next = [old[0], middle, old[2]];
            let view = |s: &[Shape]| s.iter().map(|p| Area::for_shape(p, 1.)).reduce(Area::union);
            assert_eq!(view(&old), view(&next));
            // The window stopped changing before the middle pill grew or moved.
            update_damage(&mut dirty, &next, &old, 1.);
            assert_eq!(dirty, vec![Area::for_shape(&middle, 1.)]);
            assert_eq!(dirty[0].clip(gap), Some(gap));
            dirty.clear();
            update_damage(&mut dirty, &next, &next, 1.);
            assert!(dirty.is_empty());
        }
    }

    #[test]
    fn shrinking_a_pill_keeps_the_existing_pixels_and_real_window_damage() {
        let old = [Shape { rect: rect(500., 920., 360., 40.), radius: 20. }];
        let next = [Shape { rect: rect(530., 920., 290., 40.), radius: 20. }];
        let relevant = Area::from_size(560, 945, 5, 5);
        let mut dirty = vec![Area::from_size(10, 10, 8, 8), relevant];
        update_damage(&mut dirty, &next, &old, 1.);
        assert_eq!(dirty, vec![relevant]);
    }

    #[test]
    fn dock_updates_only_a_strip_of_a_maximized_window() {
        let screen = Area::from_size(0, 0, 3840, 2160);
        let areas = [(1008., 2079., 389., 69.), (1409., 2084., 1023., 60.), (3000., 2084., 828., 60.)].map(|(x, y, w, h)| Area::for_shape(&Shape { rect: rect(x, y, w, h), radius: h / 2. }, 1.5));
        let band = areas.into_iter().reduce(Area::union).unwrap().clip(screen).unwrap();
        assert_eq!(band.bottom, 2160);
        assert!(band.top <= 2079 - 60 && band.pixels() < screen.pixels() / 12);
        assert!(band.clip(Area::from_size(1300, 1100, 900, 600)).is_none());
        assert!(band.clip(Area::from_size(2010, 2100, 60, 2)).is_some());
        assert!(band.clip(Area::from_size(0, 0, 3840, band.top)).is_none());
    }

    #[test]
    fn off_screen_source_keeps_the_correct_texture_origin() {
        let src = Source { hwnd: 1, x: -780, y: -11, w: 2860, h: 1462 };
        let surface = Area::from_size(0, 1300, 2560, 140);
        let visible = surface.clip(src.area()).unwrap();
        let region = visible.relative_to(src.x, src.y);
        assert_eq!((region.left, region.top, region.right, region.bottom), (780, 1311, 2860, 1451));
        let changed = src.damage(RectInt32 { X: 776, Y: 1421, Width: 24, Height: 16 }).unwrap();
        assert_eq!(visible.clip(changed), Some(Area::from_size(0, 1410, 20, 16)));
        assert!(src.damage(RectInt32 { X: 3000, Y: 0, Width: 24, Height: 16 }).is_none());
    }

    #[test]
    fn expanding_the_launcher_includes_its_whole_blur_margin() {
        let menu = Shape { rect: rect(968., 728., 960., 1327.), radius: 42. };
        let area = Area::for_shape(&menu, 1.5);
        assert!(area.left < 900 && area.top < 640 && area.right > 2000 && area.bottom > 2110);
        let clipped = area.clip(Area::from_size(0, 0, 3840, 2160)).unwrap();
        assert_eq!(clipped.bottom, 2160);
    }
}
