// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{last_prepare_error_detail, last_runtime_error_detail, SchedulerRunStop, Value},
    session::{MidletHeapProfile, MidletRuntime, MidletState},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

fn runtime() -> MidletRuntime {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
        let entries: [(&str, &[u8]); 2] = [
            (
                "META-INF/MANIFEST.MF",
                b"Manifest-Version: 1.0\nMIDlet-Name: GLES Proof\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: GLES Proof, , GlesProbe\n\n",
            ),
            ("GlesProbe.class", include_bytes!("fixtures/compiled/GlesProbe.class")),
        ];
        for (name, bytes) in entries {
            let (entry, config) = jar.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        jar.finish().unwrap()
    });
    MidletRuntime::new_from_package_with_limits(
        suite,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletHeapProfile::Large.into(),
    )
    .unwrap_or_else(|error| panic!("{error:?}, {:?}", last_prepare_error_detail()))
}

fn field(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    match runtime.session().scheduler().static_field(name, b"I") {
        Some(Value::Int(value)) => value,
        other => panic!("missing integer {name:?}: {other:?}"),
    }
}

fn finish(runtime: &mut MidletRuntime) {
    let result = runtime.drive(5_000_000, 100_000);
    assert_eq!(
        result,
        Ok(SchedulerRunStop::Complete),
        "{:?}",
        last_runtime_error_detail()
    );
    assert_eq!(runtime.state(), Some(MidletState::Active));
    assert_eq!(field(runtime, b"stage"), 42);
    assert_eq!(field(runtime, b"center") as u32, 0xff00_00ff);
    assert_eq!(field(runtime, b"corner") as u32, 0xffff_0000);
    assert_eq!(field(runtime, b"copied") as u32, 0xff00_00ff);
    assert_eq!(field(runtime, b"restoredTexture") as u32, 0xff00_0000);
}

fn waiting_for_gles_continuation() -> MidletRuntime {
    let mut original = runtime();
    assert_eq!(original.run(2_000).unwrap(), SchedulerRunStop::Complete);
    original.request_start().unwrap();
    let result = original.run(100_000);
    assert_eq!(
        result,
        Ok(SchedulerRunStop::Quiescent),
        "{:?}",
        last_runtime_error_detail()
    );
    assert_eq!(field(&original, b"stage"), 2);

    original
}

#[test]
fn nio_views_and_egl_gles_framebuffer_survive_a_timer_wait() {
    finish(&mut waiting_for_gles_continuation());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn nio_views_and_egl_gles_framebuffer_survive_restore() {
    let mut original = waiting_for_gles_continuation();
    let checkpoint = original.checkpoint().unwrap();
    let mut restored = runtime();
    restored.restore_checkpoint(&checkpoint).unwrap();
    finish(&mut original);
    finish(&mut restored);
    assert_eq!(
        original.checkpoint().unwrap(),
        restored.checkpoint().unwrap()
    );
}

#[test]
fn custom_host_renderer_3d_receives_gles_draws() {
    use kilox::host::{
        Clear3d, DrawBatch3d, PipelineState3d, Rect, RenderError3d, RenderTarget3d, Renderer3d,
        TextureFormat3d, TextureKey, TextureUpload, Viewport3d,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    struct CountingRenderer3d {
        draw_into_calls: Arc<AtomicUsize>,
        texture_level_uploads: Arc<AtomicUsize>,
        fail_draw: bool,
    }

    impl Renderer3d for CountingRenderer3d {
        fn begin_target(
            &mut self,
            _target: RenderTarget3d,
            _clip: Rect,
            _depth_enabled: bool,
            _initial_color: Option<&Surface>,
        ) -> Result<(), RenderError3d> {
            Ok(())
        }

        fn clear(
            &mut self,
            _clear: Clear3d<'_>,
            _viewport: Viewport3d,
            _scissor: Option<Rect>,
        ) -> Result<(), RenderError3d> {
            Ok(())
        }

        fn sync_texture(&mut self, _upload: TextureUpload<'_>) -> Result<(), RenderError3d> {
            Ok(())
        }

        fn sync_texture_levels(
            &mut self,
            _key: TextureKey,
            _dimensions: (u32, u32),
            _format: TextureFormat3d,
            mips: &[&[i8]],
        ) -> Result<(), RenderError3d> {
            self.texture_level_uploads.fetch_add(1, Ordering::Relaxed);
            assert!(!mips.is_empty());
            Ok(())
        }

        fn retain_textures(&mut self, _: &mut dyn FnMut(u64) -> bool) {}

        fn draw(
            &mut self,
            _state: &PipelineState3d,
            _batch: &DrawBatch3d<'_>,
        ) -> Result<(), RenderError3d> {
            Ok(())
        }

        fn draw_into(
            &mut self,
            _target: RenderTarget3d,
            _surface: &mut Surface,
            _depth: Option<&mut [u32]>,
            _clip: Rect,
            _state: &PipelineState3d,
            _batch: &DrawBatch3d<'_>,
        ) -> Result<(), RenderError3d> {
            self.draw_into_calls.fetch_add(1, Ordering::Relaxed);
            if self.fail_draw {
                Err(RenderError3d::BackendFailure)
            } else {
                Ok(())
            }
        }

        fn end_target(
            &mut self,
            _target: RenderTarget3d,
            _dst_logical: Option<&mut Surface>,
        ) -> Result<(), RenderError3d> {
            Ok(())
        }

        fn invalidate_caches(&mut self) {}
    }

    let draw_into_calls = Arc::new(AtomicUsize::new(0));
    let texture_level_uploads = Arc::new(AtomicUsize::new(0));
    let mut rt = runtime();
    rt.set_renderer_3d(Box::new(CountingRenderer3d {
        draw_into_calls: Arc::clone(&draw_into_calls),
        texture_level_uploads: Arc::clone(&texture_level_uploads),
        fail_draw: false,
    }));
    assert_eq!(rt.run(2_000).unwrap(), SchedulerRunStop::Complete);
    rt.request_start().unwrap();
    let result = rt.drive(5_000_000, 100_000);
    assert_eq!(
        result,
        Ok(SchedulerRunStop::Complete),
        "{:?}",
        last_runtime_error_detail()
    );
    assert!(
        draw_into_calls.load(Ordering::Relaxed) > 0,
        "expected host-injected Renderer3d::draw_into to be called by GLES"
    );

    let mut rt = runtime();
    rt.set_renderer_3d(Box::new(CountingRenderer3d {
        draw_into_calls,
        texture_level_uploads,
        fail_draw: true,
    }));
    assert_eq!(rt.run(2_000).unwrap(), SchedulerRunStop::Complete);
    rt.request_start().unwrap();
    assert!(rt.drive(5_000_000, 100_000).is_err());
    let failure = rt.session().scheduler().failure().unwrap();
    assert_eq!(
        failure.reason,
        kilox::execution::ExecutionError::Renderer3d(RenderError3d::BackendFailure)
    );
}

#[test]
fn gles_alpha_test_fog_and_polygon_offset_render_expected_pixels() {
    let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
    let entries: [(&str, &[u8]); 2] = [
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\nMIDlet-Name: GLES Effects\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: GLES Effects, , GlesEffectsProbe\n\n",
        ),
        (
            "GlesEffectsProbe.class",
            include_bytes!("fixtures/compiled/GlesEffectsProbe.class"),
        ),
    ];
    for (name, bytes) in entries {
        let (entry, config) = jar.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let suite = jar.finish().unwrap();

    let mut rt = MidletRuntime::new_from_package_with_limits(
        &suite,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletHeapProfile::Large.into(),
    )
    .unwrap_or_else(|error| panic!("{error:?}, {:?}", last_prepare_error_detail()));
    assert_eq!(rt.run(2_000).unwrap(), SchedulerRunStop::Complete);
    rt.request_start().unwrap();
    assert_eq!(
        rt.drive(5_000_000, 100_000),
        Ok(SchedulerRunStop::Complete),
        "{:?}",
        last_runtime_error_detail()
    );
    assert_eq!(field(&rt, b"done"), 1);
    assert_eq!(field(&rt, b"glError"), 0);

    // 1. Alpha test: alpha=0.25 rejected (stays red), alpha=0.75 accepted (turns green).
    let alpha_rejected = field(&rt, b"alphaRejected") as u32;
    let alpha_accepted = field(&rt, b"alphaAccepted") as u32;
    assert_eq!(alpha_rejected & 0x00ff_ffff, 0x00ff_0000);
    assert_eq!(alpha_accepted & 0x00ff_ffff, 0x0000_ff00);

    // 2. Fog: Linear f=0.5 (R/G ~= 128, B = 255) and Exp2 f=exp(-1) ~= 0.3679 (R/G ~= 94, B = 255).
    let linear = field(&rt, b"linearFogPixel") as u32;
    let (lr, lg, lb) = (
        ((linear >> 16) & 0xff) as i32,
        ((linear >> 8) & 0xff) as i32,
        (linear & 0xff) as i32,
    );
    assert!((lr - 128).abs() <= 3, "linear r={lr}");
    assert!((lg - 128).abs() <= 3, "linear g={lg}");
    assert_eq!(lb, 255);

    let exp2 = field(&rt, b"exp2FogPixel") as u32;
    let (er, eg, eb) = (
        ((exp2 >> 16) & 0xff) as i32,
        ((exp2 >> 8) & 0xff) as i32,
        (exp2 & 0xff) as i32,
    );
    assert!((er - 94).abs() <= 3, "exp2 r={er}");
    assert!((eg - 94).abs() <= 3, "exp2 g={eg}");
    assert_eq!(eb, 255);

    // 3. Polygon offset: coplanar green quad fails GL_LESS without offset, passes with negative units.
    assert_eq!(
        field(&rt, b"coplanarWithoutOffset") as u32 & 0x00ff_ffff,
        0x00ff_0000
    );
    assert_eq!(
        field(&rt, b"coplanarWithOffset") as u32 & 0x00ff_ffff,
        0x0000_ff00
    );
    assert_eq!(field(&rt, b"cullBoth") as u32, 0xff00_ff00);
    for name in [
        b"viewportLimit".as_slice(),
        b"invalidBlend",
        b"packedRead",
        b"selfCopy",
    ] {
        assert_eq!(field(&rt, name), 1, "{name:?}");
    }
}
