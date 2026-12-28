//! Optional GPU execution of the compositor's shared scene. No alternate layout.
use super::*;
use smithay::backend::{
    allocator::{
        Buffer, Modifier,
        dmabuf::{AsDmabuf, Dmabuf},
        gbm::{GbmBuffer, GbmBufferFlags, GbmDevice},
    },
    egl::{EGLContext, EGLDisplay},
    renderer::{ExportMem, element::texture::TextureRenderElement, gles::GlesRenderer},
};

type DesktopResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;
smithay::backend::renderer::element::render_elements! {
    pub(super) WorkspaceElement<R> where R: ImportMem;
    Memory=MemoryRenderBufferRenderElement<R>,
    Texture=TextureRenderElement<R::TextureId>,
}
pub(super) trait DesktopBackend: Renderer + ImportAll + ImportMem {
    fn workspace_element(
        &mut self,
        buffers: &WorkspaceBuffers,
        view: &WorkspaceView,
        scale: f64,
    ) -> std::result::Result<WorkspaceElement<Self>, Self::Error>
    where
        Self: Sized;
}
impl DesktopBackend for PixmanRenderer {
    fn workspace_element(
        &mut self,
        b: &WorkspaceBuffers,
        v: &WorkspaceView,
        scale: f64,
    ) -> std::result::Result<WorkspaceElement<Self>, Self::Error> {
        Ok(MemoryRenderBufferRenderElement::from_buffer(
            self,
            v.rect.loc.to_f64().to_physical(scale),
            &b.framebuffer,
            Some(v.alpha),
            Some(workspace_view_source(v, scale)),
            Some(v.rect.size),
            Kind::Unspecified,
        )?
        .into())
    }
}
impl DesktopBackend for GlesRenderer {
    fn workspace_element(
        &mut self,
        b: &WorkspaceBuffers,
        v: &WorkspaceView,
        scale: f64,
    ) -> std::result::Result<WorkspaceElement<Self>, Self::Error> {
        if let Some(texture) = b.gpu.as_ref() {
            Ok(TextureRenderElement::from_texture_render_buffer(
                v.rect.loc.to_f64().to_physical(scale),
                texture,
                Some(v.alpha),
                Some(workspace_view_source(v, scale)),
                Some(v.rect.size),
                Kind::Unspecified,
            )
            .into())
        } else {
            Ok(MemoryRenderBufferRenderElement::from_buffer(
                self,
                v.rect.loc.to_f64().to_physical(scale),
                &b.framebuffer,
                Some(v.alpha),
                Some(workspace_view_source(v, scale)),
                Some(v.rect.size),
                Kind::Unspecified,
            )?
            .into())
        }
    }
}

// Keep allocation, EGL import and KMS registration in agreement about layout.
// In particular, NVIDIA exposes tiled render targets, not implicit/linear ones.
fn allocate_scanout<A: std::os::fd::AsFd + 'static>(
    gbm: &GbmDevice<A>,
    display: &EGLDisplay,
    size: Size<i32, Physical>,
) -> io::Result<GbmBuffer> {
    let modifiers = display
        .dmabuf_render_formats()
        .iter()
        .filter(|f| f.code == Fourcc::Xrgb8888 && f.modifier != Modifier::Invalid)
        .map(|f| f.modifier)
        .collect::<Vec<_>>();
    let flags = GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT;
    if modifiers.is_empty() {
        return gbm
            .create_buffer_object::<()>(size.w as u32, size.h as u32, Fourcc::Xrgb8888, flags)
            .map(|bo| GbmBuffer::from_bo(bo, true));
    }
    gbm.create_buffer_object_with_modifiers2::<()>(
        size.w as u32,
        size.h as u32,
        Fourcc::Xrgb8888,
        modifiers.into_iter(),
        flags,
    )
    .map(|bo| GbmBuffer::from_bo(bo, false))
}
fn framebuffer_flags(buffer: &GbmBuffer) -> control::FbCmd2Flags {
    if Buffer::format(buffer).modifier == Modifier::Invalid {
        control::FbCmd2Flags::empty()
    } else {
        control::FbCmd2Flags::MODIFIERS
    }
}

pub(super) struct Scanout {
    pub framebuffer: control::framebuffer::Handle,
    pub dmabuf: Dmabuf,
    _buffer: GbmBuffer,
    device: DrmDeviceFd,
}
impl Drop for Scanout {
    fn drop(&mut self) {
        let _ = self.device.destroy_framebuffer(self.framebuffer);
    }
}
// An in-flight flip owns both buffers of that head, not the whole desktop.
// Coalesce intervening frames into a single copy of the newest complete scene.
#[derive(Default, Clone, Copy)]
struct Flip {
    front: usize,
    deadline: Option<Instant>,
    behind: bool,
}
fn pending_deadline(flips: &[Flip]) -> Option<Instant> {
    flips.iter().filter_map(|f| f.deadline).min()
}
impl Flip {
    fn available(&mut self) -> Option<usize> {
        if self.deadline.is_some() {
            self.behind = true;
            None
        } else {
            Some(1 - self.front)
        }
    }
    fn submitted(&mut self, index: usize, now: Instant) {
        self.front = index;
        self.deadline = Some(now + Duration::from_secs(1));
        self.behind = false;
    }
    fn complete(&mut self) -> bool {
        self.deadline.take().is_some() && std::mem::take(&mut self.behind)
    }
}
pub(super) struct DesktopGpu {
    flips: Vec<Flip>,
    pub renderer: GlesRenderer,
    pub scanouts: Vec<[Scanout; 2]>,
    pub scene: Option<[GlesTexture; 2]>,
}
impl DesktopGpu {
    pub fn new(
        device: &drm::DrmDevice,
        size: Size<i32, Physical>,
        heads: &[displays::Head],
    ) -> DesktopResult<Self> {
        // Use the display's exact device, never an unrelated first GPU.
        let gbm = GbmDevice::new(device.device_fd().clone())?;
        let display = unsafe { EGLDisplay::new(gbm.clone())? };
        let context = EGLContext::new(&display)?;
        let mut renderer = unsafe { GlesRenderer::new(context)? };
        let name = renderer.with_context(|gl| unsafe {
            let p = gl.GetString(smithay::backend::renderer::gles::ffi::RENDERER);
            if p.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(p.cast())
                    .to_string_lossy()
                    .into_owned()
            }
        })?;
        if name.is_empty()
            || ["llvmpipe", "softpipe", "software", "swrast"]
                .iter()
                .any(|s| name.to_lowercase().contains(s))
        {
            return Err(io::Error::other("no hardware GL renderer on display device").into());
        }
        tracing::info!(renderer = %name, "desktop GPU selected");
        let make = |renderer: &mut GlesRenderer, size| -> DesktopResult<Scanout> {
            let buffer = allocate_scanout(&gbm, &display, size)?;
            let mut dmabuf = buffer.export()?;
            // Validate import/render before selecting this backend.
            let mut target = renderer.bind(&mut dmabuf)?;
            let mut frame = renderer.render(&mut target, size, Transform::Normal)?;
            frame.clear(
                Color32F::new(0.027, 0.075, 0.082, 1.0),
                &[Rectangle::from_size(size)],
            )?;
            frame.finish()?.wait()?;
            drop(target);
            let framebuffer = device.add_planar_framebuffer(&buffer, framebuffer_flags(&buffer))?;
            Ok(Scanout {
                framebuffer,
                dmabuf,
                _buffer: buffer,
                device: device.device_fd().clone(),
            })
        };
        let mut scanouts = Vec::new();
        for head in heads {
            let (w, h) = head.mode.size();
            let extent = (i32::from(w), i32::from(h)).into();
            scanouts.push([make(&mut renderer, extent)?, make(&mut renderer, extent)?]);
        }
        let scene = if heads.len() == 1 && heads[0].direct() {
            None
        } else {
            let mut texture = || renderer.create_buffer(Fourcc::Xrgb8888, (size.w, size.h).into());
            Some([texture()?, texture()?])
        };
        tracing::info!("GPU desktop composition enabled on display device");
        Ok(Self {
            renderer,
            scanouts,
            scene,
            flips: vec![Flip::default(); heads.len()],
        })
    }
    pub fn framebuffer(&self, index: usize, front: usize) -> control::framebuffer::Handle {
        let slot = if self.scene.is_some() {
            self.flips[index].front
        } else {
            front
        };
        self.scanouts[index][slot].framebuffer
    }
    pub fn reset_pending(&mut self) {
        for flip in &mut self.flips {
            flip.deadline = None;
            flip.behind = false;
        }
    }
    pub fn deadline(&self) -> Option<Instant> {
        pending_deadline(&self.flips)
    }
    pub fn blocked(&self) -> bool {
        self.flips.iter().all(|f| f.deadline.is_some())
    }
    fn submit(
        &mut self,
        device: &drm::DrmDevice,
        scene_index: usize,
        i: usize,
        head: &displays::Head,
    ) -> DesktopResult<()> {
        let Some(slot) = self.flips[i].available() else {
            return Ok(());
        };
        let scene = &self.scene.as_ref().expect("multi-output scene")[scene_index];
        let mut target = self.renderer.bind(&mut self.scanouts[i][slot].dmabuf)?;
        let extent = head.tile.extent();
        let mut frame = self
            .renderer
            .render(&mut target, extent, Transform::Normal)?;
        blit_head(&mut frame, scene, head.tile)?;
        frame.finish()?.wait()?;
        drop(target);
        device.page_flip(
            head.crtc,
            self.scanouts[i][slot].framebuffer,
            control::PageFlipFlags::EVENT,
            None,
        )?;
        self.flips[i].submitted(slot, Instant::now());
        Ok(())
    }
    pub fn distribute(
        &mut self,
        device: &drm::DrmDevice,
        back: usize,
        heads: &[displays::Head],
    ) -> DesktopResult<()> {
        for (i, head) in heads.iter().enumerate() {
            self.submit(device, back, i, head)?;
        }
        Ok(())
    }
    pub fn complete(
        &mut self,
        device: &drm::DrmDevice,
        front: usize,
        i: usize,
        head: &displays::Head,
    ) -> DesktopResult<()> {
        if self.flips[i].complete() {
            self.submit(device, front, i, head)?;
        }
        Ok(())
    }
    pub fn capture(
        &mut self,
        front: usize,
        size: Size<i32, Physical>,
    ) -> DesktopResult<hardware_keys::Capture> {
        let rect = Rectangle::from_size((size.w, size.h).into());
        let mapping = if let Some(scene) = &self.scene {
            self.renderer
                .copy_texture(&scene[front], rect, Fourcc::Argb8888)?
        } else {
            let mut dmabuf = self.scanouts[0][front].dmabuf.clone();
            let target = self.renderer.bind(&mut dmabuf)?;
            self.renderer
                .copy_framebuffer(&target, rect, Fourcc::Argb8888)?
        };
        let pixels = self.renderer.map_texture(&mapping)?.to_vec();
        let stride = size.w as usize * 4;
        Ok(hardware_keys::Capture {
            pixels,
            width: size.w,
            height: size.h,
            stride: stride as i32,
        })
    }
}

// The compositor paints one scene. Sampling its native output rectangles
// here keeps rotation entirely on the display GPU, including cursor pixels.
fn blit_head(
    frame: &mut smithay::backend::renderer::gles::GlesFrame<'_, '_>,
    texture: &GlesTexture,
    tile: displays::Tile,
) -> DesktopResult<()> {
    let a = tile.area;
    let src = Rectangle::new(
        (a.loc.x as f64, a.loc.y as f64).into(),
        (a.size.w as f64, a.size.h as f64).into(),
    );
    let dst = Rectangle::from_size(tile.extent());
    let transform = tile.transform();
    Frame::render_texture_from_to(frame, texture, src, dst, &[dst], &[dst], transform, 1.0)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::backend::egl::EGLDevice;
    use smithay::backend::renderer::element::Element;

    #[test]
    fn fractional_scale_changes_geometry_not_opacity() {
        let palette = outpost_tokens::workspace_palette(
            Default::default(),
            Default::default(),
            outpost_tokens::Appearance::Dark,
            None,
        );
        let rect = CoreRect::new(30, 40, 200, 100);
        for scale in [1.0, 1.25, 1.5, 2.0, 2.5] {
            for element in snap_preview_border_elements(rect, scale, palette) {
                assert_eq!(element.color().components(), palette.focus.as_srgba_f32());
            }
            let element = solid_color_rect_element(rect, scale, [0.1, 0.2, 0.3, 0.5]);
            assert_eq!(element.color().a(), 0.5);
            assert_eq!(
                element.geometry(scale.into()),
                smithay_rect(rect).to_physical_precise_round(scale)
            );
        }
    }

    #[test]
    #[ignore = "explicit DRM primary node required; allocation/render/readback only, no modesetting"]
    fn scanout_buffers_render_and_read_back() {
        use std::os::fd::{AsFd, BorrowedFd};
        struct ProbeDevice(std::fs::File);
        impl AsFd for ProbeDevice {
            fn as_fd(&self) -> BorrowedFd<'_> {
                self.0.as_fd()
            }
        }
        impl smithay::reexports::drm::Device for ProbeDevice {}
        impl control::Device for ProbeDevice {}
        let path = std::env::var("OUTPOST_DRM_PRIMARY_NODE").expect("explicit primary node");
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        let device = std::sync::Arc::new(ProbeDevice(file));
        let gbm = GbmDevice::new(device.clone()).unwrap();
        let display = unsafe { EGLDisplay::new(gbm.clone()).unwrap() };
        let context = EGLContext::new(&display).unwrap();
        let mut renderer = unsafe { GlesRenderer::new(context).unwrap() };
        for size in [(800, 500), (2880, 1800), (3840, 2160), (5120, 2880)] {
            let size: Size<i32, Physical> = size.into();
            let buffer = allocate_scanout(&gbm, &display, size).unwrap();
            eprintln!("{size:?}: {:?}", Buffer::format(&buffer));
            let mut dmabuf = buffer.export().unwrap();
            let mut target = renderer.bind(&mut dmabuf).unwrap();
            let mut frame = renderer
                .render(&mut target, size, Transform::Normal)
                .unwrap();
            frame
                .clear(Color32F::BLACK, &[Rectangle::from_size(size)])
                .unwrap();
            frame
                .clear(
                    Color32F::new(1.0, 0.0, 0.0, 1.0),
                    &[Rectangle::new((0, 0).into(), (20, 20).into())],
                )
                .unwrap();
            frame.finish().unwrap().wait().unwrap();
            let mapping = renderer
                .copy_framebuffer(
                    &target,
                    Rectangle::from_size((size.w, size.h).into()),
                    Fourcc::Argb8888,
                )
                .unwrap();
            let bytes = renderer.map_texture(&mapping).unwrap();
            assert_eq!(&bytes[..3], &[0, 0, 255]);
            let bottom = ((size.h - 1) * size.w * 4) as usize;
            assert_eq!(&bytes[bottom..bottom + 3], &[0, 0, 0]);
            // Register only our private buffer; never set_crtc/page_flip/set_master.
            let fb = device
                .add_planar_framebuffer(&buffer, framebuffer_flags(&buffer))
                .unwrap();
            device.destroy_framebuffer(fb).unwrap();
            eprintln!("render, upright readback and KMS registration passed");
        }
    }

    #[test]
    #[ignore = "requires OUTPOST_RENDER_NODE, no modeset"]
    fn monitor_gpu_parity() {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(env::var_os("OUTPOST_RENDER_NODE").unwrap())
            .unwrap();
        let gbm = GbmDevice::new(Arc::new(file)).unwrap();
        let display = unsafe { EGLDisplay::new(gbm.clone()).unwrap() };
        let mut renderer =
            unsafe { GlesRenderer::new(EGLContext::new(&display).unwrap()).unwrap() };
        let name = renderer
            .with_context(|gl| unsafe {
                std::ffi::CStr::from_ptr(
                    gl.GetString(smithay::backend::renderer::gles::ffi::RENDERER)
                        .cast(),
                )
                .to_string_lossy()
                .into_owned()
            })
            .unwrap();
        eprintln!("GL renderer {name}");
        assert!(!name.contains("llvmpipe"));
        let portraits = [(3440, 1440, false), (2560, 1440, true), (3840, 2160, true)];
        let laptop = [(2880, 1800, false), (5120, 2880, false)];
        let external = [(5120, 2880, false)];
        for (modes, stacked) in [
            (portraits.as_slice(), false),
            (portraits.as_slice(), true),
            (laptop.as_slice(), false),
            ([laptop[1], laptop[0]].as_slice(), false),
            (external.as_slice(), false),
        ] {
            let (mut size, mut tiles) = displays::layout(modes).unwrap();
            if stacked {
                // Offset the primary beneath both portrait screens. This also
                // exercises a nonzero source Y in the final scanout shader.
                tiles[0].area.loc = (160, 3840).into();
                tiles[1].area.loc = (0, 1280).into();
                tiles[2].area.loc = (1440, 0).into();
                size = (3600, 5280).into();
            }
            let mut scene: GlesTexture = renderer
                .create_buffer(Fourcc::Xrgb8888, (size.w, size.h).into())
                .unwrap();
            let mut target = renderer.bind(&mut scene).unwrap();
            let mut frame = renderer
                .render(&mut target, size, Transform::Normal)
                .unwrap();
            frame
                .clear(Color32F::BLACK, &[Rectangle::from_size(size)])
                .unwrap();
            for tile in &tiles {
                let mut r = tile.area;
                r.size.w /= 2;
                r.size.h /= 3;
                frame.clear(Color32F::new(1., 0., 0., 1.), &[r]).unwrap();
            }
            frame.finish().unwrap().wait().unwrap();
            drop(target);
            for (tile, (w, h, rotated)) in tiles.into_iter().zip(modes.iter().copied()) {
                for reverse in 0..=usize::from(rotated) {
                    let tile = if reverse == 1 {
                        tile.opposite_portrait()
                    } else {
                        tile
                    };
                    let size = (i32::from(w), i32::from(h)).into();
                    let bo = allocate_scanout(&gbm, &display, size).unwrap();
                    let mut dmabuf = bo.export().unwrap();
                    let mut target = renderer.bind(&mut dmabuf).unwrap();
                    let mut frame = renderer
                        .render(&mut target, size, Transform::Normal)
                        .unwrap();
                    blit_head(&mut frame, &scene, tile).unwrap();
                    frame.finish().unwrap().wait().unwrap();
                    let data = renderer
                        .copy_framebuffer(
                            &target,
                            Rectangle::from_size((size.w, size.h).into()),
                            Fourcc::Argb8888,
                        )
                        .unwrap();
                    let pixels = renderer.map_texture(&data).unwrap();
                    let mut wrong = 0;
                    let (pixels, remainder) = pixels.as_chunks::<4>();
                    assert!(remainder.is_empty());
                    assert_eq!(pixels.len(), size.w as usize * size.h as usize);
                    for (i, p) in pixels.iter().enumerate() {
                        let (x, y) = (i as i32 % size.w, i as i32 / size.w);
                        let (u, v) = if reverse == 1 {
                            (size.h - 1 - y, x)
                        } else if rotated {
                            (y, size.w - 1 - x)
                        } else {
                            (x, y)
                        };
                        let red = u < tile.area.size.w / 2 && v < tile.area.size.h / 3;
                        if p[..3] != [0, 0, if red { 255 } else { 0 }] {
                            wrong += 1;
                        }
                    }
                    eprintln!("{w}x{h} {:?} wrong={wrong}", tile.transform());
                    assert_eq!(wrong, 0);
                }
            }
        }
    }

    #[test]
    #[ignore = "requires OUTPOST_RENDER_NODE, private framebuffer only"]
    fn screensaver_gpu_viewports() {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(env::var_os("OUTPOST_RENDER_NODE").unwrap())
            .unwrap();
        let gbm = GbmDevice::new(Arc::new(file)).unwrap();
        // SAFETY: this test owns the display and its current context.
        let display = unsafe { EGLDisplay::new(gbm).unwrap() };
        let mut renderer =
            unsafe { GlesRenderer::new(EGLContext::new(&display).unwrap()).unwrap() };
        let (size, tiles) =
            displays::layout(&[(3440, 1440, false), (2560, 1440, true), (3840, 2160, true)])
                .unwrap();
        let mut scene: GlesTexture = renderer
            .create_buffer(Fourcc::Xrgb8888, (size.w, size.h).into())
            .unwrap();
        for areas in [
            vec![Rectangle::from_size(size)],
            tiles.iter().map(|t| t.area).collect(),
        ] {
            let mut elements = Vec::new();
            for area in &areas {
                let source = saver_frame_size(area.size, areas.len());
                let mut pixels = Vec::new();
                for y in 0..source.h {
                    for x in 0..source.w {
                        pixels.extend_from_slice(&[
                            (x * 255 / source.w) as u8,
                            (y * 255 / source.h) as u8,
                            128,
                            255,
                        ]);
                    }
                }
                let buffer = ScreensaverUpload::new(source, std::rc::Rc::new(pixels)).buffer;
                elements.push(
                    SaverFrame {
                        view: SaverView {
                            area: *area,
                            source,
                        },
                        buffer,
                    }
                    .element(&mut renderer)
                    .unwrap(),
                );
            }
            let mut target = renderer.bind(&mut scene).unwrap();
            let mut frame = renderer
                .render(&mut target, size, Transform::Normal)
                .unwrap();
            let damage = [Rectangle::from_size(size)];
            frame.clear(Color32F::BLACK, &damage).unwrap();
            draw_render_elements(&mut frame, 1.0, &elements, &damage).unwrap();
            frame.finish().unwrap().wait().unwrap();
            let data = renderer
                .copy_framebuffer(
                    &target,
                    Rectangle::from_size((size.w, size.h).into()),
                    Fourcc::Argb8888,
                )
                .unwrap();
            let pixels = renderer.map_texture(&data).unwrap();
            for area in areas {
                let mut wrong = 0;
                for y in 0..area.size.h {
                    for x in 0..area.size.w {
                        let i = (((area.loc.y + y) * size.w + area.loc.x + x) * 4) as usize;
                        if (pixels[i] as i32 - x * 255 / area.size.w).abs() > 2
                            || (pixels[i + 1] as i32 - y * 255 / area.size.h).abs() > 2
                            || pixels[i + 2] != 128
                        {
                            wrong += 1;
                        }
                    }
                }
                eprintln!("{area:?} incorrect pixels: {wrong}");
                assert_eq!(wrong, 0);
            }
        }
    }

    #[test]
    fn slow_monitor_coalesces_without_blocking_fast_monitor() {
        let mut fast = Flip::default();
        let mut slow = Flip::default();
        let now = Instant::now();
        for f in [&mut fast, &mut slow] {
            let slot = f.available().unwrap();
            f.submitted(slot, now);
        }
        assert!(!fast.complete());
        assert_eq!(
            pending_deadline(&[fast, slow]),
            Some(now + Duration::from_secs(1))
        );
        assert_eq!(fast.available(), Some(0));
        fast.submitted(0, now);
        assert_eq!(slow.available(), None);
        assert_eq!(slow.available(), None);
        assert_eq!(slow.front, 1);
        assert!(slow.complete());
        assert_eq!(slow.available(), Some(0));
        slow.submitted(0, now);
        assert!(!slow.complete());
        assert!(!slow.complete());
    }

    fn test_renderer() -> GlesRenderer {
        for device in EGLDevice::enumerate().unwrap() {
            if let Ok(display) = unsafe { EGLDisplay::new(device) }
                && let Ok(context) = EGLContext::new(&display)
                && let Ok(renderer) = unsafe { GlesRenderer::new(context) }
            {
                return renderer;
            }
        }
        panic!("EGL device required for explicit GPU parity test");
    }
    #[test]
    #[ignore = "offscreen EGL upload performance evidence"]
    fn screensaver_upload_benchmark() {
        let mut gpu = test_renderer();
        for (w, h) in [(2880, 1800), (3840, 2160)] {
            let data = std::rc::Rc::new(vec![255; w * h * 4]);
            let size = (w as i32, h as i32).into();
            let mut upload = ScreensaverUpload::new(size, data.clone());
            for reuse in [false, true] {
                let start = Instant::now();
                for i in 0..90 {
                    let mut pixels = (*data).clone();
                    pixels[0] = i as u8;
                    let pixels = std::rc::Rc::new(pixels);
                    if reuse {
                        upload.update(size, pixels);
                    } else {
                        upload = ScreensaverUpload::new(size, pixels);
                    }
                    let _element = MemoryRenderBufferRenderElement::from_buffer(
                        &mut gpu,
                        (0.0, 0.0),
                        &upload.buffer,
                        None,
                        None,
                        None,
                        Kind::Unspecified,
                    )
                    .unwrap();
                }
                eprintln!(
                    "upload {w}x{h} reuse={reuse}: {} us/frame",
                    start.elapsed().as_micros() / 90
                );
            }
        }
    }

    fn pixels(
        renderer: &mut GlesRenderer,
        texture: &GlesTexture,
        size: Size<i32, Physical>,
    ) -> Vec<u8> {
        let mapping = renderer
            .copy_texture(
                texture,
                Rectangle::from_size((size.w, size.h).into()),
                Fourcc::Argb8888,
            )
            .unwrap();
        renderer.map_texture(&mapping).unwrap().to_vec()
    }

    #[test]
    #[ignore = "requires EGL; regression for overlapping scanout damage alpha blending"]
    fn overlapping_settings_redraws_keep_background_brightness() {
        let mut gpu = test_renderer();
        let size: Size<i32, Physical> = (32, 24).into();
        let full = Rectangle::from_size(size);
        let overlapping = vec![full, full, Rectangle::new((3, 4).into(), (12, 10).into())];
        let normalized = disjoint_output_damage(overlapping.clone(), size);
        let mut images = Vec::new();
        for damage in [vec![full], overlapping, normalized] {
            let mut texture = gpu
                .create_buffer(Fourcc::Argb8888, (32, 24).into())
                .unwrap();
            {
                let mut target = gpu.bind(&mut texture).unwrap();
                let mut frame = gpu.render(&mut target, size, Transform::Normal).unwrap();
                frame.clear(Color32F::BLACK, &[full]).unwrap();
                let element = solid_color_rect_element(core_rect(size), 1.0, [0.2, 0.4, 0.6, 0.5]);
                draw_render_elements::<GlesRenderer, _, _>(&mut frame, 1.0, &[element], &damage)
                    .unwrap();
                frame.finish().unwrap().wait().unwrap();
            }
            images.push(pixels(&mut gpu, &texture, size));
        }
        assert_ne!(
            images[0], images[1],
            "raw overlap must reproduce the brightness bug"
        );
        assert_eq!(
            images[0], images[2],
            "normalized damage must blend exactly once"
        );
    }

    fn compare(a: &[u8], b: &[u8], name: &str) {
        assert_eq!(a.len(), b.len());
        let mut total = 0u64;
        let mut bad = 0;
        for (a, b) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            let delta = (0..3)
                .map(|c| a[c].abs_diff(b[c]) as u64)
                .collect::<Vec<_>>();
            total += delta.iter().sum::<u64>();
            bad += usize::from(delta.iter().any(|d| *d > 12));
        }
        let mean = total as f64 / (a.len() / 4 * 3) as f64;
        eprintln!(
            "{name}: mean={mean:.4}, differing pixels={bad}/{}",
            a.len() / 4
        );
        assert!(mean < 1.0, "{name}: mean={mean}");
        assert!(bad <= a.len() / 4 / 100, "{name}: differing pixels={bad}");
    }
    #[test]
    #[ignore = "requires EGL; shared Workspace scene and live Overview texture parity"]
    fn shared_scene_and_overview_match_cpu() {
        let mut gpu = test_renderer();
        let mut cpu = PixmanRenderer::new().unwrap();
        for scale in [1.0, 1.5, 2.0] {
            let size: Size<i32, Physical> = (800, 500).into();
            let output = core_rect(logical_output_size(size, (scale * 100.0) as u16));
            let workspace =
                Workspace::new(WorkspaceId(1), "Parity", output, outpost_tokens::RAIL_WIDTH);
            let mut wallpaper = Vec::new();
            for y in 0..size.h {
                for x in 0..size.w {
                    wallpaper.extend_from_slice(&[
                        (x % 190 + 20) as u8,
                        (y % 180 + 30) as u8,
                        70,
                        255,
                    ]);
                }
            }
            let mut buffers = WorkspaceBuffers {
                gpu: None,
                framebuffer: MemoryRenderBuffer::new(
                    Fourcc::Xrgb8888,
                    (size.w, size.h),
                    1,
                    Transform::Normal,
                    None,
                ),
                wallpaper: MemoryRenderBuffer::from_slice(
                    &wallpaper,
                    Fourcc::Argb8888,
                    (size.w, size.h),
                    1,
                    Transform::Normal,
                    None,
                ),
                tint: workspace_tint("ember-reach"),
            };
            let palette = outpost_tokens::workspace_palette(
                Default::default(),
                Default::default(),
                outpost_tokens::Appearance::Dark,
                None,
            );
            let preview = Some(CoreRect::new(110, 60, 220, 180));
            render_workspace(
                &mut cpu,
                None,
                &mut buffers,
                &workspace,
                &[],
                &[],
                0,
                output,
                size,
                scale,
                palette,
                None,
                preview,
            )
            .unwrap();
            let mut reference = Vec::new();
            buffers
                .framebuffer
                .render()
                .draw(|bytes| -> std::result::Result<_, io::Error> {
                    reference.extend_from_slice(bytes);
                    Ok(Vec::new())
                })
                .unwrap();
            let mut texture = gpu
                .create_buffer(Fourcc::Xrgb8888, (size.w, size.h).into())
                .unwrap();
            {
                let mut target = gpu.bind(&mut texture).unwrap();
                draw_workspace(
                    &mut gpu,
                    &mut target,
                    &buffers.wallpaper,
                    &workspace,
                    &[],
                    &[],
                    0,
                    output,
                    size,
                    scale,
                    palette,
                    None,
                    preview,
                )
                .unwrap();
            }
            compare(
                &reference,
                &pixels(&mut gpu, &texture, size),
                &format!("workspace scale {scale}"),
            );
            buffers.gpu = Some(TextureRenderBuffer::from_texture(
                &gpu,
                texture,
                1,
                Transform::Normal,
                None,
            ));
            // Changing content must be sampled from the authoritative GPU target,
            // with the same source and transition geometry as CPU Overview.
            let mut view = workspace_views(
                &[workspace],
                &[true],
                logical_output_size(size, (scale * 100.0) as u16),
                ViewMode::Overview,
            )
            .remove(0);
            view.alpha = 0.73;
            let element = gpu.workspace_element(&buffers, &view, scale).unwrap();
            let mut result = gpu
                .create_buffer(Fourcc::Xrgb8888, (size.w, size.h).into())
                .unwrap();
            {
                let mut target = gpu.bind(&mut result).unwrap();
                let mut frame = gpu.render(&mut target, size, Transform::Normal).unwrap();
                frame
                    .clear(Color32F::BLACK, &[Rectangle::from_size(size)])
                    .unwrap();
                draw_render_elements(&mut frame, scale, &[element], &[Rectangle::from_size(size)])
                    .unwrap();
                frame.finish().unwrap().wait().unwrap();
            }
            let mut image = pixman::Image::new(
                pixman::FormatCode::X8R8G8B8,
                size.w as usize,
                size.h as usize,
                true,
            )
            .unwrap();
            let element = cpu.workspace_element(&buffers, &view, scale).unwrap();
            {
                let mut target = cpu.bind(&mut image).unwrap();
                let mut frame = cpu.render(&mut target, size, Transform::Normal).unwrap();
                frame
                    .clear(Color32F::BLACK, &[Rectangle::from_size(size)])
                    .unwrap();
                draw_render_elements(&mut frame, scale, &[element], &[Rectangle::from_size(size)])
                    .unwrap();
                frame.finish().unwrap().wait().unwrap();
            }
            compare(
                unsafe {
                    std::slice::from_raw_parts(
                        image.data().cast::<u8>(),
                        size.w as usize * size.h as usize * 4,
                    )
                },
                &pixels(&mut gpu, &result, size),
                &format!("overview scale {scale}"),
            );
        }
    }
}
