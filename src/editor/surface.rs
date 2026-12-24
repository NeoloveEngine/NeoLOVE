//! Window integration for the engine's existing Vulkan renderer. Software is
//! retained only when the game GPU backend cannot initialize or is requested.
use super::ui::{Fonts, Painter};
use super::{EditorFrameBuffer, blit_editor_frame, editor_surface_dimensions, save_screenshot};
use std::sync::Arc;
#[cfg(feature = "vulkan")]
use std::{cell::RefCell, rc::Rc};
use winit::{event_loop::EventLoopWindowTarget, window::Window};

#[cfg(feature = "vulkan")]
#[derive(Clone)]
struct EditorGpu {
    // Keep the device alive across window lifetimes. Each window still owns
    // its swapchain and render targets.
    instance: Result<Arc<vulkano::instance::Instance>, String>,
    queue: Rc<RefCell<Option<Arc<vulkano::device::Queue>>>>,
}

pub(super) struct EditorSurface {
    // Drop native surfaces before their owning window (softbuffer's safety contract).
    backend: Option<Backend>,
    window: Arc<Window>,
    #[cfg(feature = "vulkan")]
    gpu: EditorGpu,
    #[cfg(feature = "vulkan")]
    platform: crate::platform::SharedPlatformState,
    #[cfg(feature = "vulkan")]
    state: crate::renderer::SharedRenderState,
}
enum Backend {
    #[cfg(feature = "vulkan")]
    Game(Box<crate::gpu_renderer::VulkanPresenter>),
    Software {
        surface: softbuffer::Surface,
        _context: softbuffer::Context,
    },
}
#[cfg(feature = "vulkan")]
impl Drop for EditorSurface {
    fn drop(&mut self) {
        if let Some(Backend::Game(presenter)) = &mut self.backend
            && let Err(error) = presenter.finish_presenting()
        {
            eprintln!("editor renderer shutdown: {error}");
        }
    }
}

impl EditorSurface {
    pub fn new(event_loop: &EventLoopWindowTarget<()>, window: Arc<Window>) -> Self {
        #[cfg(not(feature = "vulkan"))]
        let _ = event_loop;
        #[cfg(feature = "vulkan")]
        let gpu = EditorGpu {
            instance: (|| {
                let library = crate::gpu_renderer::vulkan_library()?;
                vulkano::instance::Instance::new(
                    library,
                    vulkano::instance::InstanceCreateInfo {
                        flags: crate::gpu_renderer::VULKAN_INSTANCE_FLAGS,
                        enabled_extensions: vulkano::swapchain::Surface::required_extensions(
                            event_loop,
                        ),
                        max_api_version: Some(vulkano::Version::V1_1),
                        ..Default::default()
                    },
                )
                .map_err(|error| error.to_string())
            })(),
            queue: Rc::default(),
        };
        Self::with_window(
            window,
            #[cfg(feature = "vulkan")]
            gpu,
        )
    }

    pub fn auxiliary(&self, window: Arc<Window>) -> Self {
        Self::with_window(
            window,
            #[cfg(feature = "vulkan")]
            self.gpu.clone(),
        )
    }

    fn with_window(window: Arc<Window>, #[cfg(feature = "vulkan")] gpu: EditorGpu) -> Self {
        Self {
            #[cfg(feature = "vulkan")]
            gpu,
            window,
            backend: None,
            #[cfg(feature = "vulkan")]
            platform: crate::platform::new_shared_platform_state(),
            #[cfg(feature = "vulkan")]
            state: crate::renderer::new_shared_render_state(),
        }
    }
    fn initialize(&mut self) -> Result<bool, String> {
        if self.backend.is_none() {
            let requested =
                std::env::var("NEOLOVE_EDITOR_RENDERER").unwrap_or_else(|_| "auto".into());
            #[cfg(feature = "vulkan")]
            if requested != "software" {
                let queue = self.gpu.queue.borrow().clone();
                let result = self.gpu.instance.clone().and_then(|instance| {
                    crate::gpu_renderer::VulkanPresenter::from_instance_with_queue(
                        instance,
                        self.window.clone(),
                        false,
                        queue,
                    )
                });
                match result {
                    Ok((presenter, _)) => {
                        eprintln!("editor renderer: game Vulkan ({})", presenter.device_name());
                        self.gpu.queue.replace(Some(presenter.presentation_queue()));
                        self.backend = Some(Backend::Game(Box::new(presenter)));
                        return Ok(true);
                    }
                    Err(error) if requested == "vulkan" => {
                        return Err(format!("editor Vulkan initialization failed: {error}"));
                    }
                    Err(error) => eprintln!(
                        "editor renderer: software fallback; game Vulkan unavailable: {error}"
                    ),
                }
            }
            #[cfg(not(feature = "vulkan"))]
            if requested == "vulkan" {
                return Err("editor GPU rendering requires a build with --features vulkan".into());
            }
            let context = unsafe { softbuffer::Context::new(self.window.as_ref()) }
                .map_err(|error| error.to_string())?;
            let surface = unsafe { softbuffer::Surface::new(&context, self.window.as_ref()) }
                .map_err(|error| error.to_string())?;
            self.backend = Some(Backend::Software {
                surface,
                _context: context,
            });
            eprintln!("editor renderer: software");
        }
        #[cfg(feature = "vulkan")]
        if matches!(self.backend, Some(Backend::Game(_))) {
            return Ok(true);
        }
        Ok(false)
    }
    pub fn painter<'a>(
        &mut self,
        frame: &'a mut EditorFrameBuffer,
        width: u32,
        height: u32,
        fonts: Fonts,
    ) -> Result<Painter<'a>, String> {
        if self.initialize()? {
            let size = self.window.inner_size();
            let canvas = frame.canvas.get_or_insert_with(Default::default);
            canvas.begin([width, height], [size.width.max(1), size.height.max(1)]);
            Ok(Painter::recording(
                canvas,
                width as usize,
                height as usize,
                fonts,
            ))
        } else {
            Ok(Painter::new(
                frame.resize(width, height),
                width as usize,
                height as usize,
                fonts,
            ))
        }
    }
    pub fn present(
        &mut self,
        frame: &mut EditorFrameBuffer,
        screenshot: Option<&std::path::Path>,
    ) -> Result<(), String> {
        let (physical_w, physical_h, width, height) = editor_surface_dimensions(&self.window);
        match self
            .backend
            .as_mut()
            .ok_or("editor surface has no rendered frame")?
        {
            #[cfg(feature = "vulkan")]
            Backend::Game(presenter) => {
                let canvas = frame.canvas.as_mut().ok_or("missing GPU canvas")?;
                canvas.finish()?;
                if let Some(scene) = canvas.scenes.first() {
                    let aa = scene
                        .platform
                        .lock()
                        .map_err(|_| "scene platform lock poisoned")?
                        .antialiasing();
                    self.platform
                        .lock()
                        .map_err(|_| "editor platform lock poisoned")?
                        .set_antialiasing(aa);
                }
                presenter.prepare_surface(&self.platform, physical_w, physical_h)?;
                let scenes: Result<(), String> = canvas.scenes.iter().try_for_each(|scene| {
                    presenter.render_to_texture(
                        &scene.image,
                        &scene.platform,
                        &scene.state,
                        scene.physical,
                        scene.logical,
                    )
                });
                if scenes.is_err() {
                    canvas.forget_scene();
                }
                scenes?;
                self.platform
                    .lock()
                    .map_err(|_| "editor platform lock poisoned")?
                    .set_clear_color(crate::platform::Color::rgba(
                        canvas.clear[0],
                        canvas.clear[1],
                        canvas.clear[2],
                        canvas.clear[3],
                    ));
                self.state
                    .lock()
                    .map_err(|_| "editor render state lock poisoned")?
                    .queue_all(canvas.commands.drain(..));
                presenter.set_frame_capture_enabled(screenshot.is_some());
                presenter.render(
                    &self.platform,
                    &self.state,
                    physical_w,
                    physical_h,
                    width,
                    height,
                )?;
                if let Some(path) = screenshot {
                    let (w, h, pixels) = presenter
                        .captured_pixels()
                        .ok_or("GPU screenshot capture unavailable")?;
                    image::save_buffer(path, pixels, w, h, image::ColorType::Rgba8)
                        .map_err(|error| error.to_string())?;
                }
                Ok(())
            }
            Backend::Software { surface, .. } => {
                // A minimized window has no size and nothing to show.
                let (Some(physical_width), Some(physical_height)) = (
                    std::num::NonZeroU32::new(physical_w),
                    std::num::NonZeroU32::new(physical_h),
                ) else {
                    return Ok(());
                };
                surface
                    .resize(physical_width, physical_height)
                    .map_err(|error| error.to_string())?;
                let mut buffer = surface.buffer_mut().map_err(|error| error.to_string())?;
                blit_editor_frame(
                    &frame.pixels,
                    width,
                    height,
                    &mut buffer,
                    physical_w,
                    physical_h,
                );
                if let Some(path) = screenshot {
                    save_screenshot(&buffer, physical_w, physical_h, path);
                }
                buffer.present().map_err(|error| error.to_string())
            }
        }
    }
}

#[cfg(all(test, feature = "vulkan", target_os = "linux"))]
mod gpu_tests {
    use super::*;
    use crate::editor::ui::{self, Rect};
    use crate::scene::{Component, Scene, SceneKind};
    use winit::platform::run_return::EventLoopExtRunReturn;
    use winit::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopBuilder},
        window::WindowBuilder,
    };

    #[test]
    #[ignore = "requires a real Vulkan device and a graphical session"]
    fn game_gpu_renders_editor_shapes_text_and_scene_without_readback() {
        let mut builder = EventLoopBuilder::new();
        winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
        winit::platform::wayland::EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
        let mut event_loop = builder.build();
        let window = Arc::new(
            super::super::editor_window_builder()
                .with_title("NeoLOVE GPU verification")
                .with_decorations(false)
                .with_inner_size(winit::dpi::LogicalSize::new(640.0, 480.0))
                .build(&event_loop)
                .unwrap(),
        );
        let game_window = Arc::new(
            WindowBuilder::new()
                .with_title("NeoLOVE game render comparison")
                .with_decorations(false)
                .with_inner_size(winit::dpi::LogicalSize::new(240.0, 240.0))
                .build(&event_loop)
                .unwrap(),
        );
        let mut surface = EditorSurface::new(&event_loop, window.clone());
        let mut frame = EditorFrameBuffer::default();
        let fonts = ui::load_fonts().unwrap();
        let root = std::env::temp_dir().join(format!("neolove-gpu-preview-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut scene = Scene::new_for_kind(SceneKind::ThreeD);
        scene.background = [29, 43, 61, 255];
        let cube = scene.add_entity("Cube", 0.0, 0.0).id;
        scene
            .entity_mut(cube)
            .unwrap()
            .components
            .push(Component::core("MeshRenderer3D"));
        let mut runtime = crate::window::Runtime::new(root);
        runtime.start_editor_scene(&scene).unwrap();
        runtime.set_platform_window_state(240.0, 240.0);
        runtime.set_editor_camera(Some(crate::render3d::Camera3D::default()), None);
        let scene_platform = runtime.platform_state();
        let original_antialiasing =
            crate::platform::lock_platform_state(&scene_platform).antialiasing();
        let screenshot = std::path::PathBuf::from("/tmp/neolove-editor-gpu-verification.png");
        const WARMUP_FRAMES: usize = 24;
        let mut editor_frames = 0;
        let mut rendered = false;
        let mut game_pixels = None;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        event_loop.run_return(|event, _, flow| {
            assert!(
                std::time::Instant::now() < deadline,
                "GPU verification timed out waiting for window presentation"
            );
            *flow = ControlFlow::WaitUntil(deadline);
            match event {
                Event::WindowEvent {
                    event: WindowEvent::CloseRequested,
                    ..
                } => *flow = ControlFlow::Exit,
                Event::MainEventsCleared => {
                    if !rendered {
                        window.request_redraw();
                    } else {
                        game_window.request_redraw();
                    }
                }
                Event::RedrawRequested(id) if rendered && id == game_window.id() => {
                    runtime.update(0.0).unwrap();
                    let (mut presenter, _) = crate::gpu_renderer::VulkanPresenter::from_instance(
                        surface.gpu.instance.clone().unwrap(),
                        game_window.clone(),
                        false,
                    )
                    .unwrap();
                    presenter.set_frame_capture_enabled(true);
                    let size = game_window.inner_size();
                    presenter
                        .render(
                            &runtime.platform_state(),
                            &runtime.render_state(),
                            size.width,
                            size.height,
                            240,
                            240,
                        )
                        .unwrap();
                    let (w, h, pixels) = presenter.captured_pixels().unwrap();
                    game_pixels = Some((w, h, pixels.to_vec()));
                    *flow = ControlFlow::Exit;
                }
                Event::RedrawRequested(id) if !rendered && id == window.id() => {
                    // Exercise reuse of the offscreen output and shadow map
                    // while frames present without the screenshot's CPU wait.
                    let scene_size = if (8..16).contains(&editor_frames) {
                        200
                    } else {
                        240
                    };
                    let antialiasing = if (12..20).contains(&editor_frames) {
                        crate::platform::Antialiasing::Off
                    } else {
                        original_antialiasing
                    };
                    crate::platform::lock_platform_state(&scene_platform)
                        .set_antialiasing(antialiasing);
                    runtime.set_platform_window_state(scene_size as f32, scene_size as f32);
                    runtime.update(0.0).unwrap();
                    if editor_frames == 16
                        && let Some(Backend::Game(presenter)) = surface.backend.as_mut()
                    {
                        presenter.request_swapchain_recreate();
                    }
                    let (_, _, w, h) = editor_surface_dimensions(&window);
                    let mut painter = surface.painter(&mut frame, w, h, fonts.clone()).unwrap();
                    assert!(
                        painter.uses_game_renderer(),
                        "GPU verification must not pass through software fallback"
                    );
                    painter.clear([17, 25, 33, 255]);
                    painter.fill_rect(Rect::new(10.0, 10.0, 50.0, 30.0), [255, 0, 0, 255]);
                    painter.fill_rect(Rect::new(580.0, 430.0, 50.0, 30.0), [0, 0, 255, 255]);
                    let clip = painter.push_clip(Rect::new(80.0, 10.0, 30.0, 30.0));
                    painter.fill_round_rect(
                        Rect::new(65.0, 0.0, 65.0, 60.0),
                        8.0,
                        [0, 255, 0, 255],
                    );
                    painter.set_clip_raw(clip);
                    painter.text(
                        18.0,
                        65.0,
                        "The editor uses the game renderer",
                        16.0,
                        [255; 4],
                    );
                    painter.game_scene(
                        1,
                        runtime.platform_state(),
                        runtime.render_state(),
                        Rect::new(200.0, 120.0, scene_size as f32, scene_size as f32),
                        [scene_size, scene_size],
                    );
                    painter.stroke_round_rect(Rect::new(198.0, 118.0, 244.0, 244.0), 8.0, [255; 4]);
                    painter.stroke_line(20.5, 380.5, 120.5, 420.5, [255; 4]);
                    let rotation = painter.push_rotation(150.5, 400.5, std::f32::consts::FRAC_PI_2);
                    painter.stroke_line(150.5, 400.5, 180.5, 400.5, [255; 4]);
                    painter.set_rotation_raw(rotation);
                    painter.stroke_line(175.5, 415.5, 175.5, 415.5, [255; 4]);
                    drop(painter);
                    let take_screenshot = editor_frames == WARMUP_FRAMES;
                    surface
                        .present(&mut frame, take_screenshot.then_some(screenshot.as_path()))
                        .unwrap();
                    editor_frames += 1;
                    rendered = take_screenshot;
                }
                _ => {}
            }
        });
        assert!(rendered);
        let image = image::open(&screenshot).unwrap().into_rgba8();
        let sx = image.width() as f32 / 640.0;
        let sy = image.height() as f32 / 480.0;
        let pixel = |x: f32, y: f32| image.get_pixel((x * sx) as u32, (y * sy) as u32).0;
        assert_eq!(
            pixel(25.0, 20.0),
            [255, 0, 0, 255],
            "top-left shape orientation"
        );
        assert_eq!(
            pixel(605.0, 445.0),
            [0, 0, 255, 255],
            "bottom-right shape orientation"
        );
        assert_eq!(pixel(90.0, 20.0), [0, 255, 0, 255], "GPU shape clipping");
        assert_eq!(
            pixel(120.0, 20.0),
            [17, 25, 33, 255],
            "GPU clipping outside pixels"
        );
        assert_ne!(
            pixel(320.0, 240.0),
            [17, 25, 33, 255],
            "runtime scene must appear inside the viewport"
        );
        for (x, y) in [(70.0, 400.0), (150.0, 415.0), (175.0, 415.0)] {
            let p = pixel(x, y);
            assert!(
                p[0] > 180 && p[1] > 180 && p[2] > 180,
                "line missing at {x}, {y}: {p:?}"
            );
        }
        assert_eq!(
            pixel(70.0, 410.0),
            [17, 25, 33, 255],
            "narrow strips must leave surrounding pixels untouched"
        );
        let (w, h, game) = game_pixels.expect("standalone game frame");
        assert_eq!(
            [w, h],
            frame.canvas.as_ref().unwrap().scenes[0].physical,
            "comparison windows must use the same DPI"
        );
        image::save_buffer(
            "/tmp/neolove-game-gpu-verification.png",
            &game,
            w,
            h,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let mut max_difference = 0u8;
        let padding = (2.0 * sx.max(sy)).ceil() as u32;
        for y in padding..h - padding {
            for x in padding..w - padding {
                for channel in 0..4 {
                    let actual = image
                        .get_pixel((200.0 * sx) as u32 + x, (120.0 * sy) as u32 + y)
                        .0[channel];
                    let expected = game[((y * w + x) * 4) as usize + channel];
                    max_difference = max_difference.max(actual.abs_diff(expected));
                }
            }
        }
        assert!(
            max_difference <= 1,
            "Scene View differs from the standalone game by {max_difference} channel values"
        );
        assert!(
            frame.pixels.is_empty(),
            "GPU editor must not allocate a CPU window framebuffer"
        );
        assert_eq!(frame.canvas.as_ref().unwrap().scenes.len(), 1);
    }
}

#[cfg(all(test, feature = "vulkan", target_os = "linux"))]
mod window_benchmark {
    use super::*;
    use crate::editor::{
        app::{EditorApp, EditorConfig},
        hub::HubApp,
        ui::{self, FrameInput, Ui},
    };
    use crate::scene::{Component, Scene, SceneKind};
    use winit::platform::run_return::EventLoopExtRunReturn;
    use winit::{
        event::Event,
        event_loop::{ControlFlow, EventLoopBuilder},
        window::WindowBuilder,
    };
    #[test]
    #[ignore = "manual GPU Hub/editor verification and CPU submission benchmark"]
    fn benchmark_game_gpu_windows() {
        let mut builder = EventLoopBuilder::new();
        winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
        winit::platform::wayland::EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
        let mut event_loop = builder.build();
        let window = Arc::new(
            WindowBuilder::new()
                .with_title("NeoLOVE GPU UI verification")
                .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 760.0))
                .build(&event_loop)
                .unwrap(),
        );
        let mut surface = EditorSurface::new(&event_loop, window.clone());
        let mut frame = EditorFrameBuffer::default();
        let fonts = ui::load_fonts().unwrap();
        let root = std::env::temp_dir().join(format!("neolove-gpu-windows-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut config = EditorConfig::default();
        config.onboarding.completed = true;
        let mut hub = HubApp::new(config.clone(), root.join("editor.json"));
        let mut scene = Scene::new_for_kind(SceneKind::ThreeD);
        let id = scene.add_entity("Cube", 0.0, 0.0).id;
        scene
            .entity_mut(id)
            .unwrap()
            .components
            .push(Component::core("MeshRenderer3D"));
        scene.save(&root.join("scene.neoscene")).unwrap();
        std::fs::write(
            root.join("neolove.toml"),
            "[project]\nkind = \"3d\"\nstart_scene = \"scene.neoscene\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("main.luau"),
            "-- GPU editor verification fixture\n",
        )
        .unwrap();
        let mut editor = EditorApp::new(
            root.clone(),
            root.join("scene.neoscene"),
            scene,
            config.clone(),
        );
        let mut phase = 0;
        let mut count = 0;
        let mut timings = Vec::new();
        event_loop.run_return(|event, _, flow| {
            *flow = ControlFlow::Poll;
            match event {
                Event::MainEventsCleared => window.request_redraw(),
                Event::RedrawRequested(_) => {
                    let (_, _, w, h) = editor_surface_dimensions(&window);
                    let start = std::time::Instant::now();
                    let painter = surface.painter(&mut frame, w, h, fonts.clone()).unwrap();
                    assert!(painter.uses_game_renderer());
                    let mut ui = Ui::new(
                        painter,
                        FrameInput::default(),
                        config.theme.clone(),
                        editor.take_focus(),
                        editor.take_edit_buffer(),
                        editor.take_edit_cursor(),
                        editor.take_edit_selection_anchor(),
                        editor.take_pointer_capture(),
                    );
                    if phase == 0 {
                        hub.frame(&mut ui);
                    } else {
                        editor.frame(&mut ui);
                    }
                    let (f, e, c, a, p) = ui.into_focus_state();
                    editor.set_focus(f, e, c, a, p);
                    let recorded = start.elapsed();
                    let path = if phase == 0 {
                        "/tmp/neolove-hub-game-gpu.png"
                    } else {
                        "/tmp/neolove-editor-game-gpu.png"
                    };
                    surface
                        .present(
                            &mut frame,
                            (count == 29).then_some(std::path::Path::new(path)),
                        )
                        .unwrap();
                    if count > 3 {
                        timings.push((recorded, start.elapsed()));
                    }
                    count += 1;
                    if count == 30 {
                        timings.sort_by_key(|(record, _)| *record);
                        let record = timings[timings.len() / 2].0;
                        timings.sort_by_key(|(_, submit)| *submit);
                        let submit = timings[timings.len() / 2].1;
                        eprintln!(
                            "{}: record {:.3} ms, record + submit {:.3} ms; fixture {}",
                            if phase == 0 { "Hub" } else { "Editor" },
                            record.as_secs_f64() * 1000.0,
                            submit.as_secs_f64() * 1000.0,
                            root.display()
                        );
                        let captured=image::open(path).unwrap().into_rgba8();
                        let clear=captured.get_pixel(0,0).0;
                        assert!(captured.pixels().filter(|pixel|pixel.0!=clear).count()>1000,"full-window GPU verification must contain rendered UI pixels");
                        assert!(frame.pixels.is_empty());
                        if phase == 0 {
                            phase = 1;
                            count = 0;
                            timings.clear();
                        } else {
                            *flow = ControlFlow::Exit;
                        }
                    }
                }
                _ => {}
            }
        });
    }
}
