// SPDX-License-Identifier: GPL-3.0-only
//! Dynamic-offset uniform ring and growable vertex staging/ring buffers for 3D batches.

use kilox_host::RenderError3d;

use super::super::{
    geometry::{self, STRIDE},
    uniform, Gpu,
};

const UNIFORM_SLOTS: usize = 256;
const INITIAL_VERTEX_BYTES: u64 = 64 * 1024;
const MAX_BATCH_VERTEX_BYTES: u64 = 4 * 1024 * 1024;

pub(super) struct DrawRing {
    uniform: wgpu::Buffer,
    inputs: wgpu::BindGroup,
    uniform_stride: usize,
    max_slots: usize,
    uniform_staging: Vec<u8>,
    uniform_slots: usize,
    vertices: Option<wgpu::Buffer>,
    vertex_staging: Vec<u8>,
}

impl DrawRing {
    pub(super) fn new(gpu: &Gpu, uniform_layout: &wgpu::BindGroupLayout) -> Self {
        let limits = gpu.device.limits();
        let align = limits
            .min_uniform_buffer_offset_alignment
            .max(wgpu::COPY_BUFFER_ALIGNMENT as u32) as usize;
        let uniform_stride = uniform::UNIFORM_SIZE.next_multiple_of(align);
        let max_by_limit = (limits.max_buffer_size / uniform_stride as u64).max(1) as usize;
        let max_by_offset = (u32::MAX as usize / uniform_stride).max(1);
        let max_slots = UNIFORM_SLOTS.min(max_by_limit).min(max_by_offset);
        let uniform = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Kilox fixed-function state ring"),
            size: (uniform_stride * max_slots) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let inputs = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Kilox fixed-function uniforms"),
            layout: uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &uniform,
                    offset: 0,
                    size: wgpu::BufferSize::new(uniform::UNIFORM_SIZE as u64),
                }),
            }],
        });
        Self {
            uniform,
            inputs,
            uniform_stride,
            max_slots,
            uniform_staging: Vec::new(),
            uniform_slots: 0,
            vertices: None,
            vertex_staging: Vec::new(),
        }
    }

    pub(super) fn inputs(&self) -> &wgpu::BindGroup {
        &self.inputs
    }

    pub(super) fn needs_flush(
        &self,
        draw_bytes: usize,
        vertex_count: u32,
        max_buffer_size: u64,
    ) -> bool {
        if self.uniform_slots == 0 {
            return false;
        }
        if self.uniform_slots >= self.max_slots {
            return true;
        }
        let batch_limit = MAX_BATCH_VERTEX_BYTES.min(max_buffer_size);
        if (self.vertex_staging.len() as u64).saturating_add(draw_bytes as u64) > batch_limit {
            return true;
        }
        u32::try_from(self.vertex_staging.len() / STRIDE)
            .ok()
            .and_then(|first| first.checked_add(vertex_count))
            .is_none()
    }

    pub(super) fn stage(
        &mut self,
        encoded_uniform: &[u8; uniform::UNIFORM_SIZE],
        vertex_bytes: &[u8],
    ) -> Result<(u32, u32), RenderError3d> {
        if self.uniform_slots >= self.max_slots {
            return Err(RenderError3d::BackendFailure);
        }
        let uniform_offset = self
            .uniform_slots
            .checked_mul(self.uniform_stride)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or(RenderError3d::BackendFailure)?;
        let first_vertex = u32::try_from(self.vertex_staging.len() / STRIDE)
            .map_err(|_| RenderError3d::AllocationFailed)?;
        geometry::reserve(&mut self.uniform_staging, self.uniform_stride)?;
        geometry::reserve(&mut self.vertex_staging, vertex_bytes.len())?;
        let end = self.uniform_staging.len() + self.uniform_stride;
        self.uniform_staging.extend_from_slice(encoded_uniform);
        self.uniform_staging.resize(end, 0);
        self.vertex_staging.extend_from_slice(vertex_bytes);
        self.uniform_slots += 1;
        Ok((uniform_offset, first_vertex))
    }

    pub(super) fn ensure_vertices(&mut self, gpu: &Gpu) -> Result<(), RenderError3d> {
        let total_bytes = self.vertex_staging.len() as u64;
        if total_bytes == 0 {
            return Ok(());
        }
        if self
            .vertices
            .as_ref()
            .is_none_or(|buffer| buffer.size() < total_bytes)
        {
            let max_bytes = gpu.device.limits().max_buffer_size;
            let wanted = total_bytes
                .max(INITIAL_VERTEX_BYTES)
                .checked_next_power_of_two()
                .unwrap_or(max_bytes)
                .min(max_bytes);
            let aligned = (wanted & !3).max(total_bytes);
            self.vertices = Some(gpu.checked(|| {
                gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Kilox fixed-function geometry ring"),
                    size: aligned,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })?);
        }
        Ok(())
    }

    pub(super) fn upload_and_vertices(
        &self,
        gpu: &Gpu,
    ) -> Result<(&wgpu::Buffer, u64), RenderError3d> {
        let vertices = self
            .vertices
            .as_ref()
            .ok_or(RenderError3d::BackendFailure)?;
        gpu.queue
            .write_buffer(&self.uniform, 0, &self.uniform_staging);
        gpu.queue.write_buffer(vertices, 0, &self.vertex_staging);
        Ok((vertices, self.vertex_staging.len() as u64))
    }

    pub(super) fn clear(&mut self) {
        self.uniform_staging.clear();
        self.vertex_staging.clear();
        self.uniform_slots = 0;
    }
}
