// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;

use kilox_host::{
    RenderError3d, TextureFormat3d, TextureId, TextureKey, TextureUnitState, TextureUpload,
    WrapMode,
};

use super::{
    geometry::reserve,
    target::{self, COLOR},
    Gpu,
};

pub(super) struct Textures {
    pub layout: wgpu::BindGroupLayout,
    samplers: [[wgpu::Sampler; 2]; 4],
    white: wgpu::BindGroup,
    cache: HashMap<TextureId, Cached>,
    rgba: Vec<u8>,
    next: Vec<u8>,
}

struct Cached {
    key: TextureKey,
    format: TextureFormat3d,
    bindings: [wgpu::BindGroup; 4],
}

impl Textures {
    pub fn new(gpu: &Gpu) -> Self {
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Kilox fixed-function texture layout"),
                entries: &[
                    binding(
                        0,
                        wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                    ),
                    binding(
                        1,
                        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    ),
                    binding(
                        2,
                        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    ),
                ],
            });
        let samplers = std::array::from_fn(|i| {
            let wrap = |bit| {
                if i & bit == 0 {
                    wgpu::AddressMode::ClampToEdge
                } else {
                    wgpu::AddressMode::Repeat
                }
            };
            [wgpu::FilterMode::Nearest, wgpu::FilterMode::Linear].map(|filter| {
                gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                    address_mode_u: wrap(1),
                    address_mode_v: wrap(2),
                    min_filter: filter,
                    mag_filter: filter,
                    ..Default::default()
                })
            })
        });
        let texture = allocate(gpu, (1, 1), 1);
        target::write(gpu, &texture, (1, 1), 0, &[255; 4]);
        let white = bind(
            gpu,
            &layout,
            &texture.create_view(&Default::default()),
            &samplers[0],
        );
        Self {
            layout,
            samplers,
            white,
            cache: HashMap::new(),
            rgba: Vec::new(),
            next: Vec::new(),
        }
    }

    pub fn has(&self, key: TextureKey) -> bool {
        self.cache
            .get(&key.id)
            .is_some_and(|cached| cached.key == key)
    }

    pub fn retain(&mut self, live: &mut dyn FnMut(u64) -> bool) {
        self.cache.retain(|&id, _| live(id.owner()));
    }

    pub fn binding(
        &self,
        unit: Option<TextureUnitState>,
    ) -> Result<(&wgpu::BindGroup, u32), RenderError3d> {
        let Some(unit) = unit else {
            return Ok((&self.white, 0));
        };
        let cached = self
            .cache
            .get(&unit.texture.id)
            .filter(|cached| cached.key == unit.texture)
            .ok_or(RenderError3d::InvalidTexture)?;
        let wrap = usize::from(unit.wrap_s == WrapMode::Repeat)
            + 2 * usize::from(unit.wrap_t == WrapMode::Repeat);
        let model = match cached.format {
            TextureFormat3d::Alpha8 => 2,
            TextureFormat3d::Rgb24 | TextureFormat3d::Luminance8 => 0,
            _ => 1,
        };
        Ok((&cached.bindings[wrap], model))
    }

    pub fn sync(&mut self, gpu: &Gpu, upload: TextureUpload<'_>) -> Result<(), RenderError3d> {
        if self.has(upload.key) {
            return Ok(());
        }
        let mut size = (upload.width, upload.height);
        validate(gpu, size, upload.format, upload.pixels.len())?;
        let count = if upload.generate_mipmaps {
            levels(size)
        } else {
            1
        };
        self.reserve_key(upload.key)?;
        let cached = gpu.checked(|| {
            decode(&mut self.rgba, upload.format, upload.pixels, |b| b)?;
            let texture = allocate(gpu, size, count);
            for level in 0..count {
                target::write(gpu, &texture, size, level, &self.rgba);
                if level + 1 < count {
                    let next_size = smaller(size);
                    downsample(&self.rgba, &mut self.next, size, next_size)?;
                    std::mem::swap(&mut self.rgba, &mut self.next);
                    size = next_size;
                }
            }
            Ok(self.cached(gpu, upload.key, upload.format, &texture))
        })??;
        self.cache.insert(upload.key.id, cached);
        Ok(())
    }

    pub fn sync_levels(
        &mut self,
        gpu: &Gpu,
        key: TextureKey,
        size: (u32, u32),
        format: TextureFormat3d,
        mips: &[&[i8]],
    ) -> Result<(), RenderError3d> {
        if self.has(key) {
            return Ok(());
        }
        if mips.is_empty() || mips.len() > levels(size) as usize {
            return Err(RenderError3d::InvalidTexture);
        }
        let mut mip_size = size;
        for mip in mips {
            validate(gpu, mip_size, format, mip.len())?;
            mip_size = smaller(mip_size);
        }
        self.reserve_key(key)?;
        let cached = gpu.checked(|| {
            let texture = allocate(gpu, size, mips.len() as u32);
            mip_size = size;
            for (index, mip) in mips.iter().enumerate() {
                decode(&mut self.rgba, format, mip, |byte| byte as u8)?;
                target::write(gpu, &texture, mip_size, index as u32, &self.rgba);
                mip_size = smaller(mip_size);
            }
            Ok(self.cached(gpu, key, format, &texture))
        })??;
        self.cache.insert(key.id, cached);
        Ok(())
    }

    fn reserve_key(&mut self, key: TextureKey) -> Result<(), RenderError3d> {
        if !self.cache.contains_key(&key.id) {
            self.cache
                .try_reserve(1)
                .map_err(|_| RenderError3d::AllocationFailed)?;
        }
        Ok(())
    }

    fn cached(
        &self,
        gpu: &Gpu,
        key: TextureKey,
        format: TextureFormat3d,
        texture: &wgpu::Texture,
    ) -> Cached {
        let view = texture.create_view(&Default::default());
        Cached {
            key,
            format,
            bindings: std::array::from_fn(|i| bind(gpu, &self.layout, &view, &self.samplers[i])),
        }
    }
}

fn binding(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        ty,
        visibility: wgpu::ShaderStages::FRAGMENT,
        count: None,
    }
}

fn bind(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    samplers: &[wgpu::Sampler; 2],
) -> wgpu::BindGroup {
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Kilox fixed-function texture"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&samplers[0]),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&samplers[1]),
            },
        ],
    })
}

fn allocate(gpu: &Gpu, size: (u32, u32), levels: u32) -> wgpu::Texture {
    target::texture(
        gpu,
        size,
        levels,
        COLOR,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        "Kilox 3D guest texture",
    )
}

fn levels((w, h): (u32, u32)) -> u32 {
    u32::BITS - w.max(h).leading_zeros()
}

fn smaller((w, h): (u32, u32)) -> (u32, u32) {
    ((w / 2).max(1), (h / 2).max(1))
}

fn validate(
    gpu: &Gpu,
    size: (u32, u32),
    format: TextureFormat3d,
    len: usize,
) -> Result<(), RenderError3d> {
    target::check_size(gpu, size).map_err(|_| RenderError3d::InvalidTexture)?;
    if (size.0 * size.1) as usize * format.bytes_per_pixel() != len {
        return Err(RenderError3d::InvalidTexture);
    }
    Ok(())
}

fn decode<T: Copy>(
    rgba: &mut Vec<u8>,
    format: TextureFormat3d,
    bytes: &[T],
    byte: impl Fn(T) -> u8,
) -> Result<(), RenderError3d> {
    let stride = format.bytes_per_pixel();
    rgba.clear();
    reserve(rgba, bytes.len() / stride * 4)?;
    for src in bytes.chunks_exact(stride) {
        let pixel = match format {
            TextureFormat3d::Alpha8 => [255, 255, 255, byte(src[0])],
            TextureFormat3d::Luminance8 => [byte(src[0]), byte(src[0]), byte(src[0]), 255],
            TextureFormat3d::LuminanceAlpha16 => {
                [byte(src[0]), byte(src[0]), byte(src[0]), byte(src[1])]
            }
            TextureFormat3d::Rgb24 => [byte(src[0]), byte(src[1]), byte(src[2]), 255],
            TextureFormat3d::Rgba32 => [byte(src[0]), byte(src[1]), byte(src[2]), byte(src[3])],
            TextureFormat3d::Argb32 => [byte(src[1]), byte(src[2]), byte(src[3]), byte(src[0])],
            _ => return Err(RenderError3d::InvalidTexture),
        };
        rgba.extend_from_slice(&pixel);
    }
    Ok(())
}

fn downsample(
    src: &[u8],
    dst: &mut Vec<u8>,
    (w, h): (u32, u32),
    (nw, nh): (u32, u32),
) -> Result<(), RenderError3d> {
    dst.clear();
    reserve(dst, (nw * nh * 4) as usize)?;
    for y in 0..nh {
        for x in 0..nw {
            let indices = [
                (x * 2, y * 2),
                ((x * 2 + 1).min(w - 1), y * 2),
                (x * 2, (y * 2 + 1).min(h - 1)),
                ((x * 2 + 1).min(w - 1), (y * 2 + 1).min(h - 1)),
            ]
            .map(|(sx, sy)| ((sy * w + sx) * 4) as usize);
            for channel in 0..4 {
                let sum: u16 = indices.iter().map(|&i| u16::from(src[i + channel])).sum();
                dst.push(((sum + 2) / 4) as u8);
            }
        }
    }
    Ok(())
}
