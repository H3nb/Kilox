// SPDX-License-Identifier: GPL-3.0-only
use std::{
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    task::{Context, Poll, Wake, Waker},
    thread,
};

use kilox_host::{
    Clear3d, DrawBatch3d, PipelineState3d, Rect, RenderError3d, RenderTarget3d, Renderer3d,
    Surface, TextureFormat3d, TextureKey, TextureUpload, Viewport3d,
};

use super::{
    draw::{Draw, DrawOwner},
    rescale::Rescale,
    scale::RasterSize,
    target::{Attachments, Transfers},
    target_ops::TargetOps,
    textures::Textures,
};
use super::{geometry, resident, scale};

pub(crate) fn embedded_outline_slices() -> Option<[&'static [u8]; 6]> {
    super::resident::load_embedded_outline_slices().ok()
}

/// Framebuffer transfer counts for one renderer. Texture and vertex uploads are separate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TransferStats3d {
    pub color_uploads: u64,
    pub color_readbacks: u64,
    pub depth_uploads: u64,
    pub depth_readbacks: u64,
    pub draw_submissions: u64,
    pub draw_pipeline_creations: u64,
    pub queue_submits: u64,
}

/// Fixed-function 3D renderer on a native wgpu device.
///
/// Bound color and depth live in GPU attachments until resolve. Immediate
/// draws use separate attachments and load/store the caller's logical pixels.
pub struct WgpuRenderer3d {
    pub(super) gpu: Gpu,
    pub(super) active: Option<Bound>,
    pub(super) reusable: Option<(RenderTarget3d, Attachments)>,
    pub(super) immediate: Option<(RenderTarget3d, Attachments)>,
    pub(super) screen_scale: u32,
    pub(super) rescale: Option<Rescale>,
    pub(super) transfers: Transfers,
    pub(super) target_ops: TargetOps,
    pub(super) draw: Mutex<Draw>,
    pub(super) textures: Textures,
    pub(super) stats: TransferStats3d,
    pub(super) resident: Option<resident::Screen>,
    pub(super) prefer_cpu_immediate_images: bool,
}

pub(super) struct Bound {
    pub(super) id: RenderTarget3d,
    pub(super) clip: Rect,
    pub(super) attachments: Attachments,
}

pub(crate) struct Gpu {
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) lost: Arc<AtomicBool>,
}

impl WgpuRenderer3d {
    /// Constructs a renderer using the supplied native device and its queue.
    /// The renderer installs the device's loss callback.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, RenderError3d> {
        Self::with_screen_scale(device, queue, 1)
    }

    /// Configures an integer screen raster scale. Targets that exceed the
    /// adapter or attachment budget return `InvalidDimensions` before allocation.
    pub fn with_screen_scale(
        device: wgpu::Device,
        queue: wgpu::Queue,
        scale: u32,
    ) -> Result<Self, RenderError3d> {
        Self::with_screen_scale_and_device_lost_handler(device, queue, scale, |_, _| {})
    }

    /// Installs a single loss callback when a host shares this renderer's device.
    pub fn with_screen_scale_and_device_lost_handler(
        device: wgpu::Device,
        queue: wgpu::Queue,
        scale: u32,
        notify_host: impl Fn(wgpu::DeviceLostReason, String) + Send + 'static,
    ) -> Result<Self, RenderError3d> {
        if scale == 0 {
            return Err(RenderError3d::InvalidDimensions);
        }
        let lost = Arc::new(AtomicBool::new(false));
        let notify = Arc::clone(&lost);
        device.set_device_lost_callback(move |reason, message| {
            notify.store(true, Ordering::Release);
            notify_host(reason, message);
        });
        let gpu = Gpu {
            device,
            queue,
            lost,
        };
        let (textures, draw, target_ops, rescale) = gpu.checked(|| {
            let textures = Textures::new(&gpu);
            let draw = Draw::new(&gpu, &textures);
            let target_ops = TargetOps::new(&gpu);
            (
                textures,
                draw,
                target_ops,
                (scale > 1).then(|| Rescale::new(&gpu)),
            )
        })?;
        Ok(Self {
            gpu,
            active: None,
            reusable: None,
            immediate: None,
            screen_scale: scale,
            rescale,
            textures,
            draw: Mutex::new(draw),
            target_ops,
            transfers: Transfers::default(),
            stats: TransferStats3d::default(),
            resident: None,
            prefer_cpu_immediate_images: false,
        })
    }

    /// Lets the VM rasterize frequent CPU-owned image batches locally when
    /// this renderer would have to synchronize a transfer on each command.
    pub fn prefer_cpu_immediate_images(&mut self) {
        self.prefer_cpu_immediate_images = true;
    }

    /// Greatest scale allowed for a logical screen of this size and depth format.
    pub fn max_screen_scale(&self, size: (u32, u32), depth: bool) -> Result<u32, RenderError3d> {
        scale::maximum(&self.gpu, size, depth)
    }

    /// Physical color of the active bound screen, or the most recently released
    /// bound screen while its attachment is retained. An offscreen target never
    /// appears here. The texture can be sampled on this renderer's device.
    pub fn screen_color_attachment(&self) -> Option<&wgpu::Texture> {
        if let Some(pass) = &self.active {
            if matches!(pass.id, RenderTarget3d::Screen { .. }) {
                if let Ok(mut draw) = self.draw.lock() {
                    let _ = draw.flush_if(DrawOwner::Active, &self.gpu, &pass.attachments);
                }
                return Some(&pass.attachments.color);
            }
            return None;
        }
        screen_color(self.reusable.as_ref())
    }

    /// Physical color retained from the most recent immediate draw to a screen.
    pub fn immediate_screen_color_attachment(&self) -> Option<&wgpu::Texture> {
        screen_color(self.immediate.as_ref())
    }

    pub fn transfer_stats(&self) -> TransferStats3d {
        let queue_submits = self.draw.lock().map_or(0, |draw| draw.queue_submits());
        TransferStats3d {
            queue_submits,
            ..self.stats
        }
    }

    pub(super) fn flush_active_draws(&mut self) -> Result<(), RenderError3d> {
        let draw = self
            .draw
            .get_mut()
            .map_err(|_| RenderError3d::BackendFailure)?;
        if draw.owner() != DrawOwner::Active {
            return Ok(());
        }
        let Some(pass) = self.active.as_ref() else {
            draw.discard();
            return Ok(());
        };
        draw.flush(&self.gpu, &pass.attachments)
    }

    pub(super) fn flush_resident_3d_draws(&mut self) -> Result<(), RenderError3d> {
        let draw = self
            .draw
            .get_mut()
            .map_err(|_| RenderError3d::BackendFailure)?;
        if draw.owner() != DrawOwner::ResidentWorking {
            return Ok(());
        }
        let Some(working) = self
            .resident
            .as_ref()
            .and_then(|screen| screen.working.as_ref())
        else {
            draw.discard();
            return Ok(());
        };
        draw.flush(&self.gpu, working)
    }

    pub(super) fn flush_pending_draws(&mut self) -> Result<(), RenderError3d> {
        let owner = self
            .draw
            .get_mut()
            .map_err(|_| RenderError3d::BackendFailure)?
            .owner();
        match owner {
            DrawOwner::None => Ok(()),
            DrawOwner::Active => self.flush_active_draws(),
            DrawOwner::ResidentWorking => self.flush_resident_3d_draws(),
        }
    }
}

fn screen_color(pass: Option<&(RenderTarget3d, Attachments)>) -> Option<&wgpu::Texture> {
    let (id, att) = pass?;
    matches!(id, RenderTarget3d::Screen { .. }).then_some(&att.color)
}

pub(super) fn upload_color(
    gpu: &Gpu,
    rescale: &mut Option<Rescale>,
    transfers: &mut Transfers,
    att: &Attachments,
    surface: &Surface,
    resolve_depth: bool,
) -> Result<(), RenderError3d> {
    if att.size.scale == 1 {
        gpu.checked(|| transfers.upload_color(gpu, &att.color, surface))?
    } else {
        rescale
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?
            .upload_color(gpu, transfers, att, surface, resolve_depth)
    }
}

impl Renderer3d for WgpuRenderer3d {
    fn prefers_cpu_immediate_images(&self) -> bool {
        self.prefer_cpu_immediate_images
    }

    fn resident_screen(&mut self) -> Option<&mut dyn kilox_host::render3d::ResidentScreen> {
        if self.resident.is_some() {
            Some(self)
        } else {
            None
        }
    }

    fn begin_target(
        &mut self,
        target: RenderTarget3d,
        clip: Rect,
        depth_enabled: bool,
        initial_color: Option<&Surface>,
    ) -> Result<(), RenderError3d> {
        if self.active.is_some() {
            return Err(RenderError3d::TargetAlreadyActive);
        }
        let size = RasterSize::for_target(&self.gpu, target, self.screen_scale, depth_enabled)?;
        if initial_color.is_some_and(|src| src.dimensions() != size.logical) {
            return Err(RenderError3d::TargetMismatch);
        }
        self.flush_resident_3d_draws()?;
        let gpu = &self.gpu;
        let attachments = gpu.checked(|| {
            self.reusable
                .take()
                .map(|(_, att)| att)
                .filter(|att| att.matches(size, depth_enabled))
                .unwrap_or_else(|| {
                    Attachments::new(
                        gpu,
                        size,
                        depth_enabled,
                        self.rescale.as_ref().filter(|_| size.scale > 1),
                    )
                })
        })?;
        if let Some(src) = initial_color {
            upload_color(
                gpu,
                &mut self.rescale,
                &mut self.transfers,
                &attachments,
                src,
                false,
            )?;
        }
        gpu.checked(|| attachments.initialize(gpu, initial_color.is_some()))?;
        self.stats.color_uploads += u64::from(initial_color.is_some());
        self.active = Some(Bound {
            id: target,
            clip,
            attachments,
        });
        Ok(())
    }

    fn clear(
        &mut self,
        clear: Clear3d<'_>,
        viewport: Viewport3d,
        scissor: Option<Rect>,
    ) -> Result<(), RenderError3d> {
        self.gpu.check_live()?;
        let area = {
            let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
            geometry::area(pass.attachments.size.logical, pass.clip, viewport, scissor)
        };
        if let Some(area) = area {
            self.flush_pending_draws()?;
            let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
            self.target_ops.clear(
                &self.gpu,
                &mut self.transfers,
                &pass.attachments,
                clear,
                viewport,
                pass.attachments.size.scissor(area),
            )?;
        }
        Ok(())
    }

    fn sync_texture(&mut self, upload: TextureUpload<'_>) -> Result<(), RenderError3d> {
        self.gpu.check_live()?;
        if !self.textures.has(upload.key) {
            self.flush_pending_draws()?;
        }
        self.textures.sync(&self.gpu, upload)
    }

    fn has_texture(&self, key: TextureKey) -> bool {
        self.gpu.check_live().is_ok() && self.textures.has(key)
    }

    fn sync_texture_levels(
        &mut self,
        key: TextureKey,
        size: (u32, u32),
        format: TextureFormat3d,
        mips: &[&[i8]],
    ) -> Result<(), RenderError3d> {
        self.gpu.check_live()?;
        if !self.textures.has(key) {
            self.flush_pending_draws()?;
        }
        self.textures
            .sync_levels(&self.gpu, key, size, format, mips)
    }

    fn retain_textures(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        let _ = self.flush_pending_draws();
        self.textures.retain(live);
        if self.resident.is_some() {
            let _ = self.submit_batch();
            if let Some(screen) = &mut self.resident {
                screen.retain_sprites(live);
            }
        }
    }

    fn draw(
        &mut self,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d> {
        self.gpu.check_live()?;
        let area = {
            let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
            geometry::validate(state)?;
            geometry::area(
                pass.attachments.size.logical,
                pass.clip,
                state.viewport,
                state.scissor,
            )
        };
        if let Some(area) = area {
            self.flush_resident_3d_draws()?;
            let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
            self.draw
                .get_mut()
                .map_err(|_| RenderError3d::BackendFailure)?
                .record(
                    DrawOwner::Active,
                    &self.gpu,
                    &self.textures,
                    &pass.attachments,
                    area,
                    state,
                    batch,
                    &mut self.stats,
                )?;
        }
        Ok(())
    }

    fn draw_into(
        &mut self,
        target: RenderTarget3d,
        surface: &mut Surface,
        depth: Option<&mut [u32]>,
        clip: Rect,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d> {
        self.gpu.check_live()?;
        let size = target.dimensions();
        if surface.dimensions() != size {
            return Err(RenderError3d::TargetMismatch);
        }
        let raster = RasterSize::for_target(&self.gpu, target, self.screen_scale, depth.is_some())?;
        geometry::validate(state)?;
        let stride = size.0 as usize;
        let required = geometry::area(size, clip, Viewport3d::full(size.0, size.1), None)
            .map_or(0, |a| (a.y + a.height) as usize * stride);
        if depth.as_ref().is_some_and(|values| {
            values.len() < required
                || values.len() > surface.pixels().len()
                || !values.len().is_multiple_of(stride)
        }) {
            return Err(RenderError3d::DepthAttachmentMismatch);
        }
        let Some(area) = geometry::area(size, clip, state.viewport, state.scissor) else {
            return Ok(());
        };
        self.flush_pending_draws()?;
        let gpu = &self.gpu;
        let attachments = gpu.checked(|| {
            self.immediate
                .take()
                .map(|(_, att)| att)
                .filter(|att| att.matches(raster, depth.is_some()))
                .unwrap_or_else(|| {
                    Attachments::new(
                        gpu,
                        raster,
                        depth.is_some(),
                        self.rescale.as_ref().filter(|_| raster.scale > 1),
                    )
                })
        })?;
        upload_color(
            gpu,
            &mut self.rescale,
            &mut self.transfers,
            &attachments,
            surface,
            depth.is_some(),
        )?;
        self.stats.color_uploads += 1;
        // Depth32Float is not a valid WebGPU copy destination. Seed its values
        // from a color-format source via the depth-writing fullscreen pass.
        if let Some(depth) = depth.as_deref() {
            self.target_ops
                .seed(gpu, &mut self.transfers, &attachments, depth)?;
            self.stats.depth_uploads += 1;
        }
        self.draw
            .get_mut()
            .map_err(|_| RenderError3d::BackendFailure)?
            .render_immediate(
                gpu,
                &self.textures,
                &attachments,
                area,
                state,
                batch,
                &mut self.stats,
            )?;
        let resolved = if raster.scale > 1 {
            self.rescale
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?
                .reduce(gpu, &attachments, true, depth.is_some())?
        } else {
            &attachments
        };
        self.transfers
            .resolve(gpu, resolved, surface, depth, &mut self.stats)?;
        self.immediate = Some((target, attachments));
        Ok(())
    }

    fn end_target(
        &mut self,
        target: RenderTarget3d,
        dst_logical: Option<&mut Surface>,
    ) -> Result<(), RenderError3d> {
        let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
        if pass.id != target
            || dst_logical
                .as_ref()
                .is_some_and(|dst| dst.dimensions() != target.dimensions())
        {
            return Err(RenderError3d::TargetMismatch);
        }
        self.flush_active_draws()?;
        let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
        if let Some(dst) = dst_logical {
            let resolved = if pass.attachments.size.scale > 1 {
                self.rescale
                    .as_mut()
                    .ok_or(RenderError3d::BackendFailure)?
                    .reduce(&self.gpu, &pass.attachments, false, false)?
            } else {
                &pass.attachments
            };
            self.transfers
                .resolve(&self.gpu, resolved, dst, None, &mut self.stats)?;
        }
        self.reusable = self.active.take().map(|pass| (pass.id, pass.attachments));
        Ok(())
    }

    fn invalidate_caches(&mut self) {
        let _ = self.flush_pending_draws();
        if let Ok(draw) = self.draw.get_mut() {
            draw.discard();
        }
        self.active = None;
        self.reusable = None;
        self.immediate = None;
        if let Some(screen) = &mut self.resident {
            screen.invalidate();
        }
        if let Some(rescale) = &mut self.rescale {
            rescale.invalidate();
        }
        self.textures.retain(&mut |_| false);
    }
}

impl Gpu {
    pub(super) fn check_live(&self) -> Result<(), RenderError3d> {
        if self.lost.load(Ordering::Acquire) {
            return Err(RenderError3d::BackendFailure);
        }
        Ok(())
    }

    pub(super) fn checked<T>(&self, action: impl FnOnce() -> T) -> Result<T, RenderError3d> {
        self.check_live()?;
        let result = block_on(super::checked(&self.device, action)).map_err(|error| {
            #[cfg(test)]
            eprintln!("wgpu validation: {error}");
            match error {
                wgpu::Error::OutOfMemory { .. } => RenderError3d::AllocationFailed,
                _ => RenderError3d::BackendFailure,
            }
        })?;
        self.check_live()?;
        Ok(result)
    }

    pub(super) fn uniform(&self, label: &str) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub(super) fn write_words(&self, buffer: &wgpu::Buffer, words: [u32; 16]) {
        let mut bytes = [0; 64];
        for (out, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *out = word.to_le_bytes();
        }
        self.queue.write_buffer(buffer, 0, &bytes);
    }

    pub(super) fn encoder(&self) -> wgpu::CommandEncoder {
        self.device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Kilox 3D"),
            })
    }
}

pub(super) fn uniform_entry() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::FRAGMENT,
        count: None,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(64),
        },
    }
}

pub(crate) fn block_on<T>(future: impl Future<Output = T>) -> T {
    struct ThreadWaker(thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let mut future = std::pin::pin!(future);
    // Native wgpu error scopes normally complete synchronously.
    if let Poll::Ready(value) = future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        return value;
    }
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}
