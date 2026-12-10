// SPDX-License-Identifier: GPL-3.0-only
//! Access to LCDUI attachments during a bound native rendering pass.

use super::{NativeFault, Renderer3dSlot};
use crate::execution::{ExecutionError, IntMachine, Value};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{GraphicsTarget, MidpClass};
use kilox_host::{
    Point, Rect, RenderError3d, RenderTarget3d, RenderTargetId, Renderer3d, MAX_TEX_UNITS,
};

/// M3G binding state and reusable scratch buffers owned by the VM.
/// The 3D backend itself lives in the profile state so M3G, GLES, and Mascot
/// share one host-injectable `Box<dyn Renderer3d + Send>`.
#[derive(Debug)]
pub struct M3gRuntime {
    pub bound_target: Option<RenderTarget3d>,
    pub bound_origin: Point,
    pub tex_bytes: Vec<u8>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[u8; 4]>,
    pub uvs: [Vec<[f32; 3]>; MAX_TEX_UNITS],
    pub indices: Vec<u16>,
}

impl Default for M3gRuntime {
    fn default() -> Self {
        Self {
            bound_target: None,
            bound_origin: Point { x: 0, y: 0 },
            tex_bytes: Vec::new(),
            positions: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            uvs: std::array::from_fn(|_| Vec::new()),
            indices: Vec::new(),
        }
    }
}

impl M3gRuntime {
    pub(in crate::profile) fn has_bound_target(&self) -> bool {
        self.bound_target.is_some()
    }

    pub(in crate::profile) fn clear_bound_target(&mut self) {
        self.bound_target = None;
    }
}

pub struct LcduiTarget {
    graphics: GraphicsTarget,
    pub clip: Rect,
    pub origin: Point,
    pub dimensions: (u32, u32),
}

pub fn lcd_target(machine: &IntMachine, graphics: Value) -> Result<LcduiTarget, NativeFault> {
    let g_idx = machine.lcdui_index(graphics, machine.midp_id(MidpClass::Graphics))?;
    let graphics_id = machine.objects[g_idx].id;
    let Some(graphics) = machine.profile_graphics(graphics_id) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    Ok(LcduiTarget {
        graphics: graphics.target.clone(),
        clip: graphics.state.physical_clip(),
        origin: graphics.state.translation(),
        dimensions: graphics.state.target_dimensions(),
    })
}

pub fn begin_lcd_target(
    machine: &mut IntMachine,
    prepared: LcduiTarget,
    depth_buffer: bool,
    overwrite: bool,
) -> Result<(), NativeFault> {
    let software = crate::profile::native_api::renderer_factory(machine);
    match prepared.graphics {
        GraphicsTarget::Screen { .. } => {
            let profile = machine
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            let Some(ui) = profile.ui.as_mut() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let (screen_w, screen_h) = ui.screen.dimensions();
            let target = RenderTarget3d::Screen {
                width: screen_w,
                height: screen_h,
            };
            let rt = profile.m3g_runtime.get_or_insert_with(M3gRuntime::default);
            if profile.renderer_3d.is_none() {
                profile.renderer_3d = Some(Renderer3dSlot::default_software(software)?);
            }
            let renderer = profile
                .renderer_3d
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            // Preserve existing screen pixels outside the active Canvas clip (e.g. softkey bar).
            if let Some(screen) = renderer.resident_screen() {
                ui.flush_screen_layer(screen)?;
                screen.begin_3d(&ui.screen, prepared.clip, depth_buffer)?;
            } else {
                renderer.begin_target(target, prepared.clip, depth_buffer, Some(&ui.screen))?;
            }
            rt.bound_target = Some(target);
            rt.bound_origin = prepared.origin;
        }
        GraphicsTarget::Image(image_id) => {
            machine.sync_hd_image_for_cpu_write(image_id)?;
            let img_idx =
                machine.lcdui_index(Value::Object(image_id), machine.midp_id(MidpClass::Image))?;
            let image_slot =
                match crate::profile::vm::profile_handle(&machine.objects[img_idx].body) {
                    Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let profile = machine
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            let Some(image) = profile.arena.image(image_slot) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let target = RenderTarget3d::Offscreen {
                id: RenderTargetId::LcduiImage(image_id.0),
                width: prepared.dimensions.0,
                height: prepared.dimensions.1,
            };
            let initial = (!overwrite).then_some(image.surface());
            let rt = profile.m3g_runtime.get_or_insert_with(M3gRuntime::default);
            if profile.renderer_3d.is_none() {
                profile.renderer_3d = Some(Renderer3dSlot::default_software(software)?);
            }
            let renderer = profile
                .renderer_3d
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            renderer.begin_target(target, prepared.clip, depth_buffer, initial)?;
            rt.bound_target = Some(target);
            rt.bound_origin = prepared.origin;
        }
    }

    Ok(())
}

pub fn end_lcd_target(
    machine: &mut IntMachine,
    renderer: &mut dyn Renderer3d,
    target: RenderTarget3d,
    graphics: Value,
) -> Result<(), NativeFault> {
    let g_idx = machine.lcdui_index(graphics, machine.midp_id(MidpClass::Graphics))?;
    let place = {
        let graphics_id = machine.objects[g_idx].id;
        let Some(profile) = machine.profile_graphics(graphics_id) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        profile.target.clone()
    };
    let (actual, surface) = match place {
        GraphicsTarget::Screen { .. } => {
            let ui = machine
                .profile
                .ui_mut()
                .ok_or(RenderError3d::TargetMismatch)?;
            let (width, height) = ui.screen.dimensions();
            let actual = RenderTarget3d::Screen { width, height };
            if actual != target {
                return Err(RenderError3d::TargetMismatch.into());
            }
            if let Some(screen) = renderer.resident_screen() {
                ui.flush_screen_layer(screen)?;
                screen.end_3d(target)?;
                ui.mark_screen_rendered();
                return Ok(());
            }
            (actual, &mut ui.screen)
        }
        GraphicsTarget::Image(image_id) => {
            let index =
                machine.lcdui_index(Value::Object(image_id), machine.midp_id(MidpClass::Image))?;
            let image_slot = match crate::profile::vm::profile_handle(&machine.objects[index].body)
            {
                Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            };
            let Some(image) = machine.profile.arena_mut()?.image_mut(image_slot) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let (width, height) = image.surface().dimensions();
            let actual = RenderTarget3d::Offscreen {
                id: RenderTargetId::LcduiImage(image_id.0),
                width,
                height,
            };
            if target != actual {
                return Err(RenderError3d::TargetMismatch.into());
            }
            (
                actual,
                image
                    .render_surface()
                    .ok_or(RenderError3d::TargetMismatch)?,
            )
        }
    };
    if target != actual {
        return Err(RenderError3d::TargetMismatch.into());
    }
    renderer.end_target(target, Some(surface))?;
    for px in surface.pixels_mut_preserving_opacity() {
        *px |= 0xff00_0000;
    }
    surface.set_known_opaque(true);
    Ok(())
}

pub fn runtime_mut(machine: &mut IntMachine) -> Option<&mut M3gRuntime> {
    machine.profile.m3g_runtime_mut()
}

pub fn exchange_runtime(
    machine: &mut IntMachine,
    runtime: Option<M3gRuntime>,
) -> Result<Option<M3gRuntime>, ExecutionError> {
    Ok(std::mem::replace(machine.profile.m3g_slot()?, runtime))
}

pub fn ensure_runtime(
    machine: &mut IntMachine,
) -> Result<(&mut M3gRuntime, &mut dyn Renderer3d), ExecutionError> {
    let software = crate::profile::native_api::renderer_factory(machine);
    let profile = machine
        .profile
        .midp_mut()
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    let rt = profile.m3g_runtime.get_or_insert_with(M3gRuntime::default);
    if profile.renderer_3d.is_none() {
        profile.renderer_3d = Some(Renderer3dSlot::default_software(software)?);
    }
    let renderer = profile
        .renderer_3d
        .as_mut()
        .ok_or(ExecutionError::InvalidHeapState)?;
    Ok((rt, &mut **renderer))
}
