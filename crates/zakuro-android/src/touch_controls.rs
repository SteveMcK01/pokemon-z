//! Native Vulkan 1.3 virtual 3DS controller (Gen 1 Kanto Pokédex & Classic Slate themes).

use crate::pokexy_config::PokeZConfig;
use std::f32::consts::PI;
use zakuro_gpu::{Overlay, OverlayMesh, OverlayTexture, OverlayVertex};

pub const TOUCH_TEXTURE_ID: u64 = u64::MAX - 1;
pub const JOY_BASE_TEXTURE_ID: u64 = u64::MAX - 2;
pub const JOY_KNOB_TEXTURE_ID: u64 = u64::MAX - 3;
pub const HUD_RAIL_TEXTURE_ID: u64 = u64::MAX - 6;
pub const HUD_BOTTOM_TEXTURE_ID: u64 = u64::MAX - 7;

const JOY_BASE_RGBA: &[u8] = include_bytes!("assets/pokeball_joy_base.rgba");
const JOY_KNOB_RGBA: &[u8] = include_bytes!("assets/pokeball_joy_knob.rgba");
const HUD_RAIL_RGBA: &[u8] = include_bytes!("assets/hud_rail_icons.rgba");
const HUD_BOTTOM_RGBA: &[u8] = include_bytes!("assets/hud_bottom_pills.rgba");

pub mod bits {
    pub const A: u32 = 1;
    pub const B: u32 = 2;
    pub const SELECT: u32 = 4;
    pub const START: u32 = 8;
    pub const RIGHT: u32 = 16;
    pub const LEFT: u32 = 32;
    pub const UP: u32 = 64;
    pub const DOWN: u32 = 128;
    pub const R: u32 = 256;
    pub const L: u32 = 512;
    pub const X: u32 = 1024;
    pub const Y: u32 = 2048;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CircleGeom {
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RectGeom {
    pub cx: f32,
    pub cy: f32,
    pub hw: f32,
    pub hh: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TouchLayout {
    pub ww: f32,
    pub wh: f32,
    pub dpad: CircleGeom,
    pub cpad: CircleGeom,
    pub face: [CircleGeom; 4], // A, B, X, Y
    pub bottom_bar: RectGeom,
    pub l_btn: RectGeom,
    pub select_btn: RectGeom,
    pub start_btn: RectGeom,
    pub r_btn: RectGeom,
    pub rail_bg: RectGeom,
    pub menu_btn: RectGeom,
    pub ff_btn: RectGeom,
    pub pip_btn: RectGeom,
    pub skates_btn: RectGeom,
    pub stick_mode_btn: RectGeom,
    pub dialogue_bar_bg: RectGeom,
    pub dialogue_up_btn: RectGeom,
    pub dialogue_down_btn: RectGeom,
    pub dialogue_b_btn: RectGeom,
}

impl TouchLayout {
    pub fn compute(ww: f32, wh: f32, safe: [f32; 4], scale_pct: u32) -> Self {
        Self::compute_with_pip(ww, wh, safe, scale_pct, false)
    }

    pub fn compute_with_pip(ww: f32, wh: f32, safe: [f32; 4], scale_pct: u32, pip_btn_visible: bool) -> Self {
        let sx = safe[0];
        let sy = safe[1];
        let sw = safe[2].max(1.0);
        let sh = safe[3].max(1.0);
        let u = sw.min(sh);
        let sc = (scale_pct as f32 / 100.0).clamp(0.70, 1.40);
        let margin = u * 0.030;

        let joy_r = u * 0.138 * sc;
        let btn_r = u * 0.056 * sc;
        let face_step = btn_r * 1.94;
        let row_hh = (u * 0.027 * sc).clamp(u * 0.021, u * 0.036);
        let row_cy = sy + sh - margin * 0.80 - row_hh;

        let joy_right = sx + margin + 2.0 * joy_r;
        let right_inset = u * 0.028 * sc;
        let face_cx_wide = sx + sw - margin - right_inset - face_step - btn_r;
        let face_left = face_cx_wide - face_step - btn_r;
        let span_x0 = joy_right + u * 0.022;
        let span_x1 = face_left - u * 0.022;
        let span_w = span_x1 - span_x0;

        let (dpad, face_cx, face_cy, gap, pill_w, pill_hw, start_x);
        if span_w >= u * 0.30 {
            dpad = CircleGeom {
                cx: sx + margin + joy_r,
                cy: sy + sh - margin - joy_r,
                r: joy_r,
            };
            face_cx = face_cx_wide;
            face_cy = sy + sh - margin - face_step - btn_r;

            gap = (span_w * 0.024).clamp(6.0, u * 0.016);
            pill_w = ((span_w - 5.0 * gap) / 4.0).min(u * 0.118 * sc);
            pill_hw = pill_w * 0.5;
            let row_w = 4.0 * pill_w + 3.0 * gap;
            start_x = (span_x0 + span_x1) * 0.5 - row_w * 0.5;
        } else {
            let full_w = (sw - 2.0 * margin).max(64.0);
            let pad_base_y = row_cy - row_hh - u * 0.024;
            gap = (full_w * 0.016).max(4.0);
            pill_w = ((full_w - 5.0 * gap) / 4.0).min(u * 0.14 * sc);
            pill_hw = pill_w * 0.5;
            let row_w = 4.0 * pill_w + 3.0 * gap;
            start_x = sx + sw * 0.5 - row_w * 0.5;

            dpad = CircleGeom {
                cx: sx + margin + joy_r,
                cy: pad_base_y - joy_r,
                r: joy_r,
            };
            face_cx = face_cx_wide;
            face_cy = pad_base_y - face_step - btn_r;
        }
        let cpad = dpad;

        let face = [
            CircleGeom { cx: face_cx + face_step, cy: face_cy, r: btn_r }, // A
            CircleGeom { cx: face_cx, cy: face_cy + face_step, r: btn_r }, // B
            CircleGeom { cx: face_cx, cy: face_cy - face_step, r: btn_r }, // X
            CircleGeom { cx: face_cx - face_step, cy: face_cy, r: btn_r }, // Y
        ];
        let step = pill_w + gap;
        let pill = |idx: usize| RectGeom {
            cx: start_x + (idx as f32) * step + pill_hw,
            cy: row_cy,
            hw: pill_hw,
            hh: row_hh,
        };
        let bar_w = 4.0 * pill_w + 3.0 * gap + gap * 2.2;
        let bottom_bar = RectGeom {
            cx: start_x + (4.0 * pill_w + 3.0 * gap) * 0.5,
            cy: row_cy,
            hw: bar_w * 0.5,
            hh: row_hh + gap * 0.72,
        };

        // Thin right utility sidebar cleanly between top Gear row and bottom-right ABXY
        // 4 slots normally [Menu, FF, Skates, Stick/D-Pad]; 5 slots when fallback Lower-Screen toggle is needed.
        let slot_count = if pip_btn_visible { 5 } else { 4 };
        let rail_hw = (u * 0.028 * sc).clamp(24.0, 58.0);
        let slot_hh = rail_hw * 0.90;
        let slot_gap = slot_hh * 0.26;
        let rail_step = 2.0 * slot_hh + slot_gap;
        let rail_hh = ((slot_count as f32 - 1.0) * 0.5) * rail_step + slot_hh + rail_hw * 0.34;
        let rail_cx = sx + sw - margin * 0.45 - rail_hw;
        let top_guard = sy + margin + u * 0.085;
        let bot_guard = (face_cy - face_step - btn_r - u * 0.022).max(top_guard + 2.0 * rail_hh);
        let rail_cy = ((top_guard + bot_guard) * 0.5).max(top_guard + rail_hh);
        let rail_bg = RectGeom {
            cx: rail_cx,
            cy: rail_cy,
            hw: rail_hw,
            hh: rail_hh,
        };
        let half_span = (slot_count as f32 - 1.0) * 0.5;
        let rail_slot = |idx: usize| RectGeom {
            cx: rail_cx,
            cy: rail_cy + ((idx as f32) - half_span) * rail_step,
            hw: rail_hw * 0.88,
            hh: slot_hh,
        };

        // Compact far-right dialogue quick bar (▲ / ▼ / B) positioned above bottom dialogue box (y <= sy + sh * 0.68)
        let db_max_bot = sy + sh * 0.68;
        let db_gap = u * 0.012;
        let rail_bot = rail_cy + rail_hh;
        let avail = (db_max_bot - (rail_bot + db_gap)).max(42.0);
        let db_hw = rail_hw * 0.92;
        let d_slot_hh = (rail_hw * 0.72).min((avail - db_hw * 0.56) / 6.48).max(12.0);
        let d_slot_gap = d_slot_hh * 0.24;
        let d_step = 2.0 * d_slot_hh + d_slot_gap;
        let db_hh = d_step + d_slot_hh + db_hw * 0.28;
        let db_cy = (rail_bot + db_gap + db_hh).min(db_max_bot - db_hh);
        let dialogue_bar_bg = RectGeom {
            cx: rail_cx,
            cy: db_cy,
            hw: db_hw,
            hh: db_hh,
        };
        let dialogue_slot = |idx: usize| RectGeom {
            cx: rail_cx,
            cy: db_cy + ((idx as f32) - 1.0) * d_step,
            hw: db_hw * 0.86,
            hh: d_slot_hh,
        };

        Self {
            ww,
            wh,
            dpad,
            cpad,
            face,
            bottom_bar,
            l_btn: pill(0),
            select_btn: pill(1),
            start_btn: pill(2),
            r_btn: pill(3),
            rail_bg,
            menu_btn: rail_slot(0),
            ff_btn: rail_slot(1),
            pip_btn: if pip_btn_visible { rail_slot(2) } else { RectGeom::default() },
            skates_btn: rail_slot(if pip_btn_visible { 3 } else { 2 }),
            stick_mode_btn: rail_slot(if pip_btn_visible { 4 } else { 3 }),
            dialogue_bar_bg,
            dialogue_up_btn: dialogue_slot(0),
            dialogue_down_btn: dialogue_slot(1),
            dialogue_b_btn: dialogue_slot(2),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FingerRole {
    Stylus,
    Movement,
    FaceOrShoulder,
    DialogueBtn(u32),
    DialogueTapA,
    MenuBtn,
    FfBtn,
    PipBtn,
    SkatesBtn,
    StickModeBtn,
}

#[derive(Clone, Copy, Debug)]
struct TouchFinger {
    id: i32,
    active: bool,
    role: FingerRole,
    x: f32,
    y: f32,
}

impl Default for TouchFinger {
    fn default() -> Self {
        Self {
            id: -1,
            active: false,
            role: FingerRole::Stylus,
            x: 0.0,
            y: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TouchActions {
    pub toggled_pad: bool,
    pub toggled_pip: bool,
    pub toggled_ff: bool,
    pub open_menu: bool,
    pub toggled_skates: Option<bool>,
    pub toggled_dpad_mode: Option<bool>,
}

const MAX_FINGERS: usize = 10;

pub struct TouchController {
    fingers: [TouchFinger; MAX_FINGERS],
    pad_mask: u32,
    latched_pad_mask: u32,
    circle_vec: Option<[f32; 2]>,
    joy_vis_vec: [f32; 2],
    skates_mode: bool,
    dpad_mode: bool,
    rail_visible: bool,
    pip_btn_visible: bool,
    arena_stick_only: bool,
    dialogue_mode: bool,
    stylus_xy: Option<(f32, f32)>,
    pending_actions: TouchActions,
    layout: TouchLayout,
}

impl Default for TouchController {
    fn default() -> Self {
        Self {
            fingers: [TouchFinger::default(); MAX_FINGERS],
            pad_mask: 0,
            latched_pad_mask: 0,
            circle_vec: None,
            joy_vis_vec: [0.0, 0.0],
            skates_mode: false,
            dpad_mode: false,
            rail_visible: true,
            pip_btn_visible: false,
            arena_stick_only: false,
            dialogue_mode: false,
            stylus_xy: None,
            pending_actions: TouchActions::default(),
            layout: TouchLayout::default(),
        }
    }
}

fn hit_rect(r: &RectGeom, x: f32, y: f32, pad: f32) -> bool {
    x >= r.cx - r.hw - pad
        && x <= r.cx + r.hw + pad
        && y >= r.cy - r.hh - pad
        && y <= r.cy + r.hh + pad
}

fn hit_circle(c: &CircleGeom, x: f32, y: f32, scale: f32) -> bool {
    let dx = x - c.cx;
    let dy = y - c.cy;
    let rr = c.r * scale;
    dx * dx + dy * dy <= rr * rr
}

fn eval_dpad(dpad: &CircleGeom, x: f32, y: f32) -> u32 {
    let dx = x - dpad.cx;
    let dy = y - dpad.cy;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < dpad.r * 0.20 {
        return 0;
    }
    let mut mask = 0;
    if dy < -dist * 0.36 {
        mask |= bits::UP;
    }
    if dy > dist * 0.36 {
        mask |= bits::DOWN;
    }
    if dx < -dist * 0.36 {
        mask |= bits::LEFT;
    }
    if dx > dist * 0.36 {
        mask |= bits::RIGHT;
    }
    mask
}

fn eval_circle_pad(cpad: &CircleGeom, x: f32, y: f32) -> [f32; 2] {
    if cpad.r <= 1.0 {
        return [0.0, 0.0];
    }
    let nx = (x - cpad.cx) / cpad.r;
    let ny = -(y - cpad.cy) / cpad.r; // +Y is up for 3DS Circle Pad
    let mag = (nx * nx + ny * ny).sqrt();
    if mag < 0.12 {
        return [0.0, 0.0];
    }
    if mag > 1.0 {
        [nx / mag, ny / mag]
    } else {
        [nx, ny]
    }
}

impl TouchController {
    pub fn clear(&mut self) {
        self.fingers = [TouchFinger::default(); MAX_FINGERS];
        self.pad_mask = 0;
        self.latched_pad_mask = 0;
        self.circle_vec = None;
        self.joy_vis_vec = [0.0, 0.0];
        self.stylus_xy = None;
    }

    pub fn pad_bits(&self) -> u32 {
        self.pad_mask
    }

    pub fn take_pad_bits(&mut self) -> u32 {
        self.pad_mask | std::mem::take(&mut self.latched_pad_mask)
    }

    pub fn circle(&self) -> Option<[f32; 2]> {
        self.circle_vec
    }

    pub fn stylus_window_pos(&self) -> Option<(f32, f32)> {
        self.stylus_xy
    }

    pub fn take_actions(&mut self) -> TouchActions {
        std::mem::take(&mut self.pending_actions)
    }

    pub fn set_rail_visible(&mut self, visible: bool) {
        self.rail_visible = visible;
    }

    pub fn set_pip_btn_visible(&mut self, visible: bool) {
        self.pip_btn_visible = visible;
    }

    pub fn set_arena_stick_only(&mut self, only: bool) {
        self.arena_stick_only = only;
    }

    pub fn set_dialogue_mode(&mut self, active: bool) {
        if self.dialogue_mode != active {
            self.dialogue_mode = active;
            for f in &mut self.fingers {
                if matches!(
                    f.role,
                    FingerRole::Movement
                        | FingerRole::FaceOrShoulder
                        | FingerRole::DialogueBtn(_)
                        | FingerRole::DialogueTapA
                ) {
                    f.active = false;
                }
            }
            self.pad_mask = 0;
            self.latched_pad_mask = 0;
            self.circle_vec = None;
            self.joy_vis_vec = [0.0, 0.0];
        }
    }

    pub fn update_layout(&mut self, ww: f32, wh: f32, safe: [f32; 4], cfg: &PokeZConfig) {
        self.layout = TouchLayout::compute_with_pip(ww, wh, safe, cfg.touch_scale, self.pip_btn_visible);
    }

    fn classify_down(&self, x: f32, y: f32, touch_visible: bool) -> FingerRole {
        let l = &self.layout;
        if self.rail_visible {
            if hit_rect(&l.menu_btn, x, y, 8.0) {
                return FingerRole::MenuBtn;
            }
            if hit_rect(&l.ff_btn, x, y, 8.0) {
                return FingerRole::FfBtn;
            }
            if self.pip_btn_visible && hit_rect(&l.pip_btn, x, y, 8.0) {
                return FingerRole::PipBtn;
            }
            if hit_rect(&l.skates_btn, x, y, 8.0) {
                return FingerRole::SkatesBtn;
            }
            if hit_rect(&l.stick_mode_btn, x, y, 8.0) {
                return FingerRole::StickModeBtn;
            }
        }
        if touch_visible {
            if self.dialogue_mode {
                if hit_rect(&l.dialogue_up_btn, x, y, 8.0) {
                    return FingerRole::DialogueBtn(bits::UP);
                }
                if hit_rect(&l.dialogue_down_btn, x, y, 8.0) {
                    return FingerRole::DialogueBtn(bits::DOWN);
                }
                if hit_rect(&l.dialogue_b_btn, x, y, 8.0) {
                    return FingerRole::DialogueBtn(bits::B);
                }
                return FingerRole::DialogueTapA;
            }
            if hit_circle(&l.dpad, x, y, 1.28) {
                return FingerRole::Movement;
            }
            if !self.arena_stick_only
                && (l.face.iter().any(|c| hit_circle(c, x, y, 1.20))
                    || hit_rect(&l.l_btn, x, y, 10.0)
                    || hit_rect(&l.r_btn, x, y, 10.0)
                    || hit_rect(&l.select_btn, x, y, 10.0)
                    || hit_rect(&l.start_btn, x, y, 10.0))
            {
                return FingerRole::FaceOrShoulder;
            }
        }
        FingerRole::Stylus
    }

    #[allow(clippy::too_many_arguments)]
    pub fn pointer_down(
        &mut self,
        id: i32,
        x: f32,
        y: f32,
        ww: f32,
        wh: f32,
        safe: [f32; 4],
        cfg: &PokeZConfig,
        touch_vis: bool,
    ) {
        self.update_layout(ww, wh, safe, cfg);
        let role = self.classify_down(x, y, touch_vis);
        let idx = self
            .fingers
            .iter()
            .position(|f| f.active && f.id == id)
            .or_else(|| self.fingers.iter().position(|f| !f.active));
        if let Some(i) = idx {
            self.fingers[i] = TouchFinger {
                id,
                active: true,
                role,
                x,
                y,
            };
        }
        self.recompute(touch_vis);
    }

    pub fn pointer_move(&mut self, id: i32, x: f32, y: f32, touch_vis: bool) {
        if let Some(slot) = self.fingers.iter_mut().find(|f| f.active && f.id == id) {
            slot.x = x;
            slot.y = y;
        }
        self.recompute(touch_vis);
    }

    pub fn pointer_up(&mut self, id: i32, x: f32, y: f32, touch_vis: bool) {
        let mut released_role = None;
        if let Some(slot) = self.fingers.iter_mut().find(|f| f.active && f.id == id) {
            released_role = Some(slot.role);
            slot.active = false;
        }
        if let Some(role) = released_role {
            let l = &self.layout;
            match role {
                FingerRole::MenuBtn if hit_rect(&l.menu_btn, x, y, 12.0) => {
                    self.pending_actions.open_menu = true;
                }
                FingerRole::FfBtn if hit_rect(&l.ff_btn, x, y, 12.0) => {
                    self.pending_actions.toggled_ff = true;
                }
                FingerRole::PipBtn if self.pip_btn_visible && hit_rect(&l.pip_btn, x, y, 12.0) => {
                    self.pending_actions.toggled_pip = true;
                }
                FingerRole::SkatesBtn if hit_rect(&l.skates_btn, x, y, 12.0) => {
                    self.skates_mode = !self.skates_mode;
                    self.pending_actions.toggled_skates = Some(self.skates_mode);
                }
                FingerRole::StickModeBtn if hit_rect(&l.stick_mode_btn, x, y, 12.0) => {
                    self.dpad_mode = !self.dpad_mode;
                    self.pending_actions.toggled_dpad_mode = Some(self.dpad_mode);
                }
                _ => {}
            }
        }
        self.recompute(touch_vis);
    }

    pub fn pointer_cancel(&mut self) {
        self.clear();
    }

    fn recompute(&mut self, touch_visible: bool) {
        let mut mask = 0u32;
        let mut circle: Option<[f32; 2]> = None;
        let mut joy_vis = [0.0f32; 2];
        let mut stylus: Option<(f32, f32)> = None;
        let l = &self.layout;

        for f in &self.fingers {
            if !f.active {
                continue;
            }
            match f.role {
                FingerRole::Stylus => {
                    if stylus.is_none() {
                        stylus = Some((f.x, f.y));
                    }
                }
                FingerRole::Movement if touch_visible && !self.dialogue_mode => {
                    if self.arena_stick_only {
                        let v = eval_circle_pad(&l.cpad, f.x, f.y);
                        joy_vis = v;
                        circle = Some(v);
                    } else if self.dpad_mode {
                        if hit_circle(&l.dpad, f.x, f.y, 1.45) {
                            mask |= eval_dpad(&l.dpad, f.x, f.y);
                        }
                    } else {
                        let v = eval_circle_pad(&l.cpad, f.x, f.y);
                        joy_vis = v;
                        if self.skates_mode {
                            circle = Some(v);
                        } else if hit_circle(&l.dpad, f.x, f.y, 1.45) {
                            mask |= eval_dpad(&l.dpad, f.x, f.y);
                        }
                    }
                }
                FingerRole::FaceOrShoulder if touch_visible && !self.dialogue_mode => {
                    const FACE_BITS: [u32; 4] = [bits::A, bits::B, bits::X, bits::Y];
                    for (idx, c) in l.face.iter().enumerate() {
                        if hit_circle(c, f.x, f.y, 1.25) {
                            mask |= FACE_BITS[idx];
                        }
                    }
                    if hit_rect(&l.l_btn, f.x, f.y, 12.0) {
                        mask |= bits::L;
                    }
                    if hit_rect(&l.r_btn, f.x, f.y, 12.0) {
                        mask |= bits::R;
                    }
                    if hit_rect(&l.select_btn, f.x, f.y, 12.0) {
                        mask |= bits::SELECT;
                    }
                    if hit_rect(&l.start_btn, f.x, f.y, 12.0) {
                        mask |= bits::START;
                    }
                }
                FingerRole::DialogueBtn(bit) if touch_visible && self.dialogue_mode => {
                    mask |= bit;
                }
                FingerRole::DialogueTapA if touch_visible && self.dialogue_mode => {
                    mask |= bits::A;
                }
                _ => {}
            }
        }

        if touch_visible {
            self.pad_mask = mask;
            self.latched_pad_mask |= mask;
            self.circle_vec = circle;
            self.joy_vis_vec = joy_vis;
        } else {
            self.pad_mask = 0;
            self.latched_pad_mask = 0;
            self.circle_vec = None;
            self.joy_vis_vec = [0.0, 0.0];
        }
        self.stylus_xy = stylus;
    }

    /// Emits Vulkan overlay vertices & indices into `overlay`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ww: u32,
        wh: u32,
        safe: [f32; 4],
        cfg: &PokeZConfig,
        ff_active: bool,
        touch_vis: bool,
        sub_visible: bool,
        bottom_frame: Option<[f32; 4]>,
        upload_texture: bool,
        overlay: &mut Overlay,
    ) {
        if ww == 0 || wh == 0 {
            return;
        }
        self.update_layout(ww as f32, wh as f32, safe, cfg);
        if upload_texture {
            overlay.textures.push(OverlayTexture {
                id: TOUCH_TEXTURE_ID,
                offset: None,
                size: [1, 1],
                pixels: vec![255; 4],
                linear: false,
            });
            overlay.textures.push(OverlayTexture {
                id: JOY_BASE_TEXTURE_ID,
                offset: None,
                size: [256, 256],
                pixels: JOY_BASE_RGBA.to_vec(),
                linear: true,
            });
            overlay.textures.push(OverlayTexture {
                id: JOY_KNOB_TEXTURE_ID,
                offset: None,
                size: [128, 128],
                pixels: JOY_KNOB_RGBA.to_vec(),
                linear: true,
            });
            overlay.textures.push(OverlayTexture {
                id: HUD_RAIL_TEXTURE_ID,
                offset: None,
                size: [384, 256],
                pixels: HUD_RAIL_RGBA.to_vec(),
                linear: true,
            });
            overlay.textures.push(OverlayTexture {
                id: HUD_BOTTOM_TEXTURE_ID,
                offset: None,
                size: [512, 256],
                pixels: HUD_BOTTOM_RGBA.to_vec(),
                linear: true,
            });
        }

        let mut b = MeshBuilder::default();
        let mut rail_b = MeshBuilder::default();
        let mut bot_b = MeshBuilder::default();
        let l = &self.layout;
        let pokedex = cfg.ui_theme == 0;
        let op = (cfg.touch_opacity as f32 / 100.0).clamp(0.20, 1.0);
        let thick = (l.ww.min(l.wh) * 0.0028).max(2.0);
        let m = self.pad_mask;

        // Floating Bottom Screen hardware bezel (drawn behind controller controls)
        if let Some([bx, by, bw, bh]) = bottom_frame {
            if bw > 8.0 && bh > 8.0 {
                let outer_t = (thick * 2.1).max(4.0);
                let inner_t = (thick * 0.95).max(2.0);
                let cx = bx + bw * 0.5;
                let cy = by + bh * 0.5;
                let outer_rc = RectGeom {
                    cx,
                    cy,
                    hw: bw * 0.5 + inner_t + outer_t,
                    hh: bh * 0.5 + inner_t + outer_t,
                };
                let inner_rc = RectGeom {
                    cx,
                    cy,
                    hw: bw * 0.5 + inner_t,
                    hh: bh * 0.5 + inner_t,
                };
                if pokedex {
                    b.push_pill(&outer_rc, outer_t * 2.4, outer_t, [0.0; 4], [0.84, 0.14, 0.18, 0.92]);
                    b.push_pill(&inner_rc, inner_t * 2.0, inner_t, [0.0; 4], [0.88, 0.90, 0.94, 0.90]);
                } else {
                    b.push_pill(&inner_rc, outer_t * 2.0, outer_t * 0.9, [0.0; 4], [0.46, 0.66, 0.94, 0.86]);
                }
            }
        }

        // Right utility sidebar: [Menu, FF, (Fallback Bottom-Screen Toggle if shown), Skates, Stick/D-Pad]
        if self.rail_visible {
            b.push_pill(
                &l.rail_bg,
                l.rail_bg.hw * 0.72,
                thick * 0.90,
                [0.07, 0.13, 0.23, 0.86],
                [0.38, 0.56, 0.80, 0.80],
            );
            let pip_open = if cfg.one_screen_mode {
                sub_visible
            } else {
                cfg.pip_enabled && !cfg.pip_collapsed
            };
            let mut rail_slots: [(&RectGeom, bool, [f32; 3], u8); 5] = [
                (&l.menu_btn, false, [0.92, 0.96, 1.0], 0),
                (&l.ff_btn, ff_active, [1.0, 0.78, 0.24], 1),
                (&l.skates_btn, self.skates_mode, [0.24, 0.92, 0.58], 3),
                (&l.stick_mode_btn, self.dpad_mode, [0.46, 0.82, 1.0], 4),
                (&l.pip_btn, false, [0.0; 3], 255),
            ];
            let slot_count = if self.pip_btn_visible {
                rail_slots[2] = (&l.pip_btn, pip_open, [0.24, 0.86, 0.98], 2);
                rail_slots[3] = (&l.skates_btn, self.skates_mode, [0.24, 0.92, 0.58], 3);
                rail_slots[4] = (&l.stick_mode_btn, self.dpad_mode, [0.46, 0.82, 1.0], 4);
                5
            } else {
                4
            };
            for (idx, (rc, active, tint, kind)) in rail_slots[..slot_count].iter().enumerate() {
                if idx > 0 {
                    let prev_y = rail_slots[idx - 1].0.cy;
                    let div_y = (prev_y + rc.cy) * 0.5;
                    let hw = l.rail_bg.hw * 0.62;
                    b.push_line(l.rail_bg.cx - hw, div_y, l.rail_bg.cx + hw, div_y, thick * 0.45, [0.45, 0.62, 0.86, 0.34]);
                }
                if *active {
                    b.push_pill(
                        rc,
                        rc.hh * 0.45,
                        thick * 0.80,
                        [tint[0] * 0.28, tint[1] * 0.34, tint[2] * 0.42, 0.78],
                        [tint[0], tint[1], tint[2], 0.92],
                    );
                }
                let (cell_col, cell_row): (f32, f32) = match kind {
                    0 => (0.0, 0.0),                                 // X-Menu
                    1 => (1.0, 0.0),                                 // Fast-Forward
                    2 => (2.0, 0.0),                                 // Lower DS Screen Fallback
                    3 => (0.0, 1.0),                                 // Roller Skates
                    _ => (if self.dpad_mode { 2.0 } else { 1.0 }, 1.0), // Stick / D-Pad swap
                };
                let u0 = cell_col / 3.0;
                let u1 = (cell_col + 1.0) / 3.0;
                let v0 = cell_row / 2.0;
                let v1 = (cell_row + 1.0) / 2.0;
                let ir = rc.hh.min(rc.hw) * 0.90;
                let cy_off = if *kind == 1 && ff_active { -ir * 0.08 } else { 0.0 };
                let icon_tint = if *active {
                    premul([1.0, 1.0, 1.0, 0.99])
                } else {
                    premul([0.96, 0.97, 1.0, 0.94])
                };
                rail_b.push_textured_uv_quad(
                    rc.cx - ir,
                    rc.cy + cy_off - ir,
                    rc.cx + ir,
                    rc.cy + cy_off + ir,
                    u0,
                    v0,
                    u1,
                    v1,
                    icon_tint,
                );
                if *kind == 1 && ff_active {
                    let pips = (cfg.fast_forward_speed as usize + 1).clamp(1, 4);
                    let pip_r = thick * 0.62;
                    let pstep = pip_r * 3.1;
                    let px0 = rc.cx - (pips as f32 - 1.0) * pstep * 0.5;
                    let py = rc.cy + ir * 0.86;
                    for i in 0..pips {
                        b.push_circle(px0 + (i as f32) * pstep, py, pip_r, [tint[0], tint[1], tint[2], 0.98]);
                    }
                }
            }
        }

        if touch_vis && self.dialogue_mode {
            // Obscuration-free dialogue quick pill (▲ / ▼ / B) above the dialogue box; tap anywhere else for A.
            b.push_pill(
                &l.dialogue_bar_bg,
                l.dialogue_bar_bg.hw * 0.72,
                thick * 0.85,
                [0.07, 0.13, 0.23, 0.82 * op],
                [0.38, 0.56, 0.80, 0.76 * op],
            );
            let d_slots: [(&RectGeom, u32, char, [f32; 3]); 3] = [
                (&l.dialogue_up_btn, bits::UP, '^', [0.46, 0.82, 1.0]),
                (&l.dialogue_down_btn, bits::DOWN, 'v', [0.46, 0.82, 1.0]),
                (&l.dialogue_b_btn, bits::B, 'B', [0.92, 0.34, 0.40]),
            ];
            for (idx, (rc, bit, glyph, tint)) in d_slots.iter().enumerate() {
                if idx > 0 {
                    let prev_y = d_slots[idx - 1].0.cy;
                    let div_y = (prev_y + rc.cy) * 0.5;
                    let hw = l.dialogue_bar_bg.hw * 0.58;
                    b.push_line(l.dialogue_bar_bg.cx - hw, div_y, l.dialogue_bar_bg.cx + hw, div_y, thick * 0.45, [0.45, 0.62, 0.86, 0.34 * op]);
                }
                let down = (m & *bit) != 0;
                if down {
                    b.push_pill(
                        rc,
                        rc.hh * 0.45,
                        thick * 0.80,
                        [tint[0] * 0.32, tint[1] * 0.38, tint[2] * 0.46, 0.82 * op],
                        [tint[0], tint[1], tint[2], 0.96 * op],
                    );
                }
                let gh = rc.hh.min(rc.hw) * 0.92;
                let gcol = if *bit == bits::B {
                    [0.98, 0.74, 0.76, (if down { 1.0 } else { 0.92 }) * op]
                } else {
                    [0.94, 0.97, 1.0, (if down { 1.0 } else { 0.88 }) * op]
                };
                b.draw_glyph_shadowed(*glyph, rc.cx, rc.cy, gh, thick * 1.15, gcol);
            }
        }

        if touch_vis && !self.dialogue_mode {
            let show_dpad = !self.arena_stick_only && self.dpad_mode;
            // 4-way D-Pad (shown only when toggled to D-Pad mode outside Arena; otherwise Poké Ball Joystick renders below)
            if show_dpad {
                let cx = l.dpad.cx;
                let cy = l.dpad.cy;
                let r = l.dpad.r;
                let arm_w = r * 0.35;
                let arm_len = r * 0.92;
                let arm_mid = (arm_w + arm_len) * 0.5;
                let ch_sz = r * 0.22;

                if pokedex {
                    b.push_circle(cx, cy, r * 1.06, [0.58, 0.07, 0.10, 0.34 * op]);
                    b.push_ring(cx, cy, r * 1.06, thick * 1.1, [0.88, 0.24, 0.28, 0.58 * op]);
                    b.push_ring(cx, cy, r * 0.99, thick * 0.65, [0.78, 0.84, 0.88, 0.30 * op]);
                } else {
                    b.push_circle(cx, cy, r * 1.04, [0.06, 0.08, 0.11, 0.24 * op]);
                    b.push_ring(cx, cy, r * 1.04, thick, [0.65, 0.72, 0.84, 0.35 * op]);
                }
                b.push_quad(
                    [cx - arm_w, cy - arm_w],
                    [cx + arm_w, cy - arm_w],
                    [cx + arm_w, cy + arm_w],
                    [cx - arm_w, cy + arm_w],
                    if pokedex { [0.12, 0.15, 0.18, 0.56 * op] } else { [0.14, 0.17, 0.22, 0.38 * op] },
                );

                let dirs = [
                    (0.0, -1.0, bits::UP, '^', cx, cy - arm_mid),
                    (0.0, 1.0, bits::DOWN, 'v', cx, cy + arm_mid),
                    (-1.0, 0.0, bits::LEFT, '<', cx - arm_mid, cy),
                    (1.0, 0.0, bits::RIGHT, '>', cx + arm_mid, cy),
                ];
                for (ux, uy, bit, glyph, gx, gy) in dirs {
                    let down = (m & bit) != 0;
                    let (fill, rim) = if pokedex {
                        (
                            if down { [0.18, 0.76, 0.96, 0.80 * op] } else { [0.12, 0.15, 0.18, 0.56 * op] },
                            if down { [0.45, 0.92, 1.00, 0.96 * op] } else { [0.72, 0.78, 0.84, 0.62 * op] },
                        )
                    } else {
                        (
                            if down { [0.35, 0.65, 0.95, 0.68 * op] } else { [0.14, 0.17, 0.22, 0.38 * op] },
                            [0.75, 0.82, 0.94, (if down { 0.90 } else { 0.52 }) * op],
                        )
                    };
                    b.push_dpad_arm(cx, cy, ux, uy, arm_w, arm_len, arm_w * (if pokedex { 0.30 } else { 0.35 }), thick, fill, rim);
                    b.draw_glyph_shadowed(glyph, gx, gy, ch_sz, thick * 1.1, [0.94, 0.97, 1.0, (if down { 0.98 } else { 0.78 }) * op]);
                }
                if pokedex {
                    b.push_circle(cx, cy, r * 0.18, [0.06, 0.08, 0.10, 0.62 * op]);
                    b.push_ring(cx, cy, r * 0.18, thick * 0.75, [0.46, 0.52, 0.58, 0.42 * op]);
                }
            } else {
                // Translucent frosted travel guide ring behind the Poké Ball joystick
                b.push_circle(l.dpad.cx, l.dpad.cy, l.dpad.r * 1.10, [0.05, 0.10, 0.18, 0.22 * op]);
                b.push_ring(
                    l.dpad.cx,
                    l.dpad.cy,
                    l.dpad.r * 1.10,
                    if self.skates_mode { thick * 1.45 } else { thick * 0.95 },
                    if self.skates_mode { [0.24, 0.92, 0.64, 0.85 * op] } else { [0.80, 0.90, 1.0, 0.36 * op] },
                );
            }

            // Face buttons: glossy translucent glass orbs A, B, X, Y (hidden in Arena stick-only mode)
            if !self.arena_stick_only {
                const FACE_BITS: [u32; 4] = [bits::A, bits::B, bits::X, bits::Y];
                const LABELS: [char; 4] = ['A', 'B', 'X', 'Y'];
                const COLS: [[f32; 3]; 4] = [
                    [0.20, 0.78, 0.48], // A emerald
                    [0.88, 0.28, 0.34], // B crimson
                    [0.26, 0.56, 0.94], // X cobalt
                    [0.90, 0.72, 0.22], // Y amber
                ];
                for i in 0..4 {
                    let pressed = (m & FACE_BITS[i]) != 0;
                    let c = &l.face[i];
                    let fa = (if pressed { 0.78 } else { 0.42 }) * op;
                    let rim = if pressed {
                        [0.96, 0.99, 1.0, 0.98 * op]
                    } else {
                        [0.75 + COLS[i][0] * 0.25, 0.78 + COLS[i][1] * 0.22, 0.82 + COLS[i][2] * 0.18, 0.82 * op]
                    };
                    b.push_circle(c.cx, c.cy, c.r, [COLS[i][0], COLS[i][1], COLS[i][2], fa]);
                    b.push_ring(c.cx, c.cy, c.r * 0.86, thick * 0.55, [1.0, 1.0, 1.0, (if pressed { 0.32 } else { 0.16 }) * op]);
                    b.push_ring(c.cx, c.cy, c.r, thick * 1.15, rim);
                    b.draw_glyph_shadowed(
                        LABELS[i],
                        c.cx,
                        c.cy,
                        c.r * 0.78,
                        thick * 1.25,
                        [0.98, 0.99, 1.0, (if pressed { 1.0 } else { 0.94 }) * op],
                    );
                }
            }

            // Clean 4-button bottom bar: translucent navy capsule + custom glossy Poké-bezel [L] [SELECT] [START] [R]
            if !self.arena_stick_only {
                b.push_pill(
                    &l.bottom_bar,
                    l.bottom_bar.hh * 0.82,
                    thick * 0.85,
                    [0.08, 0.14, 0.24, 0.58 * op],
                    [0.34, 0.50, 0.74, 0.50 * op],
                );
                let mut draw_bar_pill = |rc: &RectGeom, bit: u32, cell_col: f32, cell_row: f32| {
                    let down = (m & bit) != 0;
                    let max_hw = rc.hw * 1.06;
                    let max_hh = rc.hh * 1.18;
                    let phh = max_hh.min(max_hw * 0.5);
                    let phw = phh * 2.0;
                    let scale = if down { 0.94 } else { 1.0 };
                    let qhw = phw * scale;
                    let qhh = phh * scale;
                    let tint = if down {
                        premul([1.0, 1.0, 1.0, (op * 1.05).min(1.0)])
                    } else {
                        premul([0.94, 0.95, 1.0, 0.94 * op])
                    };
                    let u0 = cell_col * 0.5;
                    let u1 = (cell_col + 1.0) * 0.5;
                    let v0 = cell_row * 0.5;
                    let v1 = (cell_row + 1.0) * 0.5;
                    bot_b.push_textured_uv_quad(
                        rc.cx - qhw,
                        rc.cy - qhh,
                        rc.cx + qhw,
                        rc.cy + qhh,
                        u0,
                        v0,
                        u1,
                        v1,
                        tint,
                    );
                };
                draw_bar_pill(&l.l_btn, bits::L, 0.0, 0.0);
                draw_bar_pill(&l.select_btn, bits::SELECT, 0.0, 1.0);
                draw_bar_pill(&l.start_btn, bits::START, 1.0, 1.0);
                draw_bar_pill(&l.r_btn, bits::R, 1.0, 0.0);
            }
        }

        if !b.vertices.is_empty() {
            overlay.meshes.push(OverlayMesh {
                texture: TOUCH_TEXTURE_ID,
                clip: [0, 0, ww, wh],
                vertices: b.vertices,
                indices: b.indices,
            });
        }
        if !rail_b.vertices.is_empty() {
            overlay.meshes.push(OverlayMesh {
                texture: HUD_RAIL_TEXTURE_ID,
                clip: [0, 0, ww, wh],
                vertices: rail_b.vertices,
                indices: rail_b.indices,
            });
        }
        if !bot_b.vertices.is_empty() {
            overlay.meshes.push(OverlayMesh {
                texture: HUD_BOTTOM_TEXTURE_ID,
                clip: [0, 0, ww, wh],
                vertices: bot_b.vertices,
                indices: bot_b.indices,
            });
        }

        // Textured Poké Ball Joystick (Base + sliding white center button out of black socket)
        if touch_vis && !self.dialogue_mode && (!self.dpad_mode || self.arena_stick_only) {
            let tint = premul([1.0, 1.0, 1.0, op]);
            let r = l.dpad.r;
            let (cx, cy) = (l.dpad.cx, l.dpad.cy);
            let mut base_b = MeshBuilder::default();
            base_b.push_textured_quad(cx - r, cy - r, cx + r, cy + r, tint);
            overlay.meshes.push(OverlayMesh {
                texture: JOY_BASE_TEXTURE_ID,
                clip: [0, 0, ww, wh],
                vertices: base_b.vertices,
                indices: base_b.indices,
            });

            let [vx, vy] = self.joy_vis_vec;
            let kx = cx + vx * (r * 0.54);
            let ky = cy - vy * (r * 0.54);
            let kr = r * 0.34;
            let mut knob_b = MeshBuilder::default();
            knob_b.push_textured_quad(kx - kr, ky - kr, kx + kr, ky + kr, tint);
            overlay.meshes.push(OverlayMesh {
                texture: JOY_KNOB_TEXTURE_ID,
                clip: [0, 0, ww, wh],
                vertices: knob_b.vertices,
                indices: knob_b.indices,
            });
        }
    }
}

#[derive(Default)]
struct MeshBuilder {
    vertices: Vec<OverlayVertex>,
    indices: Vec<u32>,
}

fn premul(c: [f32; 4]) -> [u8; 4] {
    let a = c[3].clamp(0.0, 1.0);
    [
        (c[0].clamp(0.0, 1.0) * a * 255.0).round() as u8,
        (c[1].clamp(0.0, 1.0) * a * 255.0).round() as u8,
        (c[2].clamp(0.0, 1.0) * a * 255.0).round() as u8,
        (a * 255.0).round() as u8,
    ]
}

impl MeshBuilder {
    fn push_tri(&mut self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], rgba: [f32; 4]) {
        let color = premul(rgba);
        let base = self.vertices.len() as u32;
        for position in [p0, p1, p2] {
            self.vertices.push(OverlayVertex {
                position,
                uv: [0.5, 0.5],
                color,
            });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    fn push_textured_quad(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 4]) {
        self.push_textured_uv_quad(x0, y0, x1, y1, 0.0, 0.0, 1.0, 1.0, color);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_textured_uv_quad(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        color: [u8; 4],
    ) {
        let base = self.vertices.len() as u32;
        for (position, uv) in [
            ([x0, y0], [u0, v0]),
            ([x1, y0], [u1, v0]),
            ([x1, y1], [u1, v1]),
            ([x0, y1], [u0, v1]),
        ] {
            self.vertices.push(OverlayVertex { position, uv, color });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn push_quad(&mut self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2], rgba: [f32; 4]) {
        let color = premul(rgba);
        let base = self.vertices.len() as u32;
        for position in [p0, p1, p2, p3] {
            self.vertices.push(OverlayVertex {
                position,
                uv: [0.5, 0.5],
                color,
            });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn push_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, thick: f32, rgba: [f32; 4]) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.001 {
            return;
        }
        let nx = (-dy / len) * (thick * 0.5);
        let ny = (dx / len) * (thick * 0.5);
        self.push_quad(
            [x0 + nx, y0 + ny],
            [x1 + nx, y1 + ny],
            [x1 - nx, y1 - ny],
            [x0 - nx, y0 - ny],
            rgba,
        );
    }

    fn push_circle(&mut self, cx: f32, cy: f32, rad: f32, rgba: [f32; 4]) {
        const SEGS: usize = 24;
        for i in 0..SEGS {
            let a0 = (i as f32) * (2.0 * PI / SEGS as f32);
            let a1 = ((i + 1) as f32) * (2.0 * PI / SEGS as f32);
            self.push_tri(
                [cx, cy],
                [cx + a0.cos() * rad, cy + a0.sin() * rad],
                [cx + a1.cos() * rad, cy + a1.sin() * rad],
                rgba,
            );
        }
    }

    fn push_half_circle(&mut self, cx: f32, cy: f32, rad: f32, top_half: bool, rgba: [f32; 4]) {
        const SEGS: usize = 16;
        let start = if top_half { PI } else { 0.0 };
        let step = PI / SEGS as f32;
        for i in 0..SEGS {
            let a0 = start + (i as f32) * step;
            let a1 = start + ((i + 1) as f32) * step;
            self.push_tri(
                [cx, cy],
                [cx + a0.cos() * rad, cy + a0.sin() * rad],
                [cx + a1.cos() * rad, cy + a1.sin() * rad],
                rgba,
            );
        }
    }

    fn push_ring(&mut self, cx: f32, cy: f32, rad: f32, thick: f32, rgba: [f32; 4]) {
        const SEGS: usize = 28;
        let r_in = rad - thick * 0.5;
        let r_out = rad + thick * 0.5;
        for i in 0..SEGS {
            let a0 = (i as f32) * (2.0 * PI / SEGS as f32);
            let a1 = ((i + 1) as f32) * (2.0 * PI / SEGS as f32);
            let (c0, s0) = (a0.cos(), a0.sin());
            let (c1, s1) = (a1.cos(), a1.sin());
            self.push_quad(
                [cx + c0 * r_in, cy + s0 * r_in],
                [cx + c0 * r_out, cy + s0 * r_out],
                [cx + c1 * r_out, cy + s1 * r_out],
                [cx + c1 * r_in, cy + s1 * r_in],
                rgba,
            );
        }
    }

    fn push_pokedex_lens(&mut self, cx: f32, cy: f32, rad: f32, a: f32) {
        self.push_circle(cx, cy, rad * 1.15, [0.12, 0.02, 0.04, a * 0.90]);
        self.push_circle(cx, cy, rad, [0.90, 0.93, 0.95, a]);
        self.push_circle(cx, cy, rad * 0.78, [0.06, 0.42, 0.72, a]);
        self.push_circle(cx - rad * 0.08, cy - rad * 0.08, rad * 0.56, [0.18, 0.78, 0.96, a]);
        self.push_circle(cx - rad * 0.24, cy - rad * 0.24, rad * 0.22, [0.85, 0.97, 1.00, a * 0.95]);
    }

    fn push_status_led(&mut self, cx: f32, cy: f32, rad: f32, rgba: [f32; 4]) {
        self.push_circle(cx, cy, rad * 1.25, [0.12, 0.03, 0.04, rgba[3] * 0.85]);
        self.push_circle(cx, cy, rad, rgba);
        self.push_circle(cx - rad * 0.25, cy - rad * 0.25, rad * 0.30, [0.96, 0.98, 1.0, rgba[3] * 0.85]);
    }

    fn push_pill(&mut self, rc: &RectGeom, cr: f32, thick: f32, fill: [f32; 4], border: [f32; 4]) {
        const ARC_SEGS: usize = 6;
        const PERIM: usize = 4 * (ARC_SEGS + 1);
        if rc.hw <= 0.0 || rc.hh <= 0.0 {
            return;
        }
        let x0 = rc.cx - rc.hw;
        let y0 = rc.cy - rc.hh;
        let x1 = rc.cx + rc.hw;
        let y1 = rc.cy + rc.hh;
        let rad = cr.min(rc.hw.min(rc.hh)).max(0.0);
        let bt = if thick > 0.0 && border[3] > 0.0 {
            thick.min((rc.hw * 0.8).min(rc.hh * 0.8))
        } else {
            0.0
        };
        let r_in = (rad - bt).max(0.0);

        let ocx = [x1 - rad, x1 - rad, x0 + rad, x0 + rad];
        let ocy = [y0 + rad, y1 - rad, y1 - rad, y0 + rad];
        let icx = [x1 - bt - r_in, x1 - bt - r_in, x0 + bt + r_in, x0 + bt + r_in];
        let icy = [y0 + bt + r_in, y1 - bt - r_in, y1 - bt - r_in, y0 + bt + r_in];

        let mut ox = [0.0f32; PERIM];
        let mut oy = [0.0f32; PERIM];
        let mut ix = [0.0f32; PERIM];
        let mut iy = [0.0f32; PERIM];
        let mut k = 0;
        for c in 0..4 {
            let a_start = (c as f32 - 1.0) * (PI * 0.5);
            for j in 0..=ARC_SEGS {
                let a = a_start + (j as f32 / ARC_SEGS as f32) * (PI * 0.5);
                let (nx, ny) = (a.cos(), a.sin());
                ox[k] = ocx[c] + nx * rad;
                oy[k] = ocy[c] + ny * rad;
                ix[k] = icx[c] + nx * r_in;
                iy[k] = icy[c] + ny * r_in;
                k += 1;
            }
        }
        if fill[3] > 0.0 {
            for k in 0..PERIM {
                let kn = (k + 1) % PERIM;
                self.push_tri([rc.cx, rc.cy], [ix[k], iy[k]], [ix[kn], iy[kn]], fill);
            }
        }
        if bt > 0.0 {
            for k in 0..PERIM {
                let kn = (k + 1) % PERIM;
                self.push_quad(
                    [ix[k], iy[k]],
                    [ox[k], oy[k]],
                    [ox[kn], oy[kn]],
                    [ix[kn], iy[kn]],
                    border,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_dpad_arm(
        &mut self,
        cx: f32,
        cy: f32,
        ux: f32,
        uy: f32,
        arm_w: f32,
        arm_len: f32,
        tip_rad: f32,
        thick: f32,
        fill: [f32; 4],
        border: [f32; 4],
    ) {
        const ARC_SEGS: usize = 6;
        const ARM_PTS: usize = 1 + (ARC_SEGS + 1) + (ARC_SEGS + 1) + 1;
        let vx = -uy;
        let vy = ux;
        let bt = if thick > 0.0 && border[3] > 0.0 { thick } else { 0.0 };
        let max_tip = arm_w.min((arm_len - arm_w - bt).max(0.0));
        let rad = tip_rad.min(max_tip).max(0.0);
        let mid_u = (arm_w + arm_len) * 0.5;
        let mid_x = cx + mid_u * ux;
        let mid_y = cy + mid_u * uy;

        let mut iu = [0.0f32; ARM_PTS];
        let mut iv = [0.0f32; ARM_PTS];
        let mut ou = [0.0f32; ARM_PTS];
        let mut ov = [0.0f32; ARM_PTS];

        let acx_l = arm_len - rad;
        let acy_l = -arm_w + rad;
        let acx_r = arm_len - rad;
        let acy_r = arm_w - rad;

        let mut k = 0;
        iu[k] = arm_w;
        iv[k] = -arm_w;
        ou[k] = arm_w + bt;
        ov[k] = -arm_w - bt;
        k += 1;

        for j in 0..=ARC_SEGS {
            let a = -(PI * 0.5) + (j as f32 / ARC_SEGS as f32) * (PI * 0.5);
            let (ca, sa) = (a.cos(), a.sin());
            iu[k] = acx_l + ca * rad;
            iv[k] = acy_l + sa * rad;
            ou[k] = acx_l + ca * (rad + bt);
            ov[k] = acy_l + sa * (rad + bt);
            k += 1;
        }
        for j in 0..=ARC_SEGS {
            let a = (j as f32 / ARC_SEGS as f32) * (PI * 0.5);
            let (ca, sa) = (a.cos(), a.sin());
            iu[k] = acx_r + ca * rad;
            iv[k] = acy_r + sa * rad;
            ou[k] = acx_r + ca * (rad + bt);
            ov[k] = acy_r + sa * (rad + bt);
            k += 1;
        }
        iu[k] = arm_w;
        iv[k] = arm_w;
        ou[k] = arm_w + bt;
        ov[k] = arm_w + bt;

        if fill[3] > 0.0 {
            for k in 0..ARM_PTS {
                let kn = (k + 1) % ARM_PTS;
                self.push_tri(
                    [mid_x, mid_y],
                    [cx + iu[k] * ux + iv[k] * vx, cy + iu[k] * uy + iv[k] * vy],
                    [cx + iu[kn] * ux + iv[kn] * vx, cy + iu[kn] * uy + iv[kn] * vy],
                    fill,
                );
            }
        }
        if bt > 0.0 {
            for k in 0..(ARM_PTS - 1) {
                let kn = k + 1;
                self.push_quad(
                    [cx + iu[k] * ux + iv[k] * vx, cy + iu[k] * uy + iv[k] * vy],
                    [cx + ou[k] * ux + ov[k] * vx, cy + ou[k] * uy + ov[k] * vy],
                    [cx + ou[kn] * ux + ov[kn] * vx, cy + ou[kn] * uy + ov[kn] * vy],
                    [cx + iu[kn] * ux + iv[kn] * vx, cy + iu[kn] * uy + iv[kn] * vy],
                    border,
                );
            }
        }
    }

    fn draw_glyph(&mut self, ch: char, cx: f32, cy: f32, h: f32, t: f32, rgba: [f32; 4]) {
        let w = h * 0.62;
        let (l, ri) = (cx - w * 0.5, cx + w * 0.5);
        let (tp, bt) = (cy - h * 0.5, cy + h * 0.5);
        match ch {
            'A' => {
                self.push_line(l, bt, cx, tp, t, rgba);
                self.push_line(cx, tp, ri, bt, t, rgba);
                self.push_line(l + w * 0.20, cy + h * 0.12, ri - w * 0.20, cy + h * 0.12, t, rgba);
            }
            'B' => {
                self.push_line(l, tp, l, bt, t, rgba);
                self.push_line(l, tp, cx + w * 0.15, tp, t, rgba);
                self.push_line(cx + w * 0.15, tp, ri, tp + h * 0.22, t, rgba);
                self.push_line(ri, tp + h * 0.22, cx + w * 0.10, cy, t, rgba);
                self.push_line(l, cy, cx + w * 0.15, cy, t, rgba);
                self.push_line(cx + w * 0.15, cy, ri, cy + h * 0.25, t, rgba);
                self.push_line(ri, cy + h * 0.25, cx + w * 0.15, bt, t, rgba);
                self.push_line(l, bt, cx + w * 0.15, bt, t, rgba);
            }
            'X' => {
                self.push_line(l, tp, ri, bt, t, rgba);
                self.push_line(ri, tp, l, bt, t, rgba);
            }
            'Y' => {
                self.push_line(l, tp, cx, cy, t, rgba);
                self.push_line(ri, tp, cx, cy, t, rgba);
                self.push_line(cx, cy, cx, bt, t, rgba);
            }
            '^' => {
                self.push_line(l, cy + h * 0.2, cx, tp + h * 0.1, t, rgba);
                self.push_line(cx, tp + h * 0.1, ri, cy + h * 0.2, t, rgba);
            }
            'v' => {
                self.push_line(l, cy - h * 0.2, cx, bt - h * 0.1, t, rgba);
                self.push_line(cx, bt - h * 0.1, ri, cy - h * 0.2, t, rgba);
            }
            '<' => {
                self.push_line(ri - w * 0.1, tp, l + w * 0.1, cy, t, rgba);
                self.push_line(l + w * 0.1, cy, ri - w * 0.1, bt, t, rgba);
            }
            '>' => {
                self.push_line(l + w * 0.1, tp, ri - w * 0.1, cy, t, rgba);
                self.push_line(ri - w * 0.1, cy, l + w * 0.1, bt, t, rgba);
            }
            'L' => {
                self.push_line(l, tp, l, bt, t, rgba);
                self.push_line(l, bt, ri, bt, t, rgba);
            }
            'R' => {
                self.push_line(l, tp, l, bt, t, rgba);
                self.push_line(l, tp, cx + w * 0.20, tp, t, rgba);
                self.push_line(cx + w * 0.20, tp, ri, tp + h * 0.24, t, rgba);
                self.push_line(ri, tp + h * 0.24, cx + w * 0.20, cy, t, rgba);
                self.push_line(l, cy, cx + w * 0.20, cy, t, rgba);
                self.push_line(cx, cy, ri, bt, t, rgba);
            }
            'S' => {
                self.push_line(ri, tp, l, tp, t, rgba);
                self.push_line(l, tp, l, cy, t, rgba);
                self.push_line(l, cy, ri, cy, t, rgba);
                self.push_line(ri, cy, ri, bt, t, rgba);
                self.push_line(ri, bt, l, bt, t, rgba);
            }
            'E' => {
                self.push_line(l, tp, l, bt, t, rgba);
                self.push_line(l, tp, ri, tp, t, rgba);
                self.push_line(l, cy, ri - w * 0.15, cy, t, rgba);
                self.push_line(l, bt, ri, bt, t, rgba);
            }
            'C' => {
                self.push_line(ri, tp, l, tp, t, rgba);
                self.push_line(l, tp, l, bt, t, rgba);
                self.push_line(l, bt, ri, bt, t, rgba);
            }
            'T' => {
                self.push_line(l, tp, ri, tp, t, rgba);
                self.push_line(cx, tp, cx, bt, t, rgba);
            }
            _ => {}
        }
    }

    fn draw_glyph_shadowed(&mut self, ch: char, cx: f32, cy: f32, h: f32, t: f32, rgba: [f32; 4]) {
        self.draw_glyph(ch, cx + t * 0.35, cy + t * 0.35, h, t * 1.45, [0.06, 0.07, 0.09, rgba[3] * 0.88]);
        self.draw_glyph(ch, cx, cy, h, t, rgba);
    }

    fn draw_label_shadowed(&mut self, text: &str, cx: f32, cy: f32, h: f32, t: f32, rgba: [f32; 4]) {
        let len = text.chars().count();
        if len == 0 {
            return;
        }
        let step = h * 0.84;
        let x0 = cx - ((len as f32 - 1.0) * 0.5) * step;
        for (i, ch) in text.chars().enumerate() {
            self.draw_glyph_shadowed(ch, x0 + (i as f32) * step, cy, h, t, rgba);
        }
    }

    fn push_rect_outline(&mut self, cx: f32, cy: f32, hw: f32, hh: f32, t: f32, rgba: [f32; 4]) {
        let (x0, x1) = (cx - hw, cx + hw);
        let (y0, y1) = (cy - hh, cy + hh);
        self.push_line(x0, y0, x1, y0, t, rgba);
        self.push_line(x1, y0, x1, y1, t, rgba);
        self.push_line(x1, y1, x0, y1, t, rgba);
        self.push_line(x0, y1, x0, y0, t, rgba);
    }

    fn draw_icon_bumper(&mut self, is_right: bool, cx: f32, cy: f32, h: f32, t: f32, rgba: [f32; 4]) {
        let base = |this: &mut Self, ox: f32, oy: f32, lt: f32, c: [f32; 4]| {
            let hw = h * 0.78;
            let hh = h * 0.48;
            let sgn = if is_right { 1.0 } else { -1.0 };
            let tip_x = ox + sgn * hw * 0.42;
            let back_x = ox - sgn * hw * 0.28;
            let ch = hh * 0.56;
            this.push_line(ox - hw, oy - hh * 0.25, ox - hw * 0.48, oy - hh, lt, c);
            this.push_line(ox - hw * 0.48, oy - hh, ox + hw * 0.48, oy - hh, lt, c);
            this.push_line(ox + hw * 0.48, oy - hh, ox + hw, oy - hh * 0.25, lt, c);
            this.push_line(ox - hw, oy + hh, ox + hw, oy + hh, lt, c);
            this.push_line(ox - hw, oy - hh * 0.25, ox - hw, oy + hh, lt, c);
            this.push_line(ox + hw, oy - hh * 0.25, ox + hw, oy + hh, lt, c);
            this.push_line(back_x, oy - ch, tip_x, oy + hh * 0.08, lt, c);
            this.push_line(tip_x, oy + hh * 0.08, back_x, oy + ch + hh * 0.16, lt, c);
        };
        base(self, cx + t * 0.35, cy + t * 0.35, t * 1.40, [0.06, 0.07, 0.09, rgba[3] * 0.85]);
        base(self, cx, cy, t, rgba);
    }

    fn draw_icon_select(&mut self, cx: f32, cy: f32, h: f32, t: f32, rgba: [f32; 4]) {
        let base = |this: &mut Self, ox: f32, oy: f32, lt: f32, c: [f32; 4]| {
            let cw = h * 0.46;
            let ch = h * 0.34;
            let off_x = h * 0.22;
            let off_y = h * 0.17;
            this.push_rect_outline(ox + off_x, oy - off_y, cw, ch, lt, [c[0], c[1], c[2], c[3] * 0.82]);
            this.push_rect_outline(ox - off_x, oy + off_y, cw, ch, lt, c);
        };
        base(self, cx + t * 0.35, cy + t * 0.35, t * 1.40, [0.06, 0.07, 0.09, rgba[3] * 0.85]);
        base(self, cx, cy, t, rgba);
    }

    fn draw_icon_start(&mut self, cx: f32, cy: f32, h: f32, t: f32, rgba: [f32; 4]) {
        let tw = h * 0.48;
        let th = h * 0.52;
        self.push_tri(
            [cx + t * 0.42 - tw * 0.65, cy + t * 0.42 - th],
            [cx + t * 0.42 + tw * 0.95, cy + t * 0.42],
            [cx + t * 0.42 - tw * 0.65, cy + t * 0.42 + th],
            [0.06, 0.07, 0.09, rgba[3] * 0.85],
        );
        self.push_tri([cx - tw * 0.65, cy - th], [cx + tw * 0.95, cy], [cx - tw * 0.65, cy + th], rgba);
    }

    fn draw_icon_gamepad(&mut self, hidden: bool, cx: f32, cy: f32, h: f32, t: f32, rgba: [f32; 4]) {
        let base = |this: &mut Self, slash: bool, ox: f32, oy: f32, lt: f32, c: [f32; 4]| {
            let hw = h * 0.78;
            let hh = h * 0.48;
            let dx = ox - hw * 0.42;
            let dsz = hh * 0.42;
            let dot_r = lt * 0.72;
            this.push_rect_outline(ox, oy, hw, hh, lt, c);
            this.push_line(dx - dsz, oy, dx + dsz, oy, lt * 0.9, c);
            this.push_line(dx, oy - dsz, dx, oy + dsz, lt * 0.9, c);
            this.push_circle(ox + hw * 0.30, oy + hh * 0.22, dot_r, c);
            this.push_circle(ox + hw * 0.56, oy - hh * 0.22, dot_r, c);
            if slash {
                this.push_line(ox - hw * 0.88, oy + hh * 1.10, ox + hw * 0.88, oy - hh * 1.10, lt * 1.05, [0.96, 0.34, 0.36, c[3]]);
            }
        };
        base(self, false, cx + t * 0.35, cy + t * 0.35, t * 1.40, [0.06, 0.07, 0.09, rgba[3] * 0.85]);
        base(self, hidden, cx, cy, t, rgba);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pokeball_joystick_walk_default_skates_and_dpad_toggle() {
        let cfg = PokeZConfig::default();
        let mut ctrl = TouchController::default();
        let (ww, wh) = (2160.0, 1848.0);
        let safe = [0.0, 0.0, ww, wh];
        ctrl.update_layout(ww, wh, safe, &cfg);
        let l = ctrl.layout;

        // Walk default: dragging bottom-left Poké Ball joystick right emits D-Pad RIGHT & no Circle Pad
        ctrl.pointer_down(1, l.dpad.cx + l.dpad.r * 0.65, l.dpad.cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_down(2, l.face[0].cx, l.face[0].cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_down(3, ww * 0.5, wh * 0.5, ww, wh, safe, &cfg, true);

        assert_ne!(ctrl.pad_bits() & bits::RIGHT, 0);
        assert_eq!(ctrl.circle(), None);
        assert_ne!(ctrl.pad_bits() & bits::A, 0);
        assert_eq!(ctrl.stylus_window_pos(), Some((ww * 0.5, wh * 0.5)));
        ctrl.pointer_up(1, l.dpad.cx, l.dpad.cy, true);

        // Toggle Roller Skates ON via right utility sidebar -> joystick now emits analog Circle Pad
        ctrl.pointer_down(4, l.skates_btn.cx, l.skates_btn.cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_up(4, l.skates_btn.cx, l.skates_btn.cy, true);
        assert_eq!(ctrl.take_actions().toggled_skates, Some(true));

        ctrl.pointer_down(5, l.dpad.cx - l.dpad.r * 0.5, l.dpad.cy - l.dpad.r * 0.5, ww, wh, safe, &cfg, true);
        let c = ctrl.circle().unwrap();
        assert!(c[0] < -0.3 && c[1] > 0.3);
        assert_eq!(ctrl.pad_bits() & (bits::LEFT | bits::UP | bits::RIGHT | bits::DOWN), 0);
        ctrl.pointer_up(5, l.dpad.cx, l.dpad.cy, true);

        // Toggle D-Pad mode ON -> overrides skates & emits 4-way D-Pad
        ctrl.pointer_down(6, l.stick_mode_btn.cx, l.stick_mode_btn.cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_up(6, l.stick_mode_btn.cx, l.stick_mode_btn.cy, true);
        assert_eq!(ctrl.take_actions().toggled_dpad_mode, Some(true));

        ctrl.pointer_down(7, l.dpad.cx, l.dpad.cy - l.dpad.r * 0.65, ww, wh, safe, &cfg, true);
        assert_ne!(ctrl.pad_bits() & bits::UP, 0);
        assert_eq!(ctrl.circle(), None);

        // Tap FF slot on right sidebar
        ctrl.pointer_down(8, l.ff_btn.cx, l.ff_btn.cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_up(8, l.ff_btn.cx, l.ff_btn.cy, true);
        assert!(ctrl.take_actions().toggled_ff);

        // Tap Menu (Companion) slot on right sidebar
        ctrl.pointer_down(9, l.menu_btn.cx, l.menu_btn.cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_up(9, l.menu_btn.cx, l.menu_btn.cy, true);
        assert!(ctrl.take_actions().open_menu);

        // Hiding rail disables rail hit-testing (e.g. during Battle & Classic X-Menu)
        ctrl.set_rail_visible(false);
        ctrl.pointer_down(10, l.ff_btn.cx, l.ff_btn.cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_up(10, l.ff_btn.cx, l.ff_btn.cy, true);
        assert!(!ctrl.take_actions().toggled_ff);
        ctrl.pointer_down(11, l.menu_btn.cx, l.menu_btn.cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_up(11, l.menu_btn.cx, l.menu_btn.cy, true);
        assert!(!ctrl.take_actions().open_menu);
    }

    #[test]
    fn draw_emits_valid_indexed_mesh_both_themes() {
        let mut ctrl = TouchController::default();
        for theme in [0, 1] {
            let cfg = PokeZConfig { ui_theme: theme, ..PokeZConfig::default() };
            let mut overlay = Overlay::default();
            ctrl.draw(
                2160,
                1848,
                [0.0, 0.0, 2160.0, 1848.0],
                &cfg,
                true,
                true,
                true,
                Some([600.0, 1000.0, 960.0, 720.0]),
                true,
                &mut overlay,
            );
            assert_eq!(overlay.textures.len(), 5);
            assert_eq!(overlay.meshes.len(), 5);
            for mesh in &overlay.meshes {
                assert!(!mesh.vertices.is_empty());
                assert_eq!(mesh.indices.len() % 3, 0);
                assert!(mesh.indices.iter().all(|&i| (i as usize) < mesh.vertices.len()));
            }
        }
    }

    #[test]
    fn pip_button_hidden_by_default_and_appears_for_fallback() {
        let mut ctrl = TouchController::default();
        let cfg = PokeZConfig::default();
        let (ww, wh) = (2160.0, 1848.0);
        let safe = [0.0, 0.0, ww, wh];

        ctrl.update_layout(ww, wh, safe, &cfg);
        assert_eq!(ctrl.layout.pip_btn.hw, 0.0);
        // When hidden, tapping the gap between ff_btn and skates_btn must not toggle pip
        let mid_y = (ctrl.layout.ff_btn.cy + ctrl.layout.skates_btn.cy) * 0.5;
        ctrl.pointer_down(1, ctrl.layout.ff_btn.cx, mid_y, ww, wh, safe, &cfg, true);
        ctrl.pointer_up(1, ctrl.layout.ff_btn.cx, mid_y, true);
        assert!(!ctrl.take_actions().toggled_pip);

        ctrl.set_pip_btn_visible(true);
        ctrl.update_layout(ww, wh, safe, &cfg);
        assert!(ctrl.layout.pip_btn.hw > 0.0);
        ctrl.pointer_down(2, ctrl.layout.pip_btn.cx, ctrl.layout.pip_btn.cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_up(2, ctrl.layout.pip_btn.cx, ctrl.layout.pip_btn.cy, true);
        assert!(ctrl.take_actions().toggled_pip);
    }

    #[test]
    fn arena_stick_only_keeps_circle_dodge_and_routes_face_region_to_stylus() {
        let mut ctrl = TouchController::default();
        let cfg = PokeZConfig::default();
        let (ww, wh) = (2160.0, 1848.0);
        let safe = [0.0, 0.0, ww, wh];
        let l = TouchLayout::compute(ww, wh, safe, cfg.touch_scale);

        ctrl.set_rail_visible(false);
        ctrl.set_arena_stick_only(true);
        ctrl.pointer_down(1, l.dpad.cx + l.dpad.r * 0.6, l.dpad.cy, ww, wh, safe, &cfg, true);
        ctrl.pointer_down(2, l.face[0].cx, l.face[0].cy, ww, wh, safe, &cfg, true);

        let c = ctrl.circle().expect("Arena dodge stick must always emit analog circle");
        assert!(c[0] > 0.4);
        assert_eq!(ctrl.pad_bits(), 0);
        assert_eq!(ctrl.stylus_window_pos(), Some((l.face[0].cx, l.face[0].cy)));
    }

    #[test]
    fn dialogue_mode_hides_bottom_pad_and_maps_tap_to_a() {
        let mut ctrl = TouchController::default();
        let cfg = PokeZConfig::default();
        let (ww, wh) = (2160.0f32, 1848.0f32);
        let safe = [0.0, 0.0, ww, wh];
        ctrl.update_layout(ww, wh, safe, &cfg);
        let l = ctrl.layout;
        assert!(
            l.dialogue_bar_bg.cy + l.dialogue_bar_bg.hh <= wh * 0.70,
            "dialogue bar must stay above bottom dialogue box: bottom={}",
            l.dialogue_bar_bg.cy + l.dialogue_bar_bg.hh
        );

        ctrl.set_dialogue_mode(true);
        let mut overlay = Overlay::default();
        ctrl.draw(
            ww as u32,
            wh as u32,
            safe,
            &cfg,
            true,
            false,
            true,
            None,
            true,
            &mut overlay,
        );
        assert!(
            !overlay.meshes.iter().any(|m| matches!(
                m.texture,
                JOY_BASE_TEXTURE_ID | JOY_KNOB_TEXTURE_ID | HUD_BOTTOM_TEXTURE_ID
            )),
            "dialogue mode must hide Poké Ball joystick and bottom L/SELECT/START/R bar"
        );
        for mesh in &overlay.meshes {
            for v in &mesh.vertices {
                assert!(
                    v.position[1] <= wh * 0.70,
                    "dialogue mode vertex intruded into bottom dialogue box: y={}",
                    v.position[1]
                );
            }
        }

        // Center-screen tap emits A with no circle pad
        ctrl.pointer_down(1, ww * 0.5, wh * 0.5, ww, wh, safe, &cfg, true);
        assert_eq!(ctrl.pad_bits(), bits::A);
        assert_eq!(ctrl.circle(), None);
        assert_eq!(ctrl.stylus_window_pos(), None);
        ctrl.pointer_up(1, ww * 0.5, wh * 0.5, true);
        assert_eq!(ctrl.pad_bits(), 0);

        // Quick-pill Up / Down / B buttons
        ctrl.pointer_down(2, l.dialogue_up_btn.cx, l.dialogue_up_btn.cy, ww, wh, safe, &cfg, true);
        assert_eq!(ctrl.pad_bits(), bits::UP);
        ctrl.pointer_up(2, l.dialogue_up_btn.cx, l.dialogue_up_btn.cy, true);

        ctrl.pointer_down(3, l.dialogue_down_btn.cx, l.dialogue_down_btn.cy, ww, wh, safe, &cfg, true);
        assert_eq!(ctrl.pad_bits(), bits::DOWN);
        ctrl.pointer_up(3, l.dialogue_down_btn.cx, l.dialogue_down_btn.cy, true);

        ctrl.pointer_down(4, l.dialogue_b_btn.cx, l.dialogue_b_btn.cy, ww, wh, safe, &cfg, true);
        assert_eq!(ctrl.pad_bits(), bits::B);

        // Exiting dialogue mode clears active dialogue finger and restores normal joystick
        ctrl.set_dialogue_mode(false);
        assert_eq!(ctrl.pad_bits(), 0);
        ctrl.pointer_down(5, l.dpad.cx + l.dpad.r * 0.65, l.dpad.cy, ww, wh, safe, &cfg, true);
        assert_ne!(ctrl.pad_bits() & bits::RIGHT, 0);
        ctrl.pointer_up(5, l.dpad.cx, l.dpad.cy, true);

        // With touch_vis == false (physical controller), dialogue_mode tap never emits A
        ctrl.set_dialogue_mode(true);
        ctrl.pointer_down(6, ww * 0.5, wh * 0.5, ww, wh, safe, &cfg, false);
        assert_eq!(ctrl.pad_bits(), 0);
    }

    #[test]
    fn take_pad_bits_latches_short_dialogue_tap_released_before_frame() {
        let mut ctrl = TouchController::default();
        let cfg = PokeZConfig::default();
        let (ww, wh) = (2160.0f32, 1848.0f32);
        let safe = [0.0, 0.0, ww, wh];
        ctrl.update_layout(ww, wh, safe, &cfg);
        ctrl.set_dialogue_mode(true);

        // Tap down and up between two frame polls
        ctrl.pointer_down(1, ww * 0.5, wh * 0.5, ww, wh, safe, &cfg, true);
        ctrl.pointer_up(1, ww * 0.5, wh * 0.5, true);
        assert_eq!(ctrl.pad_bits(), 0);
        assert_eq!(ctrl.take_pad_bits(), bits::A);
        // Consumed after one frame
        assert_eq!(ctrl.take_pad_bits(), 0);
    }
}
