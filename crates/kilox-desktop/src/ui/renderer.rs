// SPDX-License-Identifier: GPL-3.0-only
//! Safe `winit` + `wgpu` + `egui-wgpu` host window shell for the Kilox desktop GUI,
//! supporting shared GPU device ownership with `kilox-wgpu` for zero-copy HD 2D/3D presentation.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_wgpu::{Renderer as EguiRenderer, RendererOptions, ScreenDescriptor};
use egui_winit::State as EguiWinitState;
use kilox_wgpu::{create_instance_with, request_device, wgpu, PublishedScreen};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// Shared GPU handles handed to the GUI controller so `WgpuRenderer3d` and
/// `egui-wgpu` share one surface-compatible device and queue.
#[derive(Clone)]
pub(super) struct GpuHostContext {
    pub window: Arc<Window>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_name: String,
    pub device_type: wgpu::DeviceType,
    pub adapter_backend: String,
}

/// Callbacks implemented by the GUI state controller (`ui/mod.rs`).
pub(super) trait GuiController {
    fn release_inputs(&mut self);
    fn title(&self) -> String;
    fn on_gpu_ready(&mut self, gpu: GpuHostContext);
    fn tick(&mut self, now: Instant);
    fn resident_screen_source(&self) -> Option<(&PublishedScreen, bool, u32)>;
    fn set_resident_texture(&mut self, tex: Option<(egui::TextureId, (u32, u32))>);
    fn render_ui(&mut self, ui: &mut egui::Ui);
    fn handles_game_key(&self, code: KeyCode) -> bool;
    fn on_key_event(&mut self, code: KeyCode, pressed: bool, repeat: bool);
    fn on_dropped_file(&mut self, path: PathBuf);
    fn wants_continuous_repaint(&self) -> bool;
    fn target_frame_interval(&self) -> Duration;
}

struct RegisteredResidentTexture {
    texture: wgpu::Texture,
    filter: wgpu::FilterMode,
    mip_level: u32,
    id: egui::TextureId,
}

struct GpuSurfaceState {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_name: String,
    device_type: wgpu::DeviceType,
    adapter_backend: String,
    config: wgpu::SurfaceConfiguration,
    egui_renderer: EguiRenderer,
    egui_winit: EguiWinitState,
    egui_ctx: egui::Context,
    window: Arc<Window>,
    resident_tex: Option<RegisteredResidentTexture>,
    repaint_at: Option<Instant>,
}

impl GpuSurfaceState {
    fn new(event_loop: &ActiveEventLoop, title: &str) -> Result<Self, String> {
        let attrs = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(1120.0, 760.0))
            .with_min_inner_size(LogicalSize::new(680.0, 520.0));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|err| format!("failed to create GUI window: {err}"))?,
        );

        let descriptor = wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(
            event_loop.owned_display_handle(),
        ));
        let instance = create_instance_with(descriptor)
            .map_err(|err| format!("failed to initialize GPU instance: {err}"))?;
        let surface = instance
            .create_surface(Arc::clone(&window))
            .map_err(|err| format!("failed to create GPU surface: {err}"))?;

        let (adapter, device, queue) =
            match pollster::block_on(request_device(&instance, Some(&surface))) {
                Ok(gpu) => gpu,
                Err(_) => {
                    let adapter = pollster::block_on(instance.request_adapter(
                        &wgpu::RequestAdapterOptions {
                            power_preference: wgpu::PowerPreference::LowPower,
                            compatible_surface: Some(&surface),
                            force_fallback_adapter: true,
                        },
                    ))
                    .map_err(|err| format!("no compatible graphics adapter found: {err}"))?;
                    let (device, queue) = pollster::block_on(
                        adapter.request_device(&wgpu::DeviceDescriptor {
                            label: Some("kilox-gui-fallback-device"),
                            required_features: wgpu::Features::empty(),
                            required_limits: wgpu::Limits::downlevel_defaults()
                                .using_resolution(adapter.limits()),
                            ..Default::default()
                        }),
                    )
                    .map_err(|err| format!("failed to open fallback graphics device: {err}"))?;
                    (adapter, device, queue)
                }
            };

        let adapter_info = adapter.get_info();
        let adapter_name = adapter_info.name;
        let adapter_backend = format!("{:?}", adapter_info.backend);

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| "graphics surface reports no supported texture formats".to_owned())?;

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes
                .first()
                .copied()
                .unwrap_or(wgpu::PresentMode::Fifo)
        };
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Opaque);

        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode,
            view_formats: Vec::new(),
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        let egui_ctx = egui::Context::default();
        configure_theme(&egui_ctx);

        let max_texture_side = usize::try_from(device.limits().max_texture_dimension_2d).ok();
        let egui_winit = EguiWinitState::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            max_texture_side,
        );
        let egui_renderer = EguiRenderer::new(&device, format, RendererOptions::default());

        Ok(Self {
            surface,
            device,
            queue,
            adapter_name,
            device_type: adapter_info.device_type,
            adapter_backend,
            config,
            egui_renderer,
            egui_winit,
            egui_ctx,
            window,
            resident_tex: None,
            repaint_at: None,
        })
    }

    fn host_context(&self) -> GpuHostContext {
        GpuHostContext {
            window: self.window.clone(),
            device: self.device.clone(),
            queue: self.queue.clone(),
            adapter_name: self.adapter_name.clone(),
            device_type: self.device_type,
            adapter_backend: self.adapter_backend.clone(),
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
    }

    fn sync_resident_texture<C: GuiController>(&mut self, controller: &mut C) {
        let published =
            controller
                .resident_screen_source()
                .and_then(|(src, nearest, viewport_h_px)| {
                    src.texture()
                        .ok()
                        .flatten()
                        .map(|tex| (tex, nearest, viewport_h_px))
                });

        let Some((texture, nearest, viewport_h_px)) = published else {
            if let Some(old) = self.resident_tex.take() {
                self.egui_renderer.free_texture(&old.id);
            }
            controller.set_resident_texture(None);
            return;
        };

        let dims = (texture.width(), texture.height());
        let mip_count = texture.mip_level_count().max(1);
        // Pick the finest pre-averaged mip level within 2x of the actual game
        // viewport's physical height (falling back to the window height on the
        // first frame before layout runs) so high-scale HD renders (e.g. 16x =
        // 3840x5120) get crisp SSAA downsampling inside egui's single-mip view.
        let target_h = if viewport_h_px > 0 {
            viewport_h_px
        } else {
            self.config.height.max(1)
        };
        let mut mip_level = 0u32;
        while mip_level + 1 < mip_count && (dims.1 >> (mip_level + 1)) >= target_h {
            mip_level += 1;
        }
        // When downscaling an HD mipmapped texture (mip_count > 1), linear sampling
        // on the chosen box-averaged mip produces crisp SSAA text while preserving
        // integer-aligned pixel-art edges.
        let downscaling_hd = mip_count > 1 && dims.1 > target_h;
        let filter = if nearest && !downscaling_hd {
            wgpu::FilterMode::Nearest
        } else {
            wgpu::FilterMode::Linear
        };

        if let Some(existing) = &mut self.resident_tex {
            if existing.texture == texture
                && existing.filter == filter
                && existing.mip_level == mip_level
            {
                controller.set_resident_texture(Some((existing.id, dims)));
                return;
            }
            // egui's shader expects non-sRGB-aware gamma-encoded Rgba8Unorm textures.
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(wgpu::TextureFormat::Rgba8Unorm),
                usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
                base_mip_level: mip_level,
                mip_level_count: Some(1),
                ..Default::default()
            });
            self.egui_renderer.update_egui_texture_from_wgpu_texture(
                &self.device,
                &view,
                filter,
                existing.id,
            );
            existing.texture = texture;
            existing.filter = filter;
            existing.mip_level = mip_level;
            controller.set_resident_texture(Some((existing.id, dims)));
            return;
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(wgpu::TextureFormat::Rgba8Unorm),
            usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
            base_mip_level: mip_level,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let id = self
            .egui_renderer
            .register_native_texture(&self.device, &view, filter);
        self.resident_tex = Some(RegisteredResidentTexture {
            texture,
            filter,
            mip_level,
            id,
        });
        controller.set_resident_texture(Some((id, dims)));
    }

    fn render<C: GuiController>(&mut self, controller: &mut C) {
        if self.config.width == 0 || self.config.height == 0 {
            return;
        }

        self.sync_resident_texture(controller);

        let raw_input = self.egui_winit.take_egui_input(&self.window);
        let full_output = self.egui_ctx.run_ui(raw_input, |ui| {
            controller.render_ui(ui);
        });
        if blocks_game_keys(&self.egui_ctx) {
            controller.release_inputs();
        }
        // Scroll inertia and background tasks can request delayed repaints
        // while paused. Duration::MAX means wait for a real window event.
        self.repaint_at = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .filter(|out| out.repaint_delay != Duration::MAX)
            .and_then(|out| Instant::now().checked_add(out.repaint_delay));
        self.egui_winit
            .handle_platform_output(&self.window, full_output.platform_output);

        let screen_descriptor = ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };
        let tris = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        for (id, delta) in &full_output.textures_delta.set {
            self.egui_renderer
                .update_texture(&self.device, &self.queue, *id, delta);
        }

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return,
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kilox-gui-encoder"),
            });

        let extra_cmds = self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &tris,
            &screen_descriptor,
        );

        {
            let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("kilox-gui-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.08,
                            g: 0.09,
                            b: 0.11,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            let mut render_pass = render_pass.forget_lifetime();
            self.egui_renderer
                .render(&mut render_pass, &tris, &screen_descriptor);
        }

        self.queue.submit(
            extra_cmds
                .into_iter()
                .chain(std::iter::once(encoder.finish())),
        );
        frame.present();

        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }
    }
}

fn configure_theme(ctx: &egui::Context) {
    configure_fonts(ctx);
    super::theme::apply(ctx);
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::empty();
    if let Some((sans, mono)) = kilox_wgpu::embedded_ui_fonts() {
        fonts.font_data.insert(
            "fira_sans".to_owned(),
            Arc::new(egui::FontData::from_static(sans)),
        );
        fonts.font_data.insert(
            "fira_mono".to_owned(),
            Arc::new(egui::FontData::from_static(mono)),
        );
        fonts.families.insert(
            egui::FontFamily::Proportional,
            vec!["fira_sans".to_owned(), "fira_mono".to_owned()],
        );
        fonts.families.insert(
            egui::FontFamily::Monospace,
            vec!["fira_mono".to_owned(), "fira_sans".to_owned()],
        );
    }
    ctx.set_fonts(fonts);
}

// egui-winit also sets repaint on RedrawRequested. That request is being
// serviced now. Scheduling it again would keep even an empty Library busy.
fn requests_redraw(event: &WindowEvent, repaint: bool) -> bool {
    repaint && !matches!(event, WindowEvent::RedrawRequested)
}

fn blocks_game_keys(ctx: &egui::Context) -> bool {
    ctx.text_edit_focused()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
}

struct HostApp<C: GuiController> {
    controller: C,
    gpu: Option<GpuSurfaceState>,
    init_error: Option<String>,
    last_title: String,
    next_frame: Instant,
}

impl<C: GuiController> ApplicationHandler for HostApp<C> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let title = self.controller.title();
        match GpuSurfaceState::new(event_loop, &title) {
            Ok(gpu) => {
                self.controller.on_gpu_ready(gpu.host_context());
                self.last_title = self.controller.title();
                gpu.window.set_title(&self.last_title);
                gpu.window.request_redraw();
                self.gpu = Some(gpu);
            }
            Err(err) => {
                self.init_error = Some(err);
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };

        // Route mapped J2ME keys straight to the active MIDlet unless a text field
        // currently owns keyboard input, preventing toolbar buttons from stealing
        // Enter/Space/Arrow keys.
        if let WindowEvent::KeyboardInput {
            event:
                KeyEvent {
                    physical_key: PhysicalKey::Code(code),
                    state,
                    repeat,
                    ..
                },
            ..
        } = &event
        {
            if !blocks_game_keys(&gpu.egui_ctx) && self.controller.handles_game_key(*code) {
                let pressed = *state == ElementState::Pressed;
                self.controller.on_key_event(*code, pressed, *repeat);
                if !self.controller.wants_continuous_repaint() {
                    gpu.window.request_redraw();
                }
                return;
            }
        }

        let response = gpu.egui_winit.on_window_event(&gpu.window, &event);
        if requests_redraw(&event, response.repaint) && !self.controller.wants_continuous_repaint()
        {
            gpu.window.request_redraw();
        }

        match event {
            WindowEvent::Focused(false) => self.controller.release_inputs(),
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                gpu.resize(size);
                gpu.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                gpu.resize(gpu.window.inner_size());
                gpu.window.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                self.controller.on_dropped_file(path);
                gpu.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let frame_start = Instant::now();
                let interval = self.controller.target_frame_interval();
                self.next_frame = frame_start + interval;
                self.controller.tick(frame_start);
                let title = self.controller.title();
                if title != self.last_title {
                    gpu.window.set_title(&title);
                    self.last_title = title;
                }
                gpu.render(&mut self.controller);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(gpu) = self.gpu.as_ref() else {
            return;
        };
        let deadline = if self.controller.wants_continuous_repaint() {
            Some(self.next_frame)
        } else {
            gpu.repaint_at
        };
        match deadline {
            Some(at) if at > Instant::now() => {
                event_loop.set_control_flow(ControlFlow::WaitUntil(at))
            }
            _ => {
                if deadline.is_some() {
                    gpu.window.request_redraw();
                }
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }
}

pub(super) fn run_host_loop<C: GuiController>(controller: C) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|err| format!("GUI event loop failed: {err}"))?;
    let mut app = HostApp {
        controller,
        gpu: None,
        init_error: None,
        last_title: String::new(),
        next_frame: Instant::now(),
    };
    event_loop
        .run_app(&mut app)
        .map_err(|err| format!("GUI event loop exited with error: {err}"))?;
    if let Some(err) = app.init_error {
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configure_theme_loads_embedded_fira_fonts_for_proportional_and_monospace() {
        let ctx = egui::Context::default();
        configure_theme(&ctx);
        let mut proportional_w = 0.0f32;
        let mut monospace_w = 0.0f32;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let prop_galley = ui.painter().layout_no_wrap(
                "Kilox — MIDP 2.1 · 240x320".to_owned(),
                egui::FontId::proportional(14.0),
                egui::Color32::WHITE,
            );
            let mono_galley = ui.painter().layout_no_wrap(
                "0x00FF_1234 — 60 FPS".to_owned(),
                egui::FontId::monospace(13.0),
                egui::Color32::WHITE,
            );
            proportional_w = prop_galley.size().x;
            monospace_w = mono_galley.size().x;
        });
        assert!(
            proportional_w > 40.0,
            "expected proportional Fira layout width > 40, got {proportional_w}"
        );
        assert!(
            monospace_w > 40.0,
            "expected monospace Fira layout width > 40, got {monospace_w}"
        );
    }

    #[test]
    fn idle_redraw_does_not_schedule_itself_but_focus_changes_still_repaint() {
        assert!(!requests_redraw(&WindowEvent::RedrawRequested, true));
        assert!(requests_redraw(&WindowEvent::Focused(true), true));
        assert!(!requests_redraw(&WindowEvent::Focused(true), false));
    }

    #[test]
    fn game_shortcuts_are_blocked_while_settings_are_open() {
        let ctx = egui::Context::default();
        assert!(!blocks_game_keys(&ctx));
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::Modal::new("settings".into()).show(ui.ctx(), |ui| {
                    ui.label("Settings");
                });
            });
        }
        assert!(blocks_game_keys(&ctx));
        for _ in 0..3 {
            let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        }
        assert!(!blocks_game_keys(&ctx));
    }
}
