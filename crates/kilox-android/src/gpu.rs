// SPDX-License-Identifier: GPL-3.0-only

use std::{ffi::c_void, ptr::NonNull, sync::mpsc, time::Duration};

use jni::{objects::JObject, sys, Env};
use kilox_host::Surface;
use kilox_wgpu::{
    create_instance_with, request_device, supports_format, wgpu, Effect, Presenter,
    PublishedScreen, Sampling, Viewport, WgpuRenderer3d,
};
use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, RawDisplayHandle, RawWindowHandle,
};

type Result<T> = std::result::Result<T, String>;

// SAFETY: Signatures match android/native_window_jni.h and android/native_window.h.
#[allow(unsafe_code)]
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_fromSurface(env: *mut sys::JNIEnv, surface: sys::jobject) -> *mut c_void;
    fn ANativeWindow_release(window: *mut c_void);
}

struct NativeWindow(NonNull<c_void>);

impl NativeWindow {
    #[allow(unsafe_code)]
    fn acquire(env: &Env<'_>, surface: &JObject<'_>) -> Result<Self> {
        if surface.is_null() {
            return Err("Android Surface is null".into());
        }
        // SAFETY: JNI supplies an android.view.Surface local reference and
        // the current owner's JNIEnv. The NDK returns an independently owned reference.
        let window = unsafe { ANativeWindow_fromSurface(env.get_raw(), surface.as_raw()) };
        NonNull::new(window)
            .map(Self)
            .ok_or_else(|| "ANativeWindow_fromSurface returned null".into())
    }

    #[allow(unsafe_code)]
    fn surface(&self, instance: &wgpu::Instance) -> Result<wgpu::Surface<'static>> {
        // SAFETY: Only WindowSurface calls this. It keeps this reference after
        // the surface field and drops any old surface before replacing it.
        unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(RawDisplayHandle::Android(AndroidDisplayHandle::new())),
                raw_window_handle: RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(self.0)),
            })
        }
        .map_err(|error| format!("create Android Vulkan surface: {error}"))
    }
}

impl Drop for NativeWindow {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: This is the one release of the reference acquired by fromSurface.
        unsafe { ANativeWindow_release(self.0.as_ptr()) };
    }
}

struct WindowSurface {
    // Fields drop in order. wgpu must finish with the raw handle before release.
    surface: Option<wgpu::Surface<'static>>,
    native: NativeWindow,
}

impl WindowSurface {
    fn new(instance: &wgpu::Instance, native: NativeWindow) -> Result<Self> {
        let surface = Some(native.surface(instance)?);
        Ok(Self { surface, native })
    }

    fn recreate(&mut self, instance: &wgpu::Instance) -> Result<()> {
        self.surface = None;
        self.surface = Some(self.native.surface(instance)?);
        Ok(())
    }
}

pub(super) struct AndroidGpu {
    window: Option<WindowSurface>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    lost: mpsc::Receiver<String>,
    logical: (u32, u32),
    extent: (u32, u32),
    viewport: Option<Viewport>,
    presenter: Option<(wgpu::TextureFormat, Presenter)>,
    published: PublishedScreen,
    scale: u32,
}

impl AndroidGpu {
    pub(super) fn new(
        env: &Env<'_>,
        surface: &JObject<'_>,
        logical: (u32, u32),
        extent: (u32, u32),
        scale: u32,
    ) -> Result<(Self, WgpuRenderer3d)> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::VULKAN;
        let instance = create_instance_with(descriptor).map_err(|error| error.to_string())?;
        let window = WindowSurface::new(&instance, NativeWindow::acquire(env, surface)?)?;
        let (adapter, device, queue) =
            pollster::block_on(request_device(&instance, window.surface.as_ref()))
                .map_err(|error| error.to_string())?;
        let (sender, lost) = mpsc::channel();
        let mut renderer = WgpuRenderer3d::with_screen_scale_and_device_lost_handler(
            device.clone(),
            queue.clone(),
            scale,
            move |reason, message| {
                let _ = sender.send(format!("{reason:?}: {message}"));
            },
        )
        .map_err(|error| format!("create 3D pipelines: {error}"))?;
        let max = renderer
            .max_screen_scale(logical, true)
            .map_err(|error| error.to_string())?;
        if scale > max {
            return Err(format!(
                "requested scale {scale} exceeds device limit {max}"
            ));
        }
        renderer.prefer_cpu_immediate_images();
        let published = renderer
            .enable_resident_screen()
            .map_err(|error| format!("create resident compositor: {error}"))?;
        let mut gpu = Self {
            window: Some(window),
            instance,
            adapter,
            device,
            queue,
            lost,
            logical,
            extent,
            viewport: None,
            presenter: None,
            published,
            scale,
        };
        gpu.configure(extent)?;
        Ok((gpu, renderer))
    }

    pub(super) fn info(&self) -> String {
        let info = self.adapter.get_info();
        format!(
            "GPU ready: {:?} {} vendor=0x{:04x} driver={:?} driverInfo={:?} scale={} WGSL=validated",
            info.backend, info.name, info.vendor, info.driver, info.driver_info, self.scale
        )
    }

    pub(super) fn take_offscreen_warning(&self) -> Option<String> {
        self.published.take_offscreen_warning()
    }

    pub(super) fn stats(&self) -> Result<String> {
        let texture = self
            .published
            .texture()
            .map_err(|error| error.to_string())?;
        let stats = self
            .published
            .transfer_stats()
            .map_err(|error| error.to_string())?;
        let bytes = self
            .published
            .attachment_bytes()
            .map_err(|error| error.to_string())?;
        let (width, height) = texture.map_or((0, 0), |frame| (frame.width(), frame.height()));
        Ok(format!(
            "raster={width}x{height} attachmentBytes={} colorReadbacks={} draws={}",
            bytes.unwrap_or(0),
            stats.map_or(0, |stats| stats.color_readbacks),
            stats.map_or(0, |stats| stats.draw_submissions)
        ))
    }

    pub(super) fn check_device(&self) -> Result<()> {
        if let Ok(reason) = self.lost.try_recv() {
            return Err(format!("device lost ({reason})"));
        }
        Ok(())
    }

    pub(super) fn detach(&mut self) {
        self.viewport = None;
        self.window = None;
    }

    pub(super) fn attach(
        &mut self,
        env: &Env<'_>,
        surface: &JObject<'_>,
        extent: (u32, u32),
    ) -> Result<()> {
        self.check_device()?;
        if self.window.is_none() {
            self.window = Some(WindowSurface::new(
                &self.instance,
                NativeWindow::acquire(env, surface)?,
            )?);
        }
        self.configure(extent)
    }

    fn configure(&mut self, extent: (u32, u32)) -> Result<()> {
        self.extent = extent;
        self.viewport = None;
        let Some(surface) = self
            .window
            .as_ref()
            .and_then(|window| window.surface.as_ref())
        else {
            return Ok(());
        };
        let Some(viewport) = Viewport::fit(self.logical, extent) else {
            return Ok(());
        };
        if extent.0.max(extent.1) > self.device.limits().max_texture_dimension_2d {
            return Err("Android surface extent exceeds device limit".into());
        }
        let caps = surface.get_capabilities(&self.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .filter(|&format| supports_format(format))
            .max_by_key(wgpu::TextureFormat::is_srgb)
            .ok_or_else(|| "Android surface has no compatible RGB format".to_owned())?;
        let alpha = caps
            .alpha_modes
            .iter()
            .copied()
            .max_by_key(|&mode| mode == wgpu::CompositeAlphaMode::Opaque)
            .ok_or_else(|| "Android surface has no compositing alpha mode".to_owned())?;
        if !caps.present_modes.contains(&wgpu::PresentMode::Fifo)
            || !caps.usages.contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        {
            return Err("Android surface does not support FIFO rendering".into());
        }
        if self
            .presenter
            .as_ref()
            .is_none_or(|(current, _)| *current != format)
        {
            let presenter = pollster::block_on(Presenter::new(
                &self.device,
                &self.queue,
                self.logical,
                format,
                Sampling::Nearest,
                Effect::None,
            ))
            .map_err(|error| error.to_string())?;
            self.presenter = Some((format, presenter));
        }
        self.checked(|| {
            surface.configure(
                &self.device,
                &wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format,
                    width: extent.0,
                    height: extent.1,
                    present_mode: wgpu::PresentMode::Fifo,
                    desired_maximum_frame_latency: 2,
                    alpha_mode: alpha,
                    view_formats: vec![],
                },
            )
        })
        .map_err(|error| format!("configure Android surface: {error}"))?;
        self.viewport = Some(viewport);
        Ok(())
    }

    pub(super) fn draw(&mut self, logical: Option<&Surface>) -> Result<bool> {
        self.check_device()?;
        let (Some(surface), Some(viewport)) = (
            self.window
                .as_ref()
                .and_then(|window| window.surface.as_ref()),
            self.viewport,
        ) else {
            return Ok(false);
        };
        let source = self
            .published
            .texture()
            .map_err(|error| error.to_string())?;
        if source.is_none() && logical.is_none() {
            return Ok(false);
        }
        use wgpu::CurrentSurfaceTexture as Frame;
        let (frame, reconfigure) = match self.checked(|| surface.get_current_texture())? {
            Frame::Success(frame) => (frame, false),
            Frame::Suboptimal(frame) => (frame, true),
            Frame::Timeout | Frame::Occluded => return Ok(false),
            Frame::Outdated => {
                self.configure(self.extent)?;
                return Ok(false);
            }
            Frame::Lost => {
                self.check_device()?;
                if let Some(window) = &mut self.window {
                    window.recreate(&self.instance)?;
                    self.configure(self.extent)?;
                }
                return Ok(false);
            }
            Frame::Validation => {
                return Err("acquiring the Android surface failed validation".into())
            }
        };
        let view = self.checked(|| frame.texture.create_view(&Default::default()))?;
        let (_, presenter) = self
            .presenter
            .as_mut()
            .ok_or_else(|| "missing Android presentation pipeline".to_owned())?;
        let rendered = if let Some(source) = &source {
            pollster::block_on(presenter.render_texture(source, &view, viewport))
        } else if let Some(logical) = logical {
            pollster::block_on(presenter.render(logical, &view, viewport))
        } else {
            return Ok(false);
        };
        rendered.map_err(|error| error.to_string())?;
        drop(view);
        self.checked(|| frame.present())?;
        if reconfigure {
            self.configure(self.extent)?;
        }
        self.check_device()?;
        Ok(true)
    }

    pub(super) fn destroy_device_for_test(&self) -> Result<()> {
        self.device.destroy();
        // Explicit destruction reports loss after submitted work has retired.
        // Drive that callback before the test tries another surface acquire.
        let polled = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(2)),
        });
        self.check_device()?;
        polled.map_err(|error| format!("device destroy did not deliver loss: {error}"))?;
        Err("device destroy did not deliver a loss callback".into())
    }

    fn checked<T>(&self, operation: impl FnOnce() -> T) -> Result<T> {
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let internal = self.device.push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let output = operation();
        let validation = validation.pop();
        let internal = internal.pop();
        let memory = memory.pop();
        let errors = pollster::block_on(async { [validation.await, internal.await, memory.await] });
        self.check_device()?;
        match errors.into_iter().flatten().next() {
            Some(error) => Err(error.to_string()),
            None => Ok(output),
        }
    }
}
