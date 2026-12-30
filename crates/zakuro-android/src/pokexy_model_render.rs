//! Zero-dependency CPU Z-buffered textured 3D Pokémon idle portrait renderer for UI screens.
//!
//! Shares the zero-copy `a/0/0/7` `PokemonModelLibrary` + `PokemonAnimator` idle clips so any
//! species `#001..=#721` (including alternate forms & shinies) can render as an interactive 3D
//! idle portrait inside Party, Summary, and Pokédex screens.

use crate::pokexy_anim::PokemonAnimator;
use crate::pokexy_models::PokemonModelLibrary;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zakuro_fs::Title;
use zakuro_gpu::scene3d::{Scene3DModel, Scene3DTexture};

const MAX_ANIM_CACHE: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct ModelFrameBounds {
    pub min_p: [f32; 3],
    pub max_p: [f32; 3],
}

fn compute_referenced_bounds(model: &Scene3DModel) -> Option<ModelFrameBounds> {
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for sm in &model.submeshes {
        for &idx in &sm.indices {
            if let Some(&p) = sm.positions.get(idx as usize) {
                if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() {
                    any = true;
                    for k in 0..3 {
                        min_p[k] = min_p[k].min(p[k]);
                        max_p[k] = max_p[k].max(p[k]);
                    }
                }
            }
        }
    }
    if !any {
        for sm in &model.submeshes {
            for &p in &sm.positions {
                if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() {
                    any = true;
                    for k in 0..3 {
                        min_p[k] = min_p[k].min(p[k]);
                        max_p[k] = max_p[k].max(p[k]);
                    }
                }
            }
        }
    }
    if any && min_p[0].is_finite() && max_p[0].is_finite() {
        Some(ModelFrameBounds { min_p, max_p })
    } else {
        None
    }
}

fn compute_animated_idle_bounds(anim: &mut PokemonAnimator) -> Option<ModelFrameBounds> {
    let total = anim.idle_frames_count();
    let sample_ticks: [u32; 16] = if total > 1.0 {
        std::array::from_fn(|i| ((i as f32 * total) / 16.0).floor() as u32)
    } else {
        [0; 16]
    };
    let count = if total > 1.0 { 16 } else { 1 };
    let mut union: Option<ModelFrameBounds> = None;
    for &tick in &sample_ticks[..count] {
        let model = anim.sample_idle_frame(tick);
        if let Some(b) = compute_referenced_bounds(&model) {
            union = Some(match union {
                None => b,
                Some(mut cur) => {
                    for k in 0..3 {
                        cur.min_p[k] = cur.min_p[k].min(b.min_p[k]);
                        cur.max_p[k] = cur.max_p[k].max(b.max_p[k]);
                    }
                    cur
                }
            });
        }
    }
    union
}

struct UiModelState {
    library: PokemonModelLibrary,
    animators: HashMap<(u16, u8, bool, bool), Option<(PokemonAnimator, Option<ModelFrameBounds>)>>,
    static_bounds: HashMap<(u16, u8, bool, bool), ModelFrameBounds>,
}

static UI_MODELS: Mutex<Option<UiModelState>> = Mutex::new(None);

/// Mounts the zero-copy `a/0/0/7` 3D model library and `a/0/8/9` trainer dress-up library.
pub fn attach_title(title: &Title) {
    let mounted = PokemonModelLibrary::open(title).map(|library| UiModelState {
        library,
        animators: HashMap::new(),
        static_bounds: HashMap::new(),
    });
    let mut guard = UI_MODELS.lock().unwrap_or_else(|e| e.into_inner());
    *guard = mounted;
    crate::pokexy_trainer_render::attach_title(title);
}

/// Releases cached UI 3D models & animators when stopping or switching games.
pub fn clear() {
    let mut guard = UI_MODELS.lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
    crate::pokexy_trainer_render::clear();
}

/// Evaluates `species` (`1..=721`, `form`, `shiny`) at idle animation frame `anim_tick` and
/// rasterizes a centered `size_px x size_px` `ARGB_8888` 3D portrait rotated by `yaw_deg`.
pub fn render_pokemon_model_argb(
    species: u16,
    form: u8,
    shiny: bool,
    size_px: u32,
    yaw_deg: f32,
    anim_tick: u32,
) -> Option<(u32, u32, Vec<u32>)> {
    render_pokemon_model_argb_with_gender(species, form, false, shiny, size_px, yaw_deg, anim_tick)
}

/// Evaluates `species` (`1..=721`, `form`, `female`, `shiny`) at idle animation frame `anim_tick`
/// using precomputed union idle bounds so wing-flaps never cause camera zooming/pulsing.
pub fn render_pokemon_model_argb_with_gender(
    species: u16,
    form: u8,
    female: bool,
    shiny: bool,
    size_px: u32,
    yaw_deg: f32,
    anim_tick: u32,
) -> Option<(u32, u32, Vec<u32>)> {
    if !(1..=721).contains(&species) {
        return None;
    }
    let size = size_px.clamp(32, 320);

    let (model, fixed_bounds): (Arc<Scene3DModel>, Option<ModelFrameBounds>) = {
        let mut guard = UI_MODELS.lock().unwrap_or_else(|e| e.into_inner());
        let state = guard.as_mut()?;
        let key = (species, form, female, shiny);
        if !state.animators.contains_key(&key) {
            if state.animators.len() >= MAX_ANIM_CACHE {
                state.animators.clear();
            }
            let entry = state
                .library
                .load_animated_with_gender(species, form, female, shiny)
                .map(|mut anim| {
                    let bounds = compute_animated_idle_bounds(&mut anim);
                    (anim, bounds)
                });
            state.animators.insert(key, entry);
        }
        if let Some(Some((anim, bounds))) = state.animators.get_mut(&key) {
            let model = anim.sample_idle_frame(anim_tick.wrapping_mul(2));
            (model, *bounds)
        } else {
            let model = state.library.load_with_gender(species, form, female, shiny)?;
            let bounds = if let Some(&cached) = state.static_bounds.get(&key) {
                Some(cached)
            } else if let Some(b) = compute_referenced_bounds(&model) {
                if state.static_bounds.len() >= MAX_ANIM_CACHE * 2 {
                    state.static_bounds.clear();
                }
                state.static_bounds.insert(key, b);
                Some(b)
            } else {
                None
            };
            (model, bounds)
        }
    };

    let (w, h, pixels) = render_scene3d_model_argb_with_bounds(&model, size, yaw_deg, fixed_bounds);
    Some((w, h, pixels))
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn norm3(v: [f32; 3]) -> [f32; 3] {
    let len = dot3(v, v).sqrt();
    if len > 1e-6 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[inline]
fn wrap_coord(coord: i32, size: u32, raw_wrap: u8) -> u32 {
    let sz = size.max(1) as i32;
    let w = match raw_wrap & 0x7 {
        0 | 1 | 4 | 5 => coord.clamp(0, sz - 1),
        3 => {
            let period = coord.rem_euclid(sz * 2);
            if period < sz {
                period
            } else {
                sz * 2 - 1 - period
            }
        }
        _ => coord.rem_euclid(sz),
    };
    w as u32
}

#[inline]
fn sample_texture(tex: Option<&Scene3DTexture>, u: f32, v: f32, wrap_s: u8, wrap_t: u8) -> [f32; 4] {
    let Some(t) = tex else {
        return [1.0, 1.0, 1.0, 1.0];
    };
    if t.width == 0 || t.height == 0 || t.texels.is_empty() {
        return [1.0, 1.0, 1.0, 1.0];
    }
    let w = t.width;
    let h = t.height;
    let fx = u * (w as f32) - 0.5;
    let fy = (1.0 - v) * (h as f32) - 0.5;
    let x0_f = fx.floor();
    let y0_f = fy.floor();
    let tx = fx - x0_f;
    let ty = fy - y0_f;
    let x0 = x0_f as i32;
    let y0 = y0_f as i32;

    let fetch = |cx: i32, cy: i32| -> [f32; 4] {
        let sx = wrap_coord(cx, w, wrap_s);
        let sy = wrap_coord(cy, h, wrap_t);
        let idx = (sy * w + sx) as usize;
        if let Some(p) = t.texels.get(idx) {
            [
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
                p[3] as f32 / 255.0,
            ]
        } else {
            [1.0, 1.0, 1.0, 1.0]
        }
    };

    let c00 = fetch(x0, y0);
    let c10 = fetch(x0 + 1, y0);
    let c01 = fetch(x0, y0 + 1);
    let c11 = fetch(x0 + 1, y0 + 1);
    std::array::from_fn(|i| {
        let top = c00[i] + (c10[i] - c00[i]) * tx;
        let bot = c01[i] + (c11[i] - c01[i]) * tx;
        top + (bot - top) * ty
    })
}

#[inline]
fn blend_over(dst: &mut [f32; 4], src_rgb: [f32; 3], src_a: f32) {
    let sa = src_a.clamp(0.0, 1.0);
    if sa <= 1e-4 {
        return;
    }
    let da = dst[3];
    let out_a = sa + da * (1.0 - sa);
    if out_a > 1e-5 {
        let inv_a = 1.0 / out_a;
        let carry = da * (1.0 - sa);
        dst[0] = ((src_rgb[0] * sa + dst[0] * carry) * inv_a).clamp(0.0, 1.0);
        dst[1] = ((src_rgb[1] * sa + dst[1] * carry) * inv_a).clamp(0.0, 1.0);
        dst[2] = ((src_rgb[2] * sa + dst[2] * carry) * inv_a).clamp(0.0, 1.0);
        dst[3] = out_a.clamp(0.0, 1.0);
    }
}

#[derive(Clone, Copy)]
struct ProjVert {
    sx: f32,
    sy: f32,
    inv_z: f32,
    uv: [f32; 2],
    mask_uv: [f32; 2],
    normal: [f32; 3],
    valid: bool,
}

#[derive(Clone, Copy)]
struct CameraSpec {
    width: u32,
    height: u32,
    yaw_deg: f32,
    pitch_rad: f32,
    center: [f32; 3],
    eye: [f32; 3],
    target: [f32; 3],
    tan_half_y: f32,
    draw_shadow: Option<(f32, f32)>, // (floor_y_rel, bound_x)
    key_light: [f32; 3],
    ambient_base: f32,
    diffuse_gain: f32,
    rim_gain: f32,
}

/// Software-rasterizes `model` into a `size x size` straight-RGBA `ARGB_8888` buffer.
pub fn render_scene3d_model_argb(
    model: &Scene3DModel,
    size: u32,
    yaw_deg: f32,
) -> (u32, u32, Vec<u32>) {
    render_scene3d_model_argb_with_bounds(model, size, yaw_deg, None)
}

/// Software-rasterizes `model` into a `size x size` straight-RGBA `ARGB_8888` buffer using
/// optional precomputed `fixed_bounds` so camera framing remains constant across idle animation ticks.
pub fn render_scene3d_model_argb_with_bounds(
    model: &Scene3DModel,
    size: u32,
    yaw_deg: f32,
    fixed_bounds: Option<ModelFrameBounds>,
) -> (u32, u32, Vec<u32>) {
    let sz = size.max(1);
    let Some(bounds) = fixed_bounds.or_else(|| compute_referenced_bounds(model)) else {
        return (sz, sz, vec![0u32; (sz * sz) as usize]);
    };
    let min_p = bounds.min_p;
    let max_p = bounds.max_p;

    let center = [
        (min_p[0] + max_p[0]) * 0.5,
        (min_p[1] + max_p[1]) * 0.5,
        (min_p[2] + max_p[2]) * 0.5,
    ];
    let hx = ((max_p[0] - min_p[0]) * 0.5).max(0.05);
    let hy = ((max_p[1] - min_p[1]) * 0.5).max(0.05);
    let hz = ((max_p[2] - min_p[2]) * 0.5).max(0.05);

    let tan_half_y = 16.0f32.to_radians().tan();
    let pitch_rad = 10.0f32.to_radians();
    let horiz_r = (hx * hx + hz * hz).sqrt();
    let fit_half = hy.max(horiz_r * 0.88);
    let dist = (fit_half / tan_half_y) * 1.12 + horiz_r * 0.35;

    let cam = CameraSpec {
        width: sz,
        height: sz,
        yaw_deg,
        pitch_rad,
        center,
        eye: [0.0f32, dist * pitch_rad.sin(), dist * pitch_rad.cos()],
        target: [0.0f32, -hy * 0.04, 0.0f32],
        tan_half_y,
        draw_shadow: Some((min_p[1] - center[1], horiz_r)),
        key_light: norm3([0.36, 0.72, 0.59]),
        ambient_base: 0.72,
        diffuse_gain: 0.30,
        rim_gain: 0.09,
    };
    rasterize_scene3d_argb(model, &cam)
}

/// Software-rasterizes `model` into a rectangular full-body studio portrait (`width x height`)
/// spanning vertically from `min_y` (feet + subtle contact shadow) to `top_y` with soft headroom
/// and transparent alpha background.
pub fn render_scene3d_full_portrait_argb(
    model: &Scene3DModel,
    width: u32,
    height: u32,
    yaw_deg: f32,
    min_y: f32,
    top_y: f32,
) -> (u32, u32, Vec<u32>) {
    let w = width.clamp(48, 360);
    let h = height.clamp(48, 420);
    let span_y = (top_y - min_y).max(1.0);
    let cutoff_y = min_y - 1.0;

    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    for sm in &model.submeshes {
        for &vi in &sm.indices {
            let Some(&p) = sm.positions.get(vi as usize) else {
                continue;
            };
            if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() && p[1] >= cutoff_y {
                min_x = min_x.min(p[0]);
                max_x = max_x.max(p[0]);
                min_z = min_z.min(p[2]);
                max_z = max_z.max(p[2]);
            }
        }
    }
    if !min_x.is_finite() || !max_x.is_finite() {
        return (w, h, vec![0u32; (w * h) as usize]);
    }

    let frame_bottom_y = min_y - span_y * 0.04;
    let frame_top_y = top_y + span_y * 0.05;
    let center = [
        (min_x + max_x) * 0.5,
        (frame_bottom_y + frame_top_y) * 0.5,
        (min_z + max_z) * 0.5,
    ];
    let half_y = ((frame_top_y - frame_bottom_y) * 0.5).max(0.5);
    let hx = ((max_x - min_x) * 0.5).max(0.5);
    let hz = ((max_z - min_z) * 0.5).max(0.5);
    let bound_r = (hx * hx + hz * hz).sqrt();

    let aspect = (w as f32) / (h as f32);
    let tan_half_y = 13.5f32.to_radians().tan();
    let pitch_rad = 4.0f32.to_radians();
    let dist_y = half_y / tan_half_y;
    let dist_x = (bound_r * 1.12) / (tan_half_y * aspect);
    let dist = dist_y.max(dist_x) + bound_r * 0.45;

    let cam = CameraSpec {
        width: w,
        height: h,
        yaw_deg,
        pitch_rad,
        center,
        eye: [0.0f32, dist * pitch_rad.sin(), dist * pitch_rad.cos()],
        target: [0.0f32, 0.0f32, 0.0f32],
        tan_half_y,
        draw_shadow: Some((min_p_shadow(min_y, center[1]), bound_r * 0.72)),
        key_light: norm3([0.32, 0.52, 0.79]),
        ambient_base: 0.78,
        diffuse_gain: 0.25,
        rim_gain: 0.11,
    };
    rasterize_scene3d_argb(model, &cam)
}

#[inline]
fn min_p_shadow(min_y: f32, center_y: f32) -> f32 {
    min_y - center_y
}

/// Software-rasterizes a tightly framed, near-orthographic front head shot (`size x size`)
/// for 16-bit NPC/trainer minimap icon generation with crisp Gen-5 cel lighting and no shadow.
pub fn render_scene3d_head_argb(
    model: &Scene3DModel,
    size: u32,
    yaw_deg: f32,
    min_y: f32,
    max_y: f32,
) -> (u32, u32, Vec<u32>) {
    let sz = size.clamp(16, 256);
    let cutoff_y = min_y - 0.5;
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    for sm in &model.submeshes {
        for &vi in &sm.indices {
            let Some(&p) = sm.positions.get(vi as usize) else {
                continue;
            };
            if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() && p[1] >= cutoff_y {
                min_x = min_x.min(p[0]);
                max_x = max_x.max(p[0]);
                min_z = min_z.min(p[2]);
                max_z = max_z.max(p[2]);
            }
        }
    }
    if !min_x.is_finite() || !max_x.is_finite() {
        return (sz, sz, vec![0u32; (sz * sz) as usize]);
    }

    let center = [
        (min_x + max_x) * 0.5,
        (min_y + max_y) * 0.5,
        (min_z + max_z) * 0.5,
    ];
    let half_x = ((max_x - min_x) * 0.5).max(0.25);
    let half_y = ((max_y - min_y) * 0.5).max(0.25);
    let hz = ((max_z - min_z) * 0.5).max(0.25);

    let tan_half_y = 6.0f32.to_radians().tan();
    let pitch_rad = (-3.5f32).to_radians();
    let dist = (half_y.max(half_x) * 1.08) / tan_half_y + hz;

    let cam = CameraSpec {
        width: sz,
        height: sz,
        yaw_deg,
        pitch_rad,
        center,
        eye: [0.0f32, dist * pitch_rad.sin(), dist * pitch_rad.cos()],
        target: [0.0f32, 0.0f32, 0.0f32],
        tan_half_y,
        draw_shadow: None,
        key_light: norm3([0.20, 0.55, 0.81]),
        ambient_base: 0.86,
        diffuse_gain: 0.18,
        rim_gain: 0.0,
    };
    rasterize_scene3d_argb(model, &cam)
}

fn rasterize_scene3d_argb(model: &Scene3DModel, cam: &CameraSpec) -> (u32, u32, Vec<u32>) {
    let w_usize = cam.width.max(1) as usize;
    let h_usize = cam.height.max(1) as usize;
    let total = w_usize * h_usize;
    let mut color_buf = vec![[0.0f32; 4]; total];
    let mut depth_buf = vec![0.0f32; total];

    let (sin_yaw, cos_yaw) = cam.yaw_deg.to_radians().sin_cos();
    let w_f = cam.width as f32;
    let h_f = cam.height as f32;
    let tan_half_y = cam.tan_half_y;
    let tan_half_x = tan_half_y * (w_f / h_f);
    let center = cam.center;
    let eye = cam.eye;
    let cam_f = norm3(sub3(cam.target, eye));
    let cam_r = norm3(cross3(cam_f, [0.0, 1.0, 0.0]));
    let cam_u = cross3(cam_r, cam_f);

    let project_point = |wp: [f32; 3]| -> (f32, f32, f32, bool) {
        let rel = sub3(wp, eye);
        let ez = dot3(rel, cam_f);
        if !ez.is_finite() || ez <= 0.05 {
            return (0.0, 0.0, 0.0, false);
        }
        let ex = dot3(rel, cam_r);
        let ey = dot3(rel, cam_u);
        let inv_z = 1.0 / ez;
        let ndc_x = (ex * inv_z) / tan_half_x;
        let ndc_y = (ey * inv_z) / tan_half_y;
        let sx = (0.5 + 0.5 * ndc_x) * w_f;
        let sy = (0.5 - 0.5 * ndc_y) * h_f;
        (sx, sy, inv_z, sx.is_finite() && sy.is_finite())
    };

    // Subtle grounded contact shadow beneath feet (used for full-body Pokémon renders)
    if let Some((floor_y_rel, bound_x)) = cam.draw_shadow {
        let (sh_cx, sh_cy, _, sh_ok) = project_point([0.0, floor_y_rel, 0.0]);
        if sh_ok {
            let min_dim = w_f.min(h_f);
            let (rx_px, _, _, rx_ok) = project_point([bound_x * 0.72, floor_y_rel, 0.0]);
            let sh_rx = if rx_ok {
                (rx_px - sh_cx).abs().clamp(min_dim * 0.14, min_dim * 0.40)
            } else {
                min_dim * 0.24
            };
            let sh_ry = (sh_rx * 0.34).max(2.0);
            let y0 = ((sh_cy - sh_ry).floor() as isize).max(0);
            let y1 = ((sh_cy + sh_ry).ceil() as isize).min((h_usize as isize) - 1);
            let x0 = ((sh_cx - sh_rx).floor() as isize).max(0);
            let x1 = ((sh_cx + sh_rx).ceil() as isize).min((w_usize as isize) - 1);
            for py in y0..=y1 {
                let dy = ((py as f32) + 0.5 - sh_cy) / sh_ry;
                for px in x0..=x1 {
                    let dx = ((px as f32) + 0.5 - sh_cx) / sh_rx;
                    let r2 = dx * dx + dy * dy;
                    if r2 < 1.0 {
                        let falloff = (1.0 - r2) * (1.0 - r2);
                        let dst = &mut color_buf[(py as usize) * w_usize + (px as usize)];
                        blend_over(dst, [0.02, 0.05, 0.12], falloff * 0.34);
                    }
                }
            }
        }
    }

    let key_light = cam.key_light;
    let view_dir = norm3([0.0, cam.pitch_rad.sin(), cam.pitch_rad.cos()]);
    let mut projected: Vec<ProjVert> = Vec::new();

    for pass_alpha in [false, true] {
        for sm in &model.submeshes {
            if sm.alpha_blend != pass_alpha || sm.positions.is_empty() || sm.indices.len() < 3 {
                continue;
            }
            let has_normals = sm.normals.len() == sm.positions.len();
            let mask_tex_ref = sm
                .alpha_mask_texture
                .as_ref()
                .filter(|_| sm.alpha_mask_uvs.len() == sm.positions.len());
            projected.clear();
            projected.reserve(sm.positions.len());

            for (i, &pos) in sm.positions.iter().enumerate() {
                if !pos[0].is_finite() || !pos[1].is_finite() || !pos[2].is_finite() {
                    projected.push(ProjVert {
                        sx: 0.0,
                        sy: 0.0,
                        inv_z: 0.0,
                        uv: [0.0, 0.0],
                        mask_uv: [0.0, 0.0],
                        normal: [0.0, 0.0, 1.0],
                        valid: false,
                    });
                    continue;
                }
                let lx = pos[0] - center[0];
                let ly = pos[1] - center[1];
                let lz = pos[2] - center[2];
                let wp = [
                    lx * cos_yaw + lz * sin_yaw,
                    ly,
                    -lx * sin_yaw + lz * cos_yaw,
                ];
                let (sx, sy, inv_z, ok) = project_point(wp);
                let normal = if has_normals {
                    let n = sm.normals[i];
                    norm3([
                        n[0] * cos_yaw + n[2] * sin_yaw,
                        n[1],
                        -n[0] * sin_yaw + n[2] * cos_yaw,
                    ])
                } else {
                    [0.0, 0.0, 1.0]
                };
                let uv = sm.uvs.get(i).copied().unwrap_or([0.5, 0.5]);
                let mask_uv = if mask_tex_ref.is_some() {
                    sm.alpha_mask_uvs.get(i).copied().unwrap_or([0.5, 0.5])
                } else {
                    [0.0, 0.0]
                };
                projected.push(ProjVert {
                    sx,
                    sy,
                    inv_z,
                    uv,
                    mask_uv,
                    normal,
                    valid: ok,
                });
            }

            let tex_ref = sm.texture.as_ref();
            for tri in sm.indices.chunks_exact(3) {
                let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                let (Some(&a), Some(&b), Some(&c)) =
                    (projected.get(ia), projected.get(ib), projected.get(ic))
                else {
                    continue;
                };
                if !a.valid || !b.valid || !c.valid {
                    continue;
                }
                let area = (b.sx - a.sx) * (c.sy - a.sy) - (b.sy - a.sy) * (c.sx - a.sx);
                if area.abs() < 1e-4 {
                    continue;
                }
                let inv_area = 1.0 / area;

                let flat_n = if !has_normals {
                    let pa = sm.positions[ia];
                    let pb = sm.positions[ib];
                    let pc = sm.positions[ic];
                    let e1 = sub3(pb, pa);
                    let e2 = sub3(pc, pa);
                    let raw = norm3(cross3(e1, e2));
                    let rn = norm3([
                        raw[0] * cos_yaw + raw[2] * sin_yaw,
                        raw[1],
                        -raw[0] * sin_yaw + raw[2] * cos_yaw,
                    ]);
                    if dot3(rn, view_dir) < 0.0 {
                        [-rn[0], -rn[1], -rn[2]]
                    } else {
                        rn
                    }
                } else {
                    [0.0, 0.0, 1.0]
                };

                let min_x = (a.sx.min(b.sx).min(c.sx).floor() as isize).max(0);
                let max_x = (a.sx.max(b.sx).max(c.sx).ceil() as isize).min((w_usize as isize) - 1);
                let min_y = (a.sy.min(b.sy).min(c.sy).floor() as isize).max(0);
                let max_y = (a.sy.max(b.sy).max(c.sy).ceil() as isize).min((h_usize as isize) - 1);
                if min_x > max_x || min_y > max_y {
                    continue;
                }

                for py in min_y..=max_y {
                    let y = (py as f32) + 0.5;
                    for px in min_x..=max_x {
                        let x = (px as f32) + 0.5;
                        let w0 = ((c.sx - b.sx) * (y - b.sy) - (c.sy - b.sy) * (x - b.sx)) * inv_area;
                        let w1 = ((a.sx - c.sx) * (y - c.sy) - (a.sy - c.sy) * (x - c.sx)) * inv_area;
                        let w2 = ((b.sx - a.sx) * (y - a.sy) - (b.sy - a.sy) * (x - a.sx)) * inv_area;
                        if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                            continue;
                        }

                        let inv_z = w0 * a.inv_z + w1 * b.inv_z + w2 * c.inv_z;
                        if !inv_z.is_finite() || inv_z <= 0.0 {
                            continue;
                        }
                        let pix_idx = (py as usize) * w_usize + (px as usize);
                        if inv_z <= depth_buf[pix_idx] {
                            continue;
                        }

                        let z = 1.0 / inv_z;
                        let u = (w0 * a.uv[0] * a.inv_z
                            + w1 * b.uv[0] * b.inv_z
                            + w2 * c.uv[0] * c.inv_z)
                            * z;
                        let v = (w0 * a.uv[1] * a.inv_z
                            + w1 * b.uv[1] * b.inv_z
                            + w2 * c.uv[1] * c.inv_z)
                            * z;

                        let mut texel = sample_texture(tex_ref, u, v, sm.wrap_s, sm.wrap_t);
                        if let Some(mtex) = mask_tex_ref {
                            let mu = (w0 * a.mask_uv[0] * a.inv_z
                                + w1 * b.mask_uv[0] * b.inv_z
                                + w2 * c.mask_uv[0] * c.inv_z)
                                * z;
                            let mv = (w0 * a.mask_uv[1] * a.inv_z
                                + w1 * b.mask_uv[1] * b.inv_z
                                + w2 * c.mask_uv[1] * c.inv_z)
                                * z;
                            let mask = sample_texture(
                                Some(mtex),
                                mu,
                                mv,
                                sm.alpha_mask_wrap_s,
                                sm.alpha_mask_wrap_t,
                            );
                            texel[3] *= mask[3];
                        }
                        if !pass_alpha && texel[3] <= (24.0 / 255.0) {
                            continue;
                        }
                        if pass_alpha && texel[3] <= (4.0 / 255.0) {
                            continue;
                        }

                        let n = if has_normals {
                            norm3([
                                (w0 * a.normal[0] * a.inv_z
                                    + w1 * b.normal[0] * b.inv_z
                                    + w2 * c.normal[0] * c.inv_z)
                                    * z,
                                (w0 * a.normal[1] * a.inv_z
                                    + w1 * b.normal[1] * b.inv_z
                                    + w2 * c.normal[1] * c.inv_z)
                                    * z,
                                (w0 * a.normal[2] * a.inv_z
                                    + w1 * b.normal[2] * b.inv_z
                                    + w2 * c.normal[2] * c.inv_z)
                                    * z,
                            ])
                        } else {
                            flat_n
                        };

                        let ndl = dot3(n, key_light).max(0.0);
                        let shade = (cam.ambient_base + cam.diffuse_gain * ndl).min(1.06);
                        let rim = (1.0 - dot3(n, view_dir).abs()).clamp(0.0, 1.0).powi(2) * cam.rim_gain;
                        let lit_rgb = [
                            (texel[0] * shade + rim * 0.35).clamp(0.0, 1.0),
                            (texel[1] * shade + rim * 0.72).clamp(0.0, 1.0),
                            (texel[2] * shade + rim).clamp(0.0, 1.0),
                        ];

                        if !pass_alpha {
                            depth_buf[pix_idx] = inv_z;
                            color_buf[pix_idx] = [lit_rgb[0], lit_rgb[1], lit_rgb[2], 1.0];
                        } else {
                            blend_over(&mut color_buf[pix_idx], lit_rgb, texel[3]);
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::with_capacity(total);
    for px in color_buf {
        let r = (px[0] * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
        let g = (px[1] * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
        let b = (px[2] * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
        let a = (px[3] * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
        out.push((a << 24) | (r << 16) | (g << 8) | b);
    }
    (cam.width, cam.height, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zakuro_gpu::scene3d::Scene3DSubMesh;

    fn make_quad_model(tex: Scene3DTexture, z_a: f32, z_b: Option<(f32, [u8; 4])>) -> Scene3DModel {
        let mut submeshes = vec![Scene3DSubMesh {
            positions: vec![
                [-1.0, -1.0, z_a],
                [1.0, -1.0, z_a],
                [1.0, 1.0, z_a],
                [-1.0, 1.0, z_a],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            colors: Vec::new(),
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: Some(tex),
            alpha_blend: false,
            wrap_s: 0,
            wrap_t: 0,
            alpha_mask_texture: None,
            alpha_mask_uvs: Vec::new(),
            alpha_mask_wrap_s: 2,
            alpha_mask_wrap_t: 2,
        }];
        if let Some((zb, rgba)) = z_b {
            let tex_b = Scene3DTexture {
                width: 2,
                height: 2,
                texels: Arc::from(vec![rgba; 4]),
            };
            submeshes.push(Scene3DSubMesh {
                positions: vec![
                    [-0.6, -0.6, zb],
                    [0.6, -0.6, zb],
                    [0.6, 0.6, zb],
                    [-0.6, 0.6, zb],
                ],
                normals: vec![[0.0, 0.0, 1.0]; 4],
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                colors: Vec::new(),
                indices: vec![0, 1, 2, 0, 2, 3],
                texture: Some(tex_b),
                alpha_blend: false,
                wrap_s: 2,
                wrap_t: 2,
                alpha_mask_texture: None,
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            });
        }
        Scene3DModel {
            submeshes,
            min_y: -1.0,
            height: 2.0,
            max_radius: 1.5,
        }
    }

    #[test]
    fn renders_textured_quad_with_pica_uv_v_flip_and_transparent_corners() {
        // 2x2 texture top-down rows: row 0 (top, v=1) is RED; row 1 (bottom, v=0) is BLUE.
        let tex = Scene3DTexture {
            width: 2,
            height: 2,
            texels: Arc::from(vec![
                [255, 0, 0, 255],
                [255, 0, 0, 255],
                [0, 0, 255, 255],
                [0, 0, 255, 255],
            ]),
        };
        let model = make_quad_model(tex, 0.0, None);
        let (w, h, px) = render_scene3d_model_argb(&model, 96, 0.0);
        assert_eq!((w, h), (96, 96));

        // Top-left corner outside geometry must stay transparent.
        assert_eq!((px[0] >> 24) & 0xFF, 0);

        // Upper-center of quad should be reddish (row 0 / v near 1), lower-center should be bluish (row 1 / v near 0).
        let top_sample = px[28 * 96 + 48];
        let bot_sample = px[68 * 96 + 48];
        assert_eq!((top_sample >> 24) & 0xFF, 255);
        assert_eq!((bot_sample >> 24) & 0xFF, 255);
        assert!(((top_sample >> 16) & 0xFF) > (top_sample & 0xFF));
        assert!((bot_sample & 0xFF) > ((bot_sample >> 16) & 0xFF));
    }

    #[test]
    fn nearer_quad_depth_occludes_farther_quad() {
        let far_blue = Scene3DTexture {
            width: 2,
            height: 2,
            texels: Arc::from(vec![[0, 40, 240, 255]; 4]),
        };
        // Camera is on +Z, so z_b = +0.5 is closer than z_a = -0.5.
        let model = make_quad_model(far_blue, -0.5, Some((0.5, [20, 220, 40, 255])));
        let (_, _, px) = render_scene3d_model_argb(&model, 80, 0.0);
        let center = px[40 * 80 + 40];
        let g = (center >> 8) & 0xFF;
        let b = center & 0xFF;
        assert!(g > b, "nearer green quad should occlude farther blue quad: g={g} b={b}");
    }

    #[test]
    fn wrap_modes_handle_out_of_range_coords_safely() {
        assert_eq!(wrap_coord(-3, 4, 0), 0); // ClampToEdge
        assert_eq!(wrap_coord(9, 4, 0), 3);
        assert_eq!(wrap_coord(-1, 4, 2), 3); // Repeat
        assert_eq!(wrap_coord(5, 4, 2), 1);
        assert_eq!(wrap_coord(4, 4, 3), 3); // MirroredRepeat
        assert_eq!(wrap_coord(-1, 4, 3), 0);
    }

    #[test]
    fn alpha_mask_clips_alpha_blended_decal_to_mask_alpha() {
        let base_blue = Scene3DTexture {
            width: 2,
            height: 2,
            texels: Arc::from(vec![[20, 60, 220, 255]; 4]),
        };
        let red_iris = Scene3DTexture {
            width: 2,
            height: 2,
            texels: Arc::from(vec![[230, 30, 30, 255]; 4]),
        };
        // Top half (row 0, v near 1) is opaque in mask; bottom half (row 1, v near 0) is alpha=0
        let eye_mask = Scene3DTexture {
            width: 2,
            height: 2,
            texels: Arc::from(vec![
                [128, 128, 128, 255],
                [128, 128, 128, 255],
                [128, 128, 128, 0],
                [128, 128, 128, 0],
            ]),
        };
        let quad_pos = vec![
            [-1.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [1.0, 1.0, 0.0],
            [-1.0, 1.0, 0.0],
        ];
        let decal_pos = vec![
            [-1.0, -1.0, 0.05],
            [1.0, -1.0, 0.05],
            [1.0, 1.0, 0.05],
            [-1.0, 1.0, 0.05],
        ];
        let quad_uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let model = Scene3DModel {
            submeshes: vec![
                Scene3DSubMesh {
                    positions: quad_pos,
                    normals: vec![[0.0, 0.0, 1.0]; 4],
                    uvs: quad_uvs.clone(),
                    colors: Vec::new(),
                    indices: vec![0, 1, 2, 0, 2, 3],
                    texture: Some(base_blue),
                    alpha_blend: false,
                    wrap_s: 0,
                    wrap_t: 0,
                    alpha_mask_texture: None,
                    alpha_mask_uvs: Vec::new(),
                    alpha_mask_wrap_s: 2,
                    alpha_mask_wrap_t: 2,
                },
                Scene3DSubMesh {
                    positions: decal_pos,
                    normals: vec![[0.0, 0.0, 1.0]; 4],
                    uvs: quad_uvs.clone(),
                    colors: Vec::new(),
                    indices: vec![0, 1, 2, 0, 2, 3],
                    texture: Some(red_iris),
                    alpha_blend: true,
                    wrap_s: 0,
                    wrap_t: 0,
                    alpha_mask_texture: Some(eye_mask),
                    alpha_mask_uvs: quad_uvs,
                    alpha_mask_wrap_s: 0,
                    alpha_mask_wrap_t: 0,
                },
            ],
            min_y: -1.0,
            height: 2.0,
            max_radius: 1.5,
        };

        let (_, _, px) = render_scene3d_model_argb(&model, 96, 0.0);
        let top = px[30 * 96 + 48];
        let bot = px[66 * 96 + 48];
        assert!(
            ((top >> 16) & 0xFF) > (top & 0xFF),
            "top unmasked half must show red decal: 0x{top:08X}"
        );
        assert!(
            (bot & 0xFF) > ((bot >> 16) & 0xFF),
            "bottom masked-out half must preserve blue base: 0x{bot:08X}"
        );
    }

    #[test]
    fn real_rom_talonflame_fixed_bounds_and_pyroar_gender_renders() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        attach_title(&title);

        for tick in 0..8u32 {
            let (w, h, px) = render_pokemon_model_argb_with_gender(663, 0, false, false, 132, -22.0, tick)
                .expect("render Talonflame");
            assert_eq!((w, h), (132, 132));
            assert!(px.iter().any(|&p| (p >> 24) > 20), "empty Talonflame frame {tick}");
        }
        {
            let mut guard = UI_MODELS.lock().unwrap_or_else(|e| e.into_inner());
            let state = guard.as_mut().unwrap();
            let entry = state.animators.get_mut(&(663, 0, false, false)).unwrap().as_mut().unwrap();
            let fixed = entry.1.expect("Talonflame fixed union bounds must be cached");
            for k in 0..3 {
                assert!(fixed.min_p[k].is_finite() && fixed.max_p[k].is_finite());
            }
            for tick in 0..8u32 {
                let model = entry.0.sample_idle_frame(tick.wrapping_mul(2));
                let frame_b = compute_referenced_bounds(&model).unwrap();
                for k in 0..3 {
                    assert!(
                        frame_b.min_p[k] >= fixed.min_p[k] - 1.5
                            && frame_b.max_p[k] <= fixed.max_p[k] + 1.5,
                        "tick {tick} axis {k} escaped fixed union bounds: frame=({:.2}..{:.2}) fixed=({:.2}..{:.2}) total_frames={}",
                        frame_b.min_p[k],
                        frame_b.max_p[k],
                        fixed.min_p[k],
                        fixed.max_p[k],
                        entry.0.idle_frames_count()
                    );
                }
            }
        }

        let (_, _, male_px) =
            render_pokemon_model_argb_with_gender(668, 0, false, false, 132, -22.0, 0)
                .expect("render Pyroar Male");
        let (_, _, female_px) =
            render_pokemon_model_argb_with_gender(668, 0, true, false, 132, -22.0, 0)
                .expect("render Pyroar Female");
        assert!(male_px.iter().any(|&p| (p >> 24) > 20));
        assert!(female_px.iter().any(|&p| (p >> 24) > 20));
        assert_ne!(male_px, female_px, "Pyroar Male and Female renders must differ");

        clear();
    }
}
