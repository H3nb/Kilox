// SPDX-License-Identifier: GPL-3.0-only
use crate::surface::{Rect, Surface};

use super::{
    Clear3d, DrawBatch3d, PipelineState3d, RenderError3d, RenderTarget3d, TextureFormat3d,
    TextureKey, TextureUpload, Viewport3d,
};

/// Host-neutral 3D execution backend.
///
/// VM-owned textures can be re-uploaded after cache invalidation. A bound
/// pass owns its pending color and depth until a successful resolve or an
/// explicit discard. Returning control to the VM leaves the pass active.
pub trait Renderer3d: Send {
    /// Optional GPU-owned screen. Software and ordinary offscreen hosts use
    /// the logical attachments passed to the methods below.
    fn resident_screen(&mut self) -> Option<&mut dyn ResidentScreen> {
        None
    }

    /// Lets an embedding prefer CPU rasterization for image commands that
    /// otherwise wait for a framebuffer round trip after every batch.
    fn prefers_cpu_immediate_images(&self) -> bool {
        false
    }

    /// Begins a 3D rendering pass for `target` bounded by `clip`.
    /// `initial_color` supplies existing 2D pixels for 2D-to-3D composition.
    fn begin_target(
        &mut self,
        target: RenderTarget3d,
        clip: Rect,
        depth_enabled: bool,
        initial_color: Option<&Surface>,
    ) -> Result<(), RenderError3d>;

    /// Clears the active target within `viewport` (intersected with `scissor` and active `clip`).
    fn clear(
        &mut self,
        clear: Clear3d<'_>,
        viewport: Viewport3d,
        scissor: Option<Rect>,
    ) -> Result<(), RenderError3d>;

    /// Uploads or refreshes a texture if `(key.id, key.version)` is not already cached.
    fn sync_texture(&mut self, upload: TextureUpload<'_>) -> Result<(), RenderError3d>;

    /// Returns `true` if the exact `(key.id, key.version)` texture is already cached.
    fn has_texture(&self, _key: TextureKey) -> bool {
        false
    }

    /// Uploads caller-defined consecutive mipmap levels from signed Java byte arrays.
    ///
    /// Requires exact level payloads. Authored levels replace any previously cached
    /// version for the same identity after the complete upload succeeds.
    fn sync_texture_levels(
        &mut self,
        key: TextureKey,
        dimensions: (u32, u32),
        format: TextureFormat3d,
        mips: &[&[i8]],
    ) -> Result<(), RenderError3d>;

    /// Retains only textures whose stable owner satisfies `live(owner)` (used after VM GC).
    fn retain_textures(&mut self, live: &mut dyn FnMut(u64) -> bool);

    /// Renders one fixed-function primitive batch.
    fn draw(
        &mut self,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d>;

    /// Renders a single immediate-mode batch directly into a VM-owned logical framebuffer
    /// and optional IEEE-754 float-bit depth attachment (used by GLES 1.1 and Mascot Capsule).
    ///
    /// Load and store the supplied color and depth for this target. Depth rows
    /// have the color stride and cover the effective target clip. A screen
    /// can have extra color rows reserved for LCDUI. An independent bound pass
    /// remains active throughout this operation.
    fn draw_into(
        &mut self,
        target: RenderTarget3d,
        surface: &mut Surface,
        depth: Option<&mut [u32]>,
        clip: Rect,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d>;

    /// Ends the active 3D pass, optionally resolving logical 1x pixels into `dst_logical`.
    /// The target must match the active pass. A mismatched target or destination
    /// leaves the pass active for the correct resolve. `None` explicitly discards it.
    fn end_target(
        &mut self,
        target: RenderTarget3d,
        dst_logical: Option<&mut Surface>,
    ) -> Result<(), RenderError3d>;

    /// Discards all cached textures and any unresolved pass (e.g. checkpoint restore or GPU reset).
    fn invalidate_caches(&mut self);
}

/// Ordered operations on a screen whose authoritative color lives on the host.
/// All coordinates and input rasters are logical. The host keeps its published
/// frame separate from the raster modified by the guest.
pub trait ResidentScreen: Send {
    /// Opts in to command submission. The VM keeps CPU layers batched when
    /// this is false, and otherwise flushes them before offering a command.
    fn supports_2d_commands(&self) -> bool {
        false
    }

    /// Applies a logical command to the working raster. `cpu` supplies initial
    /// pixels if the host raster is invalid. `Ok(false)` leaves both working
    /// and published pixels unchanged so the caller can rasterize on the CPU.
    fn submit_2d(
        &mut self,
        _cpu: &Surface,
        _command: &crate::DrawCommand2d<'_>,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Applies a logical 2D command to a mutable offscreen image's HD GPU mirror.
    /// `cpu` seeds the mirror if not yet resident. `Ok(false)` leaves state valid
    /// so the caller can fall back to CPU rasterization.
    fn submit_offscreen_2d(
        &mut self,
        _owner: u64,
        _cpu: &Surface,
        _command: &crate::DrawCommand2d<'_>,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Composites a CPU-rasterized logical layer onto an HD offscreen image mirror.
    fn compose_offscreen(
        &mut self,
        _owner: u64,
        _cpu: &Surface,
        _layer: &Surface,
        _area: Rect,
    ) -> Result<(), RenderError3d> {
        Ok(())
    }

    /// Blits a region of a resident HD offscreen image onto the HD working screen.
    fn blit_offscreen_to_screen(
        &mut self,
        _cpu: &Surface,
        _source_owner: u64,
        _source: Rect,
        _transform: crate::ImageTransform2d,
        _top_left: crate::Point,
        _clip: Rect,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Blits a region of one resident HD offscreen image onto another (or the same) HD offscreen image.
    #[allow(clippy::too_many_arguments)]
    fn blit_offscreen_to_offscreen(
        &mut self,
        _dst_owner: u64,
        _dst_cpu: &Surface,
        _src_owner: u64,
        _source: Rect,
        _transform: crate::ImageTransform2d,
        _top_left: crate::Point,
        _clip: Rect,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Copies a logical rectangle within a resident HD offscreen image, replacing
    /// destination pixels (including alpha) and handling overlapping regions safely.
    fn copy_offscreen_area(
        &mut self,
        _owner: u64,
        _source: Rect,
        _dest_origin: crate::Point,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Copies a `GameCanvas` HD backing surface directly onto the HD screen on GPU.
    fn flush_hd_game_buffer(
        &mut self,
        _cpu: &Surface,
        _owner: u64,
        _area: Rect,
        _during_paint: bool,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Resolves a resident HD offscreen surface back to its logical 1x CPU pixels.
    fn read_offscreen(
        &mut self,
        _owner: u64,
        _output: &mut Surface,
    ) -> Result<bool, RenderError3d> {
        Ok(false)
    }

    /// Discards the GPU HD mirror for a mutable offscreen image (CPU now owns it).
    fn invalidate_offscreen(&mut self, _owner: u64) {}

    /// Drops GPU HD mirrors for offscreen images reclaimed by VM GC.
    fn retain_offscreen(&mut self, _live: &mut dyn FnMut(u64) -> bool) {}

    fn compose(&mut self, cpu: &Surface, layer: &Surface, area: Rect) -> Result<(), RenderError3d>;
    fn flush_game_buffer(
        &mut self,
        cpu: &Surface,
        buffer: &Surface,
        area: Rect,
        during_paint: bool,
    ) -> Result<(), RenderError3d>;
    fn clear_color(
        &mut self,
        cpu: &Surface,
        area: Rect,
        color: u32,
        mask: u32,
    ) -> Result<(), RenderError3d>;
    fn clear_depth(&mut self, owner: u64, area: Rect, value: f32) -> Result<(), RenderError3d>;
    fn publish(&mut self, cpu: &Surface) -> Result<(), RenderError3d>;
    /// Returns false until the requested raster has been initialized.
    fn read(&mut self, output: &mut Surface, published: bool) -> Result<bool, RenderError3d>;
    /// Preserves a depth buffer before its GPU attachment is reused for a different owner.
    fn read_depth(&mut self, owner: u64, output: &mut [u32]) -> Result<(), RenderError3d>;
    /// CPU writes now own the working raster. The prior published frame remains valid.
    fn invalidate_color(&mut self);
    fn begin_3d(&mut self, cpu: &Surface, clip: Rect, depth: bool) -> Result<(), RenderError3d>;
    fn end_3d(&mut self, screen: RenderTarget3d) -> Result<(), RenderError3d>;
    fn draw_3d(
        &mut self,
        cpu: &Surface,
        depth: (u64, &[u32]),
        clip: Rect,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<bool, RenderError3d>;
}
