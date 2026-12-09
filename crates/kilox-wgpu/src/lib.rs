// SPDX-License-Identifier: GPL-3.0-only
//! GPU presentation and fixed-function rendering for logical and HD targets.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod geometry;
mod render3d;

use std::{collections::TryReserveError, fmt};

pub use geometry::Viewport;
use kilox_host::{Surface, MAX_PIXELS};
pub use render3d::{
    PublishedScreen, TransferStats3d, WgpuRenderer3d, GPU_3D_ATTACHMENT_BUDGET_BYTES,
};
pub use wgpu;

/// Decompressed subsetted Fira Sans Regular and Fira Mono Regular TTF slices
/// (SIL OFL 1.1) shared with desktop UI frontends so `egui` avoids pulling in
/// `epaint_default_fonts` (`Ubuntu-font-1.0`).
pub fn embedded_ui_fonts() -> Option<(&'static [u8], &'static [u8])> {
    let slices = render3d::embedded_outline_slices()?;
    Some((slices[0], slices[4]))
}

const SOURCE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const SHADER: &str = include_str!("present.wgsl");

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum Sampling {
    #[default]
    Nearest,
    Linear,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum Effect {
    #[default]
    None,
    Crt,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum PresentationError {
    NoBackend,
    Adapter(wgpu::RequestAdapterError),
    Device(wgpu::RequestDeviceError),
    InvalidExtent,
    ExtentMismatch,
    UnsupportedFormat(wgpu::TextureFormat),
    Allocation(TryReserveError),
    Shader(wgpu::Error),
    Resources(wgpu::Error),
    Render(wgpu::Error),
}

impl fmt::Display for PresentationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoBackend => f.write_str("no wgpu backend compiled for this platform"),
            Self::Adapter(err) => write!(f, "no compatible wgpu adapter: {err}"),
            Self::Device(err) => write!(f, "could not open wgpu device: {err}"),
            Self::InvalidExtent => f.write_str("invalid presentation extent"),
            Self::ExtentMismatch => {
                f.write_str("frame or target dimensions differ from the viewport")
            }
            Self::UnsupportedFormat(format) => {
                write!(f, "unsupported presentation format {format:?}")
            }
            Self::Allocation(err) => write!(f, "could not allocate the framebuffer upload: {err}"),
            Self::Shader(err) => write!(f, "invalid presentation shader: {err}"),
            Self::Resources(err) => write!(f, "could not create presentation resources: {err}"),
            Self::Render(err) => write!(f, "could not submit presentation: {err}"),
        }
    }
}

impl std::error::Error for PresentationError {}

/// Creates an instance using the compiled native backends and wgpu's environment overrides.
pub fn create_instance() -> Result<wgpu::Instance, PresentationError> {
    create_instance_with(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

/// Creates an instance with the host's display handle and backend configuration.
pub fn create_instance_with(
    descriptor: wgpu::InstanceDescriptor,
) -> Result<wgpu::Instance, PresentationError> {
    if (wgpu::Instance::enabled_backend_features() & descriptor.backends).is_empty() {
        return Err(PresentationError::NoBackend);
    }
    Ok(wgpu::Instance::new(descriptor))
}

/// Requests a device with a compatible surface (or an offscreen adapter with `None`).
pub async fn request_device(
    instance: &wgpu::Instance,
    compatible_surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), PresentationError> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface,
            ..Default::default()
        })
        .await
        .map_err(PresentationError::Adapter)?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        })
        .await
        .map_err(PresentationError::Device)?;
    Ok((adapter, device, queue))
}

/// Returns whether a view format can carry the framebuffer's sRGB display colors.
pub const fn supports_format(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Rgba8Unorm
            | wgpu::TextureFormat::Rgba8UnormSrgb
            | wgpu::TextureFormat::Bgra8Unorm
            | wgpu::TextureFormat::Bgra8UnormSrgb
    )
}

/// A presenter owns one logical-size sRGB texture and a reusable CPU upload buffer.
/// RGB is interpreted as sRGB and the target is opaque, matching desktop software output.
pub struct Presenter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    hd_sampler: wgpu::Sampler,
    gpu_source: Option<(wgpu::Texture, wgpu::BindGroup)>,
    pipeline: wgpu::RenderPipeline,
    upload: Vec<u8>,
}

impl Presenter {
    pub async fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        logical: (u32, u32),
        format: wgpu::TextureFormat,
        sampling: Sampling,
        effect: Effect,
    ) -> Result<Self, PresentationError> {
        Self::with_shader(device, queue, logical, format, sampling, effect, SHADER).await
    }

    async fn with_shader(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        (width, height): (u32, u32),
        format: wgpu::TextureFormat,
        sampling: Sampling,
        effect: Effect,
        shader: &str,
    ) -> Result<Self, PresentationError> {
        if !supports_format(format) {
            return Err(PresentationError::UnsupportedFormat(format));
        }
        let max_dimension = device.limits().max_texture_dimension_2d;
        let pixels = width
            .checked_mul(height)
            .filter(|&n| n > 0 && n as usize <= MAX_PIXELS)
            .filter(|_| width.max(height) <= max_dimension)
            .ok_or(PresentationError::InvalidExtent)? as usize;
        let bytes = pixels
            .checked_mul(4)
            .ok_or(PresentationError::InvalidExtent)?;
        let mut upload = Vec::new();
        upload
            .try_reserve_exact(bytes)
            .map_err(PresentationError::Allocation)?;
        upload.resize(bytes, 0);

        let shader = checked(device, || {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Kilox presentation WGSL"),
                source: wgpu::ShaderSource::Wgsl(shader.into()),
            })
        })
        .await
        .map_err(PresentationError::Shader)?;
        let (texture, bind_group, sampler, hd_sampler, pipeline) = checked(device, || {
            let constants = [
                ("encode_srgb", f64::from(u8::from(!format.is_srgb()))),
                ("crt", f64::from(u8::from(effect == Effect::Crt))),
            ];
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Kilox presentation pipeline"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fragment_main"),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Kilox logical sRGB framebuffer"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SOURCE_FORMAT,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let filter = match sampling {
                Sampling::Nearest => wgpu::FilterMode::Nearest,
                Sampling::Linear => wgpu::FilterMode::Linear,
            };
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            });
            let hd_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: filter,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            });
            let bind_group = source_binding(device, &pipeline, &sampler, &texture);
            (texture, bind_group, sampler, hd_sampler, pipeline)
        })
        .await
        .map_err(PresentationError::Resources)?;

        Ok(Self {
            device: device.clone(),
            queue: queue.clone(),
            texture,
            bind_group,
            sampler,
            hd_sampler,
            gpu_source: None,
            pipeline,
            upload,
        })
    }

    /// Uploads the frame and renders it into a full-size, single-sample target view.
    /// The same viewport can map physical pointer coordinates into the guest.
    /// The source frame remains available for guest/readback and screenshot paths.
    pub async fn render(
        &mut self,
        frame: &Surface,
        target: &wgpu::TextureView,
        viewport: Viewport,
    ) -> Result<wgpu::SubmissionIndex, PresentationError> {
        let size = self.texture.size();
        if frame.dimensions() != (size.width, size.height)
            || frame.dimensions() != viewport.logical
            || viewport.output != (target.texture().width(), target.texture().height())
        {
            return Err(PresentationError::ExtentMismatch);
        }
        let (upload_pixels, _) = self.upload.as_chunks_mut::<4>();
        for (dst, &argb) in upload_pixels.iter_mut().zip(frame.pixels()) {
            let [_, r, g, b] = argb.to_be_bytes();
            *dst = [r, g, b, 255];
        }
        checked(&self.device, || {
            self.queue.write_texture(
                self.texture.as_image_copy(),
                &self.upload,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width * 4),
                    rows_per_image: Some(size.height),
                },
                size,
            );
            self.submit(&self.bind_group, target, viewport)
        })
        .await
        .map_err(PresentationError::Render)
    }

    /// Presents a same-device GPU attachment without a CPU upload or readback.
    ///
    /// RGB bytes carry sRGB display colors. An RGBA8 UNORM source must allow an
    /// RGBA8 sRGB view. The texture must be a single-sampled 2D image at a
    /// uniform integer scale of the logical size and distinct from the output.
    pub async fn render_texture(
        &mut self,
        source: &wgpu::Texture,
        target: &wgpu::TextureView,
        viewport: Viewport,
    ) -> Result<wgpu::SubmissionIndex, PresentationError> {
        let logical = (self.texture.width(), self.texture.height());
        if viewport.logical != logical
            || viewport.output != (target.texture().width(), target.texture().height())
            || !source.width().is_multiple_of(logical.0)
            || source.width() / logical.0 != source.height() / logical.1
            || !source.height().is_multiple_of(logical.1)
            || source.dimension() != wgpu::TextureDimension::D2
            || source.depth_or_array_layers() != 1
            || source.sample_count() != 1
        {
            return Err(PresentationError::ExtentMismatch);
        }
        if !matches!(
            source.format(),
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb
        ) {
            return Err(PresentationError::UnsupportedFormat(source.format()));
        }
        if let Some((cached, binding)) = &self.gpu_source {
            if cached == source {
                return checked(&self.device, || self.submit(binding, target, viewport))
                    .await
                    .map_err(PresentationError::Render);
            }
        }
        let sampler = if source.mip_level_count() > 1 {
            &self.hd_sampler
        } else {
            &self.sampler
        };
        let binding = checked(&self.device, || {
            source_binding(&self.device, &self.pipeline, sampler, source)
        })
        .await
        .map_err(PresentationError::Resources)?;
        let submission = checked(&self.device, || self.submit(&binding, target, viewport))
            .await
            .map_err(PresentationError::Render)?;
        self.gpu_source = Some((source.clone(), binding));
        Ok(submission)
    }

    fn submit(
        &self,
        binding: &wgpu::BindGroup,
        target: &wgpu::TextureView,
        viewport: Viewport,
    ) -> wgpu::SubmissionIndex {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Kilox presentation encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Kilox presentation pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let [x, y, width, height] = viewport.rect;
            pass.set_viewport(x, y, width, height, 0.0, 1.0);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, binding, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()])
    }
}

fn source_binding(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    sampler: &wgpu::Sampler,
    source: &wgpu::Texture,
) -> wgpu::BindGroup {
    let view = source.create_view(&wgpu::TextureViewDescriptor {
        format: Some(SOURCE_FORMAT),
        usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
        mip_level_count: None,
        ..Default::default()
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Kilox framebuffer and sampler"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

async fn checked<T>(device: &wgpu::Device, action: impl FnOnce() -> T) -> Result<T, wgpu::Error> {
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let value = action();
    // Pop all three on the creating thread before awaiting their results.
    let validation = validation.pop();
    let memory = memory.pop();
    let internal = internal.pop();
    match validation.await.or(memory.await).or(internal.await) {
        Some(error) => Err(error),
        None => Ok(value),
    }
}

#[cfg(test)]
mod tests;
