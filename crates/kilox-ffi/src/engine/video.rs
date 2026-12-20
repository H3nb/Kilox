// SPDX-License-Identifier: MPL-2.0
use crate::{FfiError, KiloxEngine, Surface};

use kilox::execution::midp::CanvasInputExt;

impl KiloxEngine {
    /// Compare for inequality with the last uploaded generation. Changes on
    /// publication, resize, successful restore or explicit invalidation. May wrap.
    pub fn frame_generation(&self) -> u64 {
        self.generation_base
            .wrapping_add(self.runtime.session().scheduler().frame_generation())
    }

    /// Force the next host upload after losing a texture or presentation surface.
    pub fn invalidate_presentation(&mut self) {
        self.generation_base = self.generation_base.wrapping_add(1);
    }

    /// Borrows the last published CPU pixels without GPU readback. Rows are
    /// tightly packed logical-width u32 words in 0xAARRGGBB order. Finish using
    /// the slice before mutating the engine. None denotes a resident frame.
    pub fn cpu_frame(&self) -> Option<&[u32]> {
        self.framebuffer_surface().map(Surface::pixels)
    }

    /// Same layout and lifetime as [Self::cpu_frame]. May synchronize the GPU
    /// and block. A read does not transfer ownership away from the host renderer.
    pub fn read_cpu_frame(&mut self) -> Result<Option<&[u32]>, FfiError> {
        self.read_cpu_surface().map(|s| s.map(Surface::pixels))
    }

    /// Same explicit readback as [Self::read_cpu_frame], retaining geometry.
    pub fn read_cpu_surface(&mut self) -> Result<Option<&Surface>, FfiError> {
        self.runtime
            .read_presented_surface()
            .map_err(FfiError::Readback)
    }

    /// Returns the current logical framebuffer pixels in row-major `0xAARRGGBB` format.
    #[doc(hidden)]
    pub fn framebuffer_argb(&self) -> &[u32] {
        self.cpu_frame().unwrap_or(&[])
    }

    /// Borrows the last completed CPU frame when available without a readback.
    pub fn framebuffer_surface(&self) -> Option<&Surface> {
        self.runtime.session().presented_surface()
    }

    /// Guest display dimensions even while pixels are resident on the GPU.
    pub fn logical_size(&self) -> (u32, u32) {
        self.runtime.session().surface().dimensions()
    }
}
