// Smooth Liquid. Modified by Startupingarage on 2026-12-27. See CHANGES.md.
// Smooth Liquid. Added by Startupingarage on 2026-12-26. See CHANGES.md.
//! Per-display optics. Only the small blur targets are shared between panes.
use super::{texture, Shape, Target};
use windows::core::*;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D::{Fxc::D3DCompile, ID3DInclude, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D11::*;

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let source = include_bytes!("../lens.hlsl");
    let (mut shader, mut errors) = (None, None);
    unsafe {
        let result = D3DCompile(source.as_ptr().cast(), source.len(), PCSTR::null(), None, None::<&ID3DInclude>, entry, target, 0, 0, &mut shader, Some(&mut errors));
        if let Err(e) = result {
            if let Some(msg) = errors {
                let b = std::slice::from_raw_parts(msg.GetBufferPointer().cast::<u8>(), msg.GetBufferSize());
                return Err(Error::new(e.code(), String::from_utf8_lossy(b).as_ref()));
            }
            return Err(e);
        }
        let blob = shader.ok_or(E_FAIL)?;
        Ok(std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()).to_vec())
    }
}

// Exactly one target per glass surface. Scratch images can be reused after
// the last pass, but Windows may still be reading a previous surface.
struct Image {
    output: ID3D11RenderTargetView,
    input: ID3D11ShaderResourceView,
}

fn target(dev: &ID3D11Device, w: u32, h: u32) -> Result<(ID3D11Texture2D, ID3D11RenderTargetView)> {
    let tex = texture(dev, w, h, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as _, None)?;
    let mut output = None;
    unsafe {
        dev.CreateRenderTargetView(&tex, None, Some(&mut output))?;
    }
    Ok((tex, output.ok_or(E_FAIL)?))
}

fn input(dev: &ID3D11Device, tex: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
    let mut v = None;
    unsafe {
        dev.CreateShaderResourceView(tex, None, Some(&mut v))?;
    }
    v.ok_or_else(|| E_FAIL.into())
}

impl Image {
    fn new(dev: &ID3D11Device, w: u32, h: u32) -> Result<Self> {
        let (tex, output) = target(dev, w, h)?;
        Ok(Self { output, input: input(dev, &tex)? })
    }
}

struct Scratch {
    w: u32,
    h: u32,
    a: Image,
    b: Image,
}

#[derive(Default)]
#[repr(C)]
struct Parameters {
    rect: [f32; 4],
    optics: [f32; 4],
    finish: [f32; 4],
    buffer: [f32; 4],
    weights: [[f32; 2]; 8],
}

// Fold adjacent Gaussian weights into one linear texture sample.
// Do this once per draw, independently of the size of the surface.
fn kernel(sigma: f32) -> (f32, [[f32; 2]; 8]) {
    let weight = |d: f32| (-0.5 * (d / sigma).powi(2)).exp();
    let mut pairs = [[0.; 2]; 8];
    let mut total = 1.;
    for (i, pair) in pairs.iter_mut().enumerate() {
        let x = (2 * i + 1) as f32;
        let (a, b) = (weight(x), weight(x + 1.));
        *pair = [x + b / (a + b).max(f32::MIN_POSITIVE), a + b];
        total += 2. * (a + b);
    }
    for pair in &mut pairs {
        pair[1] /= total;
    }
    (1. / total, pairs)
}

pub(super) struct Lens {
    vs: ID3D11VertexShader,
    passes: [ID3D11PixelShader; 4],
    constants: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    source: ID3D11ShaderResourceView,
    inverse: [f32; 2],
    scratch: Option<Scratch>,
    tint: f32,
    pub edge_lens: bool,
}

impl Lens {
    pub fn new(dev: &ID3D11Device, scene: &ID3D11Texture2D, style: Option<(f32, bool)>) -> Result<Self> {
        unsafe {
            let (mut vs, mut cb, mut sampler) = (None, None, None);
            dev.CreateVertexShader(&compile(s!("vs"), s!("vs_5_0"))?, None, Some(&mut vs))?;
            let pass = |name| -> Result<ID3D11PixelShader> {
                let mut ps = None;
                dev.CreatePixelShader(&compile(name, s!("ps_5_0"))?, None, Some(&mut ps))?;
                ps.ok_or_else(|| E_FAIL.into())
            };
            let passes = [pass(s!("reduce2"))?, pass(s!("horizontal"))?, pass(s!("vertical"))?, pass(s!("ps"))?];
            dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size_of::<Parameters>() as u32, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as _, ..Default::default() }, None, Some(&mut cb))?;
            dev.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxAnisotropy: 1,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            let mut size = D3D11_TEXTURE2D_DESC::default();
            scene.GetDesc(&mut size);
            let (tint, edge_lens) = style.unwrap_or((0.42, true));
            Ok(Self {
                vs: vs.ok_or(E_FAIL)?,
                passes,
                constants: cb.ok_or(E_FAIL)?,
                sampler: sampler.ok_or(E_FAIL)?,
                source: input(dev, scene)?,
                inverse: [1. / size.Width as f32, 1. / size.Height as f32],
                scratch: None,
                tint,
                edge_lens,
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(&mut self, dev: &ID3D11Device, ctx: &ID3D11DeviceContext, output: &mut Target, shape: Shape, scale: f32, dark: bool, dock: bool) -> Result<()> {
        let r = shape.rect;
        let (w, h) = (r.w.ceil() as u32, r.h.ceil() as u32);
        if w == 0 || h == 0 || w > 8192 || h > 8192 {
            return Err(E_FAIL.into());
        }
        if output.as_ref().is_none_or(|o| o.0 != w || o.1 != h) {
            let (tex, rt) = target(dev, w, h)?;
            *output = Some((w, h, rt, tex.cast()?));
        }
        let (_, _, rt, _) = output.as_ref().ok_or(E_FAIL)?;
        // A 16-texel kernel in a half-size image, plus bilinear support.
        // Leave this much on *both* sides, including off-screen edges.
        const PAD: u32 = 36;
        let (sw, sh) = (w.div_ceil(2) + PAD, h.div_ceil(2) + PAD);
        if self.scratch.as_ref().is_none_or(|s| s.w < sw || s.h < sh) {
            let (aw, ah) = self.scratch.as_ref().map_or((0, 0), |s| (s.w, s.h));
            let (w, h) = (aw.max(sw.next_multiple_of(32)), ah.max(sh.next_multiple_of(32)));
            self.scratch = Some(Scratch { w, h, a: Image::new(dev, w, h)?, b: Image::new(dev, w, h)? });
        }
        let s = self.scratch.as_ref().ok_or(E_FAIL)?;
        let scale = scale.clamp(0.75, 4.);
        let pane = ((r.w.min(r.h) / scale - 75.) / 155.).clamp(0., 1.);
        let (center, weights) = kernel(((1.55 + 1.75 * pane) * scale).clamp(1., 5.5));
        let data = Parameters {
            rect: [r.x, r.y, r.w, r.h],
            optics: [shape.radius, self.inverse[0], self.inverse[1], scale],
            finish: [self.tint, dark as u8 as f32, self.edge_lens as u8 as f32, dock as u8 as f32],
            buffer: [1. / s.w as f32, 1. / s.h as f32, PAD as f32, center],
            weights,
        };
        unsafe {
            ctx.UpdateSubresource(&self.constants, 0, None, (&data as *const Parameters).cast(), 0, 0);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(self.source.clone())]));
            let pass = |i: usize, w: u32, h: u32, src: Option<&Image>, dst: &ID3D11RenderTargetView| {
                ctx.PSSetShader(&self.passes[i], None);
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1., ..Default::default() }]));
                ctx.PSSetShaderResources(1, Some(&[src.map(|s| s.input.clone())]));
                ctx.OMSetRenderTargets(Some(&[Some(dst.clone())]), None);
                ctx.Draw(3, 0);
                ctx.OMSetRenderTargets(None, None);
                ctx.PSSetShaderResources(1, Some(&[None]));
            };
            pass(0, sw, sh, None, &s.a.output);
            pass(1, sw, sh, Some(&s.a), &s.b.output);
            pass(2, sw, sh, Some(&s.b), &s.a.output);
            pass(3, w, h, Some(&s.a), rt);
            ctx.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};

    #[test]
    fn gaussian_preserves_brightness() {
        for sigma in [1., 1.55, 3.3, 5.5] {
            let (middle, pairs) = kernel(sigma);
            assert!((middle + pairs.iter().map(|p| 2. * p[1]).sum::<f32>() - 1.).abs() < 1e-5);
            for (i, p) in pairs.iter().enumerate() {
                let x = (2 * i + 1) as f32;
                assert!((x..=x + 1.).contains(&p[0]));
            }
        }
        assert_eq!(size_of::<Parameters>(), 128);
    }

    fn device() -> Result<ID3D11Device> {
        let mut dev = None;
        for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            let ok = unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, None) };
            if ok.is_ok() {
                eprintln!("Direct3D test device: {kind:?}");
                return dev.ok_or_else(|| E_FAIL.into());
            }
        }
        Err(E_FAIL.into())
    }

    // Read back only synthetic test content.
    fn pixels(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, output: &Target) -> Result<Vec<u8>> {
        let (_, _, _, surface) = output.as_ref().unwrap();
        let image: ID3D11Texture2D = surface.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe {
            image.GetDesc(&mut desc);
            desc.BindFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
            let mut staging = None;
            dev.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let buffer = staging.ok_or(E_FAIL)?;
            ctx.CopyResource(&buffer, &image);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&buffer, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let mut bytes = vec![];
            for row in 0..desc.Height {
                let start = map.pData.cast::<u8>().add((row * map.RowPitch) as usize);
                bytes.extend_from_slice(std::slice::from_raw_parts(start, desc.Width as usize * 4));
            }
            ctx.Unmap(&buffer, 0);
            Ok(bytes)
        }
    }

    #[test]
    fn dark_capsules_have_one_quiet_top_reflection() -> Result<()> {
        let dev = device()?;
        let ctx = unsafe { dev.GetImmediateContext()? };
        let mut bytes = vec![24u8; 640 * 480 * 4];
        for p in bytes.chunks_exact_mut(4) {
            p[3] = 255;
        }
        let source = texture(&dev, 640, 480, D3D11_BIND_SHADER_RESOURCE.0 as _, Some(&bytes))?;
        let mut lens = Lens::new(&dev, &source, Some((0.32, true)))?;
        let mut target = None;
        for (w, h, scale) in [(240, 40, 1.), (360, 60, 1.5), (480, 80, 2.)] {
            let shape = Shape { rect: rect(64., 48., w as f32, h as f32), radius: h as f32 * 0.5 };
            for bend in [false, true] {
                lens.edge_lens = bend;
                lens.render(&dev, &ctx, &mut target, shape, scale, true, true)?;
                let px = pixels(&dev, &ctx, &target)?;
                let sample = |x: usize, y: usize| px[(y * w + x) * 4] as i32;
                let face = sample(w / 2, h / 2);
                let top = sample(w / 2, 0) - face;
                let bottom = sample(w / 2, h - 1) - face;
                let side = sample(0, h / 2) - face;
                eprintln!("capsule {w}x{h} bend={bend} face={face} top={top} bottom={bottom} side={side}");
                assert!((5..=28).contains(&top) && bottom.abs() <= 5 && side.abs() <= 6);
                assert!(px.chunks_exact(4).all(|p| p[0] as i32 <= face + 40));
            }
        }
        Ok(())
    }

    #[test]
    fn lens_keeps_the_face_soft_and_bends_only_the_edge() -> Result<()> {
        let dev = device()?;
        let ctx = unsafe { dev.GetImmediateContext()? };
        let mut bytes = vec![255u8; 640 * 480 * 4];
        for (i, pixel) in bytes.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 640, i / 640);
            let v = if x < 280 { (y / 3) % 2 } else { (x / 31 + y / 24) % 2 };
            pixel[..3].fill((v * 255) as u8);
        }
        let source = texture(&dev, 640, 480, D3D11_BIND_SHADER_RESOURCE.0 as _, Some(&bytes))?;
        let mut lens = Lens::new(&dev, &source, Some((0.32, true)))?;
        let mut target = None;
        for (w, h, rad, scale) in [(512, 384, 32., 1.), (501, 61, 30., 1.5), (481, 40, 20., 1.)] {
            let shape = Shape { rect: rect(64., 48., w as f32, h as f32), radius: rad };
            lens.edge_lens = true;
            lens.render(&dev, &ctx, &mut target, shape, scale, true, h < 100)?;
            let glass = pixels(&dev, &ctx, &target)?;
            lens.edge_lens = false;
            lens.render(&dev, &ctx, &mut target, shape, scale, true, h < 100)?;
            let flat = pixels(&dev, &ctx, &target)?;
            assert!(glass.chunks_exact(4).all(|p| p[3] == 255));
            let sample = |x: usize, y: usize| glass[(y * w + x) * 4];
            let diff = |x: usize, y: usize| sample(x, y).abs_diff(flat[(y * w + x) * 4]);
            let edge = (250..w - 40).map(|x| diff(x, 1) as usize).sum::<usize>() / (w - 290);
            let face = (0..12).map(|i| sample(100, h / 2 + i - 6)).collect::<Vec<_>>();
            let spread = face.iter().max().unwrap() - face.iter().min().unwrap();
            eprintln!("{w}x{h} edge mean delta {edge}, centre spread {spread}");
            assert!(edge > 5 && spread < 12);
            assert!(diff(w / 2, h / 2) < 3);
            // Uniform dark or blank output would also have low high-frequency contrast.
            // Inspect a strip, since a single row may land exactly between two squares.
            let stripe = (h / 2 - 6..=h / 2 + 6).flat_map(|y| (260..w - 20).map(move |x| sample(x, y))).collect::<Vec<_>>();
            assert!(stripe.iter().max().unwrap() - stripe.iter().min().unwrap() > 30);
            if let Some(path) = std::env::var_os("SMOOTH_TEST_LENS_OUTPUT") {
                std::fs::write(std::path::Path::new(&path).join(format!("lens-{w}x{h}.bgra")), glass).unwrap();
            }
        }
        Ok(())
    }

    // Sample the actual GPU output across both sides of one window, not the
    // average wallpaper colour. Exercise the same geometry with and without refraction.
    #[test]
    fn mixed_backdrops_keep_text_legible() -> Result<()> {
        use smooth_shapes::color::{rgb, Color, Palette};
        let dev = device()?;
        let ctx = unsafe { dev.GetImmediateContext()? };
        let mut bytes = vec![255u8; 640 * 480 * 4];
        for (i, p) in bytes.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 640, i / 640);
            let bg = if y < 240 {
                if x < 320 {
                    [16, 16, 16]
                } else {
                    [255, 255, 255]
                }
            } else if x < 320 {
                [255, 32, 16]
            } else {
                [32, 245, 255]
            };
            p[..3].copy_from_slice(&bg);
        }
        let source = texture(&dev, 640, 480, D3D11_BIND_SHADER_RESOURCE.0 as _, Some(&bytes))?;
        let mut lens = Lens::new(&dev, &source, Some((0.3, true)))?;
        let mut target = None;
        let mut worst = [f32::MAX; 3];
        for dark in [true, false] {
            for tint in [0.30, 0.32, 0.62, 0.95] {
                let pal = Palette::new(dark, rgb(0x5ab6e8), tint).for_widgets();
                lens.tint = tint;
                for edge in [true, false] {
                    lens.edge_lens = edge;
                    for (height, scale, dock) in [(384, 1.0, false), (60, 1.5, true)] {
                        let shape = Shape { rect: rect(64., 48., 512., height as f32), radius: 30. };
                        lens.render(&dev, &ctx, &mut target, shape, scale, dark, dock)?;
                        let frame = pixels(&dev, &ctx, &target)?;
                        let sample = |x: usize, y: usize| {
                            let p = &frame[(512 * y + x) * 4..];
                            rgb(u32::from_be_bytes([0, p[2], p[1], p[0]]))
                        };
                        if tint < 0.4 {
                            assert!(sample(80, 24).luminance() + 0.04 < sample(420, 24).luminance(), "lost backdrop variation");
                        }
                        let over = |base: Color, ink: Color| base.mix(ink, ink.a);
                        for y in (height / 4..height).step_by(height / 4) {
                            for x in (24..488).step_by(8) {
                                let bg = sample(x, y);
                                for base in [bg, over(bg, pal.card), over(bg, pal.well)] {
                                    for (i, ink) in [pal.text, pal.dim, pal.faint].into_iter().enumerate() {
                                        worst[i] = worst[i].min(base.contrast(over(base, ink)));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        eprintln!("Worst main, secondary and hint contrast: {worst:?}");
        assert!(worst[0] >= 6.0 && worst[1] >= 4.5 && worst[2] >= 4.5);
        Ok(())
    }

    /// A private, non-activating test window. No monitor, third-party windows
    /// or system permission changes are involved. No frames are written.
    #[test]
    #[ignore = "requires an interactive Windows desktop with window capture"]
    fn follows_its_own_test_window() -> Result<()> {
        use super::super::{Source, Stream};
        use std::time::{Duration, Instant};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dxgi::IDXGIDevice;
        use windows::Win32::Graphics::Gdi::{GetDC, PatBlt, ReleaseDC, BLACKNESS, WHITENESS};
        use windows::Win32::System::WinRT::{Direct3D11::*, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
        use windows::Win32::UI::WindowsAndMessaging::*;
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
        struct Runtime;
        impl Drop for Runtime {
            fn drop(&mut self) {
                unsafe {
                    RoUninitialize();
                }
            }
        }
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
            let _runtime = Runtime;
            let dev = device()?;
            let ctx = dev.GetImmediateContext()?;
            let capture = CreateDirect3D11DeviceFromDXGIDevice(&dev.cast::<IDXGIDevice>()?)?.cast()?;
            let (w, h) = (160, 96);
            let window = TestWindow(CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!("Smooth Liquid test"), WS_POPUP, 800, 400, w, h, None, None, None, None)?);
            SetWindowPos(window.0, Some(HWND_BOTTOM), 800, 400, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            let src = Source { hwnd: window.0 .0 as isize, x: 0, y: 0, w, h };
            let mut stream = Stream::open(&capture, src, false)?;
            let scene = texture(&dev, w as u32, h as u32, D3D11_BIND_SHADER_RESOURCE.0 as _, None)?;
            let mut lens = Lens::new(&dev, &scene, Some((0.32, true)))?;
            let mut output = None;
            let mut damage = vec![];
            let shape = Shape { rect: rect(0., 0., w as f32, h as f32), radius: 24. };
            for bright in [false, true, false] {
                let since = Instant::now();
                loop {
                    assert!(since.elapsed() < Duration::from_secs(5), "Timed out waiting for a painted frame");
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, Some(window.0), 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    let dc = GetDC(Some(window.0));
                    let drawn = PatBlt(dc, 0, 0, w, h, if bright { WHITENESS } else { BLACKNESS });
                    ReleaseDC(Some(window.0), dc);
                    drawn.ok()?;
                    std::thread::sleep(Duration::from_millis(32));
                    if !stream.poll(src, &mut damage) {
                        continue;
                    }
                    let frame = stream.latest.as_ref().unwrap();
                    let tex: ID3D11Texture2D = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                    let size = frame.ContentSize()?;
                    assert!(size.Width >= w && size.Height >= h);
                    let bounds = D3D11_BOX { right: w as u32, bottom: h as u32, back: 1, ..Default::default() };
                    ctx.CopySubresourceRegion(&scene, 0, 0, 0, 0, &tex, 0, Some(&bounds));
                    lens.render(&dev, &ctx, &mut output, shape, 1., true, true)?;
                    let pixels = pixels(&dev, &ctx, &output)?;
                    let level = pixels[((h / 2 * w + w / 2) * 4) as usize];
                    // White behind dark glass should now land near 72/255, with black
                    // near 9/255. Check both ends of this range to catch a bypassed shader.
                    if (bright && (65..=82).contains(&level)) || (!bright && level < 18) {
                        eprintln!("Live test window through glass: {level}");
                        break;
                    }
                }
            }
            assert!(damage.len() >= 3);
        }
        Ok(())
    }
}
