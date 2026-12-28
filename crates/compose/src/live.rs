// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Monitor-local GPU scene. Only a finished lens can be read back by a GDI client.
mod lens;
mod material;
pub use material::Material;
mod region;
use crate::{Bitmap, Gfx, Layer, Shape};
use lens::Lens;
use region::Area;
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus as Access;
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::{Common::*, IDXGIDevice, IDXGISurface};
use windows::Win32::System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Source {
    pub hwnd: isize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

// One system consent request per launch, shared by all displays. Keep the
// compositor responsive while the system owns the prompt. Never change OS
// settings or try to suppress an indicator when Windows declines the request.
const NOT_REQUESTED: i32 = -1;
const PENDING: i32 = -2;
const UNAVAILABLE: i32 = -3;
static BORDER_ACCESS: AtomicI32 = AtomicI32::new(NOT_REQUESTED);

fn request_borderless() {
    if BORDER_ACCESS.compare_exchange(NOT_REQUESTED, PENDING, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    let task = std::thread::Builder::new().name("glass-consent".into()).spawn(|| {
        use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        let status = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless).and_then(|op| op.join()).map_or(UNAVAILABLE, |s| s.0);
        if initialized {
            unsafe { RoUninitialize() };
        }
        BORDER_ACCESS.store(status, Ordering::Release);
    });
    if task.is_err() {
        BORDER_ACCESS.store(UNAVAILABLE, Ordering::Release);
    }
}

struct Stream {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    latest: Option<Direct3D11CaptureFrame>,
    borderless: bool,
    size: (i32, i32),
}
impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(frame) = self.latest.take() {
            let _ = frame.Close();
        }
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
impl Stream {
    fn open(dev: &IDirect3DDevice, src: Source, permitted: bool) -> Result<Self> {
        let api = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { api.CreateForWindow(HWND(src.hwnd as _))? };
        let size = item.Size()?;
        if size.Width < 1 || size.Height < 1 || i64::from(size.Width) * i64::from(size.Height) > 16_000_000 {
            return Err(E_FAIL.into());
        }
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        let borderless = permitted && session.SetIsBorderRequired(false).is_ok() && session.IsBorderRequired().is_ok_and(|required| !required);
        if permitted && !borderless {
            let _ = session.Close();
            let _ = pool.Close();
            return Err(E_FAIL.into());
        }
        session.SetIsCursorCaptureEnabled(false)?;
        let _ = session.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 333333 });
        // Keep complete frames: when a menu grows, it can expose parts of
        // the latest frame that haven't changed since it was captured.
        let _ = session.SetDirtyRegionMode(GraphicsCaptureDirtyRegionMode::ReportOnly);
        session.StartCapture()?;
        Ok(Self { session, pool, latest: None, borderless, size: (src.w, src.h) })
    }
    fn poll(&mut self, src: Source, damage: &mut Vec<Area>) -> bool {
        let Ok(next) = self.pool.TryGetNextFrame() else { return false };
        let initial = self.latest.is_none();
        let start = damage.len();
        if !initial {
            // Some versions of Windows don't supply damage. Empty, partial
            // or unexpectedly fragmented reports conservatively refresh all.
            if let Ok(regions) = next.DirtyRegions() {
                if let Ok(n @ 1..=64) = regions.Size() {
                    for i in 0..n {
                        match regions.GetAt(i).ok().and_then(|d| src.damage(d)) {
                            Some(area) => damage.push(area),
                            None => {
                                damage.truncate(start);
                                break;
                            }
                        }
                    }
                }
            }
        }
        if damage.len() == start {
            damage.push(src.area());
        }
        if let Some(old) = self.latest.replace(next) {
            let _ = old.Close();
        }
        true
    }
}
pub(crate) fn texture(dev: &ID3D11Device, w: u32, h: u32, bind: u32, bytes: Option<&[u8]>) -> Result<ID3D11Texture2D> {
    let d = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: bind,
        ..Default::default()
    };
    let data = bytes.map(|b| D3D11_SUBRESOURCE_DATA { pSysMem: b.as_ptr().cast(), SysMemPitch: w * 4, ..Default::default() });
    let mut out = None;
    unsafe {
        dev.CreateTexture2D(&d, data.as_ref().map(|p| p as *const _), Some(&mut out))?;
    }
    out.ok_or_else(|| E_FAIL.into())
}

pub(crate) type Target = Option<(u32, u32, ID3D11RenderTargetView, IDXGISurface)>;

/// Desktop is a hard no-capture policy. Turning off the permission request alone
/// would still create framed capture sessions on versions without border control.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CapturePolicy {
    Desktop,
    Framed,
    Borderless,
}

impl CapturePolicy {
    pub fn for_display(host: bool, borderless: bool) -> Self {
        match (host, borderless) {
            (false, _) => Self::Desktop,
            (true, false) => Self::Framed,
            (true, true) => Self::Borderless,
        }
    }

    fn allows(self, access: i32) -> bool {
        self == Self::Framed || (self == Self::Borderless && access == Access::Allowed.0)
    }
}

#[test]
fn desktop_never_opens_window_streams_even_after_previous_consent() {
    use CapturePolicy::*;
    for request in [true, false] {
        let policy = CapturePolicy::for_display(false, request);
        assert_eq!(policy, Desktop);
        for state in [NOT_REQUESTED, PENDING, UNAVAILABLE, Access::Allowed.0] {
            assert!(!policy.allows(state));
        }
    }
    assert!(CapturePolicy::for_display(true, false).allows(NOT_REQUESTED));
    assert!(!CapturePolicy::for_display(true, true).allows(PENDING));
    assert!(CapturePolicy::for_display(true, true).allows(Access::Allowed.0));
}

pub struct Live {
    policy: CapturePolicy,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    capture: Option<IDirect3DDevice>,
    renderer: Lens,
    base: Rc<Bitmap>,
    scene: ID3D11Texture2D,
    pub desktop: bool,
    pub revisions: u64,
    dirty: Vec<Area>,
    view: Option<Area>,
    pub copied_pixels: u64,
    pub skipped_frames: u64,
    streams: std::collections::HashMap<isize, Stream>,
    sources: Vec<Source>,
    retry: std::collections::HashMap<isize, Instant>,
    pub frames: u64,
    pub draws: u64,
    pub errors: u64,
    pub generation: u64,
}
impl Live {
    pub fn new(gfx: &Gfx, base: Rc<Bitmap>, widgets: Option<(f32, bool)>, policy: CapturePolicy) -> Result<Self> {
        Self::with_device(gfx.gpu(), gfx.generation(), base, widgets, policy)
    }
    fn with_device(device: ID3D11Device, generation: u64, base: Rc<Bitmap>, widgets: Option<(f32, bool)>, policy: CapturePolicy) -> Result<Self> {
        if base.w == 0 || base.h == 0 || base.w > 16384 || base.h > 16384 || base.bgra.len() != base.w as usize * base.h as usize * 4 {
            return Err(E_FAIL.into());
        }
        unsafe {
            let ctx = device.GetImmediateContext()?;
            let capture = match policy {
                CapturePolicy::Desktop => None,
                _ => Some(CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?),
            };
            let scene = texture(&device, base.w, base.h, D3D11_BIND_SHADER_RESOURCE.0 as _, Some(&base.bgra))?;
            let renderer = Lens::new(&device, &scene, widgets)?;
            if policy == CapturePolicy::Borderless {
                self::request_borderless();
            }
            Ok(Self {
                device,
                ctx,
                capture,
                renderer,
                base,
                scene,
                desktop: false,
                revisions: 0,
                policy,
                dirty: Vec::new(),
                view: None,
                copied_pixels: 0,
                skipped_frames: 0,
                streams: Default::default(),
                sources: vec![],
                retry: Default::default(),
                frames: 0,
                draws: 0,
                errors: 0,
                generation,
            })
        }
    }
    pub fn set_desktop(&mut self, plane: Rc<Bitmap>, icons: bool) {
        if (plane.w, plane.h) != (self.base.w, self.base.h) || plane.bgra.len() != self.base.bgra.len() {
            return;
        }
        self.base = plane;
        self.desktop = icons;
        self.revisions += 1;
        // Recompose only the visible area. Keep all WGC sessions and frames.
        self.view = None;
    }
    pub fn accepts_windows(&self) -> bool {
        self.policy.allows(BORDER_ACCESS.load(Ordering::Acquire))
    }
    pub fn active(&self) -> usize {
        self.streams.len()
    }
    pub fn edge_lens(&self) -> bool {
        self.renderer.edge_lens
    }
    pub fn border_status(&self) -> (i32, usize) {
        let state = if self.policy == CapturePolicy::Borderless { BORDER_ACCESS.load(Ordering::Acquire) } else { NOT_REQUESTED };
        (state, self.streams.values().filter(|s| s.borderless).count())
    }
    pub fn update(&mut self, sources: Vec<Source>, shapes: &[Shape], previous: &[Shape], scale: f32) -> Result<bool> {
        let access = if self.policy == CapturePolicy::Borderless { BORDER_ACCESS.load(Ordering::Acquire) } else { NOT_REQUESTED };
        // A pending or declined borderless request leaves a usable desktop lens.
        // Never start a framed session while the user requested a clean desktop.
        let sources = if self.policy.allows(access) { sources } else { Vec::new() };
        self.dirty.clear();
        let screen = Area::from_size(0, 0, self.base.w as i32, self.base.h as i32);
        let Some(view) = shapes.iter().map(|s| Area::for_shape(s, scale)).filter_map(|r| r.clip(screen)).reduce(Area::union) else {
            self.view = None;
            self.streams.clear();
            self.sources.clear();
            return Ok(false);
        };
        let moved = self.sources != sources || self.view != Some(view);
        let old_frames = self.frames;
        self.streams.retain(|id, s| sources.iter().any(|a| a.hwnd == *id && s.size == (a.w, a.h)));
        self.retry.retain(|_, t| t.elapsed() < Duration::from_secs(8));
        for src in &sources {
            if !self.streams.contains_key(&src.hwnd) && !self.retry.contains_key(&src.hwnd) {
                let Some(capture) = self.capture.as_ref() else { break };
                match Stream::open(capture, *src, access == Access::Allowed.0) {
                    Ok(s) => {
                        self.streams.insert(src.hwnd, s);
                    }
                    Err(_) => {
                        self.errors += 1;
                        self.retry.insert(src.hwnd, Instant::now());
                    }
                }
            }
            if let Some(stream) = self.streams.get_mut(&src.hwnd) {
                if stream.poll(*src, &mut self.dirty) {
                    self.frames += 1;
                }
            }
        }
        if moved {
            self.dirty.clear();
            self.dirty.push(view);
        } else {
            region::update_damage(&mut self.dirty, shapes, previous, scale);
        }
        let Some(changed) = self.dirty.iter().filter_map(|r| r.clip(view)).reduce(Area::union) else {
            self.skipped_frames += self.frames - old_frames;
            return Ok(false);
        };
        // An error halfway through must retry the whole visible area, even
        // if the next frame only reports a tiny change.
        self.view = None;
        unsafe {
            if moved {
                let area = changed.relative_to(0, 0);
                let offset = (area.top as usize * self.base.w as usize + area.left as usize) * 4;
                let bytes = &self.base.bgra[offset..];
                self.ctx.UpdateSubresource(&self.scene, 0, Some(&area), bytes.as_ptr().cast(), self.base.w * 4, 0);
            }
            self.sources = sources;
            for src in self.sources.iter().rev() {
                let Some(dst) = changed.clip(src.area()) else { continue };
                let Some(frame) = self.streams.get(&src.hwnd).and_then(|s| s.latest.as_ref()) else { continue };
                let tex: ID3D11Texture2D = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                tex.GetDesc(&mut desc);
                let cs = frame.ContentSize()?;
                let extent = Area::from_size(src.x, src.y, cs.Width.min(desc.Width as i32), cs.Height.min(desc.Height as i32));
                let Some(dst) = dst.clip(extent) else { continue };
                let clip = dst.relative_to(src.x, src.y);
                self.ctx.CopySubresourceRegion(&self.scene, 0, dst.left as _, dst.top as _, 0, &tex, 0, Some(&clip));
                self.copied_pixels += dst.pixels();
            }
        }
        self.view = Some(view);
        Ok(true)
    }

    pub fn affected(&self, shape: Shape, scale: f32) -> bool {
        let area = Area::for_shape(&shape, scale);
        self.dirty.iter().any(|d| d.clip(area).is_some())
    }
    pub(crate) fn draw(&mut self, layer: &Layer, output: &mut Target, shape: Shape, scale: f32, dark: bool, dock: bool) -> Result<()> {
        self.renderer.render(&self.device, &self.ctx, output, shape, scale, dark, dock)?;
        let (w, h, _, dx) = output.as_ref().ok_or(E_FAIL)?;
        let mut result = Ok(());
        layer.paint(*w as f32, *h as f32, 1., |p| result = p.gpu_image(dx, *w, *h))?;
        result?;
        layer.stretch()?;
        self.draws += 1;
        Ok(())
    }
}

/// Render example surfaces over a caller-supplied bitmap. This path never
/// creates a capture session, reads a desktop or requests system permissions.
pub fn preview(gfx: &Gfx, background: &Bitmap, shapes: &[(Shape, bool)], scale: f32, tint: f32, dark: bool) -> Result<Vec<Rc<Bitmap>>> {
    if background.bgra.len() != background.w as usize * background.h as usize * 4 {
        return Err(E_FAIL.into());
    }
    let dev = gfx.gpu();
    let ctx = unsafe { dev.GetImmediateContext()? };
    let scene = texture(&dev, background.w, background.h, D3D11_BIND_SHADER_RESOURCE.0 as _, Some(&background.bgra))?;
    let mut lens = Lens::new(&dev, &scene, Some((tint, true)))?;
    let mut images = Vec::new();
    for &(shape, dock) in shapes {
        let mut output = None;
        lens.render(&dev, &ctx, &mut output, shape, scale, dark, dock)?;
        let (w, h, _, surface) = output.ok_or(E_FAIL)?;
        let mut ok = Ok(());
        let bytes = gfx.offscreen(w, h, 1., |p| ok = p.gpu_image(&surface, w, h))?;
        ok?;
        images.push(Bitmap::new(w, h, bytes));
    }
    Ok(images)
}
