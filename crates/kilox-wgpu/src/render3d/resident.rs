// SPDX-License-Identifier: GPL-3.0-only
//! Working and published color for the optional native GPU screen.

use std::sync::{Arc, Mutex};

use kilox_host::{
    render3d::ResidentScreen, DrawBatch3d, PipelineState3d, Rect, RenderError3d, RenderTarget3d,
    Renderer3d, Surface, Viewport3d,
};

use super::{
    geometry::{self, Area},
    scale::RasterSize,
    target::{self, Attachments, COLOR},
    upload_color, Gpu, TransferStats3d, WgpuRenderer3d,
};

/// Presentation handle for the last completed frame on the renderer's device.
/// The frontend submits presentation on the same queue as the VM.
#[derive(Clone, Default)]
pub struct PublishedScreen(Arc<Mutex<Option<PublishedFrame>>>);

struct PublishedFrame {
    color: wgpu::Texture,
    transfers: TransferStats3d,
    attachment_bytes: u64,
}

impl PublishedScreen {
    pub fn transfer_stats(&self) -> Result<Option<TransferStats3d>, RenderError3d> {
        self.0
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)
            .map(|frame| frame.as_ref().map(|frame| frame.transfers))
    }

    pub fn texture(&self) -> Result<Option<wgpu::Texture>, RenderError3d> {
        self.0
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)
            .map(|frame| frame.as_ref().map(|frame| frame.color.clone()))
    }

    /// Logical bytes of live 3D targets and resident compositor textures at
    /// publication. Excludes driver padding, swapchain and transfer staging.
    pub fn attachment_bytes(&self) -> Result<Option<u64>, RenderError3d> {
        self.0
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)
            .map(|frame| frame.as_ref().map(|frame| frame.attachment_bytes))
    }
}

pub(super) struct Screen {
    frame: PublishedScreen,
    working: Option<Attachments>,
    published: Option<Attachments>,
    seeded: bool,
    immediate: Option<Attachments>,
    depth_owner: Option<u64>,
    center_read: bool,
    published_center: bool,
    composite: Composite,
}

impl Screen {
    pub fn invalidate(&mut self) {
        self.seeded = false;
        self.depth_owner = None;
        self.published = None;
        if let Ok(mut frame) = self.frame.0.lock() {
            *frame = None;
        }
    }
}

struct Composite {
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    scratch: Option<Scratch>,
    bytes: Vec<u8>,
}

struct Scratch {
    size: RasterSize,
    overlay: wgpu::Texture,
    previous: wgpu::Texture,
    binding: wgpu::BindGroup,
}

fn rgba_material_bytes(texture: &wgpu::Texture) -> u64 {
    u64::from(texture.width()) * u64::from(texture.height()) * 4
}

fn attachment_bytes(target: &Attachments) -> u64 {
    rgba_material_bytes(&target.color) + target.depth.as_ref().map_or(0, rgba_material_bytes)
}

impl Composite {
    fn new(gpu: &Gpu) -> Self {
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox screen compositing"),
                source: wgpu::ShaderSource::Wgsl(include_str!("resident.wgsl").into()),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Kilox screen compositing"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        Self {
            pipeline,
            params: gpu.uniform("Kilox screen composite parameters"),
            scratch: None,
            bytes: Vec::new(),
        }
    }

    fn binding(
        &self,
        gpu: &Gpu,
        source: &wgpu::Texture,
        previous: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Kilox screen composite sources"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &source.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &previous.create_view(&Default::default()),
                    ),
                },
            ],
        })
    }

    fn scratch(&mut self, gpu: &Gpu, size: RasterSize) -> Result<&Scratch, RenderError3d> {
        if self
            .scratch
            .as_ref()
            .is_none_or(|scratch| scratch.size != size)
        {
            self.scratch = Some(gpu.checked(|| {
                let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
                let overlay =
                    target::texture(gpu, size.logical, 1, COLOR, usage, "Kilox screen overlay");
                let previous = target::texture(
                    gpu,
                    size.physical,
                    1,
                    COLOR,
                    usage,
                    "Kilox screen source-over destination",
                );
                let binding = self.binding(gpu, &overlay, &previous);
                Scratch {
                    size,
                    overlay,
                    previous,
                    binding,
                }
            })?);
        }
        self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)
    }

    fn layer(
        &mut self,
        gpu: &Gpu,
        screen: &Attachments,
        layer: &Surface,
        area: Area,
        replace: bool,
    ) -> Result<(), RenderError3d> {
        self.scratch(gpu, screen.size)?;
        let scratch = self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)?;
        self.bytes.clear();
        geometry::reserve(
            &mut self.bytes,
            area.width as usize * area.height as usize * 4,
        )?;
        let mut translucent = false;
        let stride = layer.dimensions().0 as usize;
        for y in area.y..area.y + area.height {
            let start = y as usize * stride + area.x as usize;
            for &pixel in &layer.pixels()[start..start + area.width as usize] {
                let rgba = target::rgba(pixel);
                translucent |= rgba[3] > 0 && rgba[3] < 255;
                self.bytes.extend_from_slice(&rgba);
            }
        }
        let physical = screen.size.scissor(area);
        gpu.checked(|| {
            gpu.queue.write_texture(
                image_copy(&scratch.overlay, area),
                &self.bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(area.width * 4),
                    rows_per_image: Some(area.height),
                },
                target::extent((area.width, area.height)),
            );
            let mut encoder = gpu.encoder();
            if translucent && !replace {
                encoder.copy_texture_to_texture(
                    image_copy(&screen.color, physical),
                    image_copy(&scratch.previous, physical),
                    target::extent((physical.width, physical.height)),
                );
            }
            self.paint(
                gpu,
                &mut encoder,
                screen,
                physical,
                &scratch.binding,
                [screen.size.scale, u32::from(replace), 0, 0],
            );
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }

    fn clear(
        &mut self,
        gpu: &Gpu,
        screen: &Attachments,
        area: Area,
        color: u32,
        mask: u32,
    ) -> Result<(), RenderError3d> {
        let physical = screen.size.scissor(area);
        self.scratch(gpu, screen.size)?;
        let scratch = self.scratch.as_ref().ok_or(RenderError3d::BackendFailure)?;
        gpu.checked(|| {
            let mut encoder = gpu.encoder();
            if mask != u32::MAX {
                encoder.copy_texture_to_texture(
                    image_copy(&screen.color, physical),
                    image_copy(&scratch.previous, physical),
                    target::extent((physical.width, physical.height)),
                );
            }
            self.paint(
                gpu,
                &mut encoder,
                screen,
                physical,
                &scratch.binding,
                [1, 3, color, mask],
            );
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }

    fn opaque_copy(
        &self,
        gpu: &Gpu,
        source: &Attachments,
        screen: &Attachments,
    ) -> Result<(), RenderError3d> {
        gpu.checked(|| {
            let binding = self.binding(gpu, &source.color, &source.color);
            let mut encoder = gpu.encoder();
            self.paint(
                gpu,
                &mut encoder,
                screen,
                full(screen.size.physical),
                &binding,
                [1, 2, 0, 0],
            );
            gpu.queue.submit([encoder.finish()]);
        })?;
        Ok(())
    }

    fn paint(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Attachments,
        area: Area,
        binding: &wgpu::BindGroup,
        words: [u32; 4],
    ) {
        let mut params = [0; 16];
        params[..4].copy_from_slice(&words);
        gpu.write_words(&self.params, params);
        let mut pass = screen.pass(encoder, wgpu::LoadOp::Load, wgpu::LoadOp::Load);
        pass.set_scissor_rect(area.x, area.y, area.width, area.height);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, binding, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn full((width, height): (u32, u32)) -> Area {
    Area {
        x: 0,
        y: 0,
        width,
        height,
    }
}

fn image_copy(texture: &wgpu::Texture, area: Area) -> wgpu::TexelCopyTextureInfo<'_> {
    wgpu::TexelCopyTextureInfo {
        origin: wgpu::Origin3d {
            x: area.x,
            y: area.y,
            z: 0,
        },
        ..texture.as_image_copy()
    }
}

fn copy_color(gpu: &Gpu, source: &Attachments, dest: &Attachments) -> Result<(), RenderError3d> {
    gpu.checked(|| {
        let mut encoder = gpu.encoder();
        encoder.copy_texture_to_texture(
            source.color.as_image_copy(),
            dest.color.as_image_copy(),
            source.color.size(),
        );
        gpu.queue.submit([encoder.finish()]);
    })?;
    Ok(())
}

fn target((width, height): (u32, u32)) -> RenderTarget3d {
    RenderTarget3d::Screen { width, height }
}

impl WgpuRenderer3d {
    /// Opts in before installing this renderer in a native runtime. The host
    /// presents the returned handle and requests CPU pixels at observation boundaries.
    pub fn enable_resident_screen(&mut self) -> Result<PublishedScreen, RenderError3d> {
        if let Some(screen) = &self.resident {
            return Ok(screen.frame.clone());
        }
        if cfg!(target_arch = "wasm32") {
            return Err(RenderError3d::BackendFailure);
        }
        let frame = PublishedScreen::default();
        let composite = self.gpu.checked(|| Composite::new(&self.gpu))?;
        self.resident = Some(Screen {
            frame: frame.clone(),
            working: None,
            published: None,
            seeded: false,
            immediate: None,
            depth_owner: None,
            center_read: false,
            published_center: false,
            composite,
        });
        Ok(frame)
    }

    fn ensure_screen(&mut self, cpu: &Surface) -> Result<(), RenderError3d> {
        let resident = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let size = RasterSize::for_target(
            &self.gpu,
            target(cpu.dimensions()),
            self.screen_scale,
            false,
        )?;
        if resident
            .working
            .as_ref()
            .is_none_or(|raster| raster.size != size)
        {
            resident.working = Some(
                self.gpu
                    .checked(|| Attachments::new(&self.gpu, size, false, self.rescale.as_ref()))?,
            );
            resident.seeded = false;
        }
        if !resident.seeded {
            let working = resident
                .working
                .as_ref()
                .ok_or(RenderError3d::BackendFailure)?;
            upload_color(
                &self.gpu,
                &mut self.rescale,
                &mut self.transfers,
                working,
                cpu,
                false,
            )?;
            resident.seeded = true;
            resident.center_read = false;
            self.stats.color_uploads += 1;
        }
        Ok(())
    }
}

impl ResidentScreen for WgpuRenderer3d {
    fn compose(&mut self, cpu: &Surface, layer: &Surface, rect: Rect) -> Result<(), RenderError3d> {
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, rect, Viewport3d::full(size.0, size.1), None) else {
            return Ok(());
        };
        if layer.dimensions().0 != size.0 || layer.dimensions().1 < area.y + area.height {
            return Err(RenderError3d::TargetMismatch);
        }
        self.ensure_screen(cpu)?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        screen
            .composite
            .layer(&self.gpu, working, layer, area, false)?;
        self.stats.color_uploads += 1;
        Ok(())
    }

    fn flush_game_buffer(
        &mut self,
        cpu: &Surface,
        buffer: &Surface,
        rect: Rect,
        during_paint: bool,
    ) -> Result<(), RenderError3d> {
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, rect, Viewport3d::full(size.0, size.1), None) else {
            return Ok(());
        };
        if buffer.dimensions().0 != size.0 || buffer.dimensions().1 < area.y + area.height {
            return Err(RenderError3d::TargetMismatch);
        }
        self.ensure_screen(cpu)?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        screen
            .composite
            .layer(&self.gpu, working, buffer, area, true)?;
        self.stats.color_uploads += 1;
        if during_paint {
            if let Some(published) = &screen.published {
                screen
                    .composite
                    .layer(&self.gpu, published, buffer, area, true)?;
                self.stats.color_uploads += 1;
            }
        }
        Ok(())
    }

    fn clear_color(
        &mut self,
        cpu: &Surface,
        rect: Rect,
        color: u32,
        mask: u32,
    ) -> Result<(), RenderError3d> {
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, rect, Viewport3d::full(size.0, size.1), None) else {
            return Ok(());
        };
        self.ensure_screen(cpu)?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        screen
            .composite
            .clear(&self.gpu, working, area, color, mask)?;
        Ok(())
    }

    fn clear_depth(&mut self, owner: u64, rect: Rect, value: f32) -> Result<(), RenderError3d> {
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        if let Some(target) = screen
            .immediate
            .as_ref()
            .filter(|_| screen.depth_owner == Some(owner))
        {
            let size = target.size.logical;
            let viewport = Viewport3d::full(size.0, size.1);
            if let Some(area) = geometry::area(size, rect, viewport, None) {
                self.target_ops.clear(
                    &self.gpu,
                    &mut self.transfers,
                    target,
                    kilox_host::Clear3d {
                        depth: Some(value),
                        ..Default::default()
                    },
                    viewport,
                    target.size.scissor(area),
                )?;
            }
        }
        Ok(())
    }

    fn publish(&mut self, cpu: &Surface) -> Result<(), RenderError3d> {
        self.ensure_screen(cpu)?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        if screen
            .published
            .as_ref()
            .is_none_or(|raster| raster.size != working.size)
        {
            screen.published = Some(self.gpu.checked(|| {
                Attachments::new(&self.gpu, working.size, false, self.rescale.as_ref())
            })?);
        }
        let published = screen
            .published
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        copy_color(&self.gpu, working, published)?;
        screen.published_center = screen.center_read;
        let bytes = [
            screen.working.as_ref(),
            Some(published),
            screen.immediate.as_ref(),
            self.active.as_ref().map(|pass| &pass.attachments),
            self.reusable.as_ref().map(|(_, attachments)| attachments),
            self.immediate.as_ref().map(|(_, attachments)| attachments),
        ]
        .into_iter()
        .flatten()
        .map(attachment_bytes)
        .sum::<u64>()
            + screen.composite.scratch.as_ref().map_or(0, |scratch| {
                rgba_material_bytes(&scratch.overlay) + rgba_material_bytes(&scratch.previous)
            });
        *screen
            .frame
            .0
            .lock()
            .map_err(|_| RenderError3d::BackendFailure)? = Some(PublishedFrame {
            color: published.color.clone(),
            transfers: self.stats,
            attachment_bytes: bytes,
        });
        Ok(())
    }

    fn read(&mut self, output: &mut Surface, published: bool) -> Result<bool, RenderError3d> {
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let raster = if published {
            screen.published.as_ref()
        } else {
            screen.working.as_ref().filter(|_| screen.seeded)
        };
        let Some(raster) = raster else {
            return Ok(false);
        };
        let raster = if raster.size.scale > 1 {
            self.rescale
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?
                .reduce(
                    &self.gpu,
                    raster,
                    if published {
                        screen.published_center
                    } else {
                        screen.center_read
                    },
                    false,
                )?
        } else {
            raster
        };
        self.transfers
            .resolve(&self.gpu, raster, output, None, &mut self.stats)?;
        Ok(true)
    }

    fn read_depth(&mut self, owner: u64, output: &mut [u32]) -> Result<(), RenderError3d> {
        let screen = self
            .resident
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        let immediate = screen
            .immediate
            .as_ref()
            .filter(|_| screen.depth_owner == Some(owner))
            .ok_or(RenderError3d::DepthAttachmentMismatch)?;
        let gpu = &self.gpu;
        let source = if immediate.size.scale > 1 {
            self.rescale
                .as_mut()
                .ok_or(RenderError3d::BackendFailure)?
                .reduce(gpu, immediate, true, true)?
        } else {
            immediate
        };
        self.transfers
            .read_depth(gpu, source, output, &mut self.stats)
    }

    fn invalidate_color(&mut self) {
        if let Some(screen) = &mut self.resident {
            screen.seeded = false;
        }
    }

    fn begin_3d(&mut self, cpu: &Surface, clip: Rect, depth: bool) -> Result<(), RenderError3d> {
        self.ensure_screen(cpu)?;
        self.begin_target(target(cpu.dimensions()), clip, depth, None)?;
        let source = self
            .resident
            .as_ref()
            .and_then(|screen| screen.working.as_ref())
            .ok_or(RenderError3d::BackendFailure)?;
        let dest = &self
            .active
            .as_ref()
            .ok_or(RenderError3d::NoActiveTarget)?
            .attachments;
        if let Err(error) = copy_color(&self.gpu, source, dest) {
            self.active = None;
            return Err(error);
        }
        Ok(())
    }

    fn end_3d(&mut self, id: RenderTarget3d) -> Result<(), RenderError3d> {
        let pass = self.active.as_ref().ok_or(RenderError3d::NoActiveTarget)?;
        if pass.id != id {
            return Err(RenderError3d::TargetMismatch);
        }
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let dest = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        screen
            .composite
            .opaque_copy(&self.gpu, &pass.attachments, dest)?;
        screen.center_read = false;
        self.end_target(id, None)
    }

    fn draw_3d(
        &mut self,
        cpu: &Surface,
        (owner, depth): (u64, &[u32]),
        clip: Rect,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<bool, RenderError3d> {
        geometry::validate(state)?;
        let size = cpu.dimensions();
        let Some(area) = geometry::area(size, clip, state.viewport, state.scissor) else {
            return Ok(false);
        };
        let stride = size.0 as usize;
        if depth.len() < (area.y + area.height) as usize * stride
            || depth.len() > cpu.pixels().len()
            || !depth.len().is_multiple_of(stride)
        {
            return Err(RenderError3d::DepthAttachmentMismatch);
        }
        self.ensure_screen(cpu)?;
        let gpu = &self.gpu;
        let raster = RasterSize::for_target(gpu, target(size), self.screen_scale, true)?;
        let screen = self
            .resident
            .as_mut()
            .ok_or(RenderError3d::BackendFailure)?;
        let working = screen
            .working
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        if screen
            .immediate
            .as_ref()
            .is_none_or(|att| att.size != raster)
        {
            screen.immediate =
                Some(gpu.checked(|| Attachments::new(gpu, raster, true, self.rescale.as_ref()))?);
            screen.depth_owner = None;
        }
        let immediate = screen
            .immediate
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        copy_color(gpu, working, immediate)?;
        if screen.depth_owner != Some(owner) {
            self.target_ops
                .seed(gpu, &mut self.transfers, immediate, depth)?;
            self.stats.depth_uploads += 1;
            screen.depth_owner = Some(owner);
        }
        self.draw.render(
            gpu,
            &self.textures,
            immediate,
            area,
            state,
            batch,
            &mut self.stats,
        )?;
        copy_color(gpu, immediate, working)?;
        screen.center_read = true;
        Ok(true)
    }
}
