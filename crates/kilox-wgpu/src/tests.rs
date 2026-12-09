// SPDX-License-Identifier: GPL-3.0-only

use std::sync::{mpsc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use kilox_host::Point;

use super::{render3d::block_on, *};

fn open_test_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = create_instance().expect("wgpu built with a backend on this test platform");
    let (adapter, device, queue) = match block_on(request_device(&instance, None)) {
        Ok(device) => device,
        Err(PresentationError::Adapter(err)) => {
            let Ok(adapter) = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                force_fallback_adapter: true,
                ..Default::default()
            })) else {
                if std::env::var_os("KILOX_REQUIRE_GPU_TESTS").is_some() {
                    panic!("KILOX_REQUIRE_GPU_TESTS is set, but no hardware or software GPU adapter was found ({err})");
                }
                eprintln!("skipped offscreen GPU test: no hardware or software adapter ({err})");
                return None;
            };
            let (device, queue) = block_on(adapter.request_device(&Default::default()))
                .expect("request the available fallback device");
            (adapter, device, queue)
        }
        Err(error) => panic!("{error}"),
    };
    let info = adapter.get_info();
    eprintln!(
        "offscreen adapter: {} ({:?}, {:?})",
        info.name, info.backend, info.device_type
    );
    Some((device, queue))
}

static DEVICE_TEST: Mutex<()> = Mutex::new(());

/// Shares one process-wide offscreen GPU device across serialized tests to avoid
/// repeated Vulkan/DX12 adapter & device creation overhead.
pub(crate) fn test_device() -> Option<(MutexGuard<'static, ()>, wgpu::Device, wgpu::Queue)> {
    let serial = DEVICE_TEST.lock().unwrap_or_else(PoisonError::into_inner);
    static SHARED_DEVICE: OnceLock<Option<(wgpu::Device, wgpu::Queue)>> = OnceLock::new();
    let (device, queue) = SHARED_DEVICE.get_or_init(open_test_device).as_ref()?;
    Some((serial, device.clone(), queue.clone()))
}

/// Opens a dedicated GPU device for tests that intentionally destroy/lose the device.
pub(crate) fn fresh_test_device() -> Option<(MutexGuard<'static, ()>, wgpu::Device, wgpu::Queue)> {
    let serial = DEVICE_TEST.lock().unwrap_or_else(PoisonError::into_inner);
    let (device, queue) = open_test_device()?;
    Some((serial, device, queue))
}

fn target(
    device: &wgpu::Device,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen test target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn wait(device: &wgpu::Device, index: wgpu::SubmissionIndex) {
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: Some(Duration::from_secs(15)),
        })
        .expect("wait for GPU submission");
}

pub(crate) fn readback(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
) -> Vec<[u8; 4]> {
    let row = texture.width() * 4;
    let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let stride = row.div_ceil(alignment) * alignment;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("offscreen test readback"),
        size: u64::from(stride) * u64::from(texture.height()),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    let done = queue.submit([encoder.finish()]);
    let (tx, rx) = mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
    wait(device, done);
    rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let mapped = buffer.slice(..).get_mapped_range();
    mapped
        .chunks_exact(stride as usize)
        .flat_map(|pixels| pixels[..row as usize].as_chunks::<4>().0.iter().copied())
        .collect()
}

fn draw(presenter: &mut Presenter, frame: &Surface, target: &wgpu::Texture) {
    let viewport = Viewport::fit(frame.dimensions(), (target.width(), target.height())).unwrap();
    block_on(presenter.render(frame, &target.create_view(&Default::default()), viewport)).unwrap();
}

#[test]
fn letterbox_and_input_share_fractional_edges_and_resize() {
    let viewport = Viewport::fit((240, 320), (1000, 500)).unwrap();
    assert_eq!(viewport.rect, [312.5, 0.0, 375.0, 500.0]);
    assert_eq!(viewport.map_input(312.49, 0.0), None);
    assert_eq!(viewport.map_input(312.5, 0.0), Some(Point { x: 0, y: 0 }));
    assert_eq!(
        viewport.map_input(687.499, 499.999),
        Some(Point { x: 239, y: 319 })
    );
    assert_eq!(viewport.map_input(687.5, 300.0), None);

    let resized = Viewport::fit((240, 320), (300, 801)).unwrap();
    assert_eq!(resized.rect, [0.0, 200.5, 300.0, 400.0]);
    assert_eq!(
        resized.map_input(150.0, 400.5),
        Some(Point { x: 120, y: 160 })
    );
    assert_eq!(resized.map_input(150.0, 200.0), None);
    assert_eq!(resized.map_input(150.0, 600.5), None);
    assert_eq!(resized.map_input(f64::NAN, 201.0), None);
    assert_eq!(Viewport::fit((240, 320), (0, 801)), None);
}

#[test]
fn no_adapter_is_a_typed_error() {
    if wgpu::Instance::enabled_backend_features().is_empty() {
        assert!(matches!(
            create_instance(),
            Err(PresentationError::NoBackend)
        ));
        return;
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::empty(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    assert!(matches!(
        block_on(request_device(&instance, None)),
        Err(PresentationError::Adapter(_))
    ));
}

#[test]
fn offscreen_formats_filter_effect_resize_and_validation() {
    let Some((_serial, device, queue)) = test_device() else {
        return;
    };
    use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8Unorm, Rgba8UnormSrgb};
    let mut frame = Surface::new(2, 2, 0).unwrap();
    let argb = [0x127329c1, 0x4f1d08ed, 0xffa45014, 0x00e76139];
    frame.pixels_mut().copy_from_slice(&argb);
    for (format, bgra) in [
        (Rgba8UnormSrgb, false),
        (Rgba8Unorm, false),
        (Bgra8UnormSrgb, true),
        (Bgra8Unorm, true),
    ] {
        let mut presenter = block_on(Presenter::new(
            &device,
            &queue,
            (2, 2),
            format,
            Sampling::Nearest,
            Effect::None,
        ))
        .unwrap();
        let initial = target(&device, (2, 2), format);
        draw(&mut presenter, &frame, &initial);
        let expected = argb.map(|word| {
            let [_, r, g, b] = word.to_be_bytes();
            if bgra {
                [b, g, r, 255]
            } else {
                [r, g, b, 255]
            }
        });
        assert_eq!(readback(&device, &queue, &initial), expected, "{format:?}");
        let resized = target(&device, (6, 4), format);
        draw(&mut presenter, &frame, &resized);
        let actual = readback(&device, &queue, &resized);
        let black = [0, 0, 0, 255];
        assert_eq!(
            actual,
            [
                black,
                expected[0],
                expected[0],
                expected[1],
                expected[1],
                black,
                black,
                expected[0],
                expected[0],
                expected[1],
                expected[1],
                black,
                black,
                expected[2],
                expected[2],
                expected[3],
                expected[3],
                black,
                black,
                expected[2],
                expected[2],
                expected[3],
                expected[3],
                black,
            ],
            "{format:?}"
        );
        assert_eq!(frame.pixels(), argb);
    }

    let mut ramp = Surface::new(2, 1, 0xff00_0000).unwrap();
    ramp.pixels_mut()[1] = 0xff_ff_ff_ff;
    let output = target(&device, (6, 3), Rgba8UnormSrgb);
    let presenter = |sampling, effect| {
        block_on(Presenter::new(
            &device,
            &queue,
            (2, 1),
            Rgba8UnormSrgb,
            sampling,
            effect,
        ))
        .unwrap()
    };
    let mut nearest = presenter(Sampling::Nearest, Effect::None);
    draw(&mut nearest, &ramp, &output);
    let unfiltered = readback(&device, &queue, &output);
    assert_eq!(unfiltered[2], [0, 0, 0, 255]);
    assert_eq!(unfiltered[3], [255; 4]);
    let mut linear = presenter(Sampling::Linear, Effect::None);
    draw(&mut linear, &ramp, &output);
    let filtered = readback(&device, &queue, &output);
    assert!(filtered[2][0].abs_diff(156) <= 1);
    assert!(filtered[3][0].abs_diff(213) <= 1);
    assert_eq!(filtered[0], [0, 0, 0, 255]);
    assert_eq!(filtered[5], [255; 4]);

    let mut crt = presenter(Sampling::Nearest, Effect::Crt);
    draw(&mut crt, &ramp, &output);
    let scanlines = readback(&device, &queue, &output);
    assert_eq!(scanlines[..6], unfiltered[..6]);
    assert!(scanlines[9][0].abs_diff(221) <= 1);
    assert_eq!(scanlines[9][3], 255);
    assert_eq!(scanlines[12..], unfiltered[12..]);
    assert_eq!(ramp.pixels(), [0xff000000, 0xffffffff]);

    assert!(matches!(
        block_on(Presenter::with_shader(
            &device,
            &queue,
            (2, 2),
            Rgba8Unorm,
            Sampling::Nearest,
            Effect::None,
            "invalid WGSL"
        )),
        Err(PresentationError::Shader(_)),
    ));
    let bad_target = target(&device, (6, 3), Bgra8UnormSrgb).create_view(&Default::default());
    let viewport = Viewport::fit(ramp.dimensions(), (6, 3)).unwrap();
    assert!(matches!(
        block_on(nearest.render(&ramp, &bad_target, viewport)),
        Err(PresentationError::Render(_))
    ));
    draw(&mut nearest, &ramp, &output);
    assert_eq!(readback(&device, &queue, &output), unfiltered);
}

#[test]
#[ignore = "local presentation timing"]
fn offscreen_submission_cost() {
    let Some((_serial, device, queue)) = test_device() else {
        return;
    };
    const FRAMES: usize = 120;
    let logical = (240, 320);
    let extent = (480, 640);
    let viewport = Viewport::fit(logical, extent).unwrap();
    let frame = Surface::new(logical.0, logical.1, 0xff4d8099).unwrap();
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let view = target(&device, extent, format).create_view(&Default::default());
    for effect in [Effect::None, Effect::Crt] {
        let mut presenter = block_on(Presenter::new(
            &device,
            &queue,
            logical,
            format,
            Sampling::Nearest,
            effect,
        ))
        .unwrap();
        let mut render = || block_on(presenter.render(&frame, &view, viewport)).unwrap();
        for _ in 0..10 {
            wait(&device, render());
        }
        let start = Instant::now();
        let mut cpu = Vec::with_capacity(FRAMES);
        for _ in 0..FRAMES {
            let submitted = Instant::now();
            let done = render();
            cpu.push(submitted.elapsed().as_secs_f64() * 1_000.0);
            wait(&device, done);
        }
        let wall = start.elapsed().as_secs_f64() * 1_000.0 / FRAMES as f64;
        cpu.sort_by(f64::total_cmp);
        eprintln!("{effect:?}, {FRAMES} frames: median CPU submit {:.3} ms, mean including GPU wait {wall:.3} ms", cpu[FRAMES / 2]);
    }
}
