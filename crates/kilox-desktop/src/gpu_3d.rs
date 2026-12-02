// SPDX-License-Identifier: GPL-3.0-only
//! Optional GPU 3D setup, independent of window presentation.

use kilox::session::MidletRuntime;
use kilox_wgpu::{create_instance, request_device, WgpuRenderer3d};

pub(super) fn install(runtime: &mut MidletRuntime) -> Result<(), String> {
    let instance =
        create_instance().map_err(|err| format!("GPU 3D initialization failed: {err}"))?;
    let (adapter, device, queue) = pollster::block_on(request_device(&instance, None))
        .map_err(|err| format!("GPU 3D initialization failed: {err}"))?;
    let renderer = WgpuRenderer3d::new(device, queue)
        .map_err(|err| format!("GPU 3D renderer initialization failed: {err}"))?;
    let info = adapter.get_info();
    eprintln!("GPU 3D: {} ({:?})", info.name, info.backend);
    runtime.set_renderer_3d(Box::new(renderer));
    Ok(())
}

#[cfg(test)]
mod tests {
    use kilox::{
        execution::SchedulerRunStop,
        session::{MidletLimits, MidletRuntime},
        surface::Surface,
    };
    use kilox_wgpu::{wgpu, PresentationError};

    use super::*;

    #[test]
    fn clean_room_midlet_pixels_match_software_across_scheduler_slices() {
        let instance = create_instance().expect("test build has a native backend");
        let (adapter, device, queue) = match pollster::block_on(request_device(&instance, None)) {
            Ok(gpu) => gpu,
            Err(PresentationError::Adapter(error)) => {
                let Ok(adapter) =
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        force_fallback_adapter: true,
                        ..Default::default()
                    }))
                else {
                    eprintln!("skipped guest GPU test: no hardware or software adapter ({error})");
                    return;
                };
                let (device, queue) =
                    pollster::block_on(adapter.request_device(&Default::default()))
                        .expect("open fallback GPU device");
                (adapter, device, queue)
            }
            Err(error) => panic!("{error}"),
        };
        let info = adapter.get_info();
        eprintln!(
            "guest GPU adapter: {} ({:?}, {:?})",
            info.name, info.backend, info.device_type
        );
        let gpu = WgpuRenderer3d::new(device, queue).expect("initialize GPU 3D");
        let software = run_guest(None);
        let rendered = run_guest(Some(gpu));
        assert_eq!(rendered, software);
        let pixel = |x: usize, y: usize| rendered.pixels()[y * 32 + x];
        // The parallel camera spans [-2,2] on each axis. The near quad
        // covers [12,20), the far quad [4,28); depth keeps all four near texels.
        assert_eq!(pixel(0, 0), 0xff10_2030);
        assert_eq!(pixel(8, 16), 0xff20_a030);
        assert_eq!(pixel(13, 13), 0xfff0_1020);
        assert_eq!(pixel(18, 13), 0xff10_20f0);
        assert_eq!(pixel(13, 18), 0xffd0_8020);
        assert_eq!(pixel(18, 18), 0xffa0_2080);
    }

    fn run_guest(gpu: Option<WgpuRenderer3d>) -> Surface {
        let mut runtime = MidletRuntime::new_with_limits(
            include_bytes!("../../../tests/fixtures/m3g-gpu-subset.jar"),
            b"m3gprobe/GpuSubsetProof",
            Surface::new(32, 32, 0xff00_0000).unwrap(),
            MidletLimits::frontend_defaults(),
        )
        .unwrap();
        if let Some(gpu) = gpu {
            runtime.set_renderer_3d(Box::new(gpu));
        }
        assert_eq!(runtime.run(500), Ok(SchedulerRunStop::Complete));
        runtime.request_start().unwrap();
        let mut slices = 0;
        loop {
            match runtime.run(31).expect("execute original 3D guest") {
                SchedulerRunStop::Complete | SchedulerRunStop::Quiescent => break,
                SchedulerRunStop::BudgetExhausted => slices += 1,
                stop => panic!("unexpected guest stop {stop:?}"),
            }
            assert!(slices < 2000, "guest blocked");
        }
        assert!(slices > 1, "guest ran across scheduler slices");
        let scheduler = runtime.session().scheduler();
        let image = scheduler
            .static_object_field(b"rendered", b"Ljavax/microedition/lcdui/Image;")
            .expect("guest rendered its offscreen image");
        scheduler.image(image).unwrap().surface().clone()
    }
}
