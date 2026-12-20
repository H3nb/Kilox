// SPDX-License-Identifier: GPL-3.0-only
//! Mixed Canvas paint with two 3D passes and ordered opaque and translucent HUDs.

use std::time::{Duration, Instant};

use kilox::{
    execution::{last_runtime_error_detail, SchedulerRunStop, Value},
    host::Presentation,
    session::{MidletLimits, MidletRuntime, PointerInput},
    surface::{Point, Surface},
};
use kilox_wgpu::{wgpu, Effect, Presenter, Sampling, Viewport, WgpuRenderer3d};

use super::tests::test_device;

const LOGICAL: (u32, u32) = (240, 320);

fn start(renderer: Option<WgpuRenderer3d>) -> MidletRuntime {
    let mut runtime = MidletRuntime::new_with_limits(
        include_bytes!("../../../../tests/fixtures/m3g-mixed-screen.jar"),
        b"m3gprobe/HdScreenProof",
        Surface::new(LOGICAL.0, LOGICAL.1, 0xff00_0000).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    if let Some(renderer) = renderer {
        runtime.set_renderer_3d(Box::new(renderer));
    }
    assert_eq!(runtime.run(2_000), Ok(SchedulerRunStop::Complete));
    runtime.request_start().unwrap();
    drive(&mut runtime);
    assert_eq!(field(&runtime, b"frames"), 1);
    runtime
}

fn drive(runtime: &mut MidletRuntime) {
    let mut elapsed = 16_666_667;
    for _ in 0..32 {
        match runtime.drive(elapsed, 65_536) {
            Ok(SchedulerRunStop::Complete | SchedulerRunStop::Quiescent) => return,
            Ok(SchedulerRunStop::BudgetExhausted) => elapsed = 0,
            result => panic!("{result:?} ({:?})", last_runtime_error_detail()),
        }
    }
    panic!("guest frame exceeded its test budget");
}

fn field(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    match runtime.session().scheduler().static_field(name, b"I") {
        Some(Value::Int(value)) => value,
        other => panic!("guest static field {name:?}: {other:?}"),
    }
}

fn pointer(runtime: &mut MidletRuntime, x: i32) {
    let point = Point { x, y: 100 };
    let now = runtime.session().timeline().now_nanos();
    runtime
        .enqueue_pointer(now, PointerInput::Pressed(point))
        .unwrap();
    runtime
        .enqueue_pointer(now, PointerInput::Released(point))
        .unwrap();
}

fn repaint(runtime: &mut MidletRuntime, x: i32) {
    let last = field(runtime, b"frames");
    pointer(runtime, x);
    drive(runtime);
    assert_eq!(field(runtime, b"frames"), last + 1);
}

fn output(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Mixed Canvas presentation output"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn presenter(device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::Texture) -> Presenter {
    pollster::block_on(Presenter::new(
        device,
        queue,
        LOGICAL,
        target.format(),
        Sampling::Nearest,
        Effect::None,
    ))
    .unwrap()
}

fn wait(device: &wgpu::Device, done: wgpu::SubmissionIndex) {
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(done),
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
}

fn pixel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: &wgpu::Texture,
    x: u32,
    y: u32,
) -> u32 {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Mixed Canvas assertion readback"),
        size: 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x, y, z: 0 },
            ..source.as_image_copy()
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: Default::default(),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let done = queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
    wait(device, done);
    rx.try_recv().unwrap().unwrap();
    let bytes = buffer.slice(..).get_mapped_range();
    u32::from_be_bytes([bytes[3], bytes[0], bytes[1], bytes[2]])
}

#[test]
fn resident_guest_presents_ordered_hd_frames_and_reads_only_at_observation() {
    let Some((device, queue)) = test_device() else {
        return;
    };
    let mut software = start(None);
    repaint(&mut software, 120);
    for scale in [1, 2, 4] {
        let mut gpu =
            WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
        let published = gpu.enable_resident_screen().unwrap();
        let mut runtime = start(Some(gpu));
        let output = output(&device, LOGICAL.0 * scale, LOGICAL.1 * scale);
        let view = output.create_view(&Default::default());
        let viewport = Viewport::fit(LOGICAL, (output.width(), output.height())).unwrap();
        let mut presenter = presenter(&device, &queue, &output);
        let draw = |presenter: &mut Presenter| {
            let texture = published.texture().unwrap().unwrap();
            pollster::block_on(presenter.render_texture(&texture, &view, viewport)).unwrap();
        };
        draw(&mut presenter);
        let at = |x, y| pixel(&device, &queue, &output, x, y);
        assert_eq!(at(4 * scale, 4 * scale), 0xff10_2030);
        assert_eq!(at(21 * scale, 29 * scale), 0xfff0_8020);
        assert_eq!(at(82 * scale, 80 * scale), 0xff4c_9438);
        assert_eq!(at(90 * scale, 80 * scale), 0xffd0_2030);
        assert_eq!(at(90 * scale, 81 * scale), 0xff68_1098);
        let edge = match scale {
            1 => 87,
            2 => 175,
            4 => 350,
            _ => unreachable!(),
        };
        assert_eq!(at(edge - 1, 78 * scale), 0xff30_50e0, "{scale}x");
        assert_eq!(at(edge, 78 * scale), 0xffd0_2030, "{scale}x");

        pointer(&mut runtime, 64);
        for _ in 0..200 {
            runtime.drive(1_000_000, 7).unwrap();
            if field(&runtime, b"drawing") == 2 {
                break;
            }
        }
        assert_eq!(field(&runtime, b"drawing"), 2);
        assert_eq!(field(&runtime, b"frames"), 1);
        assert!(runtime.session().is_painting());
        draw(&mut presenter);
        assert_eq!(at(4 * scale, 4 * scale), 0xff10_2030);
        drive(&mut runtime);
        assert_eq!(field(&runtime, b"frames"), 2);
        draw(&mut presenter);
        assert_eq!(at(4 * scale, 4 * scale), 0xff40_c0a0);
        assert_eq!(
            published.transfer_stats().unwrap().unwrap().color_readbacks,
            0
        );

        repaint(&mut runtime, 120);
        for (name, expected) in [
            (b"readPixel".as_slice(), 0xff4c_9438),
            (b"readAgain", 0xff68_1098),
            (b"imagePixel", 0xffc0_316a),
            (b"glError", 0),
            (b"copyAreaRejected", 1),
        ] {
            assert_eq!(field(&software, name) as u32, expected, "{name:?}");
            assert_eq!(field(&runtime, name) as u32, expected, "{name:?}, {scale}x");
        }
        draw(&mut presenter);
        assert_eq!(at(110 * scale, 120 * scale), 0xffc0_316a);
        // Two GLES reads share one working readback. Releasing the mutable
        // offscreen image immediately returns its one logical color resolve.
        assert_eq!(
            published.transfer_stats().unwrap().unwrap().color_readbacks,
            2
        );

        let snapshot = runtime.read_presented_surface().unwrap().unwrap();
        assert_eq!(snapshot.dimensions(), LOGICAL);
        assert_eq!(
            snapshot.pixels()[120 * LOGICAL.0 as usize + 110],
            0xffc0_316a
        );
        let path =
            std::env::temp_dir().join(format!("kilox-ppm-{}-{scale}.ppm", std::process::id()));
        let config = crate::config::RunConfig::parse([
            "test.jar".to_owned(),
            "--dump-ppm".to_owned(),
            path.to_string_lossy().into_owned(),
        ])
        .unwrap()
        .unwrap();
        let mut engine = kilox_ffi::KiloxEngine::from_workbench_runtime(runtime, true);
        crate::runner::dump_window_frame(&mut engine, &config).unwrap();
        let ppm = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let header = b"P6\n240 320\n255\n";
        assert!(ppm.starts_with(header));
        let index = header.len() + (120 * LOGICAL.0 as usize + 110) * 3;
        assert_eq!(&ppm[index..index + 3], &[0xc0, 0x31, 0x6a]);
    }
}

#[test]
#[ignore = "release-mode mixed guest timing on the selected adapter"]
fn mixed_guest_presentation_cost() {
    let Some((device, queue)) = test_device() else {
        return;
    };
    let dims = (LOGICAL.0 * 2, LOGICAL.1 * 2);
    let mut software = start(None);
    let presentation = Presentation::new(LOGICAL, LOGICAL, dims).unwrap();
    let mut pixels = vec![0; (dims.0 * dims.1) as usize];
    time_frames("software 1x", || {
        repaint(&mut software, 64);
        presentation
            .present_into_rgb(software.session().presented_surface().unwrap(), &mut pixels)
            .unwrap();
        std::hint::black_box(&pixels);
    });

    let target = output(&device, dims.0, dims.1);
    let view = target.create_view(&Default::default());
    let viewport = Viewport::fit(LOGICAL, dims).unwrap();
    for scale in [1, 2, 4] {
        for resident in [false, true] {
            let mut renderer =
                WgpuRenderer3d::with_screen_scale(device.clone(), queue.clone(), scale).unwrap();
            let published = resident.then(|| renderer.enable_resident_screen().unwrap());
            let mut runtime = start(Some(renderer));
            let mut presenter = presenter(&device, &queue, &target);
            let label = if resident {
                "resident"
            } else {
                "resolve + upload"
            };
            time_frames(&format!("GPU {scale}x {label}"), || {
                repaint(&mut runtime, 64);
                let frame = if let Some(published) = &published {
                    let texture = published.texture().unwrap().unwrap();
                    pollster::block_on(presenter.render_texture(&texture, &view, viewport))
                } else {
                    let logical = runtime.session().presented_surface().unwrap();
                    pollster::block_on(presenter.render(logical, &view, viewport))
                };
                wait(&device, frame.unwrap());
            });
            if let Some(published) = &published {
                let stats = published.transfer_stats().unwrap().unwrap();
                assert_eq!(stats.color_readbacks, 0);
                assert_eq!(stats.draw_submissions, 141 * 8);
                eprintln!("  {stats:?}");
            }
        }
    }
}

fn time_frames(label: &str, mut draw: impl FnMut()) {
    let mut samples = [Duration::ZERO; 120];
    for sample in [Duration::ZERO; 20].iter_mut().chain(samples.iter_mut()) {
        let start = Instant::now();
        draw();
        *sample = start.elapsed();
    }
    samples.sort_unstable();
    let ms = |index: usize| samples[index].as_secs_f64() * 1000.0;
    eprintln!("{label}: median {:.3} ms, p95 {:.3} ms", ms(60), ms(113));
}
