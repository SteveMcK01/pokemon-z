use crate::{
    audio::Audio,
    bridge::{self, Command},
    geometry,
    input::Input,
    one_screen::{self, OneScreenState},
    pacing::{emulation_rates_scaled, held_at_60, next_deadline, outruns_60, PACE_WINDOW},
    presentation::cpu_pixels,
    platform,
    pokexy_config::{self, PokeZConfig},
    pokexy_fashion,
    pokexy_field,
    pokexy_follower,
    pokexy_live,
    pokexy_map,
    pokexy_patches::PokeZPatcher,
    pokexy_pc,
    pokexy_wild,
    sensors::Sensors,
    settings::{Advanced, Binding, Layout, RightStick},
    touch_controls::TouchController,
};
use android_activity::{
    input::{Axis, InputEvent, KeyAction, MotionAction, Source},
    AndroidApp, InputStatus, MainEvent, PollEvent,
};
use ndk::native_window::NativeWindow;
use raw_window_handle::{
    AndroidDisplayHandle, DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle,
    WindowHandle,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zakuro_common::Screen;
use zakuro_core::{services::hid::PadState, Config, FrameOutcome, System};
use zakuro_gpu::{
    backend::{framegen, vulkan::VulkanPresenter}, GpuScreen, Overlay, OverlayMesh, OverlayTexture,
    OverlayVertex, PresentError, Presenter, ScreenImage,
};

// Keep a NativeWindow reference until its Vulkan surface has been destroyed.
struct Window(NativeWindow);
/// A fixed 60 Hz source lets a 120 Hz panel hold an even 2-vsync cadence.
fn request_frame_rate(window: &Window, rate: f32) {
    // Exported by libnativewindow, not libandroid; ndk-sys alone leaves it unresolved at dlopen.
    #[link(name = "nativewindow")]
    extern "C" {
        fn ANativeWindow_setFrameRate(window: *mut ndk_sys::ANativeWindow, rate: f32, compatibility: i8) -> i32;
    }
    let result = unsafe { ANativeWindow_setFrameRate(window.0.ptr().as_ptr(), rate, 1) };
    log::info!("ANativeWindow_setFrameRate({rate}, fixed_source) = {result}");
}
impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}
impl HasDisplayHandle for Window {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe { DisplayHandle::borrow_raw(AndroidDisplayHandle::new().into()) })
    }
}
const PROFILE_BANNER_TEXTURE_ID: u64 = u64::MAX - 4;
const PROFILE_CAPTION_TEXTURE_ID: u64 = u64::MAX - 5;
const PROFILE_BANNER_W: u32 = 512;
const PROFILE_BANNER_H: u32 = 62;

static CURRENT_AUDIO_GAIN_BITS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(1.0f32.to_bits());

#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeAudioGain(
    _: jni::JNIEnv<'_>,
    _: jni::objects::JObject<'_>,
) -> jni::sys::jfloat {
    f32::from_bits(CURRENT_AUDIO_GAIN_BITS.load(std::sync::atomic::Ordering::Relaxed))
}
const PROFILE_BANNER_V_START: f32 = 644.0 / 768.0;
const PROFILE_BANNER_RGBA: &[u8] = include_bytes!("assets/profile_banner.rgba");

struct Surface {
    presenter: VulkanPresenter,
    window: Window,
    /// the frame rate asked of the window.
    rate: f32,
    shared: bool,
    settings: Advanced,
    cursor_texture: bool,
    touch_texture: bool,
    profile_banner_texture: bool,
    profile_caption_size: [u32; 2],
    last_profile_caption: Vec<u8>,
    cpu_images: [Option<zakuro_core::Screen>; 3],
}
impl Surface {
    fn new(window: NativeWindow, settings: &Advanced, entry: ash::Entry) -> Result<Self, String> {
        let window = Window(window);
        request_frame_rate(&window, 60.0);
        let size = (
            window.0.width().max(1) as u32,
            window.0.height().max(1) as u32,
        );
        let presenter = VulkanPresenter::with_entry(&window, size, entry).map_err(|e| {
            format!("Could not start Vulkan. Zakuro needs a Vulkan 1.3 capable driver. {e}")
        })?;
        let mut surface = Self {
            presenter,
            window,
            rate: 60.0,
            shared: false,
            settings: settings.clone(),
            cursor_texture: false,
            touch_texture: false,
            profile_banner_texture: false,
            profile_caption_size: [0, 0],
            last_profile_caption: Vec::new(),
            cpu_images: [None, None, None],
        };
        surface.configure(settings);
        Ok(surface)
    }
    /// Presents to Android's next window on the same Vulkan device, so the renderer's
    /// images stay shared at full resolution after an app switch.
    fn reattach(&mut self, window: NativeWindow) -> Result<(), String> {
        let window = Window(window);
        request_frame_rate(&window, self.rate);
        let size = (window.0.width().max(1) as u32, window.0.height().max(1) as u32);
        self.presenter.attach_surface(&window, size).map_err(|e| e.to_string())?;
        self.window = window;
        Ok(())
    }
    fn set_rate(&mut self, rate: f32) {
        if self.rate != rate {
            self.rate = rate;
            request_frame_rate(&self.window, rate);
        }
    }
    fn configure(&mut self, settings: &Advanced) {
        self.settings = settings.clone();
        self.presenter.set_layout(geometry::layout(settings));
        self.presenter.set_orientation(geometry::orientation(settings));
        self.presenter.set_top_width(settings.top_width);
        self.presenter
            .set_scaling(geometry::filter(settings), settings.integer_scale);
        self.presenter.set_stereo(geometry::stereo(settings));
        self.presenter
            .set_geometry(settings.stretch, settings.swap_screens, geometry::spacing(settings));
        let (effect, strength) = geometry::effect(settings);
        self.presenter.set_picture_effect(effect, strength);
        self.presenter.set_background(geometry::background(settings));
    }
    /// the Custom picture effect's shader from the app's shaders folder, compiled once per
    /// presenter; on any error the normal picture shows and the message names the file.
    fn load_picture_shader(&mut self, app: &AndroidApp) {
        if self.settings.picture_effect != crate::settings::PictureEffect::Custom {
            return;
        }
        let name = &self.settings.custom_shader;
        let result = match app.external_data_path() {
            _ if name.is_empty() => Err("no Custom shader file is set".to_owned()),
            Some(base) => zakuro_gpu::backend::picture_shader::load(&base.join("shaders"), name)
                .and_then(|spirv| self.presenter.set_custom_shader(Some(&spirv)).map_err(|e| format!("{name}: {e}"))),
            None => Err("the shaders folder is unavailable".to_owned()),
        };
        if let Err(error) = result {
            platform::message(app, &format!("Picture shader not used, {error}"));
        }
    }
    fn resize(&mut self) {
        self.presenter.resize(
            self.window.0.width().max(1) as u32,
            self.window.0.height().max(1) as u32,
        );
    }
    fn touch(&self, x: f32, y: f32, top_as_bottom: bool) -> Option<(u16, u16)> {
        if top_as_bottom {
            geometry::touch_top_as_bottom(
                &self.settings,
                self.window.0.width().max(1) as u32,
                self.window.0.height().max(1) as u32,
                x,
                y,
            )
        } else {
            geometry::touch(
                &self.settings,
                self.window.0.width().max(1) as u32,
                self.window.0.height().max(1) as u32,
                x,
                y,
            )
        }
    }
    fn present(
        &mut self,
        system: &mut System,
        cursor: Option<[f32; 2]>,
        touch_overlay: Option<(&mut TouchController, [f32; 4], &PokeZConfig, bool, bool, bool)>,
    ) -> Result<(), PresentError> {
        let shown = geometry::places(
            &self.settings,
            self.window.0.width().max(1) as u32,
            self.window.0.height().max(1) as u32,
            system.draws_in_3d(),
        );
        let empty = (std::sync::Arc::new(Vec::new()), 0, 0);
        let (top, top_gpu) = if shown
            .iter()
            .any(|(_, s)| matches!(s, zakuro_gpu::Shown::Top | zakuro_gpu::Shown::Both))
        {
            picture(system, Screen::Top, self.shared)
        } else {
            (empty.clone(), None)
        };
        let (bottom, bottom_gpu) = if shown.iter().any(|(_, s)| *s == zakuro_gpu::Shown::Bottom) {
            picture(system, Screen::Bottom, self.shared)
        } else {
            (empty.clone(), None)
        };
        let right = if shown
            .iter()
            .any(|(_, s)| matches!(s, zakuro_gpu::Shown::Right | zakuro_gpu::Shown::Both))
        {
            right_picture(system, self.shared)
        } else {
            None
        };
        let (right, right_gpu) = right
            .as_ref()
            .map(|(image, gpu)| (image, *gpu))
            .unwrap_or((&empty, None));
        let top_pixels = cpu_pixels(&mut self.cpu_images[0], &top, top_gpu.is_some());
        let bottom_pixels = cpu_pixels(&mut self.cpu_images[1], &bottom, bottom_gpu.is_some());
        let right_pixels = cpu_pixels(&mut self.cpu_images[2], right, right_gpu.is_some());
        let mut overlay = Overlay::default();
        if let Some((touch_ctrl, safe, pz_cfg, ff_active, touch_vis, sub_visible)) = touch_overlay {
            let width = self.window.0.width().max(1) as u32;
            let height = self.window.0.height().max(1) as u32;
            let upload = !self.touch_texture;
            self.touch_texture = true;
            let is_floating_pip = self.settings.layout == crate::settings::Layout::Custom
                && self.settings.top_size > 0
                && self.settings.bottom_size > 0
                && self.settings.top_x <= self.settings.bottom_x
                && self.settings.top_x + self.settings.top_size
                    >= self.settings.bottom_x + self.settings.bottom_size;
            let bottom_frame = if pz_cfg.one_screen_mode
                && pz_cfg.one_screen_sub_style == 0
                && is_floating_pip
            {
                shown
                    .iter()
                    .find(|(_, sh)| *sh == zakuro_gpu::Shown::Bottom)
                    .map(|(v, _)| [v.x, v.y, v.width, v.height])
            } else {
                None
            };
            touch_ctrl.draw(
                width,
                height,
                safe,
                pz_cfg,
                ff_active,
                touch_vis,
                sub_visible,
                bottom_frame,
                upload,
                &mut overlay,
            );
        }
        if one_screen::is_profile_app_active() {
            self.profile_banner(system, &shown, &mut overlay);
        }
        if let Some(cursor) = cursor {
            self.cursor(cursor, &mut overlay);
        }
        let result = self.presenter.present(
            ScreenImage {
                pixels: top_pixels,
                width: top.1,
                height: top.2,
                gpu: top_gpu,
            },
            ScreenImage {
                pixels: bottom_pixels,
                width: bottom.1,
                height: bottom.2,
                gpu: bottom_gpu,
            },
            ScreenImage {
                pixels: right_pixels,
                width: right.1,
                height: right.2,
                gpu: right_gpu,
            },
            &overlay,
        );
        if result.is_err() {
            self.cpu_images = [None, None, None];
        }
        result
    }
    fn profile_banner(
        &mut self,
        system: &mut System,
        shown: &[(zakuro_gpu::Viewport, zakuro_gpu::Shown)],
        overlay: &mut Overlay,
    ) {
        let Some((v, _)) = shown.iter().find(|(_, sh)| *sh == zakuro_gpu::Shown::Bottom) else {
            return;
        };
        let win_w = self.window.0.width().max(1) as u32;
        let win_h = self.window.0.height().max(1) as u32;
        let clip = [0, 0, win_w, win_h];

        if !self.profile_banner_texture {
            overlay.textures.push(OverlayTexture {
                id: PROFILE_BANNER_TEXTURE_ID,
                offset: None,
                size: [PROFILE_BANNER_W, PROFILE_BANNER_H],
                pixels: PROFILE_BANNER_RGBA.to_vec(),
                linear: true,
            });
            self.profile_banner_texture = true;
        }

        let bx0 = v.x;
        let bx1 = v.x + v.width;
        let by0 = v.y + v.height * PROFILE_BANNER_V_START;
        let by1 = v.y + v.height;
        overlay.meshes.push(OverlayMesh {
            texture: PROFILE_BANNER_TEXTURE_ID,
            clip,
            vertices: vec![
                OverlayVertex { position: [bx0, by0], uv: [0.0, 0.0], color: [255; 4] },
                OverlayVertex { position: [bx1, by0], uv: [1.0, 0.0], color: [255; 4] },
                OverlayVertex { position: [bx1, by1], uv: [1.0, 1.0], color: [255; 4] },
                OverlayVertex { position: [bx0, by1], uv: [0.0, 1.0], color: [255; 4] },
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
        });

        let (top_arc, top_w, top_h) = system.read_screen_scaled(Screen::Top);
        if let Some((pixels, cw, ch, min_row, max_row)) =
            one_screen::extract_profile_top_caption_rgba(&top_arc, top_w, top_h)
        {
            if self.profile_caption_size != [cw, ch] || self.last_profile_caption != pixels {
                overlay.textures.push(OverlayTexture {
                    id: PROFILE_CAPTION_TEXTURE_ID,
                    offset: None,
                    size: [cw, ch],
                    pixels: pixels.clone(),
                    linear: true,
                });
                self.profile_caption_size = [cw, ch];
                self.last_profile_caption = pixels;
            }
            let pad = (ch / 35).max(1);
            let r0 = min_row.saturating_sub(pad);
            let r1 = (max_row + 1 + pad).min(ch);
            let active_h = (r1 - r0).max(1) as f32;
            let v0 = r0 as f32 / ch as f32;
            let v1 = r1 as f32 / ch as f32;

            let text_x0 = v.x + v.width * 0.032;
            let max_text_w = v.width * 0.855;
            let min_ref_h = (ch as f32) * (20.0 / 35.0);
            let scale = (v.height * 0.088 / active_h.max(min_ref_h)).min(max_text_w / cw as f32);
            let quad_w = cw as f32 * scale;
            let quad_h = active_h * scale;
            let bar_center_y = v.y + v.height * 0.942;
            let text_y0 = bar_center_y - quad_h * 0.5;
            let text_y1 = text_y0 + quad_h;

            overlay.meshes.push(OverlayMesh {
                texture: PROFILE_CAPTION_TEXTURE_ID,
                clip,
                vertices: vec![
                    OverlayVertex { position: [text_x0, text_y0], uv: [0.0, v0], color: [255; 4] },
                    OverlayVertex { position: [text_x0 + quad_w, text_y0], uv: [1.0, v0], color: [255; 4] },
                    OverlayVertex { position: [text_x0 + quad_w, text_y1], uv: [1.0, v1], color: [255; 4] },
                    OverlayVertex { position: [text_x0, text_y1], uv: [0.0, v1], color: [255; 4] },
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
            });
        }
    }
    fn cursor(&mut self, cursor: [f32; 2], overlay: &mut Overlay) {
        let width = self.window.0.width().max(1) as u32;
        let height = self.window.0.height().max(1) as u32;
        let id = u64::MAX;
        if !self.cursor_texture {
            overlay.textures.push(OverlayTexture {
                id,
                offset: None,
                size: [1, 1],
                pixels: vec![255; 4],
                linear: false,
            });
            self.cursor_texture = true;
        }
        for (v, shown) in geometry::places(&self.settings, width, height, true) {
            if shown != zakuro_gpu::Shown::Bottom {
                continue;
            }
            let (x, y) = geometry::point(&self.settings, v, cursor);
            let mut mesh = OverlayMesh {
                texture: id,
                clip: [
                    v.x.max(0.0) as u32,
                    v.y.max(0.0) as u32,
                    (v.x + v.width).min(width as f32) as u32,
                    (v.y + v.height).min(height as f32) as u32,
                ],
                vertices: Vec::new(),
                indices: Vec::new(),
            };
            for [left, top, right, bottom] in [
                [x - 7.0, y - 1.5, x + 7.0, y + 1.5],
                [x - 1.5, y - 7.0, x + 1.5, y + 7.0],
            ] {
                let base = mesh.vertices.len() as u32;
                for position in [[left, top], [right, top], [right, bottom], [left, bottom]] {
                    mesh.vertices.push(OverlayVertex {
                        position,
                        uv: [0.5; 2],
                        color: [255, 220, 64, 255],
                    });
                }
                mesh.indices
                    .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            overlay.meshes.push(mesh);
        }
    }
}
fn right_picture(
    system: &mut System,
    shared: bool,
) -> Option<(zakuro_core::Screen, Option<GpuScreen>)> {
    if shared {
        if let Some(gpu) = system.gpu_right_eye() {
            return Some((
                (std::sync::Arc::new(Vec::new()), system.gpu.scaled(400), system.gpu.scaled(240)),
                Some(gpu),
            ));
        }
    }
    system.read_right_eye_scaled().map(|screen| (screen, None))
}
fn picture(
    system: &mut System,
    screen: Screen,
    shared: bool,
) -> (zakuro_core::Screen, Option<GpuScreen>) {
    if shared {
        if let Some(gpu) = system.gpu_screen(screen) {
            return (
                (
                    std::sync::Arc::new(Vec::new()),
                    system.gpu.scaled(screen.width()),
                    system.gpu.scaled(screen.height()),
                ),
                Some(gpu),
            );
        }
    }
    // Counted for the benchmark line: each fallback copies the screen on the CPU at render scale.
    CPU_SCREENS[screen as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    (system.read_screen_scaled(screen), None)
}
static CPU_SCREENS: [std::sync::atomic::AtomicU32; 2] = [std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicU32::new(0)];

impl Input {
    fn read(
        &mut self,
        app: &AndroidApp,
        surface: Option<&Surface>,
        settings: &Advanced,
        touch_ctrl: &mut TouchController,
        pz_cfg: &PokeZConfig,
        touch_vis: bool,
        top_as_bottom: bool,
    ) {
        let Ok(mut events) = app.input_events_iter() else {
            return;
        };
        let mut menu = false;
        while events.next(|event| {
            match event {
                InputEvent::KeyEvent(key) => {
                    let code = u32::from(key.key_code()) as i32;
                    if code == 4 {
                        menu |= key.action() == KeyAction::Up;
                        return InputStatus::Handled;
                    }
                    if settings.binding(code).is_none()
                        && settings.tilt_button.keycode() != Some(code)
                    {
                        return InputStatus::Unhandled;
                    }
                    match key.action() {
                        // a hotkey held through a pause would otherwise fire again on its repeats
                        KeyAction::Down if key.repeat_count() > 0 && settings.binding(code).is_some_and(|b| b.hotkey().is_some()) => {}
                        KeyAction::Down => {
                            self.keys.insert(code);
                            self.latched.insert(code);
                        }
                        KeyAction::Up => {
                            self.keys.remove(&code);
                        }
                        _ => return InputStatus::Unhandled,
                    }
                }
                InputEvent::MotionEvent(motion) => {
                    let source: u32 = motion.source().into();
                    if source & u32::from(Source::Joystick) == u32::from(Source::Joystick) {
                        if motion.pointer_count() == 0 {
                            return InputStatus::Unhandled;
                        }
                        let p = motion.pointer_at_index(0);
                        self.state.circle_x = p.axis_value(Axis::X);
                        self.state.circle_y = -p.axis_value(Axis::Y);
                        self.state.c_stick_x = p.axis_value(Axis::Z);
                        self.state.c_stick_y = -p.axis_value(Axis::Rz);
                        self.axes.clear();
                        for (pressed, bit) in [
                            (p.axis_value(Axis::HatX) < -0.5, 21),
                            (p.axis_value(Axis::HatX) > 0.5, 22),
                            (p.axis_value(Axis::HatY) < -0.5, 19),
                            (p.axis_value(Axis::HatY) > 0.5, 20),
                            (
                                p.axis_value(Axis::Ltrigger).max(p.axis_value(Axis::Brake)) > 0.5,
                                104,
                            ),
                            (
                                p.axis_value(Axis::Rtrigger).max(p.axis_value(Axis::Gas)) > 0.5,
                                105,
                            ),
                        ] {
                            if pressed {
                                self.axes.insert(bit);
                                self.latched.insert(bit);
                            }
                        }
                    } else if source & u32::from(Source::Touchscreen)
                        == u32::from(Source::Touchscreen)
                    {
                        let (ww, wh) = surface
                            .map(|s| (s.window.0.width().max(1) as f32, s.window.0.height().max(1) as f32))
                            .unwrap_or((1.0, 1.0));
                        let safe = bridge::safe_rect(ww, wh);
                        match motion.action() {
                            MotionAction::Cancel => {
                                touch_ctrl.pointer_cancel();
                            }
                            MotionAction::Down => {
                                if motion.pointer_count() > 0 {
                                    let p = motion.pointer_at_index(0);
                                    touch_ctrl.pointer_down(p.pointer_id(), p.x(), p.y(), ww, wh, safe, pz_cfg, touch_vis);
                                }
                            }
                            MotionAction::PointerDown => {
                                let idx = motion.pointer_index();
                                if idx < motion.pointer_count() {
                                    let p = motion.pointer_at_index(idx);
                                    touch_ctrl.pointer_down(p.pointer_id(), p.x(), p.y(), ww, wh, safe, pz_cfg, touch_vis);
                                }
                            }
                            MotionAction::Move => {
                                for p in motion.pointers() {
                                    touch_ctrl.pointer_move(p.pointer_id(), p.x(), p.y(), touch_vis);
                                }
                            }
                            MotionAction::PointerUp => {
                                let idx = motion.pointer_index();
                                if idx < motion.pointer_count() {
                                    let p = motion.pointer_at_index(idx);
                                    touch_ctrl.pointer_up(p.pointer_id(), p.x(), p.y(), touch_vis);
                                }
                            }
                            MotionAction::Up => {
                                if motion.pointer_count() > 0 {
                                    let idx = motion.pointer_index().min(motion.pointer_count() - 1);
                                    let p = motion.pointer_at_index(idx);
                                    touch_ctrl.pointer_up(p.pointer_id(), p.x(), p.y(), touch_vis);
                                } else {
                                    touch_ctrl.clear();
                                }
                            }
                            _ => return InputStatus::Unhandled,
                        }
                        let pos = touch_ctrl
                            .stylus_window_pos()
                            .and_then(|(x, y)| surface.and_then(|s| s.touch(x, y, top_as_bottom)));
                        self.finger = None;
                        self.state.touch = pos;
                        self.latched_touch = pos.or(self.latched_touch);
                    } else {
                        return InputStatus::Unhandled;
                    }
                }
                _ => return InputStatus::Unhandled,
            }
            InputStatus::Handled
        }) {}
        if menu {
            platform::pause_menu(app);
        }
    }
}

fn display_key(s: &Advanced) -> (Layout, bool, i32, i32, i32, i32, i32, i32, i32, i32) {
    (
        s.layout,
        s.swap_screens,
        s.small_screen,
        (s.top_width * 10.0).round() as i32,
        s.top_x,
        s.top_y,
        s.top_size,
        s.bottom_x,
        s.bottom_y,
        s.bottom_size,
    )
}

fn apply_touch_actions(
    app: &AndroidApp,
    touch_ctrl: &mut TouchController,
    pz_cfg: &mut PokeZConfig,
    files_dir: Option<&std::path::Path>,
    ff_active: &mut bool,
    one_screen: &mut OneScreenState,
) {
    let actions = touch_ctrl.take_actions();
    if actions.toggled_pad {
        if pz_cfg.battle_auto_hide && one_screen.effective_scene() == one_screen::SceneKind::Battle {
            let shown = one_screen.toggle_battle_pad();
            platform::message(
                app,
                if shown {
                    "Battle controls shown"
                } else {
                    "Battle controls hidden"
                },
            );
        } else {
            pz_cfg.touch_visible = !pz_cfg.touch_visible;
            if let Some(dir) = files_dir {
                if let Err(e) = pz_cfg.save(dir) {
                    log::warn!("save PokeZConfig: {e}");
                }
            }
            platform::message(
                app,
                if pz_cfg.touch_visible {
                    "Virtual controller shown"
                } else {
                    "Virtual controller hidden"
                },
            );
        }
    }
    if actions.toggled_pip {
        if pz_cfg.one_screen_mode {
            let shown = one_screen.toggle_manual(&pz_cfg);
            platform::message(
                app,
                if shown {
                    "Bottom screen shown"
                } else {
                    "Bottom screen hidden"
                },
            );
        } else {
            pz_cfg.pip_collapsed = !pz_cfg.pip_collapsed;
            if let Some(dir) = files_dir {
                let _ = pz_cfg.save(dir);
            }
            platform::message(
                app,
                if pz_cfg.pip_collapsed {
                    "PiP compact HUD on"
                } else {
                    "PiP compact HUD off"
                },
            );
        }
    }
    if actions.toggled_ff {
        *ff_active = !*ff_active;
        let label = match pz_cfg.fast_forward_speed {
            0 => "Fast-forward: 2x",
            1 => "Fast-forward: 3x",
            2 => "Fast-forward: 4x",
            _ => "Fast-forward: Max",
        };
        platform::message(app, if *ff_active { label } else { "Fast-forward: 1x" });
    }
    if actions.open_menu {
        platform::companion_screen(app);
    }
    if let Some(skates_on) = actions.toggled_skates {
        platform::message(
            app,
            if skates_on {
                "Roller Skates ON (Circle Pad)"
            } else {
                "Walk Mode (Default D-Pad)"
            },
        );
    }
    if let Some(dpad_on) = actions.toggled_dpad_mode {
        platform::message(
            app,
            if dpad_on {
                "4-Way D-Pad Controls"
            } else {
                "Poké Ball Joystick Controls"
            },
        );
    }
}

/// the longest the first frame waits for shader warm-up.
const WARM_HOLD_CAP: Duration = Duration::from_secs(30);

/// pictures that went up on the top screen: the game's own that were not replaced first, and generated ones.
fn pictures_shown() -> u64 {
    use std::sync::atomic::Ordering::Relaxed;
    (zakuro_core::DISTINCT_PICTURES.load(Relaxed) + framegen::GENERATED_SHOWN.load(Relaxed)).saturating_sub(framegen::REAL_DROPPED.load(Relaxed))
}

/// gives the game the room, under the player's nickname and this install's console number while
/// in it (two consoles in a room must not share the core's default), and tells the room the game.
fn link_room(system: &mut System, room: &zakuro_core::room::Connection, settings: &crate::settings::Advanced, launch: &platform::Launch) {
    system.room = Some(room.link());
    system.config.username = crate::room::nickname(settings);
    if let Some(id) = launch.console_id {
        system.config.console_id = id;
    }
    room.playing(&launch.name);
}

pub fn run(app: &AndroidApp) -> Result<(), String> {
    // Rayon defaults to one worker per core (8 on Snapdragon 8 Gen 2); idle workers spin in the
    // kernel on the cores the emulation thread needs. Three cover the big cores beside it.
    if std::env::var_os("RAYON_NUM_THREADS").is_none() {
        std::env::set_var("RAYON_NUM_THREADS", "3");
    }
    // Android has no XDG_CACHE_HOME or HOME, so the GPU pipeline cache would never persist.
    if std::env::var_os("XDG_CACHE_HOME").is_none() {
        if let Some(files) = app.internal_data_path() {
            let cache = files.join("cache");
            if std::fs::create_dir_all(&cache).is_ok() {
                std::env::set_var("XDG_CACHE_HOME", &cache);
            }
        }
    }
    let launch = platform::launch(app)?;
    let _session = bridge::Session::start(app);
    let files_dir = app.internal_data_path();
    let mut pz_cfg = files_dir.as_deref().map(PokeZConfig::load).unwrap_or_default();
    let mut touch_ctrl = TouchController::default();
    let mut one_screen = OneScreenState::default();
    one_screen.reset();
    let mut overworld_entered_once = false;
    let mut dialogue_enter_streak: u8 = 0;
    let mut seen_fatal_errors: usize = 0;
    let mut zero_game_secs: u32 = 0;
    let mut stall_reported = false;
    let mut aspect_patcher = one_screen::CameraAspectPatcher::default();
    let mut zone_tracker = pokexy_live::LiveZoneTracker::default();
    let mut patcher = PokeZPatcher::default();
    if let Some(dir) = files_dir.as_deref() {
        patcher.attach_files_dir(dir);
    }
    patcher.set_boot_mode(launch.boot_mode);
    one_screen::set_boot_skip_active(launch.boot_mode != 0);
    let mut field_ctrl = pokexy_field::FieldAndBattleController::default();
    let mut follower = pokexy_follower::FollowerController::new();
    let mut wild_ctrl = pokexy_wild::WildOverworldController::new();
    let mut scene3d_resume_cooldown: u8 = 0;
    let mut active_aspect: Option<f32> = None;
    let mut last_display_key = None;
    let mut ff_active = false;
    let mut prev_open_battle_tap = false;
    let mut subscreen_sync: Option<(u8, u8, u8)> = None;
    let mut amie_switch_screen = false;
    let mut amie_switch_poll_div: u8 = 0;
    let mut pss_subscreen = false;
    let mut pss_poll_div: u8 = 0;
    let mut pss_shortcut: Option<(u8, u8, u8)> = None;
    let mut settings = launch.advanced.clone();
    if !launch.rooms {
        settings.room_mode = crate::settings::RoomMode::Off; // stable: no network permission, a room stored by a nightly is ignored
    }
    // The stock Qualcomm driver throws a C++ exception from pipeline creation for
    // translated vertex shaders, which Rust cannot unwind: the process aborts.
    // shortcut: "no custom driver" stands for "stock Qualcomm"; check the device name if other SoCs matter.
    if settings.safe_gpu_shaders && !settings.custom_driver && settings.shader_mode == crate::settings::ShaderMode::Gpu {
        log::warn!("GPU vertex shaders on the system driver: using Auto (safe_gpu_shaders)");
        platform::message(app, "GPU vertex shaders crash the system driver, using Auto. Turn off the guard in Performance settings to test.");
        settings.shader_mode = crate::settings::ShaderMode::Auto;
    }
    // The game runs as if the switch were off, on the renderer's side too.
    if settings.frame_generation && !app.internal_data_path().is_some_and(|files| framegen::shaders_ready(&files.join("lsfg"))) {
        log::warn!("frame generation is on with no imported shaders: off for this run");
        platform::message(app, "Frame generation is off for this game: no Lossless.dll has been imported. Import yours in Performance settings.");
        settings.frame_generation = false;
    }
    // Read by Mesa when the custom driver creates its device, which happens below.
    if settings.custom_driver && settings.turnip_sysmem {
        std::env::set_var("TU_DEBUG", "sysmem");
        log::info!("custom driver: TU_DEBUG=sysmem");
    }
    zakuro_gpu::backend::set_renderer_options(settings.renderer_options());
    // dropped when run returns: the connection first, then the room this device opened
    let (mut _room_server, mut room): (Option<zakuro_core::room::Server>, Option<zakuro_core::room::Connection>) = (None, None);
    // the room settings asked for at start, joined on a thread while the game loads
    let mut joining = crate::room::open_in_background(&settings);
    // the settings the room was joined with, for linking a restarted game
    let mut room_settings = settings.clone();
    let mut room_status_at = Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now);
    // Declared before surfaces/core so custom libraries outlive every Vulkan object.
    let driver = crate::driver::Driver::load(launch.driver.as_ref())?;
    let mut paused = false;
    let mut menu_soft_paused = false;
    let init_gain = if settings.mute { 0.0 } else { settings.volume.clamp(0.0, 1.0) };
    CURRENT_AUDIO_GAIN_BITS.store(init_gain.to_bits(), std::sync::atomic::Ordering::Relaxed);
    let (mut keyboard_shown, mut keyboard_refused) = (false, false);
    for axis in [
        Axis::Z,
        Axis::Rz,
        Axis::HatX,
        Axis::HatY,
        Axis::Ltrigger,
        Axis::Rtrigger,
        Axis::Brake,
        Axis::Gas,
    ] {
        app.enable_motion_axis(axis);
    }
    let mut surface: Option<Surface> = None;
    let mut second: Option<Surface> = None;
    // The main presenter while Android has taken its window away (app switch).
    let mut parked: Option<Surface> = None;
    let mut system: Option<System> = None;
    let mut hold: Option<Instant> = None;
    let (mut pace_since, mut pace_frames, mut panel_outruns_60) = (Instant::now(), 0u32, false);
    let mut audio: Option<Audio> = None;
    let mut sensors = Sensors::new();
    let mut input = Input::default();
    // held while the Blow binding is: the game's microphone hears noise
    let blowing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (mut resumed, mut focused, mut destroy) = (false, false, false);
    let mut rotation = platform::rotation(app).unwrap_or(0);
    let mut failure = None;
    let frame_time = Duration::from_secs_f64(zakuro_core::CYCLES_PER_FRAME as f64 / 268_111_856.0);
    let mut emulation_interval = settings.emulation_interval(frame_time);
    let mut effective_speed = settings.speed_limit;
    let mut display_paced = effective_speed == 100 && settings.frame_cap == 60;
    let present_interval = settings.presentation_interval();
    let mut next_present = Instant::now();
    let mut ff_skip_streak: u32 = 0;
    let mut ff_rendered_for_present = false;
    let mut ff_unrendered_vblanks: u32 = 0;
    let mut ff_last_rendered_top: u64 = 0;
    let mut stats_start = Instant::now();
    let mut stats_frames = 0u32;
    let mut stats_cycles = 0u64;
    let mut next_frame = Instant::now();
    let mut retry_audio = Instant::now();
    let mut benchmark_start = Instant::now();
    let mut benchmark_frames = 0u32;
    let mut benchmark_cycles = 0u64;
    let mut benchmark_presented = 0u32;
    let mut core_time = Duration::ZERO;
    // Averages hide hitches: track the worst frame and frames over budget.
    let (mut worst_core, mut worst_frame, mut slow_frames) = (Duration::ZERO, Duration::ZERO, 0u32);
    let mut present_time = Duration::ZERO;
    let mut last_hitch_log: Option<Instant> = None;
    // The HUD's second: emulation work, worst whole frame, frames over 20 ms (vsync frames are ~16.7 ms).
    let (mut hud_work, mut hud_worst, mut hud_frames, mut hud_slow) = (Duration::ZERO, Duration::ZERO, 0u32, 0u32);
    // Shader compiles (pipelines, vertex programs) at the last hitch line and HUD update.
    let compiles = || {
        let load = |counter: &std::sync::atomic::AtomicU32| counter.load(std::sync::atomic::Ordering::Relaxed);
        (load(&zakuro_gpu::PIPELINES_COMPILED), load(&zakuro_gpu::PROGRAMS_COMPILED))
    };
    let (mut hitch_compiles, mut hud_compiles) = (compiles(), compiles());
    let mut hud_game = zakuro_core::GAME_FRAMES.load(std::sync::atomic::Ordering::Relaxed);
    let mut hud_distinct = pictures_shown();
    let mut told_frame_generation_failed = false;
    let mut frame_generation = app.internal_data_path().map(|files| framegen::FrameGenOptions {
        multiplier: if settings.frame_generation_multiplier >= 4 { 4 } else { 2 },
        flow_percent: settings.frame_generation_flow.clamp(25, 100) as u32,
        dir: files.join("lsfg"),
        rest_at_refresh_rate: settings.frame_generation_rest,
    });
    // Benchmark window baselines: game pictures, distinct pictures, interpolation counts (between, rough, off beat).
    let (mut bench_game, mut bench_distinct, mut bench_counts) = (hud_game, hud_distinct, (0u64, 0u64, 0u64));
    let hint_target = if emulation_interval.is_zero() || emulation_interval < frame_time / 2 {
        frame_time / 2
    } else {
        emulation_interval
    };
    platform::start_performance_hints(app, hint_target.as_nanos() as i64);
    loop {
        let active = resumed && (focused || menu_soft_paused) && !paused && surface.is_some();
        let timeout = if active {
            // ms-granular wakeup: stop 1 ms short, the tail is spun below.
            next_frame
                .saturating_duration_since(Instant::now())
                .saturating_sub(Duration::from_millis(1))
        } else {
            Duration::from_millis(250)
        };
        app.poll_events(Some(timeout), |event| {
            let PollEvent::Main(event) = event else {
                return;
            };
            match event {
                MainEvent::InitWindow { .. } => {
                    // Back from an app switch: same device, so GPU images stay shared at full resolution.
                    let reattached = match (parked.take(), app.native_window()) {
                        (Some(mut s), Some(window)) => match s.reattach(window) {
                            Ok(()) => {
                                surface = Some(s);
                                last_display_key = None;
                                next_frame = Instant::now();
                                true
                            }
                            Err(e) => {
                                log::warn!("could not reattach the window ({e}), starting a new presenter");
                                false
                            }
                        },
                        _ => false,
                    };
                    if let (false, Some(window)) = (reattached, app.native_window()) {
                        match Surface::new(window, &geometry::display(&settings, false, second.is_some()), driver.entry.clone()) {
                            Ok(mut s) => {
                                s.load_picture_shader(app);
                                // Keep the default mailbox path at every speed; the guest timer controls game speed.
                                if system.is_some() {
                                    // Only when reattaching failed: the renderer keeps its device, so screens are read back.
                                    log::warn!("window recreated: presentation now uses GPU readback on the new Vulkan device");
                                }
                                surface = Some(s);
                                last_display_key = None;
                                next_frame = Instant::now();
                            }
                            Err(e) => failure = Some(e),
                        }
                    }
                }
                MainEvent::TerminateWindow { .. } => {
                    // Keep the presenter's device while a game runs; only the surface goes with the window.
                    if let (Some(mut s), true) = (surface.take(), system.is_some()) {
                        s.presenter.detach_surface();
                        parked = Some(s);
                    }
                    audio = None;
                    input = Input::default();
                    last_display_key = None;
                    touch_ctrl.clear();
                    bridge::clear_input();
                }
                MainEvent::WindowResized { .. } | MainEvent::ContentRectChanged { .. } => {
                    if let Some(s) = &mut surface {
                        s.resize();
                    }
                    last_display_key = None;
                    input.state.touch = None;
                    input.finger = None;
                    touch_ctrl.clear();
                }
                MainEvent::ConfigChanged { .. } => {
                    rotation = platform::rotation(app).unwrap_or(rotation);
                    if let Some(s) = &mut surface {
                        s.resize();
                    }
                }
                MainEvent::Resume { .. } => {
                    resumed = true;
                    next_frame = Instant::now();
                }
                MainEvent::GainedFocus => {
                    focused = true;
                    next_frame = Instant::now();
                }
                MainEvent::LostFocus => {
                    focused = false;
                    if !menu_soft_paused && !bridge::soft_pause_pending() {
                        audio = None;
                    }
                    input = Input::default();
                    last_display_key = None;
                    touch_ctrl.clear();
                    bridge::clear_input();
                }
                MainEvent::Pause | MainEvent::Stop => {
                    resumed = false;
                    audio = None;
                    input = Input::default();
                    last_display_key = None;
                    touch_ctrl.clear();
                    bridge::clear_input();
                }
                MainEvent::Destroy => {
                    destroy = true;
                    surface = None;
                    parked = None;
                    audio = None;
                }
                MainEvent::InputAvailable => {
                    let eff_scene = one_screen.effective_scene();
                    let arena_mode = eff_scene == one_screen::SceneKind::SuperTrainingArena
                        && pz_cfg.one_screen_mode
                        && pz_cfg.native_gen6_ui;
                    touch_ctrl.set_rail_visible(
                        !one_screen.x_menu_open()
                            && eff_scene != one_screen::SceneKind::TownMap
                            && eff_scene != one_screen::SceneKind::StrInput
                            && eff_scene != one_screen::SceneKind::PhotoReview
                            && !eff_scene.is_sheet3_scene()
                            && !eff_scene.is_dual_bottom_primary()
                            && !eff_scene.is_dual_top_stack(),
                    );
                    touch_ctrl.set_pip_btn_visible(!pz_cfg.one_screen_mode || one_screen.bottom_visible(&pz_cfg));
                    touch_ctrl.set_arena_stick_only(arena_mode);
                    let eff_touch_vis = one_screen.effective_touch_visible(&pz_cfg);
                    input.read(
                        app,
                        surface.as_ref(),
                        &settings,
                        &mut touch_ctrl,
                        &pz_cfg,
                        eff_touch_vis,
                        arena_mode,
                    );
                    apply_touch_actions(app, &mut touch_ctrl, &mut pz_cfg, files_dir.as_deref(), &mut ff_active, &mut one_screen);
                }
                MainEvent::RedrawNeeded { .. } => {
                    if let (Some(s), Some(system)) = (&mut surface, &mut system) {
                        let (ww, wh) = (s.window.0.width().max(1) as f32, s.window.0.height().max(1) as f32);
                        let safe = bridge::safe_rect(ww, wh);
                        let sub_visible = one_screen.bottom_visible(&pz_cfg);
                        let eff_scene = one_screen.effective_scene();
                        let raw_overworld = one_screen.scene() == one_screen::SceneKind::Overworld;
                        let arena_mode = eff_scene == one_screen::SceneKind::SuperTrainingArena
                            && pz_cfg.one_screen_mode
                            && pz_cfg.native_gen6_ui;
                        touch_ctrl.set_rail_visible(
                            !one_screen.x_menu_open()
                                && eff_scene != one_screen::SceneKind::TownMap
                                && eff_scene != one_screen::SceneKind::StrInput
                                && eff_scene != one_screen::SceneKind::PhotoReview
                                && !eff_scene.is_sheet3_scene()
                                && !eff_scene.is_dual_bottom_primary()
                                && !eff_scene.is_dual_top_stack(),
                        );
                        touch_ctrl.set_pip_btn_visible(!pz_cfg.one_screen_mode || sub_visible);
                        touch_ctrl.set_arena_stick_only(arena_mode);
                        let eff_touch_vis = one_screen.effective_touch_visible(&pz_cfg);
                        if second.is_none() {
                            let desired = one_screen::effective_display(
                                &geometry::display(&settings, false, false),
                                ww as u32,
                                wh as u32,
                                &pz_cfg,
                                sub_visible,
                                active_aspect,
                                eff_scene,
                                raw_overworld,
                            );
                            one_screen::sync_scene_rects(&desired, ww as u32, wh as u32, eff_scene);
                            let key = display_key(&desired);
                            if last_display_key != Some(key) {
                                s.configure(&desired);
                                last_display_key = Some(key);
                            }
                        }
                        if let Err(e) = s.present(
                            system,
                            (settings.right_stick == RightStick::Cursor).then_some(input.cursor),
                            Some((&mut touch_ctrl, safe, &pz_cfg, ff_active, eff_touch_vis, sub_visible)),
                        ) {
                            if !matches!(e, PresentError::OutOfDate) {
                                failure = Some(e.to_string());
                            }
                        }
                    }
                }
                _ => {}
            }
            if let Some(sensors) = &mut sensors {
                sensors.set_active(resumed && focused && !paused && settings.motion_enabled && surface.is_some());
            }
            if !(resumed && (focused || menu_soft_paused) && !paused && surface.is_some()) {
                benchmark_frames = 0;
                benchmark_cycles = 0;
                benchmark_presented = 0;
                stats_cycles = 0;
                stats_frames = 0;
                stats_start = Instant::now();
                (hud_work, hud_worst, hud_frames, hud_slow) = (Duration::ZERO, Duration::ZERO, 0, 0);
                core_time = Duration::ZERO;
                present_time = Duration::ZERO;
            }
        });
        if let Some(result) = joining.as_ref().and_then(|joined| joined.try_recv().ok()) {
            joining = None;
            match result {
                Ok((server, connection, said)) => {
                    platform::message(app, &said);
                    if let Some(system) = &mut system {
                        link_room(system, &connection, &room_settings, &launch);
                    }
                    (_room_server, room) = (server, Some(connection));
                }
                Err(message) => platform::message(app, &message),
            }
        }
        // once a second is enough for a dialog the player opens by hand
        if room_status_at.elapsed() >= Duration::from_secs(1) {
            room_status_at = Instant::now();
            let members = room.as_ref().map(|room| room.members()).unwrap_or_default();
            bridge::set_room_status(crate::room::status(room.as_ref().map(|room| (room.room(), members.as_slice())), joining.is_some()));
        }
        // as the desktop does: a room that went away is left, said once, and the game plays on alone
        if room.as_ref().is_some_and(|room| !room.open()) {
            // the desktop's leave_room: the room this device hosts goes too, so joining again can reopen its port
            room = None;
            _room_server = None;
            if let Some(system) = &mut system {
                system.room = None;
            }
            platform::message(app, "Left the room: it closed or the connection was lost. The game runs without local wireless.");
        }
        for command in bridge::pending() {
            match command {
                Command::Pause => {
                    if let Some(sys) = system.as_mut() {
                        if let Some(msg) =
                            field_ctrl.restore_active_borrow(&mut sys.memory, pokexy_live::live_in_battle())
                        {
                            platform::message(app, &msg);
                        }
                    }
                    paused = true;
                    menu_soft_paused = false;
                    audio = None;
                    input = Input::default();
                    last_display_key = None;
                    touch_ctrl.clear();
                    bridge::clear_input();
                }
                Command::SoftPause => {
                    if let Some(sys) = system.as_mut() {
                        if let Some(msg) =
                            field_ctrl.restore_active_borrow(&mut sys.memory, pokexy_live::live_in_battle())
                        {
                            platform::message(app, &msg);
                        }
                    }
                    paused = false;
                    menu_soft_paused = true;
                    input = Input::default();
                    last_display_key = None;
                    touch_ctrl.clear();
                    bridge::clear_input();
                    next_frame = Instant::now();
                }
                Command::SoftResume => {
                    menu_soft_paused = false;
                    next_frame = Instant::now();
                }
                Command::Resume => {
                    paused = false;
                    menu_soft_paused = false;
                    next_frame = Instant::now();
                }
                // Java calls finish() right after; leave on its MainEvent::Destroy. Returning
                // here freed this thread's looper while the input queue was still attached,
                // and NativeActivity.onPause then crashed detaching it.
                Command::Exit => {
                    if let Some(sys) = system.as_mut() {
                        let _ = field_ctrl.restore_active_borrow(&mut sys.memory, pokexy_live::live_in_battle());
                    }
                    field_ctrl.reset();
                    paused = true;
                    menu_soft_paused = false;
                }
                // the connection goes before the room this device opened, as at the end of run
                Command::ReloadCheats => {
                    if let Some(system) = &mut system {
                        if let Some(program_id) = system.title.as_ref().map(|title| title.program_id()) {
                            // the player's cheats from the file, the enhancements as they were
                            let enhancements: Vec<_> = system.cheats.drain(..).filter(|cheat| cheat.builtin).collect();
                            system.cheats = zakuro_core::cheats::load(&zakuro_core::cheats::path(&launch.data, program_id));
                            log::info!("cheats reloaded, {} on", system.cheats.iter().filter(|cheat| cheat.enabled).count());
                            system.cheats.extend(enhancements);
                        }
                    }
                }
                Command::LeaveRoom if joining.is_some() => {
                    // the joining thread finds no one to hand the room to and drops it
                    joining = None;
                    platform::message(app, "Stopped joining the room.");
                }
                Command::LeaveRoom if room.is_some() => {
                    room = None;
                    _room_server = None;
                    if let Some(system) = &mut system {
                        system.room = None;
                    }
                    platform::message(app, "Left the room. The game runs without local wireless.");
                }
                Command::LeaveRoom => platform::message(app, "Not in a room."),
                Command::JoinRoom if room.is_some() => platform::message(app, "Already in a room. Leave it first."),
                Command::JoinRoom if joining.is_some() => platform::message(app, "Already joining a room."),
                Command::JoinRoom if !launch.rooms => platform::message(app, "Local wireless rooms are in the nightly build only."),
                Command::JoinRoom => {
                    // Off at launch still joins Room address, as the desktop's Join room does
                    let mut asked = settings.clone();
                    if asked.room_mode == crate::settings::RoomMode::Off {
                        asked.room_mode = crate::settings::RoomMode::Join;
                    }
                    joining = crate::room::open_in_background(&asked);
                    room_settings = asked;
                    platform::message(app, "Joining the room…");
                }
                Command::Restart => {
                    if let Some(sys) = system.as_mut() {
                        let _ = field_ctrl.restore_active_borrow(&mut sys.memory, pokexy_live::live_in_battle());
                    }
                    system = None;
                    if let Some(s) = &mut surface {
                        s.cpu_images = [None, None, None];
                    }
                    if let Some(s) = &mut second {
                        s.cpu_images = [None, None, None];
                    }
                    audio = None;
                    input = Input::default();
                    menu_soft_paused = false;
                    one_screen.reset();
                    overworld_entered_once = false;
                    dialogue_enter_streak = 0;
                    seen_fatal_errors = 0;
                    zero_game_secs = 0;
                    stall_reported = false;
                    touch_ctrl.set_dialogue_mode(false);
                    aspect_patcher.reset();
                    zone_tracker.reset();
                    patcher.reset();
                    field_ctrl.reset();
                    follower.clear();
                    wild_ctrl.clear();
                    scene3d_resume_cooldown = 0;
                    pokexy_map::clear();
                    pokexy_pc::clear();
                    pokexy_fashion::clear();
                    crate::pokexy_sprites::clear();
                    crate::pokexy_model_render::clear();
                    crate::pokexy_npc_icons::clear();
                    crate::pokexy_cry::clear();
                    active_aspect = None;
                    last_display_key = None;
                    prev_open_battle_tap = false;
                    subscreen_sync = None;
                    amie_switch_screen = false;
                    amie_switch_poll_div = 0;
                    pss_subscreen = false;
                    pss_poll_div = 0;
                    pss_shortcut = None;
                    touch_ctrl.clear();
                    bridge::clear_input();
                    next_frame = Instant::now();
                    platform::message(app, "Restarting game");
                }
                Command::Recalibrate => {
                    if let Some(sensors) = &mut sensors {
                        sensors.recalibrate();
                    }
                    platform::message(app, "Hold the device still briefly to recalibrate motion");
                }
                // each display shows one fixed screen, as geometry::display places them
                Command::CycleLayout if settings.dual_display && second.is_some() => {
                    platform::message(app, "Layout is fixed with two displays")
                }
                Command::Screenshot => match &mut system {
                    Some(system) => {
                        let top = system.read_screen_scaled(Screen::Top);
                        let bottom = system.read_screen_scaled(Screen::Bottom);
                        let (pixels, width, height) = crate::shot::both_screens((&top.0, top.1, top.2), (&bottom.0, bottom.1, bottom.2));
                        platform::screenshot(app, &pixels, width, height);
                    }
                    None => platform::message(app, "Screenshot failed: the game picture is not ready."),
                },
                Command::Swap | Command::CycleLayout => {
                    if matches!(command, Command::Swap) {
                        if pz_cfg.one_screen_mode && second.is_none() {
                            let shown = one_screen.toggle_manual(&pz_cfg);
                            platform::message(
                                app,
                                if shown { "Bottom screen shown" } else { "Bottom screen hidden" },
                            );
                        } else {
                            settings.swap_screens = !settings.swap_screens;
                        }
                    } else {
                        settings.layout = settings.layout.next();
                        platform::message(app, settings.layout.label());
                    }
                    last_display_key = None;
                    if let Some(surface) = &mut surface {
                        if !(pz_cfg.one_screen_mode && second.is_none()) {
                            surface.configure(&geometry::display(&settings, false, second.is_some()));
                        }
                    }
                    if let Some(external) = &mut second {
                        external.configure(&geometry::display(&settings, true, true));
                    }
                    input.state.touch = None;
                    input.finger = None;
                    touch_ctrl.clear();
                    bridge::clear_input();
                }
                Command::Save(slot) | Command::Load(slot) => {
                    if let Some(system) = &mut system {
                        if matches!(command, Command::Save(_)) {
                            let _ = field_ctrl.restore_active_borrow(
                                &mut system.memory,
                                pokexy_live::live_in_battle(),
                            );
                        } else {
                            field_ctrl.reset();
                        }
                        let id = system
                            .title
                            .as_ref()
                            .map(|title| title.program_id())
                            .unwrap_or(0);
                        let path = crate::storage::state_path(&launch.data, id, slot);
                        let result = if matches!(command, Command::Save(_)) {
                            system
                                .save_state()
                                .and_then(|bytes| crate::storage::save(&path, &bytes))
                        } else {
                            crate::storage::load(&path).and_then(|bytes| system.load_state(&bytes))
                        };
                        let what = if slot == 0 { "Quick state".to_string() } else { format!("Slot {slot}") };
                        let done = if matches!(command, Command::Save(_)) { "saved" } else { "loaded" };
                        match result {
                            Ok(()) => platform::message(app, &format!("{what} {done}")),
                            Err(error) => platform::message(app, &format!("{what} not {done}: {error}")),
                        }
                        audio = None;
                        input = Input::default();
                        bridge::clear_input();
                        next_frame = Instant::now();
                    } else {
                        platform::message(app, "Game has not started yet");
                    }
                }
            }
        }
        // a title waiting on the software keyboard gets an Android text dialog
        if let Some(system) = &mut system {
            if let Some((text, button)) = bridge::keyboard_answer() {
                let refused = system.keyboard_request().is_some_and(|request| {
                    button + 1 >= request.buttons.len() && !request.accepts(&text)
                });
                if refused {
                    keyboard_shown = false;
                } else {
                    system.answer_keyboard(&text, button);
                }
                keyboard_refused = refused;
            }
            match system.keyboard_request() {
                Some(request) if !keyboard_shown => {
                    platform::show_keyboard(app, request, keyboard_refused);
                    keyboard_shown = true;
                }
                None => (keyboard_shown, keyboard_refused) = (false, false),
                _ => {}
            }
        }
        if let Some(window) = bridge::second_surface() {
            second = None;
            if settings.dual_display {
                if let Some(window) = window {
                    match Surface::new(
                        window,
                        &geometry::display(&settings, true, true),
                        driver.entry.clone(),
                    ) {
                        Ok(mut external) => {
                            external.load_picture_shader(app);
                            second = Some(external);
                        }
                        Err(error) => {
                            platform::message(app, &format!("Second display unavailable: {error}"));
                            platform::close_second_display(app);
                        }
                    }
                }
            }
            if let Some(main) = &mut surface {
                main.configure(&geometry::display(&settings, false, second.is_some()));
            }
            input.state.touch = None;
            input.finger = None;
            bridge::clear_input();
        }
        if let Some(sensors) = &mut sensors {
            sensors.set_active(
                resumed && focused && !paused && settings.motion_enabled && surface.is_some(),
            );
        }
        if let Some(error) = failure.take() {
            return Err(error);
        }
        if destroy {
            break;
        }
        if let Some(sys) = system.as_mut() {
            if let Some(title) = sys.title.as_ref() {
                pokexy_map::sync_zone_map(
                    title,
                    pokexy_live::live_zone_id(),
                    pokexy_live::live_player_pose().map(|p| (p.tile_x, p.tile_y)),
                );
            }
            if pokexy_pc::has_pending_command() || pokexy_live::has_pending_menu_command() {
                let _ = field_ctrl.restore_active_borrow(
                    &mut sys.memory,
                    pokexy_live::live_in_battle(),
                );
            }
            if let Some(msg) = pokexy_pc::process_pc_commands(
                &mut sys.memory,
                pokexy_live::live_in_battle(),
                pokexy_live::live_zone_id(),
            ) {
                platform::message(app, &msg);
            }
            if let Some(msg) = pokexy_live::process_menu_commands(
                &mut sys.memory,
                pokexy_live::live_in_battle(),
            ) {
                platform::message(app, &msg);
            }
            if let Some(msg) = pokexy_fashion::process_fashion_commands(
                &mut sys.memory,
                pokexy_live::live_in_battle(),
                pokexy_live::live_zone_id(),
            ) {
                platform::message(app, &msg);
            }
        }
        if !(resumed && (focused || menu_soft_paused) && !paused && surface.is_some()) {
            continue;
        }
        let s = surface.as_mut().unwrap();
        if system.is_none() {
            let device = s.presenter.shared_device();
            if settings.custom_driver && settings.hardware_renderer && device.is_none() {
                return Err("The selected custom driver cannot supply the Vulkan device required by this renderer. Choose Software 3D rendering or System driver.".into());
            }
            s.shared = device.is_some() && !settings.gpu_readback;
            let addons = launch.addons.as_ref().map(|(dir, id)| crate::addons::find(dir, *id)).unwrap_or_default();
            if !addons.problems.is_empty() {
                platform::message(app, &format!("Not used: {}.", addons.problems.join("; ")));
            }
            let config = Config {
                update: addons.update,
                dlc: addons.dlc,
                dlp_child: addons.dlp_child,
                recompiled: settings.aot.then(|| launch.code.clone()),
                require_recompiled: settings.aot,
                new3ds: settings.new_3ds,
                language: settings.language as u8,
                slider_3d: settings.slider_3d,
                skip_idle_loops: settings.skip_idle_loops,
                request_wait_idle: settings.request_wait_idle,
                interpolate: settings.interpolate_on_main(second.is_some()) && s.shared,
                data_dir: Some(launch.data.clone()),
                hardware_renderer: settings.hardware_renderer,
                texture_packs: launch.texture_packs,
                resolution: launch.resolution,
                device,
                ..Config::default()
            };
            let mut loaded = zakuro_core::loader::load_with_title_hook(&launch.game, config, |title, data_dir| {
                let mod_dir = data_dir.map(|d| zakuro_core::mods::dir(d, title.program_id()));
                crate::pokexy_qol::apply_romfs_qol(title, mod_dir.as_deref(), &pz_cfg);
                if let Some(dir) = files_dir.as_deref().or(data_dir) {
                    crate::pokexy_dex::build_and_cache_dex(title, dir, &pz_cfg, settings.language as u8);
                }
                crate::pokexy_sprites::attach_title(title);
                crate::pokexy_model_render::attach_title(title);
                crate::pokexy_npc_icons::attach_title(title);
                crate::pokexy_cry::attach_title(title);
                crate::pokexy_sfx::ensure_extracted_from_title(
                    title,
                    files_dir.as_deref().or(data_dir),
                );
                follower.attach_title(title, files_dir.as_deref().or(data_dir));
                wild_ctrl.attach_title(title);
            })
            .map_err(|e| e.to_string())?;
            loaded.set_clock_override(pz_cfg.clock_override_hour_min());
            loaded.set_cpu_clock_percent(pz_cfg.cpu_clock_percent());
            if settings.region >= 0 {
                loaded.config.region = settings.region as u8;
            }
            // dump_textures: each new texture as a PNG in the app's external folder, which a computer
            // reaches over USB (Android/data/<package>/files), else under the game's data folder
            let base = app.external_data_path().unwrap_or_else(|| launch.data.clone());
            let dump = loaded.title.as_ref().filter(|_| settings.dump_textures).map(|title| base.join("dump/textures").join(format!("{:016X}", title.program_id())));
            if let Some(dump) = &dump {
                log::info!("saving textures to {}", dump.display());
            }
            zakuro_gpu::pack::set_dump_folder(dump);
            if let Some(room) = &room {
                link_room(&mut loaded, room, &room_settings, &launch);
            }
            // the handheld's microphone only when chosen; Game asked for RECORD_AUDIO, refused it hears silence
            let listen = (settings.microphone == crate::settings::MicrophoneSource::Device).then_some(crate::audio::listen as crate::input::Listen);
            loaded.microphone = Some(Box::new(crate::input::BlowMicrophone::new(blowing.clone(), listen)));
            // without a picture the cameras see black, as before
            if let Some(path) = &launch.camera {
                match crate::camera::load(path) {
                    Ok(picture) => {
                        log::info!("the cameras see the chosen picture");
                        loaded.camera = Some(Box::new(picture));
                    }
                    Err(error) => platform::message(app, &format!("Camera picture not used: {error}")),
                }
            }
            // The loader selected only enhancements matching this title/build.
            for cheat in loaded.cheats.iter_mut().filter(|cheat| cheat.builtin) {
                cheat.enabled = settings.enhancements.contains(&cheat.name);
            }
            // the loader's line counts only the core config; these are the ones that run
            let on: Vec<&str> = loaded.cheats.iter().filter(|cheat| cheat.builtin && cheat.enabled).map(|cheat| cheat.name.as_str()).collect();
            if !on.is_empty() {
                log::info!("enhancements on from this game's settings: {}", on.join(", "));
            }
            for name in &settings.enhancements {
                if !loaded
                    .cheats
                    .iter()
                    .any(|cheat| cheat.builtin && &cheat.name == name)
                {
                    platform::message(
                        app,
                        &format!("Enhancement unavailable for this title/build: {name}"),
                    );
                }
            }
            let available: Vec<_> = loaded
                .cheats
                .iter()
                .filter(|cheat| cheat.builtin)
                .take(32)
                .map(
                    |cheat| serde_json::json!({"name": cheat.name, "note": cheat.notes.join("\n")}),
                )
                .collect();
            let metadata = serde_json::to_vec(&available).map_err(|e| e.to_string())?;
            if metadata.len() <= 64 * 1024 {
                if let Err(error) = crate::storage::save(
                    &launch.data.join("available-enhancements.json"),
                    &metadata,
                ) {
                    platform::message(
                        app,
                        &format!("Could not publish available enhancements: {error}"),
                    );
                }
            }
            if settings.interpolate
                && (!settings.interpolate_on_main(second.is_some())
                    || !s.shared
                    || !loaded.gpu.interpolates())
            {
                platform::message(app, "Frame interpolation requires shared GPU presentation");
            }
            if settings.hardware_renderer && !loaded.gpu.draws_on_gpu() {
                return Err("Could not start the Vulkan hardware renderer. Select Software 3D rendering to troubleshoot, or use a compatible Vulkan 1.3 driver.".into());
            }
            if !loaded.gpu.shows_directly() {
                log::warn!("Vulkan renderer is not sharing the presentation device");
            }
            // Built here, not at the first picture: the build takes ~0.5 s on the presenting thread.
            // A top picture of another size rebuilds it there.
            // ponytail: stereo 3D is not known at load time, so a 3D game may still prebuild a graph it never uses.
            if settings.frame_generation && settings.frame_generation_prebuild && display_paced && s.shared && settings.frame_cap == 60 && loaded.gpu.draws_on_gpu() {
                if let Some(options) = &frame_generation {
                    s.presenter.prebuild_frame_generation(options, loaded.gpu.scaled(Screen::Top.width()), loaded.gpu.scaled(Screen::Top.height()));
                }
            }
            system = Some(loaded);
            next_frame = Instant::now();
            hold = settings.warm_before_start.then(Instant::now);
        }
        // the first frame waits for the launch warm-up (30 s at most), the window staying alive meanwhile
        if let Some(since) = hold {
            use std::sync::atomic::Ordering::Relaxed;
            let left = zakuro_gpu::WARM_LEFT.each_ref().map(|n| n.load(Relaxed));
            if left != [0, 0] && since.elapsed() < WARM_HOLD_CAP {
                platform::stats(app, &format!("Preparing shaders... {} left", left[0] + left[1]));
                next_frame = Instant::now() + Duration::from_millis(100);
                continue;
            }
            let queued = zakuro_gpu::WARM_QUEUED.each_ref().map(|n| n.load(Relaxed));
            log::info!("held the first frame {:?} for shader warm-up: programs {}/{} warmed, pipelines {}/{} warmed{}",
                since.elapsed(), queued[0].saturating_sub(left[0]), queued[0], queued[1].saturating_sub(left[1]), queued[1],
                if left == [0, 0] { "" } else { " (cap reached)" });
            platform::stats(app, "");
            hold = None;
            next_frame = Instant::now();
        }
        if Instant::now() + Duration::from_millis(2) < next_frame {
            continue;
        }
        // FIFO already waits for vsync; spinning here would only burn the main core.
        if !(s.presenter.waits_for_display() && display_paced) {
            while Instant::now() < next_frame {
                std::thread::yield_now();
            }
        }
        if pokexy_config::take_reload() {
            if let Some(dir) = files_dir.as_deref() {
                pz_cfg = PokeZConfig::load(dir);
                last_display_key = None;
                if let Some(sys) = system.as_mut() {
                    sys.set_clock_override(pz_cfg.clock_override_hour_min());
                    sys.set_cpu_clock_percent(pz_cfg.cpu_clock_percent());
                }
            }
        }
        let arena_mode = one_screen.effective_scene() == one_screen::SceneKind::SuperTrainingArena
            && pz_cfg.one_screen_mode
            && pz_cfg.native_gen6_ui;
        touch_ctrl.set_arena_stick_only(arena_mode);
        touch_ctrl.set_dialogue_mode(dialogue_enter_streak >= 4);
        let eff_touch_vis = one_screen.effective_touch_visible(&pz_cfg);
        input.read(app, Some(s), &settings, &mut touch_ctrl, &pz_cfg, eff_touch_vis, arena_mode);
        apply_touch_actions(app, &mut touch_ctrl, &mut pz_cfg, files_dir.as_deref(), &mut ff_active, &mut one_screen);
        let motion = if settings.motion_enabled {
            sensors.as_mut().and_then(|s| s.sample(rotation))
        } else {
            None
        };
        let system = system.as_mut().unwrap();
        one_screen.drain_requests();
        one_screen.update_cros(
            system.cro.modules.iter().map(|m| m.name.as_str()),
            pz_cfg.one_screen_mode && pz_cfg.native_gen6_ui,
        );
        let early_eff = one_screen.effective_scene();
        if !pz_cfg.one_screen_mode
            || !pz_cfg.native_gen6_ui
            || one_screen.bottom_visible(&pz_cfg)
            || early_eff == one_screen::SceneKind::Battle
            || one_screen.x_menu_open()
            || one_screen::is_save_dialog_active()
        {
            dialogue_enter_streak = 0;
            touch_ctrl.set_dialogue_mode(false);
        }
        let mut virtual_input = bridge::input();
        let touch_pad_bits = touch_ctrl.take_pad_bits();
        if one_screen.effective_touch_visible(&pz_cfg) {
            virtual_input.buttons |= touch_pad_bits;
            if virtual_input.sticks[0].is_none() {
                virtual_input.sticks[0] = touch_ctrl.circle();
            }
        }
        // Java runs them: quick load confirms first, saving takes the thumbnail.
        for hotkey in input.hotkeys(&settings, &virtual_input) {
            platform::hotkey(app, hotkey);
        }
        if let Some(on) = input.toggle_fast_forward(&settings, &virtual_input) {
            ff_active = on;
            platform::message(app, if on { "Fast-forward on" } else { "Fast-forward off" });
        }
        let held_ff = input.fast_forward(&settings, &virtual_input);
        let speed = if menu_soft_paused {
            100
        } else if ff_active {
            pz_cfg.fast_forward_percent()
        } else if held_ff {
            settings.fast_forward_speed
        } else {
            settings.speed_limit
        };
        if speed != effective_speed {
            effective_speed = speed;
            let mut paced = settings.clone();
            paced.speed_limit = speed;
            emulation_interval = paced.emulation_interval(frame_time);
            display_paced = speed == 100 && settings.frame_cap == 60;
            next_frame = Instant::now();
            let target = if emulation_interval.is_zero() || emulation_interval < frame_time / 2 {
                frame_time / 2
            } else {
                emulation_interval
            };
            platform::start_performance_hints(app, target.as_nanos() as i64);
            log::info!("Fast-forward speed changed: {}%", speed);
        }
        system.set_dsp_realtime_pacing(effective_speed != 100);
        let interpolate = settings.interpolate_on_main(second.is_some())
            && s.shared
            && system.gpu.shows_directly()
            && display_paced
            && !menu_soft_paused;
        if system.gpu.interpolates() != interpolate {
            system.set_interpolation(interpolate);
        }
        let ff_skip_eligible =
            ff_active && pz_cfg.fast_forward_frame_skip && !menu_soft_paused && !display_paced;
        let cur_rendered_top = system.gpu.rendered_top_frames;
        if cur_rendered_top != ff_last_rendered_top {
            ff_last_rendered_top = cur_rendered_top;
            ff_rendered_for_present = true;
            ff_unrendered_vblanks = 0;
        }
        let skip_render =
            if ff_skip_eligible && ff_rendered_for_present && Instant::now() < next_present && ff_skip_streak < 2 {
                ff_skip_streak += 1;
                true
            } else {
                ff_skip_streak = 0;
                if ff_skip_eligible && !ff_rendered_for_present {
                    ff_unrendered_vblanks = ff_unrendered_vblanks.saturating_add(1);
                } else {
                    ff_unrendered_vblanks = 0;
                }
                false
            };
        system.gpu.set_skip_rendering(skip_render);
        blowing.store(input.held(&settings, &virtual_input, Binding::Blow), std::sync::atomic::Ordering::Relaxed);
        let mut configured = input.configured(&settings, &virtual_input, motion);
        one_screen.observe_buttons(
            configured.buttons.bits(),
            configured.touch,
            pz_cfg.one_screen_mode && pz_cfg.native_gen6_ui,
        );
        if let (Some(external), Some((x, y, width, height))) = (&second, bridge::second_touch()) {
            configured.touch =
                geometry::touch(&external.settings, width, height, x, y).or(configured.touch);
        }
        let (ww, wh) = (s.window.0.width().max(1) as f32, s.window.0.height().max(1) as f32);
        let want_fs = pz_cfg.one_screen_mode && pz_cfg.full_screen_3d && second.is_none();
        let raw_scene = one_screen.scene();
        let in_battle_scene = raw_scene == one_screen::SceneKind::Battle;
        let allow_battle_flag =
            raw_scene.allows_battle_flag() && (in_battle_scene || overworld_entered_once);
        let in_battle = in_battle_scene || (allow_battle_flag && pokexy_live::live_in_battle());
        let win_aspect = ww / wh;
        let cam_target_aspect = if in_battle
            && pz_cfg.one_screen_mode
            && pz_cfg.native_gen6_ui
            && !one_screen.bottom_visible(&pz_cfg)
            && win_aspect < 1.55
        {
            (win_aspect / 0.771).clamp(5.0 / 3.0, 2.20)
        } else {
            win_aspect
        };
        active_aspect = aspect_patcher.sync(&mut system.memory, want_fs, cam_target_aspect);
        if in_battle_scene
            && pz_cfg.one_screen_mode
            && pz_cfg.native_gen6_ui
            && !one_screen.bottom_visible(&pz_cfg)
            && configured.touch.is_none()
            && !field_ctrl.is_macro_busy()
        {
            let open_tap = touch_ctrl.stylus_window_pos().is_some();
            if open_tap && !prev_open_battle_tap {
                pokexy_field::request_ui_action_if_idle(32);
            }
            prev_open_battle_tap = open_tap;
        } else {
            prev_open_battle_tap = false;
        }
        if pokexy_live::has_pending_menu_command() {
            let _ = field_ctrl.restore_active_borrow(&mut system.memory, in_battle);
            if let Some(msg) = pokexy_live::process_menu_commands(&mut system.memory, in_battle) {
                platform::message(app, &msg);
            }
        }
        let user_active = !configured.buttons.is_empty() || configured.touch.is_some();
        let raw_bottom_visible = one_screen.bottom_visible(&pz_cfg);
        let field_toast = {
            let (battle_hook, field_hook) = patcher.hooks_mut();
            field_ctrl.sync_before_frame(
                &mut system.memory,
                battle_hook,
                field_hook,
                &pz_cfg,
                in_battle,
                raw_bottom_visible,
            )
        };
        if let Some(msg) = field_toast.and_then(|m| patcher.process_external_toast(m, system, in_battle)) {
            platform::message(app, &msg);
        }
        let sync_req = one_screen::take_subscreen_tab_sync();
        if sync_req != 0 {
            subscreen_sync = Some((sync_req, 3, if field_ctrl.is_macro_busy() { 22 } else { 3 }));
        }
        if one_screen::sheet3_mode() == 0 || in_battle {
            subscreen_sync = None;
        } else if let Some((desired, retries, cooldown)) = subscreen_sync {
            if one_screen.scene() == one_screen::SceneKind::Overworld && !field_ctrl.is_macro_busy() {
                if cooldown > 0 {
                    subscreen_sync = Some((desired, retries, cooldown - 1));
                } else {
                    let bottom = system.read_screen_scaled(Screen::Bottom);
                    let detected =
                        one_screen::classify_overworld_subscreen_rgba(&bottom.0, bottom.1, bottom.2);
                    if detected == Some(desired) {
                        subscreen_sync = None;
                    } else if retries > 0 {
                        let go_right = if retries == 1 {
                            true
                        } else {
                            detected
                                .and_then(|c| one_screen::choose_subscreen_tab_arrow(c, desired))
                                .unwrap_or(true)
                        };
                        pokexy_field::request_ui_action(if go_right { 55 } else { 54 });
                        subscreen_sync = Some((desired, retries - 1, 28));
                    } else {
                        subscreen_sync = None;
                    }
                }
            }
        }
        let sc_req = one_screen::take_pss_shortcut();
        if sc_req != 0 {
            pss_shortcut = Some((sc_req, 8, 2));
        }
        if one_screen::sheet3_mode() != 1 || in_battle {
            pss_shortcut = None;
        } else if let Some((target, steps_left, cooldown)) = pss_shortcut {
            if subscreen_sync.is_none() && !field_ctrl.is_macro_busy() {
                if cooldown > 0 {
                    pss_shortcut = Some((target, steps_left, cooldown - 1));
                } else if steps_left == 0 {
                    pss_shortcut = None;
                } else if one_screen.scene() != one_screen::SceneKind::Overworld {
                    field_ctrl.enqueue_button_tap(PadState::B);
                    pss_shortcut = Some((target, steps_left - 1, 24));
                } else if one_screen.effective_scene() == one_screen::SceneKind::PssOffline {
                    let bottom = system.read_screen_scaled(Screen::Bottom);
                    let state = one_screen::classify_pss_screen_rgba(&bottom.0, bottom.1, bottom.2);
                    pss_subscreen = state != one_screen::PssScreenState::MainHub;
                    match state {
                        one_screen::PssScreenState::MainHub => {
                            field_ctrl.enqueue_touch_tap(160, 14);
                            pss_shortcut = Some((target, steps_left - 1, 24));
                        }
                        one_screen::PssScreenState::MenuPage1 => {
                            if target == 2 {
                                field_ctrl.enqueue_touch_tap(229, 194);
                                pss_shortcut = None;
                            } else {
                                field_ctrl.enqueue_touch_tap(308, 116);
                                pss_shortcut = Some((target, steps_left - 1, 22));
                            }
                        }
                        one_screen::PssScreenState::MenuPage2 => {
                            let pt = match target {
                                1 => Some((89, 123)),
                                3 => Some((89, 194)),
                                4 => Some((229, 194)),
                                _ => None,
                            };
                            if let Some((tx, ty)) = pt {
                                field_ctrl.enqueue_touch_tap(tx, ty);
                                pss_shortcut = None;
                            } else {
                                field_ctrl.enqueue_touch_tap(12, 116);
                                pss_shortcut = Some((target, steps_left - 1, 22));
                            }
                        }
                        one_screen::PssScreenState::Subscreen => {
                            field_ctrl.enqueue_button_tap(PadState::B);
                            pss_shortcut = Some((target, steps_left - 1, 22));
                        }
                    }
                }
            }
        }
        if !skip_render
            && one_screen.scene() == one_screen::SceneKind::Overworld
            && one_screen.effective_scene() == one_screen::SceneKind::PssOffline
            && !field_ctrl.is_macro_busy()
            && subscreen_sync.is_none()
            && pss_shortcut.is_none()
        {
            if pss_poll_div == 0 {
                let bottom = system.read_screen_scaled(Screen::Bottom);
                pss_subscreen = one_screen::classify_pss_screen_rgba(&bottom.0, bottom.1, bottom.2)
                    != one_screen::PssScreenState::MainHub;
                pss_poll_div = 8;
            } else {
                pss_poll_div -= 1;
            }
        } else if !skip_render && pss_shortcut.is_none() {
            pss_subscreen = false;
            pss_poll_div = 0;
        }
        if !skip_render
            && one_screen.scene() == one_screen::SceneKind::Overworld
            && one_screen.effective_scene() == one_screen::SceneKind::Amie
            && !field_ctrl.is_macro_busy()
            && subscreen_sync.is_none()
        {
            if amie_switch_poll_div == 0 {
                let bottom = system.read_screen_scaled(Screen::Bottom);
                amie_switch_screen =
                    one_screen::detect_amie_switch_screen_rgba(&bottom.0, bottom.1, bottom.2);
                amie_switch_poll_div = 10;
            } else {
                amie_switch_poll_div -= 1;
            }
        } else if !skip_render {
            amie_switch_screen = false;
            amie_switch_poll_div = 0;
        }
        configured.touch = one_screen::filter_sheet3_overworld_touch(
            configured.touch,
            one_screen.scene() == one_screen::SceneKind::Overworld,
            one_screen.effective_scene(),
            amie_switch_screen,
            pss_subscreen,
        );
        if !menu_soft_paused {
            field_ctrl.apply_macro_input(&mut configured, user_active);
            if one_screen.scene() == one_screen::SceneKind::TownMap {
                if let Some((tx, ty)) = configured.touch {
                    one_screen::publish_town_map_touch(tx, ty);
                }
            }
        }
        one_screen.drain_requests();
        let eff_scene = one_screen.effective_scene();
        let raw_overworld = one_screen.scene() == one_screen::SceneKind::Overworld;
        let live_zone = pokexy_live::live_zone_id();
        let (battle_hook_ro, field_hook_ro) = patcher.hooks();
        if !overworld_entered_once
            && raw_overworld
            && live_zone >= 0
            && (!field_hook_ro.is_installed() || field_hook_ro.is_field_menu_live())
        {
            overworld_entered_once = true;
        }
        let overworld_ready = raw_overworld && overworld_entered_once && live_zone >= 0;
        let battle_prompt_state = battle_hook_ro.prompt_state_code();
        let waza_forget_live = battle_hook_ro.is_waza_forget_live();
        let active_player_bpp = if in_battle {
            battle_hook_ro.active_player_btlpoke_ptr(&mut system.memory)
        } else {
            None
        };
        let active_enemy_bpp = if in_battle {
            battle_hook_ro.active_enemy_btlpoke_ptr(&mut system.memory)
        } else {
            None
        };
        let sync_toast = zone_tracker.sync(
            &mut system.memory,
            in_battle_scene,
            allow_battle_flag,
            active_player_bpp,
            active_enemy_bpp,
            |mem| {
                if in_battle {
                    patcher.hooks().0.live_battle_party_overlay_with_species(mem)
                } else {
                    None
                }
            },
            |mem| {
                if in_battle {
                    patcher.hooks().0.live_battle_field_snapshot(mem)
                } else {
                    None
                }
            },
            |mem, ow_party| in_battle && patcher.hooks().0.is_rental_player_party(mem, ow_party),
            &pz_cfg,
            active_aspect.unwrap_or(5.0 / 3.0),
        );
        if let Some(msg) = sync_toast {
            platform::message(app, &msg);
        }
        one_screen::publish_ui_state(
            in_battle,
            one_screen.x_menu_open(),
            one_screen.bottom_visible(&pz_cfg),
            field_ctrl.is_macro_busy(),
            eff_scene,
            field_ctrl.is_fly_mode_active(),
            raw_overworld,
            amie_switch_screen,
            pss_subscreen,
            overworld_ready,
            battle_prompt_state,
            waza_forget_live,
        );
        if let Some(msg) = pokexy_fashion::maybe_auto_equip_grayscale_boy(
            &mut system.memory,
            pz_cfg.grayscale_custom_boy,
            in_battle,
            pokexy_live::live_zone_id(),
        ) {
            platform::message(app, &msg);
        }
        let pose = pokexy_live::live_player_pose();
        let raw_suppress_3d = in_battle
            || eff_scene != one_screen::SceneKind::Overworld
            || one_screen::is_save_dialog_active()
            || one_screen::is_profile_app_active();
        if raw_suppress_3d {
            scene3d_resume_cooldown = 6;
        } else {
            scene3d_resume_cooldown = scene3d_resume_cooldown.saturating_sub(1);
        }
        let suppress_overworld_3d = raw_suppress_3d || scene3d_resume_cooldown > 0 || menu_soft_paused;
        let a_pressed = (configured.buttons.bits() & 1) != 0;
        let mut instances = Vec::with_capacity(7);
        let mut move_x = configured.circle_x;
        let mut move_z = -configured.circle_y;
        if configured.buttons.contains(PadState::RIGHT) {
            move_x += 1.0;
        }
        if configured.buttons.contains(PadState::LEFT) {
            move_x -= 1.0;
        }
        if configured.buttons.contains(PadState::UP) {
            move_z -= 1.0;
        }
        if configured.buttons.contains(PadState::DOWN) {
            move_z += 1.0;
        }
        let move_len = (move_x * move_x + move_z * move_z).sqrt();
        let player_input_xz = if move_len >= 0.25 {
            Some([move_x / move_len, move_z / move_len])
        } else {
            None
        };
        let (w_insts, wild_cmd, wild_toast, wild_nudge) = if menu_soft_paused {
            let cmd = if in_battle {
                crate::pokexy_wild::WildEncounterCommand::Vanilla
            } else {
                crate::pokexy_wild::WildEncounterCommand::Suppress
            };
            (Vec::new(), cmd, None, None)
        } else {
            let in_cutscene_or_event = patcher.hooks().1.is_event_manager_active()
                || eff_scene == one_screen::SceneKind::Cutscene;
            if let Some(f_inst) = follower.step_frame(
                system.gpu.scene3d_stats(),
                &pz_cfg,
                suppress_overworld_3d,
                in_cutscene_or_event,
                a_pressed,
                player_input_xz,
            ) {
                instances.push(f_inst);
            }
            if let Some((cry_sp, cry_form)) = follower.take_pending_cry() {
                platform::play_pokemon_cry(app, cry_sp, cry_form);
            }
            wild_ctrl.step_frame(
                follower.library_mut(),
                pose,
                &pz_cfg,
                suppress_overworld_3d,
                player_input_xz,
                patcher.wild_hook_status(),
            )
        };
        let mut wild_grass_actors = Vec::with_capacity(8);
        let follower_actor = if !suppress_overworld_3d {
            follower.active_grass_actor()
        } else {
            None
        };
        if !suppress_overworld_3d {
            if let Some(p) = pose {
                wild_ctrl.collect_ground_grass_actors(
                    [p.world_x, p.world_y, p.world_z],
                    &mut wild_grass_actors,
                );
            }
        }
        let kusa_suppressed = in_battle
            || patcher.hooks().1.is_event_manager_active()
            || eff_scene == one_screen::SceneKind::Cutscene
            || matches!(live_zone, 63..=70);
        let native_kusa_live = patcher.hooks_mut().1.sync_native_kusa_actors(
            &mut system.memory,
            kusa_suppressed,
            overworld_ready && !suppress_overworld_3d,
            follower_actor,
            &wild_grass_actors,
        );
        wild_ctrl.set_native_kusa_active(native_kusa_live);
        if !kusa_suppressed
            && overworld_ready
            && (!native_kusa_live || wild_ctrl.has_pending_kusa_op())
            && wild_ctrl.has_pending_kusa_op()
        {
            let fm_ptr = patcher.hooks_mut().1.last_field_menu_ptr();
            if let Some(kusa_mgr) = crate::pokexy_field_hook::read_kusa_mgr_with_menu(
                &mut system.memory,
                pokexy_live::live_ram_delta(),
                fm_ptr,
            ) {
                if let Some((hide, pos)) = wild_ctrl.pop_kusa_op() {
                    let (_, field_hook) = patcher.hooks_mut();
                    if !field_hook.try_dispatch_kusa_tile(
                        &mut system.memory,
                        kusa_mgr,
                        hide,
                        pos,
                    ) {
                        wild_ctrl.push_front_kusa_op((hide, pos));
                    }
                }
            }
        }
        if menu_soft_paused {
            system.set_input(zakuro_core::services::hid::InputState::default());
        } else {
            if let Some([nx, ny]) = wild_nudge {
                if configured.buttons.is_empty()
                    && configured.touch.is_none()
                    && player_input_xz.is_none()
                {
                    configured.circle_x = nx;
                    configured.circle_y = ny;
                }
            }
            system.set_input(configured);
        }
        instances.extend(w_insts);
        if let Some(msg) = wild_toast {
            platform::message(app, &msg);
        }
        let hint = match pose {
            Some(p) if !instances.is_empty() && !suppress_overworld_3d && !skip_render => {
                zakuro_gpu::scene3d::Scene3DCameraHint {
                    player_world_pos: [p.world_x, p.world_y, p.world_z],
                    enabled: true,
                }
            }
            _ => zakuro_gpu::scene3d::Scene3DCameraHint::default(),
        };
        let scene_instances = if skip_render { Vec::new() } else { instances };
        system.gpu.set_scene3d(hint, scene_instances);
        patcher.sync_before_frame(system, &pz_cfg, in_battle, wild_cmd);
        one_screen::set_boot_skip_active(patcher.is_boot_skip_active());
        if let Some(msg) = patcher.take_boot_skip_toast() {
            platform::message(app, &msg);
        }
        while let Some(msg) = patcher.take_hook_toast() {
            platform::message(app, &msg);
        }
        if benchmark_frames == 0 {
            benchmark_start = Instant::now();
        }
        let core_start = Instant::now();
        for part in &zakuro_gpu::FRAME_NS {
            part.store(0, std::sync::atomic::Ordering::Relaxed);
        }
        let cycles_before = system.cpu.cycles;
        let outcome = system.run_frame();
        if system.gpu.rendered_top_frames != ff_last_rendered_top {
            ff_last_rendered_top = system.gpu.rendered_top_frames;
            ff_rendered_for_present = true;
            ff_unrendered_vblanks = 0;
        }
        patcher.sync_after_frame(system, &pz_cfg, in_battle);
        while let Some(msg) = patcher.take_hook_toast() {
            platform::message(app, &msg);
        }
        let event_mgr_active = patcher.hooks().1.is_event_manager_active();
        let dialogue_eligible = pz_cfg.one_screen_mode
            && pz_cfg.native_gen6_ui
            && !one_screen.bottom_visible(&pz_cfg)
            && !in_battle
            && !one_screen.x_menu_open()
            && !one_screen::is_save_dialog_active();
        if dialogue_eligible && eff_scene == one_screen::SceneKind::Cutscene {
            dialogue_enter_streak = 4;
        } else if dialogue_eligible
            && eff_scene == one_screen::SceneKind::Overworld
            && event_mgr_active
        {
            dialogue_enter_streak = dialogue_enter_streak.saturating_add(1).min(4);
        } else {
            dialogue_enter_streak = 0;
        }
        touch_ctrl.set_dialogue_mode(dialogue_enter_streak >= 4);
        let cycles = system.cpu.cycles.saturating_sub(cycles_before);
        stats_cycles += cycles;
        benchmark_cycles += cycles;
        let work = core_start.elapsed();
        core_time += work;
        // Emulation work only: under FIFO the present below includes the vsync wait,
        // which would read as a full 16.7 ms frame and over-boost the clocks.
        platform::report_frame(app, work.as_nanos() as i64);
        worst_core = worst_core.max(core_start.elapsed());
        let sound = system.take_audio();
        if audio.as_ref().is_some_and(Audio::disconnected) {
            audio = None;
        }
        if audio.is_none() && Instant::now() >= retry_audio {
            audio = Audio::open(settings.audio_queue_managed, settings.low_latency_audio)
                .inspect_err(|e| log::warn!("AAudio: {e}"))
                .ok();
            retry_audio = Instant::now() + Duration::from_secs(2);
        }
        let effective_gain = if pokexy_live::live_audio_muted(settings.mute) {
            0.0
        } else {
            settings.volume.clamp(0.0, 1.0)
        };
        CURRENT_AUDIO_GAIN_BITS.store(effective_gain.to_bits(), std::sync::atomic::Ordering::Relaxed);
        if let Some(audio) = &audio {
            if !sound.is_empty() {
                audio.push(&sound, effective_gain);
            }
        }
        match outcome {
            FrameOutcome::Completed => {}
            FrameOutcome::Exited => break,
            FrameOutcome::Faulted => return Err(format!("game faulted: {}", system.debug_output)),
        }
        let present_start = Instant::now();
        // Under FIFO the display is the cap; a timer gate would drop frames that arrive a hair early.
        // fast-forward and other frame caps go without: the panel paces the generated pictures
        let failed = s.presenter.frame_generation_failed();
        if failed && !told_frame_generation_failed {
            told_frame_generation_failed = true;
            platform::message(app, "Frame generation could not start on this device or driver. The game goes on without it.");
        }
        let generating = settings.frame_generation
            && !failed
            && display_paced
            && s.shared
            && settings.frame_cap == 60
            && !menu_soft_paused;
        let generation = frame_generation.as_ref().filter(|_| generating);
        s.presenter.set_frame_generation(generation);
        s.set_rate(generation.map_or(60.0, |options| options.per_tick() as f32 * 60.0));
        s.presenter.set_vsync((settings.vsync_pacing || generating) && display_paced && !menu_soft_paused);
        s.presenter.set_short_queue(settings.short_vsync_queue);
        let vsync = s.presenter.waits_for_display() && display_paced && !menu_soft_paused;
        let want_present = if ff_skip_eligible {
            present_start >= next_present
                && !skip_render
                && (ff_rendered_for_present || ff_unrendered_vblanks >= 4)
        } else {
            vsync || present_start >= next_present
        };
        if want_present {
            let (ww, wh) = (s.window.0.width().max(1) as f32, s.window.0.height().max(1) as f32);
            let safe = bridge::safe_rect(ww, wh);
            let sub_visible = one_screen.bottom_visible(&pz_cfg);
            let eff_scene = one_screen.effective_scene();
            let raw_overworld = one_screen.scene() == one_screen::SceneKind::Overworld;
            if second.is_none() {
                let desired = one_screen::effective_display(
                    &geometry::display(&settings, false, false),
                    ww as u32,
                    wh as u32,
                    &pz_cfg,
                    sub_visible,
                    active_aspect,
                    eff_scene,
                    raw_overworld,
                );
                one_screen::sync_scene_rects(&desired, ww as u32, wh as u32, eff_scene);
                let key = display_key(&desired);
                if last_display_key != Some(key) {
                    s.configure(&desired);
                    last_display_key = Some(key);
                }
            }
            touch_ctrl.set_rail_visible(
                !one_screen.x_menu_open()
                    && eff_scene != one_screen::SceneKind::TownMap
                    && eff_scene != one_screen::SceneKind::PhotoReview
                    && !eff_scene.is_sheet3_scene()
                    && !eff_scene.is_dual_bottom_primary()
                    && !eff_scene.is_dual_top_stack(),
            );
            touch_ctrl.set_pip_btn_visible(!pz_cfg.one_screen_mode || sub_visible);
            touch_ctrl.set_arena_stick_only(
                eff_scene == one_screen::SceneKind::SuperTrainingArena
                    && pz_cfg.one_screen_mode
                    && pz_cfg.native_gen6_ui,
            );
            match s.present(
                system,
                (settings.right_stick == RightStick::Cursor).then_some(input.cursor),
                Some((
                    &mut touch_ctrl,
                    safe,
                    &pz_cfg,
                    ff_active,
                    one_screen.effective_touch_visible(&pz_cfg),
                    sub_visible,
                )),
            ) {
                Ok(()) => {
                    let extra = framegen::EXTRA_PRESENTS.swap(0, std::sync::atomic::Ordering::Relaxed) as u32;
                    stats_frames += 1 + extra;
                    benchmark_presented += 1 + extra;
                },
                Err(PresentError::OutOfDate) => {}
                Err(e) => return Err(e.to_string()),
            }
            if let Some(external) = &mut second {
                // Separate Vulkan devices cannot consume the main renderer's image views.
                if let Err(error) = external.present(
                    system,
                    (settings.right_stick == RightStick::Cursor).then_some(input.cursor),
                    None,
                ) {
                    if !matches!(error, PresentError::OutOfDate) {
                        platform::message(app, &format!("Second display disconnected: {error}"));
                        second = None;
                        s.configure(&geometry::display(&settings, false, false));
                        bridge::clear_input();
                        platform::close_second_display(app);
                    }
                }
            }
            let effective_present_interval = if menu_soft_paused {
                Duration::from_millis(66)
            } else if ff_skip_eligible {
                Duration::from_millis(33)
            } else {
                present_interval
            };
            ff_rendered_for_present = false;
            ff_skip_streak = 0;
            ff_unrendered_vblanks = 0;
            next_present = (next_present + effective_present_interval).max(present_start);
        }
        let present = present_start.elapsed();
        present_time += present;
        let frame = core_start.elapsed();
        (hud_work, hud_worst, hud_frames) = (hud_work + work, hud_worst.max(frame), hud_frames + 1);
        hud_slow += u32::from(frame > Duration::from_millis(20));
        worst_frame = worst_frame.max(frame);
        slow_frames += u32::from(frame > Duration::from_micros(16_000));
        if frame > Duration::from_millis(25)
            && last_hitch_log.is_none_or(|last| last.elapsed() >= Duration::from_secs(1))
        {
            last_hitch_log = Some(Instant::now());
            let timestamp_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
            // Compiles since the previous hitch line: tells shader work from other stalls.
            let now = compiles();
            let since = (now.0.wrapping_sub(hitch_compiles.0), now.1.wrapping_sub(hitch_compiles.1));
            hitch_compiles = now;
            log::info!("frame hitch timestamp_ms={timestamp_ms} core_ms={:.2} present_ms={:.2} total_ms={:.2} core_over_budget={} present_over_budget={} pipelines_compiled={} programs_compiled={}",
                work.as_secs_f64() * 1000.0, present.as_secs_f64() * 1000.0, frame.as_secs_f64() * 1000.0,
                work > Duration::from_nanos(16_666_667), present > Duration::from_nanos(16_666_667),
                since.0, since.1);
            // where this frame's emulation time went (nested: gpu holds decode/vertices/upload/submit)
            let parts: Vec<String> = zakuro_gpu::FRAME_PARTS.iter().zip(&zakuro_gpu::FRAME_NS)
                .map(|(name, ns)| format!("{name}_ms={:.2}", ns.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e6)).collect();
            log::info!("frame hitch parts {}", parts.join(" "));
        }
        benchmark_frames += 1;
        if stats_start.elapsed() >= Duration::from_secs(1) {
            let elapsed = stats_start.elapsed();
            let (fps, speed) =
                emulation_rates_scaled(stats_cycles, system.cycles_per_frame(), elapsed);
            // pictures the game itself drew: Ultra Moon shows 60 refreshes but 30 of these
            let game = zakuro_core::GAME_FRAMES.load(std::sync::atomic::Ordering::Relaxed);
            let game_fps = game.wrapping_sub(hud_game) as f64 / elapsed.as_secs_f64();
            hud_game = game;
            let distinct = pictures_shown();
            let distinct_fps = distinct.wrapping_sub(hud_distinct) as f64 / elapsed.as_secs_f64();
            hud_distinct = distinct;
            if system.fatal_errors.len() > seen_fatal_errors {
                for err in &system.fatal_errors[seen_fatal_errors..] {
                    log::error!("3DS fatal error reported: {err}");
                    if let Some(dir) = files_dir.as_deref() {
                        let _ = std::fs::write(
                            dir.join("last_stall.log"),
                            format!("fatal_error: {err}\nzone={live_zone} scene={eff_scene:?}\n"),
                        );
                    }
                    platform::message(app, &format!("3DS Error: {err}"));
                }
                seen_fatal_errors = system.fatal_errors.len();
            }
            if game_fps < 0.5 && !menu_soft_paused && !paused && overworld_entered_once {
                zero_game_secs = zero_game_secs.saturating_add(1);
                if zero_game_secs == 4 && !stall_reported {
                    let pc = system.cpu.regs[15];
                    let lr = system.cpu.regs[14];
                    let r0 = system.cpu.regs[0];
                    let r4 = system.cpu.regs[4];
                    let psr = system.cpu.cpsr;
                    let cpsr_flags = format!(
                        "{}{}{}{}",
                        if psr.n { 'N' } else { '-' },
                        if psr.z { 'Z' } else { '-' },
                        if psr.c { 'C' } else { '-' },
                        if psr.v { 'V' } else { '-' },
                    );
                    let aot_exec = system
                        .recompiled
                        .as_ref()
                        .is_some_and(|l| l.has_code(0x0039_391C));
                    let aot_amx = system
                        .recompiled
                        .as_ref()
                        .is_some_and(|l| l.has_code(0x004C_BBB8));
                    let pawn_diag = crate::pokexy_field_hook::inspect_pawn_stall(
                        &mut system.memory,
                        pc,
                        r0,
                        r4,
                    );
                    let cur_info = system.kernel.current().map_or_else(
                        || "thread=<none>".to_owned(),
                        |t| format!("thread={} ({:?}) {}", t.name, t.status, system.kernel.describe_wait(t.id)),
                    );
                    let cros: Vec<&str> = system.cro.modules.iter().map(|m| m.name.as_str()).collect();
                    let diag = format!(
                        "0 game FPS stall: zone={live_zone} scene={eff_scene:?} pc=0x{pc:08X} lr=0x{lr:08X} r0=0x{r0:08X} r4=0x{r4:08X} flags={cpsr_flags} aot={aot_exec}/{aot_amx} {} {cur_info} threads={} fatal={} cros=[{}]",
                        pawn_diag.as_deref().unwrap_or(""),
                        system.kernel.live_thread_count(),
                        system.fatal_errors.len(),
                        cros.join(","),
                    );
                    log::error!("{diag}");
                    if let Some(dir) = files_dir.as_deref() {
                        let _ = std::fs::write(dir.join("last_stall.log"), format!("{diag}\n"));
                    }
                    let short_msg = if let Some(p) = pawn_diag {
                        format!(
                            "Stall z{live_zone} pc=0x{pc:X} aot={aot_exec}/{aot_amx} [{cros_list}]\n{p}",
                            cros_list = cros.join(",")
                        )
                    } else {
                        format!(
                            "Stall @ zone {live_zone} pc=0x{pc:08X} lr=0x{lr:08X} r0=0x{r0:X} fl={cpsr_flags} {cur_info}"
                        )
                    };
                    platform::message(app, &short_msg);
                    stall_reported = true;
                }
            } else {
                zero_game_secs = 0;
                stall_reported = false;
            }
            if settings.show_fps {
                let now = compiles();
                let new = now.0.wrapping_sub(hud_compiles.0) + now.1.wrapping_sub(hud_compiles.1);
                hud_compiles = now;
                platform::stats(
                    app,
                    &format!(
                        "{:.1} FPS ({:.0}%) | {:.0} game | {:.0} distinct | {:.1} shown\nemu {:.1} ms | worst {:.1} ms | {} slow | {} compiles",
                        fps, speed, game_fps, distinct_fps, f64::from(stats_frames) / elapsed.as_secs_f64(),
                        hud_work.as_secs_f64() * 1000.0 / f64::from(hud_frames.max(1)), hud_worst.as_secs_f64() * 1000.0, hud_slow, new
                    ),
                );
            }
            (hud_work, hud_worst, hud_frames, hud_slow) = (Duration::ZERO, Duration::ZERO, 0, 0);
            stats_frames = 0;
            stats_cycles = 0;
            stats_start = Instant::now();
        }
        if benchmark_frames == 300 {
            let waits = zakuro_gpu::take_wait_stats();
            let by = zakuro_gpu::take_caller_stats();
            let ms = |i: usize| format!("{}/{:.1}ms", by[i].0, by[i].1.as_secs_f64() * 1000.0);
            let elapsed = benchmark_start.elapsed().as_secs_f64();
            let (audio_ms, underruns) = audio.as_ref().map_or((0.0, 0), Audio::take_stats);
            let short_presses = std::mem::take(&mut input.short_presses);
            let (fps, speed) = emulation_rates_scaled(
                benchmark_cycles,
                system.cycles_per_frame(),
                benchmark_start.elapsed(),
            );
            let (game_now, distinct_now) = (
                zakuro_core::GAME_FRAMES.load(std::sync::atomic::Ordering::Relaxed),
                pictures_shown(),
            );
            let bench_game_fps = game_now.wrapping_sub(bench_game) as f64 / elapsed;
            let bench_distinct_fps = distinct_now.wrapping_sub(bench_distinct) as f64 / elapsed;
            let counts = system.interpolation_counts();
            let fg = framegen::take_stats();
            log::info!("benchmark frames=300 fps={:.2} speed_percent={:.1} presented_fps={:.2} speed_limit={} core_ms={:.3} present_ms={:.3} worst_core_ms={:.1} worst_frame_ms={:.1} slow={} vsync={} cpu_top={} cpu_bottom={} resolution={} textures={} shared={} gpu_waits={:.2} gpu_wait_ms={:.3} readbacks={:.2} readback_ms={:.3} wb[sync={} fill={} rows={} read={} flush={} pic={} room={}] audio_queue_ms={:.0} audio_underruns={} short_presses={} game_fps={:.2} distinct_fps={:.2} between={} rough={} off_beat={} fg_gpu_ms={:.2} fg_cpu_ms={:.2} fg_passes={}",
                fps, speed,
                f64::from(benchmark_presented) / elapsed, effective_speed,
                core_time.as_secs_f64() * 1000.0 / 300.0,
                present_time.as_secs_f64() * 1000.0 / 300.0, worst_core.as_secs_f64() * 1000.0, worst_frame.as_secs_f64() * 1000.0,
                slow_frames, vsync, CPU_SCREENS[0].swap(0, std::sync::atomic::Ordering::Relaxed), CPU_SCREENS[1].swap(0, std::sync::atomic::Ordering::Relaxed), launch.resolution, launch.texture_packs, s.shared,
                waits.0 as f64 / 300.0, waits.1.as_secs_f64() * 1000.0 / 300.0, waits.2 as f64 / 300.0, waits.3.as_secs_f64() * 1000.0 / 300.0,
                ms(0), ms(1), ms(2), ms(3), ms(4), ms(5), ms(6), audio_ms, underruns, short_presses,
                bench_game_fps, bench_distinct_fps, counts.0.saturating_sub(bench_counts.0), counts.1.saturating_sub(bench_counts.1), counts.2.saturating_sub(bench_counts.2), fg.0, fg.1, fg.2);
            (bench_game, bench_distinct, bench_counts) = (game_now, distinct_now, counts);
            (worst_core, worst_frame, slow_frames) = (Duration::ZERO, Duration::ZERO, 0);
            benchmark_frames = 0;
            benchmark_cycles = 0;
            benchmark_presented = 0;
            core_time = Duration::ZERO;
            present_time = Duration::ZERO;
        }
        // Keep one step of debt for alternating heavy/cheap guest ticks; lifecycle resets above.
        // With vsync pacing the timer is only a ceiling above a 60 Hz panel. A panel that stays
        // at 120 Hz lets that ceiling set the pace, so it becomes exactly 60 Hz once measured.
        if vsync {
            pace_frames += 1;
            if pace_frames == PACE_WINDOW {
                panel_outruns_60 |= outruns_60(pace_frames, pace_since.elapsed());
                if settings.frame_generation && held_at_60(pace_frames, pace_since.elapsed()) {
                    if let Some(options) = frame_generation.as_mut().filter(|options| options.multiplier == 4) {
                        options.multiplier = 2;
                        platform::message(app, "This screen is set to 60 Hz, so frame generation uses 2× instead of 4×. Allow 120 Hz in the Android display settings for 4×.");
                    }
                }
                (pace_since, pace_frames) = (Instant::now(), 0);
            }
        } else {
            (pace_since, pace_frames, panel_outruns_60) = (Instant::now(), 0, false);
        }
        let step = if !vsync { emulation_interval } else { Duration::from_secs_f64(1.0 / if panel_outruns_60 { 60.0 } else { 61.0 }) };
        next_frame = next_deadline(next_frame, Instant::now(), step);
    }
    Ok(())
}
