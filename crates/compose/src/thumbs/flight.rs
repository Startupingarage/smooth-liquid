// Smooth Liquid. Added by Startupingarage on 2026-12-29. See CHANGES.md.
//! A short DirectComposition transform of a live DWM visual. The existing dock
//! target is used, with neither a second HWND nor a saved bitmap of another app.
use super::*;
use std::time::Duration;

pub struct Flight {
    device: IDCompositionDesktopDevice,
    root: IDCompositionVisual2,
    visual: IDCompositionVisual2,
    id: isize,
}
impl Drop for Flight {
    fn drop(&mut self) {
        unsafe {
            let _ = self.root.RemoveVisual(&self.visual);
            let _ = DwmUnregisterThumbnail(self.id);
            let _ = self.device.Commit();
        }
    }
}

#[derive(Clone, Copy)]
pub struct Journey {
    pub frame: Rect,
    pub icon: Rect,
    pub restoring: bool,
    pub bottom: bool,
    pub taper: bool,
    pub duration: Duration,
}
const STEPS: usize = 16;
impl Journey {
    // The edge nearest the dock reaches the icon first. Map the source to a
    // trapezoid in homogeneous coordinates without slicing the picture.
    fn at(self, u: f32, src: (f32, f32)) -> [f32; 7] {
        let v = if self.restoring { 1. - u } else { u };
        let t = v * v * (3. - 2. * v);
        let curve = 4. * t * (1. - t);
        let bend = if self.taper { curve } else { 0. };
        let from = self.frame;
        let to = self.icon;
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let width = mix(from.w, to.w);
        let x = mix(from.cx(), to.cx());
        let y = mix(from.y, to.y);
        let end = mix(from.bottom(), to.bottom());
        let near = width * (1. - 0.65 * bend);
        let far = width * (1. + 0.19 * bend);
        let drift = (to.cx() - from.cx()) * 0.123 * bend;
        let (top, bottom, delta) = if self.bottom { (far, near, drift) } else { (near, far, -drift) };
        let ratio = top / bottom.max(1.);
        let left = x - delta - top * 0.5;
        let other = x + delta - bottom * 0.5;
        // Apply perspective after scaling. The weight is positive at both ends.
        let alpha = (1. - (t / 0.93).min(1.).powi(3)) * (if self.restoring { (1. - u.powi(6)).max(0.) } else { 1. });
        [top / src.0, (ratio * other - left) / src.1, (ratio * end - y) / src.1, (ratio - 1.) / src.1, left, y, alpha]
    }
    unsafe fn animate(&self, tree: &Tree, node: &IDCompositionVisual2, src: (f32, f32)) -> Result<()> {
        let group = tree.dev.CreateEffectGroup()?;
        let matrix = tree.dev.CreateMatrixTransform3D()?;
        let seconds = self.duration.as_secs_f64();
        let delta = seconds / STEPS as f64;
        let keys: [[f32; 7]; STEPS + 1] = std::array::from_fn(|i| self.at(i as f32 / STEPS as f32, src));
        let animate = |col: usize| -> Result<IDCompositionAnimation> {
            let a = tree.dev.CreateAnimation()?;
            for i in 0..STEPS {
                let x = keys[i][col];
                a.AddCubic(i as f64 * delta, x, (keys[i + 1][col] - x) / delta as f32, 0., 0.)?;
            }
            a.End(seconds, keys[STEPS][col])?;
            Ok(a)
        };
        for (index, (r, c)) in [(0, 0), (1, 0), (1, 1), (1, 3), (3, 0), (3, 1)].into_iter().enumerate() {
            matrix.SetMatrixElement(r, c, &animate(index)?)?;
        }
        matrix.SetMatrixElement2(2, 2, 1.)?;
        matrix.SetMatrixElement2(3, 3, 1.)?;
        group.SetOpacity(&animate(6)?)?;
        group.SetTransform3D(&matrix)?;
        node.SetEffect(&group)
    }
}
impl Thumbs {
    /// Unsupported composition paths are intentionally left to Windows.
    pub fn flight(&mut self, src: isize, route: Journey) -> Option<Flight> {
        if route.duration.is_zero() || route.frame.w <= 1. || route.frame.h <= 1. || route.icon.w <= 1. || route.icon.h <= 1. {
            return None;
        }
        let f = shared()?;
        let win = self.win;
        let tree = self.tree()?;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            let _ = DwmUnregisterThumbnail(plain);
            if size.cx <= 1 || size.cy <= 1 {
                return None;
            }
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            const ENABLE_3D: u32 = 0x400_0000;
            let info = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                rcDestination: whole,
                rcSource: whole,
                opacity: 255,
                fVisible: true.into(),
                ..Default::default()
            };
            let mut raw = std::ptr::null_mut();
            let mut id = 0;
            let visual = tree.dev.CreateVisual().ok()?;
            if f(win, source, 2, &info, tree.dev.as_raw(), &mut raw, &mut id).is_err() || raw.is_null() {
                if id != 0 {
                    let _ = DwmUnregisterThumbnail(id);
                }
                if !raw.is_null() {
                    drop(IUnknown::from_raw(raw));
                }
                return None;
            }
            let raw = IUnknown::from_raw(raw);
            let link = Flight { root: tree.host.clone(), device: tree.dev.clone(), visual, id };
            let pic: IDCompositionVisual2 = raw.cast().ok()?;
            link.visual.AddVisual(&pic, false, None).ok()?;
            route.animate(tree, &link.visual, (size.cx as f32, size.cy as f32)).ok()?;
            tree.host.AddVisual(&link.visual, true, None).ok()?;
            tree.dev.Commit().ok()?;
            Some(link)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edges_meet_the_icon_and_reverse_without_flipping_the_image() {
        for bottom in [false, true] {
            let frame = rect(100., 120., 1600., 900.);
            let icon = rect(723., if bottom { 1022. } else { 7. }, 34., 34.);
            for taper in [false, true] {
                for restoring in [false, true] {
                    let route = Journey { frame, icon, bottom, taper, restoring, duration: Duration::from_millis(170) };
                    for i in 0..=64 {
                        let [a, b, c, d, e, f, alpha] = route.at(i as f32 / 64., (1600., 900.));
                        let project = |x: f32, y: f32| ((a * x + b * y + e) / (1. + d * y), (c * y + f) / (1. + d * y));
                        let (x, y) = project(0., 0.);
                        let (l, v) = project(0., 900.);
                        let (r, _) = project(1600., 900.);
                        assert!(x.is_finite() && l.is_finite() && y < v && r > l && 1. + d * 900. > 0.);
                        assert!((0.0..=1.0).contains(&alpha));
                        if i == 0 || i == 64 {
                            let end = if (i == 64) ^ restoring { icon } else { frame };
                            assert!((end.x - x).abs() < 0.01 && (end.y - y).abs() < 0.01);
                            assert!((end.right() - r).abs() < 0.01 && (end.bottom() - v).abs() < 0.01);
                        } else if i == 32 && taper {
                            assert_eq!((r - l) < a * 1600., bottom);
                        }
                    }
                }
            }
        }
    }
}
