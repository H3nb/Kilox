// SPDX-License-Identifier: GPL-3.0-only

mod draw;
mod geometry;
mod target;
mod target_ops;
mod textures;

use std::{
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    task::{Context, Poll, Wake, Waker},
    thread,
};

use kilox_host::{
    Clear3d, DrawBatch3d, PipelineState3d, Rect, RenderError3d, RenderTarget3d, Renderer3d,
    Surface, TextureFormat3d, TextureKey, TextureUpload, Viewport3d,
};

use self::{
    draw::Draw,
    target::{Attachments, Transfers},
    target_ops::TargetOps,
    textures::Textures,
};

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
}

/// Logical-resolution fixed-function 3D renderer on a native wgpu device.
///
/// Bound color and depth live in GPU attachments until resolve. Immediate
/// draws use separate attachments and load/store the caller's logical pixels.
pub struct WgpuRenderer3d {
    gpu: Gpu,
    active: Option<Bound>,
    reusable: Option<Attachments>,
    immediate: Option<Attachments>,
    transfers: Transfers,
    target_ops: TargetOps,
    draw: Draw,
    textures: Textures,
    stats: TransferStats3d,
}

struct Bound {
    id: RenderTarget3d,
    clip: Rect,
    attachments: Attachments,
}

pub(super) struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    lost: Arc<AtomicBool>,
}

impl WgpuRenderer3d {
    /// Constructs a renderer using the supplied native device and its queue.
    /// The renderer installs the device's loss callback.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, RenderError3d> {
        let lost = Arc::new(AtomicBool::new(false));
        let notify = Arc::clone(&lost);
        device.set_device_lost_callback(move |_, _| notify.store(true, Ordering::Release));
        let gpu = Gpu {
            device,
            queue,
            lost,
        };
        let (textures, draw, target_ops) = gpu.checked(|| {
            let textures = Textures::new(&gpu);
            let draw = Draw::new(&gpu, &textures);
            let target_ops = TargetOps::new(&gpu);
            (textures, draw, target_ops)
        })?;
        Ok(Self {
            gpu,
            active: None,
            reusable: None,
            immediate: None,
            textures,
            draw,
            target_ops,
            transfers: Transfers::default(),
            stats: TransferStats3d::default(),
        })
    }

    pub fn transfer_stats(&self) -> TransferStats3d {
        self.stats
    }
}

impl Renderer3d for WgpuRenderer3d {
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
        let size = target.dimensions();
        target::check_size(&self.gpu, size)?;
        if initial_color.is_some_and(|src| src.dimensions() != size) {
            return Err(RenderError3d::TargetMismatch);
        }
        let gpu = &self.gpu;
        let attachments = gpu.checked(|| {
            let attachments = self
                .reusable
                .take()
                .filter(|att| att.matches(size, depth_enabled))
                .unwrap_or_else(|| Attachments::new(gpu, size, depth_enabled));
            if let Some(src) = initial_color {
                self.transfers.upload_color(gpu, &attachments.color, src)?;
            }
            attachments.initialize(gpu, initial_color.is_some());
            Ok(attachments)
        })??;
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
        let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
        if let Some(area) = geometry::area(pass.attachments.size, pass.clip, viewport, scissor) {
            self.target_ops.clear(
                &self.gpu,
                &mut self.transfers,
                &pass.attachments,
                clear,
                viewport,
                area,
            )?;
        }
        Ok(())
    }

    fn sync_texture(&mut self, upload: TextureUpload<'_>) -> Result<(), RenderError3d> {
        self.gpu.check_live()?;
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
        self.textures
            .sync_levels(&self.gpu, key, size, format, mips)
    }

    fn retain_textures(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        self.textures.retain(live);
    }

    fn draw(
        &mut self,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d> {
        self.gpu.check_live()?;
        let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
        geometry::validate(state, batch)?;
        if let Some(area) = geometry::area(
            pass.attachments.size,
            pass.clip,
            state.viewport,
            state.scissor,
        ) {
            self.draw.render(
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
        target::check_size(&self.gpu, size)?;
        geometry::validate(state, batch)?;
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
        let gpu = &self.gpu;
        let attachments = gpu.checked(|| {
            let att = self
                .immediate
                .take()
                .filter(|att| att.matches(size, depth.is_some()))
                .unwrap_or_else(|| Attachments::new(gpu, size, depth.is_some()));
            self.transfers.upload_color(gpu, &att.color, surface)?;
            Ok(att)
        })??;
        self.stats.color_uploads += 1;
        // Depth32Float is not a valid WebGPU copy destination. Seed its values
        // from a color-format source via the depth-writing fullscreen pass.
        if let Some(depth) = depth.as_deref() {
            self.target_ops
                .seed(gpu, &mut self.transfers, &attachments, depth)?;
            self.stats.depth_uploads += 1;
        }
        self.draw.render(
            gpu,
            &self.textures,
            &attachments,
            area,
            state,
            batch,
            &mut self.stats,
        )?;
        self.transfers
            .resolve(gpu, &attachments, surface, depth, &mut self.stats)?;
        self.immediate = Some(attachments);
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
        if let Some(dst) = dst_logical {
            self.transfers
                .resolve(&self.gpu, &pass.attachments, dst, None, &mut self.stats)?;
        }
        self.reusable = self.active.take().map(|pass| pass.attachments);
        Ok(())
    }

    fn invalidate_caches(&mut self) {
        self.active = None;
        self.reusable = None;
        self.immediate = None;
        self.textures.retain(&mut |_| false);
    }
}

impl Gpu {
    fn check_live(&self) -> Result<(), RenderError3d> {
        if self.lost.load(Ordering::Acquire) {
            return Err(RenderError3d::BackendFailure);
        }
        Ok(())
    }

    fn checked<T>(&self, action: impl FnOnce() -> T) -> Result<T, RenderError3d> {
        self.check_live()?;
        let result =
            block_on(super::checked(&self.device, action)).map_err(|error| match error {
                wgpu::Error::OutOfMemory { .. } => RenderError3d::AllocationFailed,
                _ => RenderError3d::BackendFailure,
            })?;
        self.check_live()?;
        Ok(result)
    }

    fn uniform(&self, label: &str) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn write_words(&self, buffer: &wgpu::Buffer, words: [u32; 16]) {
        let mut bytes = [0; 64];
        for (out, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *out = word.to_le_bytes();
        }
        self.queue.write_buffer(buffer, 0, &bytes);
    }

    fn encoder(&self) -> wgpu::CommandEncoder {
        self.device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Kilox 3D"),
            })
    }
}

fn uniform_entry() -> wgpu::BindGroupLayoutEntry {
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

#[cfg(test)]
mod tests;
