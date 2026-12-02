// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fmt,
    sync::{mpsc, Arc},
};

use kilox::surface::Surface;
use kilox_wgpu::{
    create_instance_with, request_device, supports_format, wgpu, Effect, PresentationError,
    Presenter, PublishedScreen, Sampling, Viewport, WgpuRenderer3d,
};
use winit::{dpi::PhysicalSize, event_loop::ActiveEventLoop, window::Window};

#[derive(Debug)]
pub(crate) enum SurfaceError {
    Create(wgpu::CreateSurfaceError),
    Configure(&'static str),
    Validation(wgpu::Error),
    Acquire,
    DeviceLost(String),
    Renderer3d(String),
    Presentation(PresentationError),
}

impl fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Create(err) => write!(f, "could not create the GPU window surface: {err}"),
            Self::Configure(reason) => {
                write!(f, "could not configure the GPU window surface: {reason}")
            }
            Self::Validation(err) => write!(f, "GPU window surface error: {err}"),
            Self::Acquire => f.write_str("GPU window surface rejected frame acquisition"),
            Self::DeviceLost(reason) => write!(f, "GPU presentation device lost: {reason}"),
            Self::Presentation(err) => err.fmt(f),
            Self::Renderer3d(err) => f.write_str(err),
        }
    }
}

impl From<PresentationError> for SurfaceError {
    fn from(err: PresentationError) -> Self {
        Self::Presentation(err)
    }
}

#[derive(Clone, Copy)]
pub(super) struct FrameOptions {
    pub logical: (u32, u32),
    pub sampling: Sampling,
    pub effect: Effect,
}

pub(super) struct WindowSurface {
    surface: Option<wgpu::Surface<'static>>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    device_lost: mpsc::Receiver<String>,
    options: FrameOptions,
    presenter: Option<(wgpu::TextureFormat, Presenter)>,
    viewport: Option<Viewport>,
    resident: Option<PublishedScreen>,
}

impl WindowSurface {
    pub fn new_with_renderer(
        event_loop: &ActiveEventLoop,
        window: &Arc<Window>,
        options: FrameOptions,
        scale: Option<u32>,
    ) -> Result<(Self, Option<WgpuRenderer3d>), SurfaceError> {
        let descriptor = wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(
            event_loop.owned_display_handle(),
        ));
        let instance = create_instance_with(descriptor)?;
        let surface = instance
            .create_surface(Arc::clone(window))
            .map_err(SurfaceError::Create)?;
        let (adapter, device, queue) =
            pollster::block_on(request_device(&instance, Some(&surface)))?;
        let (lost_sender, device_lost) = mpsc::channel();
        let on_lost = move |reason, message| {
            let _ = lost_sender.send(format!("{reason:?}: {message}"));
        };
        let mut resident = None;
        let renderer = if let Some(scale) = scale {
            let mut renderer = WgpuRenderer3d::with_screen_scale_and_device_lost_handler(
                device.clone(),
                queue.clone(),
                scale,
                on_lost,
            )
            .map_err(|err| {
                SurfaceError::Renderer3d(format!("GPU 3D initialization failed: {err}"))
            })?;
            crate::gpu_3d::check_scale(&renderer, options.logical, scale)
                .map_err(SurfaceError::Renderer3d)?;
            resident = Some(renderer.enable_resident_screen().map_err(|err| {
                SurfaceError::Renderer3d(format!("GPU screen initialization failed: {err}"))
            })?);
            Some(renderer)
        } else {
            device.set_device_lost_callback(on_lost);
            None
        };
        let info = adapter.get_info();
        eprintln!(
            "GPU presentation adapter: {} ({:?})",
            info.name, info.backend
        );
        let mut result = Self {
            surface: Some(surface),
            instance,
            adapter,
            device,
            queue,
            device_lost,
            options,
            presenter: None,
            viewport: None,
            resident,
        };
        result.resize(window.inner_size())?;
        Ok((result, renderer))
    }

    pub fn viewport(&self) -> Option<Viewport> {
        self.viewport
    }

    pub fn suspend(&mut self) {
        self.surface = None;
        self.viewport = None;
    }

    pub fn recreate(&mut self, window: &Arc<Window>) -> Result<(), SurfaceError> {
        self.suspend();
        self.surface = Some(
            self.instance
                .create_surface(Arc::clone(window))
                .map_err(SurfaceError::Create)?,
        );
        self.resize(window.inner_size())
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) -> Result<(), SurfaceError> {
        self.viewport = None;
        let Some(surface) = &self.surface else {
            return Ok(());
        };
        let Some(viewport) = Viewport::fit(self.options.logical, (size.width, size.height)) else {
            return Ok(());
        };
        if size.width.max(size.height) > self.device.limits().max_texture_dimension_2d {
            return Err(SurfaceError::Configure(
                "window size exceeds the GPU texture limit",
            ));
        }
        let caps = surface.get_capabilities(&self.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .filter(|&format| supports_format(format))
            .find(wgpu::TextureFormat::is_srgb)
            .or_else(|| {
                caps.formats
                    .iter()
                    .copied()
                    .find(|&format| supports_format(format))
            })
            .ok_or(SurfaceError::Configure(
                "adapter provides no compatible window format",
            ))?;
        let alpha_mode = caps
            .alpha_modes
            .iter()
            .copied()
            .find(|&mode| mode == wgpu::CompositeAlphaMode::Opaque)
            .or_else(|| caps.alpha_modes.first().copied())
            .ok_or(SurfaceError::Configure(
                "adapter provides no window alpha mode",
            ))?;
        if !caps.usages.contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            || !caps.present_modes.contains(&wgpu::PresentMode::Fifo)
        {
            return Err(SurfaceError::Configure(
                "adapter provides no FIFO render target",
            ));
        }
        if self
            .presenter
            .as_ref()
            .is_none_or(|(current, _)| *current != format)
        {
            self.presenter = Some((
                format,
                pollster::block_on(Presenter::new(
                    &self.device,
                    &self.queue,
                    self.options.logical,
                    format,
                    self.options.sampling,
                    self.options.effect,
                ))?,
            ));
        }
        self.checked(|| {
            surface.configure(
                &self.device,
                &wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format,
                    width: size.width,
                    height: size.height,
                    present_mode: wgpu::PresentMode::Fifo,
                    desired_maximum_frame_latency: 2,
                    alpha_mode,
                    view_formats: vec![],
                },
            )
        })?;
        self.viewport = Some(viewport);
        Ok(())
    }

    pub fn draw(
        &mut self,
        window: &Arc<Window>,
        logical: Option<&Surface>,
    ) -> Result<(), SurfaceError> {
        if let Ok(reason) = self.device_lost.try_recv() {
            return Err(SurfaceError::DeviceLost(reason));
        }
        let (Some(surface), Some(viewport)) = (&self.surface, self.viewport) else {
            return Ok(());
        };
        let resident = self
            .resident
            .as_ref()
            .map(PublishedScreen::texture)
            .transpose()
            .map_err(|err| {
                SurfaceError::Renderer3d(format!("GPU screen publication failed: {err}"))
            })?
            .flatten();
        if resident.is_none() && logical.is_none() {
            return Ok(());
        }
        let (texture, reconfigure) = match self.checked(|| surface.get_current_texture())? {
            wgpu::CurrentSurfaceTexture::Success(texture) => (texture, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(())
            }
            wgpu::CurrentSurfaceTexture::Outdated => return self.resize(window.inner_size()),
            wgpu::CurrentSurfaceTexture::Lost => return self.recreate(window),
            wgpu::CurrentSurfaceTexture::Validation => return Err(SurfaceError::Acquire),
        };
        let view = self.checked(|| {
            texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default())
        })?;
        let Some((_, presenter)) = &mut self.presenter else {
            return Err(SurfaceError::Configure(
                "window has no presentation pipeline",
            ));
        };
        if let Some(frame) = &resident {
            pollster::block_on(presenter.render_texture(frame, &view, viewport))?;
        } else if let Some(frame) = logical {
            pollster::block_on(presenter.render(frame, &view, viewport))?;
        }
        drop(view);
        window.pre_present_notify();
        self.checked(|| texture.present())?;
        if reconfigure {
            self.resize(window.inner_size())?;
        }
        Ok(())
    }

    fn checked<T>(&self, operation: impl FnOnce() -> T) -> Result<T, SurfaceError> {
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let internal = self.device.push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let result = operation();
        let validation = validation.pop();
        let internal = internal.pop();
        let memory = memory.pop();
        pollster::block_on(async {
            let errors = [validation.await, internal.await, memory.await];
            match errors.into_iter().flatten().next() {
                Some(err) => Err(SurfaceError::Validation(err)),
                None => Ok(result),
            }
        })
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use winit::{
        application::ApplicationHandler, event::WindowEvent, event_loop::EventLoop,
        platform::windows::EventLoopBuilderExtWindows, window::WindowId,
    };

    #[test]
    #[ignore = "requires an interactive Windows desktop and a GPU or software adapter"]
    fn native_window_resizes_and_recreates_surface() {
        #[derive(Default)]
        struct Lifecycle {
            finished: bool,
        }

        impl ApplicationHandler for Lifecycle {
            fn resumed(&mut self, event_loop: &ActiveEventLoop) {
                let window = Arc::new(
                    event_loop
                        .create_window(
                            Window::default_attributes()
                                .with_title("Kilox GPU presentation test")
                                .with_inner_size(PhysicalSize::new(480, 320)),
                        )
                        .unwrap(),
                );
                let initial = window.inner_size();
                let logical = (240, 320);
                let (mut surface, renderer) = WindowSurface::new_with_renderer(
                    event_loop,
                    &window,
                    FrameOptions {
                        logical,
                        sampling: Sampling::Nearest,
                        effect: Effect::Crt,
                    },
                    Some(2),
                )
                .unwrap();
                use kilox::host::{Clear3d, Point, Rect, RenderTarget3d, Renderer3d, Viewport3d};
                let mut renderer = renderer.unwrap();
                let screen = RenderTarget3d::Screen {
                    width: logical.0,
                    height: logical.1,
                };
                let clip = Rect {
                    origin: Point { x: 0, y: 0 },
                    width: logical.0,
                    height: logical.1,
                };
                renderer.begin_target(screen, clip, false, None).unwrap();
                renderer
                    .clear(
                        Clear3d {
                            color: Some(0xff3a7b42),
                            ..Default::default()
                        },
                        Viewport3d::full(logical.0, logical.1),
                        None,
                    )
                    .unwrap();
                renderer.end_target(screen, None).unwrap();
                let color = renderer.screen_color_attachment().unwrap();
                assert_eq!((color.width(), color.height()), (480, 640));
                let viewport = surface.viewport().unwrap();
                let swapchain = surface.surface.as_ref().unwrap();
                let texture = match swapchain.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(texture)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
                    error => panic!("could not acquire test window frame: {error:?}"),
                };
                let view = texture.texture.create_view(&Default::default());
                let (_, presenter) = surface.presenter.as_mut().unwrap();
                pollster::block_on(presenter.render_texture(color, &view, viewport)).unwrap();
                drop(view);
                window.pre_present_notify();
                texture.present();
                assert_eq!(renderer.transfer_stats().color_readbacks, 0);
                let frame = Surface::new(logical.0, logical.1, 0xff3a7b42).unwrap();
                surface.draw(&window, Some(&frame)).unwrap();
                surface.resize(PhysicalSize::new(0, 0)).unwrap();
                assert!(surface.viewport().is_none());
                let _ = window.request_inner_size(PhysicalSize::new(600, 400));
                let size = window.inner_size();
                assert_ne!(size, initial);
                let expected = Viewport::fit(logical, (size.width, size.height));
                surface.resize(size).unwrap();
                assert_eq!(surface.viewport(), expected);
                surface.draw(&window, Some(&frame)).unwrap();
                surface.suspend();
                assert!(surface.surface.is_none());
                surface.recreate(&window).unwrap();
                assert_eq!(surface.viewport(), expected);
                surface.draw(&window, Some(&frame)).unwrap();
                self.finished = true;
                event_loop.exit();
            }

            fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
        }

        let event_loop = EventLoop::builder().with_any_thread(true).build().unwrap();
        let mut lifecycle = Lifecycle::default();
        event_loop.run_app(&mut lifecycle).unwrap();
        assert!(lifecycle.finished);
    }
}
