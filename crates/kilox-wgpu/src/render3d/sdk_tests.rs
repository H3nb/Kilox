// SPDX-License-Identifier: MPL-2.0
use super::*;
#[test]
fn sdk_explicit_readback_matches_software_without_losing_presentation() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 1).unwrap();
    let screen = gpu.enable_resident_screen().unwrap();
    let open = |config| {
        kilox_ffi::KiloxEngine::prepare_runtime(
            include_bytes!("../../../../tests/fixtures/embedding-budget-48_0.jar"),
            None,
            1,
            16,
            24,
            config,
        )
        .unwrap()
    };
    let mut config = kilox_ffi::EngineConfig::default();
    config.renderer_3d = Some(Box::new(gpu));
    let mut resident = open(config);
    let mut software = open(Default::default());
    for engine in [&mut resident, &mut software] {
        for dt in [0, 10_000_000, 0] {
            engine.advance(dt).unwrap();
        }
    }
    assert!(screen.texture().unwrap().is_some());
    assert!(resident.cpu_frame().is_none());
    assert_eq!(resident.logical_size(), (16, 24));
    assert_eq!(software.cpu_frame().unwrap()[0], 0xff11_2233);
    assert_eq!(resident.read_cpu_frame().unwrap(), software.cpu_frame());
    assert!(resident.cpu_frame().is_none());
    assert!(screen.texture().unwrap().is_some());
}
