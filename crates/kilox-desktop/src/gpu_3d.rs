// SPDX-License-Identifier: GPL-3.0-only
//! Optional GPU 3D setup, independent of window presentation.

use kilox::session::MidletRuntime;
use kilox_wgpu::{create_instance, request_device, WgpuRenderer3d};

pub(super) fn install(runtime: &mut MidletRuntime, scale: u32) -> Result<(), String> {
    let instance =
        create_instance().map_err(|err| format!("GPU 3D initialization failed: {err}"))?;
    let (adapter, device, queue) = pollster::block_on(request_device(&instance, None))
        .map_err(|err| format!("GPU 3D initialization failed: {err}"))?;
    let mut renderer = WgpuRenderer3d::with_screen_scale(device, queue, scale)
        .map_err(|err| format!("GPU 3D renderer initialization failed: {err}"))?;
    check_scale(&renderer, runtime.session().surface().dimensions(), scale)?;
    let info = adapter.get_info();
    eprintln!(
        "GPU 3D: {} ({:?}), {scale}x internal scale",
        info.name, info.backend
    );
    renderer.prefer_cpu_immediate_images();
    runtime.set_renderer_3d(Box::new(renderer));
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
mod tests {
    use kilox::{
        archive::PackageArchive,
        execution::{last_runtime_error_detail, SchedulerRunStop, Value},
        session::{MidletLimits, MidletRuntime},
        surface::Surface,
    };
    use kilox_wgpu::{wgpu, PresentationError};

    use super::*;

    fn renderer() -> Option<WgpuRenderer3d> {
        renderer_at_scale(1)
    }

    pub(super) fn renderer_at_scale(scale: u32) -> Option<WgpuRenderer3d> {
        let (device, queue) = test_device()?;
        Some(WgpuRenderer3d::with_screen_scale(device, queue, scale).expect("initialize GPU 3D"))
    }

    pub(super) fn test_device() -> Option<(wgpu::Device, wgpu::Queue)> {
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
                    if std::env::var_os("KILOX_REQUIRE_GPU_TESTS").is_some() {
                        panic!("KILOX_REQUIRE_GPU_TESTS is set, but no hardware or software GPU adapter was found ({error})");
                    }
                    eprintln!("skipped guest GPU test: no hardware or software adapter ({error})");
                    return None;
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
        Some((device, queue))
    }

    #[test]
    fn clean_room_midlet_pixels_match_software_across_scheduler_slices() {
        let Some(gpu) = renderer() else { return };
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

    #[test]
    fn m3g_offscreen_texture_reuse_matches_software_at_1x_and_4x() {
        let fixture = include_bytes!("../../../tests/fixtures/m3g-immediate.jar");
        let class = b"m3gprobe/M3gImmediateProof";
        let software = run_fixture(fixture, class, (64, 64), None);
        for scale in [1, 4] {
            let Some(gpu) = renderer_at_scale(scale) else {
                return;
            };
            let hardware = run_fixture(fixture, class, (64, 64), Some(gpu));
            for field in [
                b"rendered".as_slice(),
                b"afterSet",
                b"afterTarget",
                b"projectiveTexture",
                b"clipped",
            ] {
                let expected = image_field(&software, field);
                let actual = image_field(&hardware, field);
                assert_eq!(actual.dimensions(), expected.dimensions());
                for (i, (&a, &b)) in actual.pixels().iter().zip(expected.pixels()).enumerate() {
                    assert_pixel(a, b, field, i);
                }
            }
            for (field, argb) in [
                (b"rendered".as_slice(), 0xfff0_1414),
                (b"afterSet", 0xff14_f014),
                (b"afterTarget", 0xff14_14f0),
            ] {
                assert_eq!(image_field(&hardware, field).pixels()[32 * 64 + 32], argb);
            }
        }
    }

    #[test]
    fn gles_guest_readback_matches_software_pixels() {
        let Some(gpu) = renderer() else { return };
        let fixture = probe_package(
            include_bytes!("../../../tests/fixtures/gles-effects.jar"),
            "GlesEffectsProbe.class",
            include_bytes!("../../../tests/fixtures/compiled/GlesEffectsProbe.class"),
        );
        let software = run_fixture(fixture, b"GlesEffectsProbe", (16, 16), None);
        let hardware = run_fixture(fixture, b"GlesEffectsProbe", (16, 16), Some(gpu));
        for name in [
            b"alphaRejected".as_slice(),
            b"alphaAccepted",
            b"linearFogPixel",
            b"exp2FogPixel",
            b"coplanarWithoutOffset",
            b"coplanarWithOffset",
            b"cullBoth",
        ] {
            assert_pixel(field(&hardware, name), field(&software, name), name, 0);
        }
        for flag in [
            b"done".as_slice(),
            b"viewportLimit",
            b"invalidBlend",
            b"packedRead",
            b"selfCopy",
        ] {
            assert_eq!(field(&hardware, flag), 1, "{flag:?}");
        }
        assert_eq!(field(&hardware, b"glError"), 0);
    }

    #[test]
    fn mascot_guest_pixels_match_in_gpu_and_hybrid_modes() {
        let fixture = probe_package(
            include_bytes!("../../../tests/fixtures/mascot-primitives.jar"),
            "MascotPrimitiveProbe.class",
            include_bytes!("../../../tests/fixtures/compiled/MascotPrimitiveProbe.class"),
        );
        let software = run_fixture(fixture, b"MascotPrimitiveProbe", (16, 16), None);
        for hybrid in [false, true] {
            let Some(mut gpu) = renderer() else { return };
            if hybrid {
                gpu.prefer_cpu_immediate_images();
            }
            let hardware = run_fixture(fixture, b"MascotPrimitiveProbe", (16, 16), Some(gpu));
            for name in [
                b"transparent".as_slice(),
                b"topRight",
                b"bottomLeft",
                b"bottomRight",
                b"clipped",
                b"nearest",
                b"commandPixel",
                b"commandLayout",
                b"figureLeft",
                b"figureRight",
                b"figureImmediate",
                b"optionalPrimitiveTexture",
                b"perspectiveUp",
            ] {
                let actual = field(&hardware, name);
                let expected = field(&software, name);
                if hybrid {
                    assert_eq!(actual, expected, "{name:?}");
                } else {
                    assert_pixel(actual, expected, name, 0);
                }
            }
            assert_eq!(field(&hardware, b"stage"), 2);
            assert_eq!(field(&hardware, b"outsideCommand"), 1);
        }
    }

    fn probe_package(jar: &'static [u8], name: &str, class: &[u8]) -> &'static [u8] {
        let archive = PackageArchive::open(jar).unwrap();
        assert_eq!(
            archive.read(name).unwrap().as_deref(),
            Some(class),
            "refresh {name} in its GPU fixture JAR"
        );
        jar
    }

    fn assert_pixel(actual: u32, expected: u32, field: &[u8], index: usize) {
        let same = actual
            .to_be_bytes()
            .into_iter()
            .zip(expected.to_be_bytes())
            .all(|(a, b)| a.abs_diff(b) <= 1);
        assert!(
            same,
            "{} pixel {index} {actual:08x} != {expected:08x}",
            String::from_utf8_lossy(field)
        );
    }

    fn field(runtime: &MidletRuntime, name: &[u8]) -> u32 {
        match runtime.session().scheduler().static_field(name, b"I") {
            Some(Value::Int(value)) => value as u32,
            value => panic!("missing test field {name:?}: {value:?}"),
        }
    }

    fn image_field<'a>(runtime: &'a MidletRuntime, name: &[u8]) -> &'a Surface {
        let scheduler = runtime.session().scheduler();
        let image = scheduler
            .static_object_field(name, b"Ljavax/microedition/lcdui/Image;")
            .expect("guest rendered its offscreen image");
        scheduler.image(image).unwrap().surface()
    }

    fn runtime(
        fixture: &[u8],
        class: &[u8],
        size: (u32, u32),
        gpu: Option<WgpuRenderer3d>,
    ) -> MidletRuntime {
        let mut runtime = MidletRuntime::new_with_limits(
            fixture,
            class,
            Surface::new(size.0, size.1, 0xff00_0000).unwrap(),
            MidletLimits::frontend_defaults(),
        )
        .unwrap();
        if let Some(gpu) = gpu {
            runtime.set_renderer_3d(Box::new(gpu));
        }
        assert_eq!(runtime.run(2_000), Ok(SchedulerRunStop::Complete));
        runtime.request_start().unwrap();
        runtime
    }

    fn run_fixture(
        fixture: &[u8],
        class: &[u8],
        size: (u32, u32),
        gpu: Option<WgpuRenderer3d>,
    ) -> MidletRuntime {
        let mut runtime = runtime(fixture, class, size, gpu);
        for _ in 0..10 {
            match runtime.drive(5_000_000, 100_000) {
                Ok(SchedulerRunStop::Complete) => return runtime,
                Ok(SchedulerRunStop::Quiescent | SchedulerRunStop::BudgetExhausted) => {}
                other => panic!("guest stopped: {other:?} {:?}", last_runtime_error_detail()),
            }
        }
        panic!("guest did not complete");
    }

    fn run_guest(gpu: Option<WgpuRenderer3d>) -> Surface {
        let mut runtime = runtime(
            include_bytes!("../../../tests/fixtures/m3g-gpu-subset.jar"),
            b"m3gprobe/GpuSubsetProof",
            (32, 32),
            gpu,
        );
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
        image_field(&runtime, b"rendered").clone()
    }
}
