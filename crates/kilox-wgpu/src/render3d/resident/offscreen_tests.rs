// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use kilox_host::{draw2d::Region, DrawCommand2d, Renderer3d, Shape2d};

#[test]
fn removing_an_offscreen_source_releases_its_cached_binding() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 2).unwrap();
    gpu.enable_resident_screen().unwrap();
    let cpu = Surface::new(8, 8, 0xff00_0000).unwrap();
    let origin = Point { x: 0, y: 0 };
    let clip = Rect {
        origin,
        width: 8,
        height: 8,
    };
    let draw = DrawCommand2d::Shape {
        shape: Shape2d::FillRect(Region {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
        }),
        translation: origin,
        clip,
        color: 0xff00_ff00,
        stroke_dotted: false,
    };
    let cached =
        |gpu: &WgpuRenderer3d| gpu.resident.as_ref().unwrap().composite.has_cached_source();
    for owner in 1..=4 {
        assert!(gpu.submit_offscreen_2d(owner, &cpu, &draw).unwrap());
        assert!(gpu
            .blit_offscreen_to_screen(&cpu, owner, clip, ImageTransform2d::Identity, origin, clip)
            .unwrap());
        gpu.publish(&cpu).unwrap();
        assert!(cached(&gpu));
        gpu.invalidate_offscreen(100);
        assert!(cached(&gpu));
        match owner {
            1 => gpu.invalidate_offscreen(owner),
            2 => gpu.retain_offscreen(&mut |_| false),
            3 => gpu.invalidate_caches(),
            _ => {
                let resized = Surface::new(9, 8, 0xff00_0000).unwrap();
                assert!(gpu.submit_offscreen_2d(owner, &resized, &draw).unwrap());
            }
        }
        assert!(!cached(&gpu));
    }
}

#[test]
fn adapter_budget_fits_four_qvga_mirrors_at_16x_only_on_discrete_devices() {
    use wgpu::DeviceType::*;
    let one = 240 * 320 * 16 * 16 * 4_u64;
    for kind in [IntegratedGpu, VirtualGpu, Cpu, Other, DiscreteGpu] {
        let pool = OffscreenPool::new(kind);
        let discrete = kind == DiscreteGpu;
        let limit = if discrete { 300 } else { 256 } * 1024 * 1024;
        assert!(pool.can_fit(limit));
        assert!(!pool.can_fit(limit + 1));
        assert!(pool.can_fit(3 * one));
        assert_eq!(pool.can_fit(4 * one), discrete);
        assert!(!pool.can_fit(5 * one));
    }
}

#[test]
fn full_pool_preserves_pixels_and_reuses_freed_bytes_and_slots() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let mut gpu = WgpuRenderer3d::with_screen_scale(device, queue, 2).unwrap();
    let published = gpu.enable_resident_screen().unwrap();
    // A repeated enable must not change the budget of a live pool.
    gpu.enable_resident_screen_for_adapter(wgpu::DeviceType::DiscreteGpu)
        .unwrap();
    let pool = &mut gpu.resident.as_mut().unwrap().offscreen;
    assert!(!pool.can_fit(256 * 1024 * 1024 + 1));
    let mut cpu = Surface::new(128, 128, 0xff00_0000).unwrap();
    let bytes = 128 * 128 * 2 * 2 * 4;
    let clip = Rect {
        origin: Point { x: 0, y: 0 },
        width: 128,
        height: 128,
    };
    let draw = DrawCommand2d::Shape {
        shape: Shape2d::FillRect(Region {
            x: 0,
            y: 0,
            width: 128,
            height: 128,
        }),
        translation: clip.origin,
        clip,
        color: 0xff00_ff00,
        stroke_dotted: false,
    };
    // Exercise byte and slot limits independently with small real textures.
    for (limit, count) in [(4 * bytes, 4), (17 * bytes, 16)] {
        gpu.resident
            .as_mut()
            .unwrap()
            .offscreen
            .set_test_budget(limit);
        for id in 1..=count {
            assert!(gpu.submit_offscreen_2d(id, &cpu, &draw).unwrap());
        }
        assert!(published.take_offscreen_warning().is_none());
        assert!(!gpu.submit_offscreen_2d(count + 1, &cpu, &draw).unwrap());
        let message = published.clone().take_offscreen_warning().unwrap();
        assert!(message.contains(if count == 4 { "1 MiB" } else { "16 images" }));
        assert!(message.contains("1x CPU"));
        assert!(!gpu.submit_offscreen_2d(count + 1, &cpu, &draw).unwrap());
        assert!(published.take_offscreen_warning().is_none());
        assert_eq!(
            gpu.resident.as_ref().unwrap().offscreen.attachment_bytes(),
            count * bytes
        );
        assert!(gpu.submit_offscreen_2d(1, &cpu, &draw).unwrap());
        assert!(gpu.read_offscreen(count, &mut cpu).unwrap());
        assert!(cpu.pixels().iter().all(|&pixel| pixel == 0xff00_ff00));
        assert!(!gpu.read_offscreen(count + 1, &mut cpu).unwrap());
        gpu.invalidate_offscreen(1);
        assert!(gpu.submit_offscreen_2d(count + 1, &cpu, &draw).unwrap());
        gpu.retain_offscreen(&mut |_| false);
        assert_eq!(
            gpu.resident.as_ref().unwrap().offscreen.attachment_bytes(),
            0
        );
        cpu.pixels_mut().fill(0xff00_0000);
    }
}

/// Run in a fresh process for each scale so driver allocations are independent.
#[test]
#[ignore = "release-mode resident memory measurement on the selected adapter"]
fn offscreen_pool_memory() {
    let Some((_serial, device, queue)) = crate::tests::test_device() else {
        return;
    };
    let scale = std::env::var("KILOX_VRAM_SCALE")
        .unwrap_or_else(|_| "16".into())
        .parse::<u32>()
        .unwrap();
    let mut gpu = WgpuRenderer3d::with_screen_scale(device.clone(), queue, scale).unwrap();
    let budget = std::env::var("KILOX_VRAM_MIB")
        .unwrap_or_else(|_| "256".into())
        .parse::<u64>()
        .unwrap();
    assert!(matches!(budget, 256 | 300 | 375));
    let published = if budget == 300 {
        gpu.enable_resident_screen_for_adapter(wgpu::DeviceType::DiscreteGpu)
            .unwrap()
    } else {
        gpu.enable_resident_screen().unwrap()
    };
    if budget == 375 {
        gpu.resident
            .as_mut()
            .unwrap()
            .offscreen
            .set_test_budget(budget * 1024 * 1024);
    }
    let cpu = Surface::new(240, 320, 0xff00_0000).unwrap();
    let clip = Rect {
        origin: Point { x: 0, y: 0 },
        width: 240,
        height: 320,
    };
    let draw = DrawCommand2d::Shape {
        shape: Shape2d::FillRect(Region {
            x: 0,
            y: 0,
            width: 240,
            height: 320,
        }),
        translation: clip.origin,
        clip,
        color: 0x8080_4020,
        stroke_dotted: false,
    };
    let sample = |gpu: &mut WgpuRenderer3d, phase: &str, count: u64| {
        gpu.publish(&cpu).unwrap();
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(15)),
            })
            .unwrap();
        let pool = gpu.resident.as_ref().unwrap().offscreen.attachment_bytes();
        let tracked = published.attachment_bytes().unwrap().unwrap();
        println!(
            "vram pid={} scale={scale} phase={phase} count={count} pool={pool} tracked={tracked}",
            std::process::id()
        );
        if std::env::var_os("KILOX_VRAM_STEP").is_some() {
            std::io::stdin().read_line(&mut String::new()).unwrap();
        }
    };
    assert!(gpu.submit_2d(&cpu, &draw).unwrap());
    if std::env::var_os("KILOX_VRAM_3D").is_some() {
        gpu.begin_3d(&cpu, clip, true).unwrap();
        gpu.clear(
            kilox_host::Clear3d {
                color: Some(0xff10_2030),
                depth: Some(1.0),
                ..Default::default()
            },
            Viewport3d::full(240, 320),
            None,
        )
        .unwrap();
        gpu.end_3d(target(cpu.dimensions())).unwrap();
    }
    sample(&mut gpu, "screen", 0);
    let mut count = 0;
    loop {
        let owner = count + 1;
        if !gpu.submit_offscreen_2d(owner, &cpu, &draw).unwrap() {
            sample(&mut gpu, "declined", count);
            break;
        }
        count = owner;
        assert!(gpu
            .blit_offscreen_to_screen(
                &cpu,
                owner,
                clip,
                ImageTransform2d::Identity,
                clip.origin,
                clip
            )
            .unwrap());
        sample(&mut gpu, "accepted", count);
    }
    assert!(count > 0);
    let per_image = 240 * 320 * u64::from(scale).pow(2) * 4;
    assert_eq!(count, (budget * 1024 * 1024 / per_image).min(16));
    let warning = published.take_offscreen_warning().unwrap();
    let reason = if count == 16 {
        "16 images".to_owned()
    } else {
        format!("{budget} MiB")
    };
    assert!(warning.contains(&reason), "{warning}");
    println!("{warning}");
    gpu.invalidate_offscreen(count);
    sample(&mut gpu, "released", count - 1);
    assert!(gpu.submit_offscreen_2d(count + 1, &cpu, &draw).unwrap());
    sample(&mut gpu, "reused", count);
    gpu.retain_offscreen(&mut |_| false);
    sample(&mut gpu, "cleared", 0);
}
