// SPDX-License-Identifier: GPL-3.0-only
//! Optional GPU 3D setup, independent of window presentation.

use kilox_ffi::KiloxEngine;
use kilox_wgpu::{create_instance, request_device, WgpuRenderer3d};

pub(super) fn install(runtime: &mut KiloxEngine, scale: u32) -> Result<(), String> {
    let instance =
        create_instance().map_err(|err| format!("GPU 3D initialization failed: {err}"))?;
    let (adapter, device, queue) = pollster::block_on(request_device(&instance, None))
        .map_err(|err| format!("GPU 3D initialization failed: {err}"))?;
    let mut renderer = WgpuRenderer3d::with_screen_scale(device, queue, scale)
        .map_err(|err| format!("GPU 3D renderer initialization failed: {err}"))?;
    check_scale(&renderer, runtime.logical_size(), scale)?;
    let info = adapter.get_info();
    eprintln!(
        "GPU 3D: {} ({:?}), {scale}x internal scale",
        info.name, info.backend
    );
    renderer.prefer_cpu_immediate_images();
    runtime
        .install_startup_renderer(Box::new(renderer))
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) fn check_scale(
    renderer: &WgpuRenderer3d,
    (width, height): (u32, u32),
    scale: u32,
) -> Result<(), String> {
    let max = renderer
        .max_screen_scale((width, height), true)
        .map_err(|err| format!("GPU 3D screen {width}x{height}: {err}"))?;
    if scale > max {
        return Err(format!(
            "--3d-scale {scale} exceeds maximum {max} for {width}x{height} with color and depth"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod hd_tests;
#[cfg(test)]
mod mixed_tests;
#[cfg(test)]
pub(crate) mod tests;
