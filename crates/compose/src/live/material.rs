// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! A native GDI client needs the *finished* lens in a DIB. Retain the two
//! textures across frames and read only this client's material, never a
//! captured application's unfiltered pixels. No disk cache or shared handles.
use super::*;

pub struct Material {
    pub scene: Live,
    target: Target,
    readback: Option<ID3D11Texture2D>,
}

impl Material {
    /// Apply a finished lens only to a GDI palette's two base fills. Both
    /// the real manager and the offline tour keep the control pixels intact.
    #[inline]
    pub fn native_pixel(pixel: u32, glass: u32, background: u32, surface: u32) -> u32 {
        let rgb = pixel & 0x00ff_ffff;
        if rgb == background {
            glass
        } else if rgb == surface {
            // Three quarters glass, one quarter native card.
            let rb = 0xff00ff;
            let g = 0xff00;
            0xff00_0000 | ((((glass & rb) * 3 + (rgb & rb)) >> 2) & rb) | ((((glass & g) * 3 + (rgb & g)) >> 2) & g)
        } else {
            pixel
        }
    }

    pub fn new(base: Rc<Bitmap>, tint: f32, refract: bool, borderless: bool) -> Result<Self> {
        let device = crate::gfx::d3d_device()?;
        let scene = Live::with_device(device, 0, base, Some((tint.clamp(0., 1.), refract)), super::CapturePolicy::for_display(true, borderless))?;
        Ok(Self { scene, target: None, readback: None })
    }

    /// The caller drives Live::update and calls this only for changed areas.
    pub fn pixels(&mut self, shape: Shape, scale: f32, dark: bool) -> Result<Vec<u32>> {
        let live = &mut self.scene;
        let size = self.target.as_ref().map(|t| (t.0, t.1));
        live.renderer.render(&live.device, &live.ctx, &mut self.target, shape, scale, dark, false)?;
        let (w, h, _, surface) = self.target.as_ref().ok_or(E_FAIL)?;
        let src: ID3D11Texture2D = surface.cast()?;
        let mut pixels = vec![0u32; *w as usize * *h as usize];
        unsafe {
            if size != Some((*w, *h)) || self.readback.is_none() {
                self.readback = None;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                src.GetDesc(&mut desc);
                desc.BindFlags = 0;
                desc.MiscFlags = 0;
                desc.Usage = D3D11_USAGE_STAGING;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                live.device.CreateTexture2D(&desc, None, Some(&mut self.readback))?;
            }
            let dst = self.readback.as_ref().ok_or(E_FAIL)?;
            live.ctx.CopyResource(dst, &src);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            live.ctx.Map(dst, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            if mapped.pData.is_null() || mapped.RowPitch < 4 * *w {
                live.ctx.Unmap(dst, 0);
                return Err(E_FAIL.into());
            }
            for (row, line) in pixels.chunks_exact_mut(*w as usize).enumerate() {
                let ptr = mapped.pData.cast::<u8>().add(row * mapped.RowPitch as usize);
                std::ptr::copy_nonoverlapping(ptr, line.as_mut_ptr().cast::<u8>(), line.len() * 4);
            }
            live.ctx.Unmap(dst, 0);
        }
        live.draws += 1;
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;
    fn desktop(x: usize) -> Rc<Bitmap> {
        let mut data = [32, 32, 32, 255].repeat(320 * 200);
        for y in 68..132 {
            for i in x..x + 60 {
                let p = (y * 320 + i) * 4;
                data[p..p + 4].copy_from_slice(&[30, 190, 240, 255]);
            }
        }
        Bitmap::new(320, 200, data)
    }

    #[test]
    #[ignore = "requires a Windows D3D11 device"]
    fn stationary_lens_loses_yellow_at_the_old_icon_position() -> Result<()> {
        let _init = unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
        let mut mat = Material::new(desktop(40), 0.32, true, false)?;
        let shapes = [Shape { rect: rect(10., 10., 300., 180.), radius: 22. }];
        assert!(mat.scene.update(vec![], &shapes, &[], 1.)?);
        let before = mat.pixels(shapes[0], 1., true)?;
        assert!(!mat.scene.update(vec![], &shapes, &shapes, 1.)?);
        mat.scene.set_desktop(desktop(220), true);
        assert!(mat.scene.update(vec![], &shapes, &shapes, 1.)?);
        assert!(mat.scene.affected(shapes[0], 1.));
        let after = mat.pixels(shapes[0], 1., true)?;
        let (left, right) = (90 * 300 + 60, 90 * 300 + 240);
        let yellow = |p: u32| ((p >> 16) & 255) as i32 - (p & 255) as i32;
        println!("Old/new yellow signal at both positions: {} {} -> {} {}", yellow(before[left]), yellow(before[right]), yellow(after[left]), yellow(after[right]));
        assert!(yellow(before[left]) > 25 && yellow(before[right]) < 8);
        assert!(yellow(after[left]) < 8 && yellow(after[right]) > 25);
        assert_eq!(before[right], after[left]);
        Ok(())
    }
}
