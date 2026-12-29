// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! The picture stays read-only. Preview and export share the same screen geometry.
//! All file, WIC, COM and WinRT work here runs on demand, off the window thread.
use crate::{
    image::{self, Pixels},
    util::Monitor,
};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::{E_FAIL, GENERIC_READ};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{DWPOS_SPAN, DWPOS_TILE};

pub type Size = (u32, u32);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Fill,
    Fit,
    Actual,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub mode: Mode,
    /// Relative position across the available crop or the letterbox margins.
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}
impl Default for Frame {
    fn default() -> Self {
        Self { mode: Mode::Fill, x: 0.5, y: 0.5, zoom: 1. }
    }
}
impl Frame {
    /// Image bounds in screen pixels. Can extend outside the screen.
    pub fn layout(self, (iw, ih): Size, (sw, sh): Size) -> (f32, f32, f32, f32) {
        let sx = sw as f32 / iw.max(1) as f32;
        let sy = sh as f32 / ih.max(1) as f32;
        let k = match self.mode {
            Mode::Fit => sx.min(sy),
            Mode::Fill => sx.max(sy),
            Mode::Actual => 1.,
        } * self.zoom.clamp(1., 4.);
        let w = (iw as f32 * k).max(1.);
        let h = (ih as f32 * k).max(1.);
        let x = (sw as f32 - w) * self.x.clamp(0., 1.);
        let y = (sh as f32 - h) * self.y.clamp(0., 1.);
        (x, y, w, h)
    }
}
const MAX_PIXELS: u64 = 36_000_000;
pub fn monitor_size(m: &Monitor) -> Size {
    (m.w.max(1) as u32, m.h.max(1) as u32)
}
fn decode(path: &Path) -> Result<(IWICImagingFactory, IWICBitmapSource, Size)> {
    unsafe {
        let f = image::wic()?;
        let decoder = f.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w > 65536 || h > 65536 || u64::from(w) * u64::from(h) > 160_000_000 {
            return Err(E_FAIL.into());
        }
        Ok((f, frame.cast()?, (w, h)))
    }
}
pub fn preview(path: &Path) -> Result<(Size, Pixels)> {
    let (f, src, sz) = decode(path)?;
    Ok((sz, image::copy_out(&f, &src, 1120)?))
}

fn render(path: &Path, expected: Size, (sw, sh): Size, frame: Frame) -> Result<Pixels> {
    if sw == 0 || sh == 0 || u64::from(sw) * u64::from(sh) > MAX_PIXELS {
        return Err(E_FAIL.into());
    }
    let (f, mut src, (iw, ih)) = decode(path)?;
    if (iw, ih) != expected {
        return Err(E_FAIL.into());
    }
    let (x, y, w, h) = frame.layout((iw, ih), (sw, sh));
    let axis = |pos: f32, extent: f32, source: u32, screen: u32| {
        let first = ((-pos).max(0.) / extent * source as f32).round() as u32;
        let first = first.min(source - 1);
        let last = (((screen as f32 - pos) / extent * source as f32).round() as u32).clamp(first + 1, source);
        let px = (pos.max(0.).round() as u32).min(screen - 1);
        let dst = ((extent.round() as u32).max(1)).min(screen - px);
        (first as i32, (last - first) as i32, px, dst)
    };
    let (a, c, dx, dw) = axis(x, w, iw, sw);
    let (b, d, dy, dh) = axis(y, h, ih, sh);
    unsafe {
        // Crop before resizing so a zoomed-in 4K screen never needs a 16K bitmap.
        if (c as u32, d as u32) != (iw, ih) {
            let clip = f.CreateBitmapClipper()?;
            clip.Initialize(&src, &WICRect { X: a, Y: b, Width: c, Height: d })?;
            src = clip.cast()?;
        }
        if (c as u32, d as u32) != (dw, dh) {
            let scaler = f.CreateBitmapScaler()?;
            let mode = if dw < c as u32 || dh < d as u32 { WICBitmapInterpolationModeFant } else { WICBitmapInterpolationModeHighQualityCubic };
            scaler.Initialize(&src, dw, dh, mode)?;
            src = scaler.cast()?;
        }
        let conv = f.CreateFormatConverter()?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let mut bgra = [0u8, 0, 0, 255].repeat((sw * sh) as usize);
        let begin = ((dy * sw + dx) * 4) as usize;
        let end = begin + (((dh - 1) * sw + dw) * 4) as usize;
        conv.CopyPixels(std::ptr::null(), sw * 4, &mut bgra[begin..end])?;
        // A premultiplied pixel with alpha set to 255 is its composition over black.
        for alpha in bgra[3..].iter_mut().step_by(4) {
            *alpha = 255;
        }
        Ok(Pixels { w: sw, h: sh, bgra })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Desktop,
    Lock,
}

fn current_lock_image() -> Option<PathBuf> {
    use windows::Foundation::Uri;
    let uri = windows::System::UserProfile::LockScreen::OriginalImageFile().ok()?;
    if !uri.SchemeName().ok()?.to_string_lossy().eq_ignore_ascii_case("file") {
        return None;
    }
    let path = Uri::UnescapeComponent(&uri.Path().ok()?).ok()?.to_string_lossy();
    let local = path.strip_prefix('/').unwrap_or(&path);
    (local.as_bytes().get(1) == Some(&b':')).then(|| PathBuf::from(local.replace('/', "\\")))
}
fn lock_image(path: &Path) -> Result<bool> {
    use windows::Storage::StorageFile;
    use windows::System::UserProfile::{LockScreen, UserProfilePersonalizationSettings as Personalize};
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
    // The personalization API reports support but returns false for an
    // unpackaged Win32 client on Windows 10 22H2. The x64 lock screen API
    // accepts the same file. Both calls run under the current user.
    if LockScreen::SetImageFileAsync(&file).and_then(|op| op.join()).is_ok() {
        return Ok(true);
    }
    if !Personalize::IsSupported()? {
        return Ok(false);
    }
    Personalize::Current()?.TrySetLockScreenImageAsync(&file)?.join()
}
fn desktop_image(path: &Path, m: &Monitor) -> Result<bool> {
    let d = super::desktop()?;
    unsafe {
        // A span or a tiled arrangement belongs to all screens. Do not silently
        // change its global mode just to edit a single display.
        if matches!(d.GetPosition()?, DWPOS_SPAN | DWPOS_TILE) && d.GetMonitorDevicePathCount()? > 1 {
            return Ok(false);
        }
        for i in 0..d.GetMonitorDevicePathCount()? {
            let id = d.GetMonitorDevicePathAt(i)?;
            let mon = PCWSTR(id.0);
            let area = d.GetMonitorRECT(mon);
            let here = area.is_ok_and(|r| (r.left, r.top, r.right - r.left, r.bottom - r.top) == (m.x, m.y, m.w, m.h));
            let changed = if here { d.SetWallpaper(mon, &HSTRING::from(path.as_os_str())).is_ok() } else { false };
            CoTaskMemFree(Some(id.0 as _));
            if here {
                return Ok(changed);
            }
        }
        Ok(false)
    }
}

/// Keep only two alternating, app-managed renditions for each display. Never
/// encode into an input file. A failed operation leaves the current image intact.
pub fn apply(source: &Path, expected: Size, frame: Frame, m: &Monitor, target: Target) -> Result<bool> {
    let dir = crate::util::data_dir().join("rendered-wallpaper");
    std::fs::create_dir_all(&dir).map_err(|_| Error::from(E_FAIL))?;
    let name = if target == Target::Lock { "lock".to_owned() } else { format!("desktop-{}-{}", m.x, m.y) };
    let slot = |i: u8| dir.join(format!("{name}-{i}.png"));
    let old = match target {
        Target::Lock => current_lock_image(),
        Target::Desktop => match super::current(m.x, m.y) {
            super::Picture::File(p) => Some(PathBuf::from(p)),
            _ => None,
        },
    };
    let same = |p: &Path, q: &Path| p == q || p.to_string_lossy().eq_ignore_ascii_case(&q.to_string_lossy()) || p.canonicalize().is_ok_and(|a| q.canonicalize().is_ok_and(|b| a == b));
    let output = [slot(0), slot(1)].into_iter().find(|p| !same(p, source) && !old.as_ref().is_some_and(|o| same(p, o))).ok_or(Error::from(E_FAIL))?;
    let frame = render(source, expected, monitor_size(m), frame)?;
    // Replace our private output with a complete PNG. A stale rendition cannot
    // change the original, even when the latter is linked to an earlier one.
    let pending = dir.join(format!("{name}.{}-{}.png", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
    if pending.exists() || same(&pending, source) {
        return Err(E_FAIL.into());
    }
    image::save_png(&pending, &frame)?;
    std::fs::rename(pending, &output).map_err(|_| Error::from(E_FAIL))?;
    match target {
        Target::Desktop => desktop_image(&output, m),
        Target::Lock => lock_image(&output),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "explicit disposable Windows VM only, applies an image on its single display"]
    fn guest_wallpaper_round_trip() {
        use crate::util;
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        let dir = util::data_dir();
        assert_eq!(std::env::var("SMOOTH_TEST").as_deref(), Ok("1"));
        assert_eq!(std::env::var("SMOOTH_DISPOSABLE_GUEST").as_deref(), Ok("desktop-test"));
        assert_eq!(dir, Path::new(r"C:\LiquidTest\wallpaper"));
        assert!(dir.join("guest.marker").is_file());
        assert_eq!(util::monitors().len(), 1);
        let m = util::monitors().remove(0);
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        }
        let original = include_bytes!("../../../../artwork/sea.png");
        let source = dir.join("sample.png");
        std::fs::write(&source, original).unwrap();
        let before = super::super::current(m.x, m.y);
        let (size, _) = preview(&source).unwrap();
        let mut paths = Vec::new();
        for mode in [Mode::Fill, Mode::Fit, Mode::Actual] {
            assert!(apply(&source, size, Frame { mode, ..Frame::default() }, &m, Target::Desktop).unwrap());
            let super::super::Picture::File(now) = super::super::current(m.x, m.y) else { panic!("no wallpaper") };
            let now = PathBuf::from(now);
            assert!(now.starts_with(dir.join("rendered-wallpaper")), "wrong output path");
            assert_eq!(preview(&now).unwrap().0, monitor_size(&m));
            paths.push(now);
        }
        assert_ne!(paths[0], paths[1]);
        assert_eq!(paths[0], paths[2]);
        if let super::super::Picture::File(old) = before {
            assert!(desktop_image(Path::new(&old), &m).unwrap());
        }
        let lock_dir = dir.join("rendered-wallpaper");
        let mut last = current_lock_image();
        for index in 0..2 {
            let frame = Frame { zoom: 1.0 + index as f32, ..Frame::default() };
            assert!(apply(&source, size, frame, &m, Target::Lock).unwrap());
            let current = current_lock_image().expect("lock image");
            assert!(current.starts_with(&lock_dir), "{current:?}");
            assert_ne!(last.as_ref(), Some(&current));
            last = Some(current);
        }
        println!("Desktop round trip, 3 modes. Lock screen result verified twice");
        assert_eq!(std::fs::read(&source).unwrap(), original);
    }
    #[test]
    fn frame_tracks_corners_and_shows_all_of_fit() {
        let mut f = Frame::default();
        assert_eq!(f.layout((400, 100), (200, 100)), (-100., 0., 400., 100.));
        f.x = 0.;
        assert_eq!(f.layout((400, 100), (200, 100)).0, 0.);
        f.x = 1.;
        assert_eq!(f.layout((400, 100), (200, 100)).0, -200.);
        f.mode = Mode::Fit;
        assert_eq!(f.layout((400, 100), (200, 100)), (0., 25., 200., 50.));
        f.mode = Mode::Actual;
        assert_eq!(f.layout((300, 100), (200, 100)), (-100., 0., 300., 100.));
        for mode in [Mode::Fill, Mode::Fit, Mode::Actual] {
            for src in [(1, 1000), (401, 231), (70, 900), (1, 1)] {
                for dst in [(1920, 1080), (768, 1366), (1, 1)] {
                    for zoom in [1., 2., 4.] {
                        let (x, y, w, h) = Frame { mode, zoom, ..Frame::default() }.layout(src, dst);
                        assert!((x + w / 2. - dst.0 as f32 / 2.).abs() < 0.01);
                        assert!((y + h / 2. - dst.1 as f32 / 2.).abs() < 0.01);
                    }
                }
            }
        }
    }
    #[test]
    fn wic_decodes_a_real_image_without_changing_the_desktop() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let original = include_bytes!("../../../../artwork/sea.png").to_vec();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../artwork/sea.png");
        let path = if path.is_file() {
            path
        } else {
            // The test executable can also run on an isolated guest without source files.
            let p = std::env::temp_dir().join(format!("smooth-background-test-{}.png", crate::util::sha256(&original)));
            if !p.exists() {
                use std::io::Write;
                std::fs::File::create_new(&p).unwrap().write_all(&original).unwrap();
            }
            assert_eq!(std::fs::read(&p).unwrap(), original);
            p
        };
        let (size, small) = preview(&path).unwrap();
        assert!(small.w.max(small.h) <= 1120);
        for mode in [Mode::Fill, Mode::Fit, Mode::Actual] {
            for (w, h) in [(321, 200), (73, 171), (103, 1)] {
                let p = render(&path, size, (w, h), Frame { mode, x: 0.7, y: 0.2, ..Frame::default() }).unwrap();
                assert_eq!(p.bgra.len(), (w * h * 4) as usize);
                assert!(p.bgra.chunks_exact(4).all(|c| c[3] == 255));
                if mode == Mode::Fit && h > w {
                    assert_eq!(&p.bgra[..4], &[0, 0, 0, 255]);
                }
            }
        }
        assert!(render(&path, (0, 0), (1, 1), Frame::default()).is_err());
        assert!(render(&path, size, (9000, 9000), Frame::default()).is_err());
        assert_eq!(std::fs::read(path).unwrap(), original);
    }
}
