//! High-resolution 3D X/Y Trainer Card full-body portrait assembler & software renderer.
//!
//! Reads the live/patched Pokémon X/Y dress-up GARC (`a/0/8/9`) and authentic trainer idle poses
//! (`a/1/4/0` & `a/1/5/6`), assembles the player's equipped [`FashionFields`] head-to-toe, applies
//! `_0m`/`_m`/`_h` skin/iris/hair compositing, evaluates the in-game idle pose via 3x4 skeletal
//! skinning, and renders via [`crate::pokexy_model_render::render_scene3d_full_portrait_argb`].

use crate::garc::GarcIndex;
use crate::pokexy_anim::{
    euler_zyx_to_quat, parse_gf1_motion_pack, quat_trs_to_3x4, Gf1Motion,
};
use crate::pokexy_bch::{
    decompress_lz11, extract_bch_all_textures, extract_bch_skinned_parts, mul_3x4,
    parse_gf_container_slots, trs_to_3x4, BchBone, ExtractedBchSkinnedParts,
};
use crate::pokexy_fashion::FashionFields;
use crate::pokexy_model_render::{render_scene3d_full_portrait_argb, render_scene3d_head_argb};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zakuro_fs::Title;
use zakuro_gpu::scene3d::{Scene3DModel, Scene3DSubMesh, Scene3DTexture};

const MAX_PORTRAIT_CACHE: usize = 12;
const H3D_BONE_FLAG_SEGMENT_SCALE_COMPENSATE: u32 = 1u32 << 22;

struct DressupConfig {
    table_base: usize,
    mbase: usize,
    tbase: usize,
    fallback_model: usize,
    hat_acc_cat: u16,
    socks_cat: u16,
    shoes_cat: u16,
    bag_cat: u16,
    dress_cat: Option<u16>,
    face00_model: usize,
    default_shoe_row: usize,
    default_socks_row: usize,
}

const MALE_CFG: DressupConfig = DressupConfig {
    table_base: 449,
    mbase: 456,
    tbase: 495,
    fallback_model: 494, // bt0002_00
    hat_acc_cat: 10,
    socks_cat: 6,
    shoes_cat: 7,
    bag_cat: 8,
    dress_cat: None,
    face00_model: 465,
    default_shoe_row: 8,  // Black Sneakers (b2_shoes_shoes)
    default_socks_row: 4, // No Socks (bare ankle mask)
};

const FEMALE_CFG: DressupConfig = DressupConfig {
    table_base: 0,
    mbase: 7,
    tbase: 71,
    fallback_model: 70, // bt0001_00
    hat_acc_cat: 11,
    socks_cat: 7,
    shoes_cat: 8,
    bag_cat: 9,
    dress_cat: Some(6),
    face00_model: 21,
    default_shoe_row: 0,  // Riding Boots Pink (b1_shoes_lboots)
    default_socks_row: 0, // Knee Socks Black
};

#[derive(Clone, Default)]
pub(crate) struct TrainerMotionLibs {
    pub male_idle: Option<Gf1Motion>,
    pub female_idle: Option<Gf1Motion>,
}

struct TrainerDressupState {
    garc_bytes: Vec<u8>,
    garc_index: GarcIndex,
    motions: TrainerMotionLibs,
    cache: HashMap<PortraitCacheKey, (u32, u32, Vec<u32>)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PortraitCacheKey {
    fields: FashionFields,
    width: u32,
    height: u32,
    yaw_i32: i32,
}

static TRAINER_DRESSUP: Mutex<Option<TrainerDressupState>> = Mutex::new(None);

fn unpack_tm_slots(entry: &[u8]) -> Vec<Vec<u8>> {
    let decomp;
    let payload = if entry.first() == Some(&0x11) {
        let Some(d) = decompress_lz11(entry, 4 * 1024 * 1024) else {
            return Vec::new();
        };
        decomp = d;
        &decomp[..]
    } else {
        entry
    };
    let Some(slots) = parse_gf_container_slots(payload) else {
        return Vec::new();
    };
    slots
        .into_iter()
        .filter_map(|opt| opt.map(|(s, e)| payload[s..e].to_vec()))
        .collect()
}

pub(crate) fn load_trainer_motions(title: &Title) -> TrainerMotionLibs {
    let mut libs = TrainerMotionLibs::default();
    if let Some(a140) = title.romfs_file_slice("a/1/4/0") {
        if let Ok(idx) = GarcIndex::parse(a140) {
            if let Some(entry2) = idx.entry_slice(a140, 2) {
                // a/1/4/0 e=2 is tr0001 (Female): slot 4 is Serena's relaxed hand-on-hip pose
                let subs = unpack_tm_slots(entry2);
                if let Some(pack) = subs.first().and_then(|s| parse_gf1_motion_pack(s)) {
                    libs.female_idle = pack.motions.into_iter().find(|m| m.slot == 4);
                }
            }
            if let Some(entry7) = idx.entry_slice(a140, 7) {
                // a/1/4/0 e=7 is tr0002 (Male): slot 9 is Calem's broad relaxed standing idle
                let subs = unpack_tm_slots(entry7);
                if let Some(pack) = subs.first().and_then(|s| parse_gf1_motion_pack(s)) {
                    libs.male_idle = pack.motions.into_iter().find(|m| m.slot == 9);
                }
            }
        }
    }
    if libs.female_idle.is_none() || libs.male_idle.is_none() {
        if let Some(a156) = title.romfs_file_slice("a/1/5/6") {
            if let Ok(idx) = GarcIndex::parse(a156) {
                if let Some(entry0) = idx.entry_slice(a156, 0) {
                    let subs = unpack_tm_slots(entry0);
                    if libs.female_idle.is_none() {
                        if let Some(pack) = subs.first().and_then(|s| parse_gf1_motion_pack(s)) {
                            libs.female_idle = pack.motions.into_iter().find(|m| m.slot == 1);
                        }
                    }
                    if libs.male_idle.is_none() {
                        if let Some(pack) = subs.get(1).and_then(|s| parse_gf1_motion_pack(s)) {
                            libs.male_idle = pack.motions.into_iter().find(|m| m.slot == 1);
                        }
                    }
                }
            }
        }
    }
    libs
}

/// Caches `a/0/8/9` (including any active `pokexy_custom_boy` patched textures) and authentic
/// trainer idle poses (`a/1/4/0`, `a/1/5/6`) when a title loads.
pub fn attach_title(title: &Title) {
    let mounted = title.read_romfs_file("a/0/8/9").and_then(|garc_bytes| {
        let garc_index = GarcIndex::parse(&garc_bytes).ok()?;
        let motions = load_trainer_motions(title);
        Some(TrainerDressupState {
            garc_bytes,
            garc_index,
            motions,
            cache: HashMap::new(),
        })
    });
    let mut guard = TRAINER_DRESSUP.lock().unwrap_or_else(|e| e.into_inner());
    *guard = mounted;
}

/// Releases cached `a/0/8/9` dress-up bytes and rendered portraits when stopping or switching games.
pub fn clear() {
    let mut guard = TRAINER_DRESSUP.lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

/// Renders a head-only 3D shot from the currently attached `a/0/8/9` trainer dress-up state.
pub(crate) fn render_cached_trainer_head_argb(
    fields: &FashionFields,
    size: u32,
    yaw_deg: f32,
) -> Option<(u32, u32, Vec<u32>)> {
    let guard = TRAINER_DRESSUP.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.as_ref()?;
    render_trainer_head_from_garc(&state.garc_bytes, &state.garc_index, fields, size, yaw_deg)
}

/// Renders a waist-up 3D portrait of the player character wearing `fields`.
pub fn render_trainer_portrait_argb(
    fields: &FashionFields,
    width: u32,
    height: u32,
    yaw_deg: f32,
) -> Option<(u32, u32, Vec<u32>)> {
    let w = width.clamp(48, 360);
    let h = height.clamp(48, 420);
    let yaw_i32 = (yaw_deg * 10.0).round() as i32;
    let key = PortraitCacheKey {
        fields: fields.clone(),
        width: w,
        height: h,
        yaw_i32,
    };

    let mut guard = TRAINER_DRESSUP.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.as_mut()?;
    if let Some(cached) = state.cache.get(&key) {
        return Some(cached.clone());
    }
    let rendered = render_from_garc_bytes(
        &state.garc_bytes,
        &state.garc_index,
        Some(&state.motions),
        fields,
        w,
        h,
        yaw_deg,
    )?;
    if state.cache.len() >= MAX_PORTRAIT_CACHE {
        state.cache.clear();
    }
    state.cache.insert(key, rendered.clone());
    Some(rendered)
}

#[derive(Debug, Default)]
pub(crate) struct DressupTables {
    by_cat: HashMap<u16, Vec<(u16, u16)>>,
    t1: Vec<Vec<u16>>,
    t2: Vec<Vec<u16>>,
    t3: Vec<Vec<u16>>,
    t3_cnt: usize,
    t4: Vec<Vec<u16>>,
    t4_cnt: usize,
}

fn read_u16_le(d: &[u8], off: usize) -> Option<u16> {
    let b = d.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

pub(crate) fn parse_u16_offset_lists(data: &[u8]) -> Vec<Vec<u16>> {
    let Some(first_off) = read_u16_le(data, 0).map(|v| v as usize) else {
        return Vec::new();
    };
    if first_off < 2 || first_off > data.len() || (first_off & 1) != 0 {
        return Vec::new();
    }
    let n = first_off / 2;
    let mut offs = Vec::with_capacity(n);
    for i in 0..n {
        offs.push(read_u16_le(data, i * 2).unwrap_or(0) as usize);
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let s = offs[i].min(data.len());
        let e = offs.get(i + 1).copied().unwrap_or(data.len()).min(data.len());
        let mut row = Vec::new();
        if e >= s {
            for pos in (s..e).step_by(2) {
                if let Some(v) = read_u16_le(data, pos) {
                    row.push(v);
                }
            }
        }
        out.push(row);
    }
    out
}

fn parse_tex_sub_table(data: &[u8]) -> (usize, Vec<Vec<u16>>) {
    let Some(cnt) = read_u16_le(data, 0).map(|v| v as usize) else {
        return (0, Vec::new());
    };
    if cnt == 0 || data.len() < (1 + cnt + 2 * cnt + 1) * 2 {
        return (0, Vec::new());
    }
    let offs_base = (1 + cnt) * 2;
    let total_lists = cnt * 2;
    let mut out = Vec::with_capacity(total_lists);
    for li in 0..total_lists {
        let s = read_u16_le(data, offs_base + li * 2).unwrap_or(0) as usize;
        let e = read_u16_le(data, offs_base + (li + 1) * 2).unwrap_or(s as u16) as usize;
        let mut vals = Vec::new();
        if e >= s && e <= data.len() {
            for pos in (s..e).step_by(2) {
                if let Some(v) = read_u16_le(data, pos) {
                    vals.push(v);
                }
            }
        }
        out.push(vals);
    }
    (cnt, out)
}

pub(crate) fn parse_dressup_tables(
    garc: &[u8],
    index: &GarcIndex,
    base: usize,
) -> Option<DressupTables> {
    let t0 = index.entry_slice(garc, base)?;
    let mut by_cat: HashMap<u16, Vec<(u16, u16)>> = HashMap::new();
    for chunk in t0.chunks_exact(6) {
        let cat = u16::from_le_bytes([chunk[0], chunk[1]]);
        let sub = u16::from_le_bytes([chunk[2], chunk[3]]);
        let idx = u16::from_le_bytes([chunk[4], chunk[5]]);
        by_cat.entry(cat).or_default().push((sub, idx));
    }
    let t1 = index
        .entry_slice(garc, base + 1)
        .map(parse_u16_offset_lists)
        .unwrap_or_default();
    let t2 = index
        .entry_slice(garc, base + 2)
        .map(parse_u16_offset_lists)
        .unwrap_or_default();
    let (t3_cnt, t3) = index
        .entry_slice(garc, base + 3)
        .map(parse_tex_sub_table)
        .unwrap_or((0, Vec::new()));
    let (t4_cnt, t4) = index
        .entry_slice(garc, base + 4)
        .map(parse_tex_sub_table)
        .unwrap_or((0, Vec::new()));

    Some(DressupTables {
        by_cat,
        t1,
        t2,
        t3,
        t3_cnt,
        t4,
        t4_cnt,
    })
}

fn entry_bch_bytes(garc: &[u8], index: &GarcIndex, idx: usize) -> Option<Vec<u8>> {
    let raw = index.entry_slice(garc, idx)?;
    if raw.starts_with(b"BCH\0") {
        return Some(raw.to_vec());
    }
    if raw.first() == Some(&0x11) {
        let dec = decompress_lz11(raw, 8 * 1024 * 1024)?;
        if dec.starts_with(b"BCH\0") {
            return Some(dec);
        }
    }
    None
}

fn resolve_l1_models(l1: &[u16]) -> Vec<u16> {
    if l1.len() < 2 {
        return Vec::new();
    }
    let n_items = (l1[0] & 0xFF) as usize;
    let n_sub = l1[1] as usize;
    let start = 2 + n_items;
    let mut out = Vec::new();
    if start < l1.len() {
        for &v in &l1[start..(start + n_sub).min(l1.len())] {
            if v < 60000 {
                out.push(v);
            }
        }
    }
    out
}

/// Resolves `(model_garc_idx, sub_id, Vec<(tex_slot, tex_garc_idx)>)` for `(cat, row_idx, variant_idx)`.
fn resolve_cat_item_variant(
    tables: &DressupTables,
    cfg: &DressupConfig,
    cat: u16,
    row_idx: usize,
    variant_idx: usize,
) -> Option<(Option<usize>, u16, Vec<(u16, usize)>)> {
    let rows = tables.by_cat.get(&cat)?;
    let &(sub, idx) = rows.get(row_idx).or_else(|| rows.first())?;

    // Battle dress-up GARC (`a/0/8/9`) marks Pajama clothes with `n_models = 0` & placeholder textures;
    // remap them cleanly to full-scale UV-matched clothes so chest/legs never vanish or glitch.
    if cfg.table_base == 449 {
        if cat == 4 && sub == 17 && row_idx != 22 {
            return resolve_cat_item_variant(tables, cfg, 4, 22, variant_idx);
        }
        if cat == 5 && sub == 22 && row_idx != 1 {
            return resolve_cat_item_variant(tables, cfg, 5, 1, variant_idx);
        }
    } else {
        if cat == 4 && sub == 19 && row_idx != 0 {
            return resolve_cat_item_variant(tables, cfg, 4, 0, variant_idx);
        }
        if cat == 5 && sub == 29 && row_idx != 6 {
            return resolve_cat_item_variant(tables, cfg, 5, 6, variant_idx);
        }
    }

    let mut model_garc = None;
    if let Some(l1) = tables.t1.get(sub as usize) {
        let n_items = (l1.first().copied().unwrap_or(0) & 0xFF) as usize;
        let n_vars = (l1.first().copied().unwrap_or(0) >> 8) as usize;
        let n_sub = l1.get(1).copied().unwrap_or(0) as usize;
        let tail = l1.get(2 + n_items..).unwrap_or(&[]);
        if n_vars >= 2 && tail.len() >= 4 {
            // Multiple `(model_rel, flag)` pairs (e.g., pants `_lboots` vs `_shoes`, female hair bangs)
            let mut models = Vec::new();
            for pair in tail.chunks_exact(2) {
                if pair[0] < 60000 {
                    models.push(cfg.mbase + pair[0] as usize);
                }
            }
            if !models.is_empty() {
                model_garc = Some(models[variant_idx.min(models.len() - 1)]);
            }
        } else if n_sub > 0 {
            if let Some(&rel_m) = resolve_l1_models(l1).first() {
                model_garc = Some(cfg.mbase + rel_m as usize);
            }
        }
    }
    if cfg.table_base == 449 && cat == 0 && sub == 3 && model_garc.is_none() {
        model_garc = Some(cfg.mbase + 20);
    }
    if cfg.table_base != 449 && cat == cfg.shoes_cat && sub == 40 && model_garc == Some(cfg.mbase + 44) {
        model_garc = None;
    }

    let mut tex_refs = Vec::new();
    if (idx as usize) < tables.t2.len() {
        let l2 = &tables.t2[idx as usize];
        if l2.len() == 2 {
            if l2[1] < 60000 {
                tex_refs.push((l2[0], cfg.tbase + l2[1] as usize));
            }
        } else if l2.len() >= 3 && (l2.len() & 1) == 1 {
            let slot = l2[0];
            for &rel_t in &l2[1..] {
                if rel_t < 60000 {
                    tex_refs.push((slot, cfg.tbase + rel_t as usize));
                }
            }
        } else {
            for pair in l2.chunks_exact(2) {
                if pair[1] < 60000 {
                    tex_refs.push((pair[0], cfg.tbase + pair[1] as usize));
                }
            }
        }
    }
    Some((model_garc, sub, tex_refs))
}

fn resolve_cat_item(
    tables: &DressupTables,
    cfg: &DressupConfig,
    cat: u16,
    row_idx: usize,
) -> Option<(Option<usize>, Vec<(u16, usize)>)> {
    let (m, _, t) = resolve_cat_item_variant(tables, cfg, cat, row_idx, 0)?;
    Some((m, t))
}

/// Color presets matching Pokémon X/Y hair colors (`0..=4`) and contact/eye colors (`0..=4`).
fn hair_color_rgb(hair_color: u8) -> [f32; 3] {
    match hair_color {
        0 => [0.16, 0.17, 0.21], // Black
        1 => [0.48, 0.30, 0.20], // Medium Brown
        2 => [0.87, 0.72, 0.34], // Honey Blonde
        3 => [0.76, 0.35, 0.18], // Orange / Auburn
        4 => [0.64, 0.50, 0.32], // Dark Blonde / Caramel
        5 => [0.88, 0.80, 0.62], // Platinum Blonde (if present)
        _ => [0.48, 0.30, 0.20],
    }
}

fn eye_color_rgb(fields: &FashionFields) -> [f32; 3] {
    let idx = if fields.contacts {
        fields.contact_color
    } else {
        // Default starter iris color if contacts disabled (Brown=1 / Blue-Gray=2)
        2
    };
    match idx {
        0 => [0.34, 0.20, 0.12], // Brown
        1 => [0.54, 0.40, 0.16], // Hazel
        2 => [0.24, 0.38, 0.66], // Standard Blue / Slate
        3 => [0.18, 0.56, 0.36], // Green
        4 => [0.18, 0.52, 0.82], // Blue
        _ => [0.24, 0.38, 0.66],
    }
}

/// Skin-tone RGB multipliers converting GameFreak's neutral base skin (~0.85, 0.83, 0.84)
/// into Pokémon X/Y's 4 calibrated skin tones while preserving baked shading & AO.
fn skin_tone_mul(skin: u8) -> [f32; 3] {
    match skin {
        0 => [1.14, 1.01, 0.92], // Fair / Pale
        1 => [1.12, 0.94, 0.81], // Light (canonical Calem/Serena)
        2 => [0.96, 0.74, 0.58], // Medium Tan
        3 => [0.72, 0.50, 0.37], // Deep Tan
        _ => [1.12, 0.94, 0.81],
    }
}

/// Returns normalized `[0..=1]` mask intensities (auto-selecting RGB luminance vs A8 alpha-only).
fn mask_samples_01(msk: &Scene3DTexture) -> (bool, u32, u32) {
    let rgb_active = msk
        .texels
        .iter()
        .any(|p| p[0] > 8 || p[1] > 8 || p[2] > 8);
    (rgb_active, msk.width.max(1), msk.height.max(1))
}

#[inline]
fn sample_mask_01(msk: &Scene3DTexture, rgb_active: bool, mw: u32, mh: u32, x: u32, y: u32, w: u32, h: u32) -> f32 {
    let mx = (x * mw / w.max(1)).min(mw - 1);
    let my = (y * mh / h.max(1)).min(mh - 1);
    let m = msk.texels[(my * mw + mx) as usize];
    let raw = if rgb_active {
        m[0].max(m[1]).max(m[2])
    } else {
        m[3]
    };
    raw as f32 / 255.0
}

/// Applies Pokémon X/Y skin-tone tinting (via `_0m`/`_1m` skin mask) and eye/contact iris tinting
/// onto a face or mouth diffuse texture while keeping white sclera/catchlights & dark lashes pure.
fn apply_face_skin_and_eye_tint(
    diffuse: &Scene3DTexture,
    mask: Option<&Scene3DTexture>,
    skin_mul: [f32; 3],
    eye_rgb: [f32; 3],
    tint_eyes: bool,
) -> Scene3DTexture {
    let m_info = mask.map(mask_samples_01);
    let mut texels = Vec::with_capacity(diffuse.texels.len());
    for y in 0..diffuse.height {
        for x in 0..diffuse.width {
            let p = diffuse.texels[(y * diffuse.width + x) as usize];
            let skin_w = match (mask, m_info) {
                (Some(msk), Some((rgb_active, mw, mh))) => {
                    sample_mask_01(msk, rgb_active, mw, mh, x, y, diffuse.width, diffuse.height)
                }
                _ => {
                    // Fallback if no mask: neutral pixels darker than pure sclera white
                    let avg = (p[0] as f32 + p[1] as f32 + p[2] as f32) / 3.0;
                    if avg > 180.0 && avg < 245.0 { 1.0 } else { 0.0 }
                }
            };

            let r0 = p[0] as f32 / 255.0;
            let g0 = p[1] as f32 / 255.0;
            let b0 = p[2] as f32 / 255.0;

            let mut out_r = r0 * (1.0 - skin_w + skin_mul[0] * skin_w);
            let mut out_g = g0 * (1.0 - skin_w + skin_mul[1] * skin_w);
            let mut out_b = b0 * (1.0 - skin_w + skin_mul[2] * skin_w);

            if tint_eyes && skin_w < 0.35 {
                let lum = 0.299 * r0 + 0.587 * g0 + 0.114 * b0;
                // Iris sits in mid-luminance `(0.26..0.82)` inside the non-skin eye cutout.
                if (0.26..0.82).contains(&lum) && (p[2] as i16 - p[0] as i16) >= -10 {
                    let iris_w = 1.0 - skin_w / 0.35;
                    let ir = (lum * eye_rgb[0] * 1.95).clamp(0.0, 1.0);
                    let ig = (lum * eye_rgb[1] * 1.95).clamp(0.0, 1.0);
                    let ib = (lum * eye_rgb[2] * 1.95).clamp(0.0, 1.0);
                    out_r = out_r * (1.0 - iris_w) + ir * iris_w;
                    out_g = out_g * (1.0 - iris_w) + ig * iris_w;
                    out_b = out_b * (1.0 - iris_w) + ib * iris_w;
                }
            }

            texels.push([
                (out_r * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                (out_g * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                (out_b * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                p[3],
            ]);
        }
    }
    Scene3DTexture {
        width: diffuse.width,
        height: diffuse.height,
        texels: Arc::from(texels),
    }
}

/// Applies skin-tone tinting onto bare arms/neck/hands inside clothing textures via paired `_m` mask
/// (and falls back cleanly on pure-neutral pale skin regions if `_m` is empty).
fn apply_clothing_skin_mask(
    diffuse: &Scene3DTexture,
    mask: Option<&Scene3DTexture>,
    skin_mul: [f32; 3],
) -> Scene3DTexture {
    let Some(msk) = mask else {
        return diffuse.clone();
    };
    let (rgb_active, mw, mh) = mask_samples_01(msk);
    let (mut min_v, mut max_v) = (255u8, 0u8);
    for p in msk.texels.iter() {
        let v = if rgb_active { p[0].max(p[1]).max(p[2]) } else { p[3] };
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }
    // Skip empty masks (all 0 or all 255 in alpha-unused formats)
    if max_v <= 8 || min_v >= 245 {
        return diffuse.clone();
    }
    let mut texels = Vec::with_capacity(diffuse.texels.len());
    for y in 0..diffuse.height {
        for x in 0..diffuse.width {
            let p = diffuse.texels[(y * diffuse.width + x) as usize];
            let m = sample_mask_01(msk, rgb_active, mw, mh, x, y, diffuse.width, diffuse.height);
            let r = (p[0] as f32 / 255.0) * (1.0 - m + skin_mul[0] * m);
            let g = (p[1] as f32 / 255.0) * (1.0 - m + skin_mul[1] * m);
            let b = (p[2] as f32 / 255.0) * (1.0 - m + skin_mul[2] * m);
            texels.push([
                (r * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                (g * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                (b * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                p[3],
            ]);
        }
    }
    Scene3DTexture {
        width: diffuse.width,
        height: diffuse.height,
        texels: Arc::from(texels),
    }
}

/// Applies hair color tinting + highlight mask (`_h`) onto a decoded hair texture.
fn apply_hair_tint(
    diffuse: &Scene3DTexture,
    mask: Option<&Scene3DTexture>,
    tint_rgb: [f32; 3],
) -> Scene3DTexture {
    let m_info = mask.map(mask_samples_01);
    let mut texels = Vec::with_capacity(diffuse.texels.len());
    for y in 0..diffuse.height {
        for x in 0..diffuse.width {
            let p = diffuse.texels[(y * diffuse.width + x) as usize];
            let luma = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0;
            let h = match (mask, m_info) {
                (Some(msk), Some((rgb_active, mw, mh))) => {
                    sample_mask_01(msk, rgb_active, mw, mh, x, y, diffuse.width, diffuse.height)
                }
                _ => 0.25,
            };
            let boost = 1.38 + h * 0.34;
            texels.push([
                (luma * tint_rgb[0] * boost * 255.0).clamp(0.0, 255.0) as u8,
                (luma * tint_rgb[1] * boost * 255.0).clamp(0.0, 255.0) as u8,
                (luma * tint_rgb[2] * boost * 255.0).clamp(0.0, 255.0) as u8,
                p[3],
            ]);
        }
    }
    Scene3DTexture {
        width: diffuse.width,
        height: diffuse.height,
        texels: Arc::from(texels),
    }
}

/// Computes world 3x4 matrices + `world * inv_bind` skin matrices with custom local Euler pose overrides.
fn build_posed_skin_mats(
    bones: &[BchBone],
    pose_rot_deltas: &HashMap<&'static str, [f32; 3]>,
) -> (Vec<[f32; 12]>, Vec<[f32; 12]>) {
    let mut world: Vec<[f32; 12]> = Vec::with_capacity(bones.len());
    let mut skin_mats: Vec<[f32; 12]> = Vec::with_capacity(bones.len());
    for b in bones {
        let mut rot = b.rotation;
        if let Some(delta) = pose_rot_deltas.get(b.name.as_str()) {
            rot[0] += delta[0];
            rot[1] += delta[1];
            rot[2] += delta[2];
        }
        let local = trs_to_3x4(b.scale, rot, b.translation);
        let wm = if b.parent >= 0 && (b.parent as usize) < world.len() {
            let p_idx = b.parent as usize;
            let parent_scale = bones[p_idx].scale;
            if (b.flags & H3D_BONE_FLAG_SEGMENT_SCALE_COMPENSATE) != 0
                && (parent_scale[0] - 1.0).abs()
                    .max((parent_scale[1] - 1.0).abs())
                    .max((parent_scale[2] - 1.0).abs())
                    > 1e-4
            {
                let inv_ps = [
                    if parent_scale[0].abs() > 1e-5 { 1.0 / parent_scale[0] } else { 1.0 },
                    if parent_scale[1].abs() > 1e-5 { 1.0 / parent_scale[1] } else { 1.0 },
                    if parent_scale[2].abs() > 1e-5 { 1.0 / parent_scale[2] } else { 1.0 },
                ];
                let comp = trs_to_3x4(inv_ps, [0.0; 3], [0.0; 3]);
                mul_3x4(&world[p_idx], &mul_3x4(&comp, &local))
            } else {
                mul_3x4(&world[p_idx], &local)
            }
        } else {
            local
        };
        skin_mats.push(mul_3x4(&wm, &b.inv_bind));
        world.push(wm);
    }
    (world, skin_mats)
}

pub(crate) enum PoseSource<'a> {
    Gf1(&'a Gf1Motion, f32),
    Procedural(&'a HashMap<&'static str, [f32; 3]>),
}

fn build_posed_skin_mats_from_gf1(
    bones: &[BchBone],
    motion: &Gf1Motion,
    frame: f32,
) -> (Vec<[f32; 12]>, Vec<[f32; 12]>) {
    let mut track_by_name: HashMap<&str, &crate::pokexy_anim::Gf1BoneTrack> =
        HashMap::with_capacity(motion.bones.len());
    for bt in &motion.bones {
        track_by_name.insert(bt.name.as_str(), bt);
    }

    let mut parent_scales: Vec<[f32; 3]> = Vec::with_capacity(bones.len());
    let mut world: Vec<[f32; 12]> = Vec::with_capacity(bones.len());
    let mut skin_mats: Vec<[f32; 12]> = Vec::with_capacity(bones.len());

    for b in bones {
        let bt = track_by_name.get(b.name.as_str()).copied();
        let is_root = b.name == "Origin" || b.parent < 0;

        let mut trans = b.translation;
        let mut rot_q = euler_zyx_to_quat(b.rotation[0], b.rotation[1], b.rotation[2]);
        let mut scale = b.scale;
        let mut is_world = false;

        if let Some(tr) = bt {
            is_world = tr.is_world_space;
            if !is_root {
                if let Some(c) = &tr.channels[0] {
                    trans[0] = c.eval(frame);
                }
                if let Some(c) = &tr.channels[2] {
                    trans[2] = c.eval(frame);
                }
            }
            if let Some(c) = &tr.channels[1] {
                trans[1] = c.eval(frame);
            }
            let has_rot = tr.channels[3].is_some() || tr.channels[4].is_some() || tr.channels[5].is_some();
            if has_rot {
                let rx = tr.channels[3].as_ref().map_or(b.rotation[0], |c| c.eval(frame));
                let ry = tr.channels[4].as_ref().map_or(b.rotation[1], |c| c.eval(frame));
                let rz = tr.channels[5].as_ref().map_or(b.rotation[2], |c| c.eval(frame));
                rot_q = euler_zyx_to_quat(rx, ry, rz);
            }
            if let Some(c) = &tr.channels[6] {
                scale[0] = c.eval(frame);
            }
            if let Some(c) = &tr.channels[7] {
                scale[1] = c.eval(frame);
            }
            if let Some(c) = &tr.channels[8] {
                scale[2] = c.eval(frame);
            }
        }
        parent_scales.push(scale);

        let local = if b.parent >= 0 && (b.parent as usize) < parent_scales.len() {
            let p_idx = b.parent as usize;
            let ps = parent_scales[p_idx];
            if (b.flags & H3D_BONE_FLAG_SEGMENT_SCALE_COMPENSATE) != 0
                && (ps[0] - 1.0).abs().max((ps[1] - 1.0).abs()).max((ps[2] - 1.0).abs()) > 1e-4
            {
                let mut rs = quat_trs_to_3x4(scale, rot_q, trans);
                let inv = [
                    if ps[0].abs() > 1e-5 { 1.0 / ps[0] } else { 1.0 },
                    if ps[1].abs() > 1e-5 { 1.0 / ps[1] } else { 1.0 },
                    if ps[2].abs() > 1e-5 { 1.0 / ps[2] } else { 1.0 },
                ];
                for r in 0..3 {
                    rs[r * 4] *= inv[0];
                    rs[r * 4 + 1] *= inv[1];
                    rs[r * 4 + 2] *= inv[2];
                }
                rs
            } else {
                quat_trs_to_3x4(scale, rot_q, trans)
            }
        } else {
            quat_trs_to_3x4(scale, rot_q, trans)
        };

        let mut wm = if b.parent >= 0 && (b.parent as usize) < world.len() {
            mul_3x4(&world[b.parent as usize], &local)
        } else {
            local
        };
        if is_world {
            wm[3] = trans[0];
            wm[7] = trans[1];
            wm[11] = trans[2];
        }
        skin_mats.push(mul_3x4(&wm, &b.inv_bind));
        world.push(wm);
    }
    (world, skin_mats)
}

fn build_posed_skin_mats_from_source(
    bones: &[BchBone],
    pose: &PoseSource<'_>,
) -> (Vec<[f32; 12]>, Vec<[f32; 12]>) {
    match pose {
        PoseSource::Gf1(mot, frame) => build_posed_skin_mats_from_gf1(bones, mot, *frame),
        PoseSource::Procedural(deltas) => build_posed_skin_mats(bones, deltas),
    }
}

fn skin_part_into(
    parts: &ExtractedBchSkinnedParts,
    pose: &PoseSource<'_>,
    filter_fn: &dyn Fn(usize, &str, u16, bool) -> Option<Scene3DTexture>,
    out_submeshes: &mut Vec<Scene3DSubMesh>,
) -> (Option<f32>, f32) {
    let (world, skin_mats) = build_posed_skin_mats_from_source(&parts.bones, pose);
    let mut waist_y: Option<f32> = None;
    for (bi, b) in parts.bones.iter().enumerate() {
        if b.name == "Waist" || b.name == "Hips" {
            let wy = world[bi][7];
            if wy.is_finite() {
                waist_y = Some(match waist_y {
                    Some(prev) => prev.min(wy),
                    None => wy,
                });
            }
        }
    }

    let mut max_y = f32::NEG_INFINITY;
    for (mi, part) in parts.parts.iter().enumerate() {
        let Some(tex) = filter_fn(mi, &part.mesh.material_tex_name, part.node_index, part.visible) else {
            continue;
        };
        let mesh = &part.mesh;
        let alpha_blend = tex.texels.iter().any(|p| p[3] > 2 && p[3] < 248);

        for sm in &mesh.submeshes {
            let mut positions = Vec::with_capacity(mesh.bind_positions.len());
            let mut normals = Vec::with_capacity(mesh.bind_normals.len());
            for (vi, &p0) in mesh.bind_positions.iter().enumerate() {
                let n0 = mesh.bind_normals.get(vi).copied().unwrap_or([0.0, 1.0, 0.0]);
                if sm.bone_palette.is_empty() || skin_mats.is_empty() {
                    positions.push(p0);
                    normals.push(n0);
                    continue;
                }
                let idxs = mesh.bone_indices[vi];
                let wts = mesh.bone_weights[vi];
                if sm.skinning == 2 {
                    let pal_slot = (idxs[0] as usize).min(sm.bone_palette.len() - 1);
                    let b_idx = (sm.bone_palette[pal_slot] as usize).min(world.len() - 1);
                    let m = &world[b_idx];
                    let p = [
                        m[0] * p0[0] + m[1] * p0[1] + m[2] * p0[2] + m[3],
                        m[4] * p0[0] + m[5] * p0[1] + m[6] * p0[2] + m[7],
                        m[8] * p0[0] + m[9] * p0[1] + m[10] * p0[2] + m[11],
                    ];
                    let nx = m[0] * n0[0] + m[1] * n0[1] + m[2] * n0[2];
                    let ny = m[4] * n0[0] + m[5] * n0[1] + m[6] * n0[2];
                    let nz = m[8] * n0[0] + m[9] * n0[1] + m[10] * n0[2];
                    let len = (nx * nx + ny * ny + nz * nz).sqrt();
                    positions.push(p);
                    normals.push(if len > 1e-5 { [nx / len, ny / len, nz / len] } else { n0 });
                } else {
                    let mut px = 0.0f32;
                    let mut py = 0.0f32;
                    let mut pz = 0.0f32;
                    let mut nx = 0.0f32;
                    let mut ny = 0.0f32;
                    let mut nz = 0.0f32;
                    let mut wsum = 0.0f32;
                    for c in 0..4 {
                        let w = wts[c];
                        if c > 0 && w <= 0.0 {
                            continue;
                        }
                        let pal_slot = (idxs[c] as usize).min(sm.bone_palette.len() - 1);
                        let b_idx = (sm.bone_palette[pal_slot] as usize).min(skin_mats.len() - 1);
                        let m = &skin_mats[b_idx];
                        px += w * (m[0] * p0[0] + m[1] * p0[1] + m[2] * p0[2] + m[3]);
                        py += w * (m[4] * p0[0] + m[5] * p0[1] + m[6] * p0[2] + m[7]);
                        pz += w * (m[8] * p0[0] + m[9] * p0[1] + m[10] * p0[2] + m[11]);
                        nx += w * (m[0] * n0[0] + m[1] * n0[1] + m[2] * n0[2]);
                        ny += w * (m[4] * n0[0] + m[5] * n0[1] + m[6] * n0[2]);
                        nz += w * (m[8] * n0[0] + m[9] * n0[1] + m[10] * n0[2]);
                        wsum += w;
                    }
                    if wsum <= 1e-5 {
                        positions.push(p0);
                        normals.push(n0);
                    } else {
                        positions.push([px, py, pz]);
                        let len = (nx * nx + ny * ny + nz * nz).sqrt();
                        normals.push(if len > 1e-5 { [nx / len, ny / len, nz / len] } else { n0 });
                    }
                }
            }
            for &vi in &sm.indices {
                if let Some(p) = positions.get(vi as usize) {
                    if p[1].is_finite() {
                        max_y = max_y.max(p[1]);
                    }
                }
            }
            out_submeshes.push(Scene3DSubMesh {
                positions,
                normals,
                uvs: mesh.uvs.clone(),
                colors: Vec::new(),
                indices: sm.indices.clone(),
                texture: Some(tex.clone()),
                alpha_blend,
                wrap_s: mesh.wrap_s,
                wrap_t: mesh.wrap_t,
                alpha_mask_texture: None,
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            });
        }
    }
    (waist_y, max_y)
}

fn natural_trainer_card_pose() -> HashMap<&'static str, [f32; 3]> {
    let mut map = HashMap::new();
    // Pokémon X/Y battle skeletons (`tr0001_00_ba`, `tr0002_00_ba`) bind in T-pose along X.
    // Lower both shoulders & upper arms closer to torso sides with slight forward elbow relax + curled fingers.
    map.insert("Spine1", [0.0, 0.06, 0.0]);
    map.insert("Spine2", [0.0, 0.08, 0.0]);
    map.insert("Head", [0.02, -0.10, 0.0]);
    map.insert("LShoulder", [0.0, 0.0, -0.18]);
    map.insert("LArmA", [0.0, 0.05, -1.08]);
    map.insert("LArmB", [0.0, 0.0, -0.10]);
    map.insert("LForeArm", [0.0, 0.12, 0.14]);
    map.insert("RShoulder", [0.0, 0.0, 0.18]);
    map.insert("RArmA", [0.0, -0.05, 1.08]);
    map.insert("RArmB", [0.0, 0.0, 0.10]);
    map.insert("RForeArm", [0.0, -0.12, -0.14]);
    for b in ["LFingerA1", "LFingerB1", "LFingerC1", "LFingerA2", "LFingerB2", "LFingerC2"] {
        map.insert(b, [0.0, 0.0, 0.25]);
    }
    for b in ["RFingerA1", "RFingerB1", "RFingerC1", "RFingerA2", "RFingerB2", "RFingerC2"] {
        map.insert(b, [0.0, 0.0, -0.25]);
    }
    map
}

fn load_tex_from_entry(garc: &[u8], index: &GarcIndex, entry_idx: usize) -> Vec<(String, Scene3DTexture)> {
    let Some(bch) = entry_bch_bytes(garc, index, entry_idx) else {
        return Vec::new();
    };
    extract_bch_all_textures(&bch).into_iter().collect()
}

pub(crate) fn render_from_garc_bytes(
    garc: &[u8],
    index: &GarcIndex,
    motions: Option<&TrainerMotionLibs>,
    fields: &FashionFields,
    width: u32,
    height: u32,
    yaw_deg: f32,
) -> Option<(u32, u32, Vec<u32>)> {
    let chosen_clip = motions.and_then(|libs| {
        if fields.gender == 0 {
            libs.male_idle.as_ref()
        } else {
            libs.female_idle.as_ref()
        }
    });
    render_with_motion_override(garc, index, chosen_clip.map(|m| (m, 0.0)), fields, width, height, yaw_deg)
}

pub(crate) fn render_trainer_head_from_garc(
    garc: &[u8],
    index: &GarcIndex,
    fields: &FashionFields,
    size: u32,
    yaw_deg: f32,
) -> Option<(u32, u32, Vec<u32>)> {
    let scene_model = assemble_trainer_scene_model(garc, index, None, fields, true)?;
    let max_y = scene_model.min_y + scene_model.height;
    Some(render_scene3d_head_argb(
        &scene_model,
        size,
        yaw_deg,
        scene_model.min_y,
        max_y,
    ))
}

pub(crate) fn render_with_motion_override(
    garc: &[u8],
    index: &GarcIndex,
    motion_clip: Option<(&Gf1Motion, f32)>,
    fields: &FashionFields,
    width: u32,
    height: u32,
    yaw_deg: f32,
) -> Option<(u32, u32, Vec<u32>)> {
    let scene_model = assemble_trainer_scene_model(garc, index, motion_clip, fields, false)?;
    let top_y = scene_model.min_y + scene_model.height;
    Some(render_scene3d_full_portrait_argb(
        &scene_model,
        width,
        height,
        yaw_deg,
        scene_model.min_y,
        top_y,
    ))
}

fn assemble_trainer_scene_model(
    garc: &[u8],
    index: &GarcIndex,
    motion_clip: Option<(&Gf1Motion, f32)>,
    fields: &FashionFields,
    head_only: bool,
) -> Option<Scene3DModel> {
    let cfg = if fields.gender == 0 { &MALE_CFG } else { &FEMALE_CFG };
    let tables = parse_dressup_tables(garc, index, cfg.table_base)?;
    let proc_pose = natural_trainer_card_pose();
    let pose = match motion_clip {
        Some((mot, fr)) => PoseSource::Gf1(mot, fr),
        None => PoseSource::Procedural(&proc_pose),
    };

    let hat_worn = fields.hat > 0;
    let skin_idx = (fields.skin as usize).min(tables.t3_cnt.saturating_sub(1));
    let mut submeshes: Vec<Scene3DSubMesh> = Vec::new();
    let mut top_y = f32::NEG_INFINITY;

    // 1. Face (cat=3 or face00 for skin=0)
    let face_model_idx = if skin_idx == 0 {
        Some(cfg.face00_model)
    } else {
        resolve_cat_item(&tables, cfg, 3, skin_idx).and_then(|(m, _)| m)
    };
    let face_t3_slot = if hat_worn { skin_idx } else { tables.t3_cnt + skin_idx };
    let mut face_eye_tex: Option<Scene3DTexture> = None;
    let mut face_eye_mask: Option<Scene3DTexture> = None;
    let mut face_mouth_tex: Option<Scene3DTexture> = None;
    let mut face_mouth_mask: Option<Scene3DTexture> = None;
    if let Some(vals) = tables.t3.get(face_t3_slot) {
        for &rel_t in vals.iter().skip(1) {
            for (name, tex) in load_tex_from_entry(garc, index, cfg.tbase + rel_t as usize) {
                if name.ends_with("_0m") {
                    face_eye_mask = Some(tex);
                } else if name.ends_with("_1m") {
                    face_mouth_mask = Some(tex);
                } else if name.ends_with("_0") {
                    face_eye_tex = Some(tex);
                } else if name.ends_with("_1") {
                    face_mouth_tex = Some(tex);
                }
            }
        }
    }
    let skin_mul = skin_tone_mul(fields.skin);
    let eye_rgb = eye_color_rgb(fields);
    if let Some(m_idx) = face_model_idx {
        if let Some(bch) = entry_bch_bytes(garc, index, m_idx) {
            if let Some(parts) = extract_bch_skinned_parts(&bch) {
                let tinted_face = face_eye_tex.as_ref().map(|ft| {
                    apply_face_skin_and_eye_tint(ft, face_eye_mask.as_ref(), skin_mul, eye_rgb, true)
                });
                let tinted_mouth = face_mouth_tex.as_ref().map(|mt| {
                    apply_face_skin_and_eye_tint(mt, face_mouth_mask.as_ref(), skin_mul, eye_rgb, false)
                });
                let (_wy, my) = skin_part_into(
                    &parts,
                    &pose,
                    &|_mi, mat_tex, node_idx, _vis| {
                        let lower = mat_tex.to_ascii_lowercase();
                        // Skip floating face-paint decals (`paintl` / `paintr` / node 1 on male face)
                        if lower.contains("paint") || (fields.gender == 0 && node_idx == 1) {
                            return None;
                        }
                        if lower.contains("_1") {
                            tinted_mouth.clone().or_else(|| tinted_face.clone())
                        } else {
                            tinted_face.clone().or_else(|| tinted_mouth.clone())
                        }
                    },
                    &mut submeshes,
                );
                top_y = top_y.max(my);
            }
        }
    }

    // 2. Hair (cat=2; 1-based in FashionFields; Female id=0 maps to Medium=row 2)
    let hair_row = if fields.gender == 0 {
        (fields.hair_style.max(1) - 1) as usize
    } else if fields.hair_style == 0 {
        2
    } else {
        (fields.hair_style - 1) as usize
    };
    let hair_row = hair_row.min(tables.t4_cnt.saturating_sub(1));
    let mut hair_model_idx: Option<usize> = None;
    if let Some(rows) = tables.by_cat.get(&2) {
        if let Some(&(sub, _)) = rows.get(hair_row).or_else(|| rows.first()) {
            if let Some(l1) = tables.t1.get(sub as usize) {
                let n_items = (l1.first().copied().unwrap_or(0) & 0xFF) as usize;
                let n_vars = (l1.first().copied().unwrap_or(0) >> 8) as usize;
                let start = 2 + n_items;
                let mut candidates = Vec::new();
                for pair in l1.get(start..).unwrap_or(&[]).chunks(2) {
                    if let Some(&m) = pair.first() {
                        if m < 60000 {
                            candidates.push(cfg.mbase + m as usize);
                        }
                    }
                }
                let pick = if n_vars >= 2 && fields.hair_front > 0 && candidates.len() >= 2 {
                    candidates[1]
                } else if let Some(&c) = candidates.first() {
                    c
                } else {
                    0
                };
                if pick > 0 {
                    hair_model_idx = Some(pick);
                }
            }
        }
    }
    let hair_t4_slot = if hat_worn { hair_row } else { tables.t4_cnt + hair_row };
    let mut hair_base_tex: Option<Scene3DTexture> = None;
    let mut hair_mask_tex: Option<Scene3DTexture> = None;
    if let Some(vals) = tables.t4.get(hair_t4_slot) {
        for &rel_t in vals.iter().skip(1) {
            for (name, tex) in load_tex_from_entry(garc, index, cfg.tbase + rel_t as usize) {
                if name.ends_with("_h") {
                    hair_mask_tex = Some(tex);
                } else {
                    hair_base_tex = Some(tex);
                }
            }
        }
    }
    if let (Some(m_idx), Some(hbase)) = (hair_model_idx, hair_base_tex.as_ref()) {
        if let Some(bch) = entry_bch_bytes(garc, index, m_idx) {
            if let Some(parts) = extract_bch_skinned_parts(&bch) {
                let tinted_hair =
                    apply_hair_tint(hbase, hair_mask_tex.as_ref(), hair_color_rgb(fields.hair_color));
                let any_vis_node0 = parts.parts.iter().any(|p| p.node_index == 0);
                let (_wy, my) = skin_part_into(
                    &parts,
                    &pose,
                    &|_mi, _mat_tex, node_idx, _vis| {
                        if hat_worn && any_vis_node0 && node_idx == 1 {
                            return None;
                        }
                        Some(tinted_hair.clone())
                    },
                    &mut submeshes,
                );
                top_y = top_y.max(my);
            }
        }
    }

    // Helper for clothing parts (Hat, HatAcc, Top/Dress, Bottom, Socks, Shoes, Bag)
    let mut add_clothing_part_variant = |cat: u16, row: usize, variant: usize| {
        let Some((Some(m_idx), _sub, tex_refs)) = resolve_cat_item_variant(&tables, cfg, cat, row, variant) else {
            return;
        };
        let Some(bch) = entry_bch_bytes(garc, index, m_idx) else {
            return;
        };
        let Some(parts) = extract_bch_skinned_parts(&bch) else {
            return;
        };
        let mut first_diffuse: Option<Scene3DTexture> = None;
        let mut mask_tex: Option<Scene3DTexture> = None;
        for (_slot, t_idx) in tex_refs {
            for (name, tex) in load_tex_from_entry(garc, index, t_idx) {
                if name.ends_with("_m") {
                    if mask_tex.is_none() {
                        mask_tex = Some(tex);
                    }
                } else if first_diffuse.is_none() {
                    first_diffuse = Some(tex);
                }
            }
        }
        let Some(diffuse) = first_diffuse else {
            return;
        };
        let tex = apply_clothing_skin_mask(&diffuse, mask_tex.as_ref(), skin_mul);
        let (_wy, my) = skin_part_into(
            &parts,
            &pose,
            &|_mi, _mat_tex, _node_idx, vis| vis.then(|| tex.clone()),
            &mut submeshes,
        );
        top_y = top_y.max(my);
    };

    // 3. Hat & optional Hat Accessory
    if hat_worn {
        add_clothing_part_variant(0, (fields.hat - 1) as usize, 0);
        if fields.hat_accessory > 0 {
            add_clothing_part_variant(cfg.hat_acc_cat, (fields.hat_accessory - 1) as usize, 0);
        }
    }

    // 4..5. Full body clothing (skip when rendering head-only icon)
    if !head_only {
        // 4. Determine Shoes first so Bottom & Socks select matching `_lboots` vs `_shoes` leg geometry
        let req_shoe_row = if fields.shoes > 0 {
            (fields.shoes - 1) as usize
        } else {
            cfg.default_shoe_row
        };
        let (chosen_shoe_row, chosen_shoe_sub) =
            match resolve_cat_item_variant(&tables, cfg, cfg.shoes_cat, req_shoe_row, 0) {
                Some((Some(_), sub, trefs)) if !trefs.is_empty() => (req_shoe_row, sub),
                _ => {
                    let sub = resolve_cat_item_variant(&tables, cfg, cfg.shoes_cat, cfg.default_shoe_row, 0)
                        .map(|(_, s, _)| s)
                        .unwrap_or(0);
                    (cfg.default_shoe_row, sub)
                }
            };
        let shoe_variant = if fields.gender == 0 {
            if chosen_shoe_sub == 27 { 0 } else { 1 }
        } else if chosen_shoe_sub == 38 || chosen_shoe_sub == 39 {
            0
        } else {
            1
        };

        // 5. Top / One-Piece Dress + Bottom + Socks/Bare Legs + Shoes + Bag
        let wearing_dress = fields.gender != 0 && fields.dress > 0 && cfg.dress_cat.is_some();
        if wearing_dress {
            if let Some(d_cat) = cfg.dress_cat {
                add_clothing_part_variant(d_cat, (fields.dress - 1) as usize, 0);
            }
        } else {
            let top_row = if fields.top > 0 { (fields.top - 1) as usize } else { 0 };
            add_clothing_part_variant(4, top_row, 0);
            let bot_row = if fields.bottom > 0 { (fields.bottom - 1) as usize } else { 0 };
            add_clothing_part_variant(5, bot_row, shoe_variant);
        }

        let socks_row = if fields.socks > 0 {
            (fields.socks - 1) as usize
        } else {
            cfg.default_socks_row
        };
        add_clothing_part_variant(cfg.socks_cat, socks_row, shoe_variant);
        add_clothing_part_variant(cfg.shoes_cat, chosen_shoe_row, 0);

        if fields.bag > 0 {
            add_clothing_part_variant(cfg.bag_cat, (fields.bag - 1) as usize, 0);
        }
    }

    // Fallback to full bt0002_00 / bt0001_00 if modular assembly produced no submeshes
    if submeshes.is_empty() {
        if let Some(bch) = entry_bch_bytes(garc, index, cfg.fallback_model) {
            if let Some(parts) = extract_bch_skinned_parts(&bch) {
                let (_wy, my) = skin_part_into(
                    &parts,
                    &pose,
                    &|_mi, _mat_tex, _node_idx, vis| {
                        vis.then(|| Scene3DTexture {
                            width: 1,
                            height: 1,
                            texels: Arc::from(vec![[210, 215, 225, 255]]),
                        })
                    },
                    &mut submeshes,
                );
                top_y = my;
            }
        }
    }

    if submeshes.is_empty() || !top_y.is_finite() {
        return None;
    }

    let min_all_y = submeshes
        .iter()
        .flat_map(|s| s.indices.iter().filter_map(|&vi| s.positions.get(vi as usize).map(|p| p[1])))
        .filter(|y| y.is_finite())
        .fold(f32::INFINITY, f32::min);

    Some(Scene3DModel {
        submeshes,
        min_y: min_all_y,
        height: (top_y - min_all_y).max(1.0),
        max_radius: 1.0,
    })
}

pub(crate) fn save_argb_png(path: &std::path::Path, w: u32, h: u32, argb: &[u32]) {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if (c & 1) != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            }
        }
        !c
    }
    fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(payload);
        let mut crc_in = Vec::with_capacity(4 + payload.len());
        crc_in.extend_from_slice(tag);
        crc_in.extend_from_slice(payload);
        out.extend_from_slice(&crc32(&crc_in).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0);
        for x in 0..w as usize {
            let p = argb[y * w as usize + x];
            raw.push(((p >> 16) & 0xFF) as u8);
            raw.push(((p >> 8) & 0xFF) as u8);
            raw.push((p & 0xFF) as u8);
            raw.push(((p >> 24) & 0xFF) as u8);
        }
    }
    let mut z = vec![0x78u8, 0x01u8];
    let mut pos = 0usize;
    while pos < raw.len() {
        let chunk_len = (raw.len() - pos).min(65535);
        let last = if pos + chunk_len >= raw.len() { 1u8 } else { 0u8 };
        z.push(last);
        z.extend_from_slice(&(chunk_len as u16).to_le_bytes());
        z.extend_from_slice(&(!(chunk_len as u16)).to_le_bytes());
        z.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
    }
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in &raw {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    z.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());

    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &z);
    push_chunk(&mut png, b"IEND", &[]);
    let _ = std::fs::write(path, &png);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokexy_fashion::grayscale_custom_boy_fields;

    #[test]
    fn hair_and_eye_color_tables_produce_distinct_tints() {
        assert_ne!(hair_color_rgb(0), hair_color_rgb(2));
        let mut f = FashionFields {
            contacts: true,
            contact_color: 3,
            ..FashionFields::default()
        };
        let green = eye_color_rgb(&f);
        f.contact_color = 4;
        let blue = eye_color_rgb(&f);
        assert!(green[1] > green[2]);
        assert!(blue[2] > blue[1]);
    }

    #[test]
    fn parses_real_pokemon_x_dressup_and_saves_sanity_pngs() {
        let rom_path =
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let Ok(title) = zakuro_fs::Title::load(rom_path) else {
            return;
        };
        let Some(garc_slice) = title.romfs_file_slice("a/0/8/9") else {
            panic!("a/0/8/9 missing in Pokemon X ROM");
        };
        let index = GarcIndex::parse(garc_slice).expect("valid a/0/8/9 GARC");

        // Build Custom Boy patched a/0/8/9 entry overrides in memory (just like runtime boot)
        let mut replacements = std::collections::BTreeMap::new();
        for (ei, meta) in index.entries().iter().enumerate() {
            if meta.len == 0 || meta.len > 6 * 1024 * 1024 {
                continue;
            }
            if let Some(sl) = index.entry_slice(garc_slice, ei) {
                if let Some((new_bytes, _tex_names, _sk8)) = crate::pokexy_bch::process_garc_entry(
                    sl,
                    true,
                    false,
                    crate::pokexy_bch::SkateboardStyle::default(),
                ) {
                    replacements.insert(ei, new_bytes);
                }
            }
        }
        let patched_garc = crate::garc::rebuild_garc_with_replacements(garc_slice, &replacements)
            .expect("rebuild custom boy a/0/8/9");
        let patched_index = GarcIndex::parse(&patched_garc).expect("patched index");

        let scratch_dir = std::path::Path::new(
            "/home/SteveMcK01/.gemini/antigravity/brain/ed655f3b-1cd3-4aa0-93c6-2be6e468f57c/scratch",
        );
        let _ = std::fs::create_dir_all(scratch_dir);

        let motions = load_trainer_motions(&title);
        let presets = [
            ("full_custom_boy.png", &patched_garc[..], &patched_index, grayscale_custom_boy_fields()),
            (
                "full_vanilla_calem.png",
                garc_slice,
                &index,
                FashionFields {
                    gender: 0,
                    skin: 1,
                    hair_color: 1,
                    hair_style: 1,
                    hair_front: 1,
                    hat: 2,
                    hat_accessory: 0,
                    top: 1,
                    bottom: 5,
                    bag: 1,
                    contacts: false,
                    ..FashionFields::default()
                },
            ),
            (
                "full_vanilla_serena.png",
                garc_slice,
                &index,
                FashionFields {
                    gender: 1,
                    skin: 1,
                    hair_color: 2,
                    hair_style: 2,
                    hair_front: 1,
                    hat: 2,
                    hat_accessory: 0,
                    top: 1,
                    bottom: 1,
                    dress: 0,
                    socks: 1,
                    shoes: 1,
                    bag: 1,
                    contacts: false,
                    ..FashionFields::default()
                },
            ),
            (
                "full_serena_bare_legs.png",
                garc_slice,
                &index,
                FashionFields {
                    gender: 1,
                    skin: 2,
                    hair_color: 2,
                    hair_style: 2,
                    hair_front: 1,
                    hat: 2,
                    hat_accessory: 0,
                    top: 1,
                    bottom: 1,
                    dress: 0,
                    socks: 8,
                    shoes: 20,
                    bag: 1,
                    contacts: false,
                    ..FashionFields::default()
                },
            ),
            (
                "full_male_pajama.png",
                garc_slice,
                &index,
                FashionFields {
                    gender: 0,
                    skin: 1,
                    hair_color: 1,
                    hair_style: 1,
                    hair_front: 1,
                    hat: 0,
                    top: 10,
                    bottom: 8,
                    socks: 5,
                    shoes: 1,
                    bag: 0,
                    contacts: false,
                    ..FashionFields::default()
                },
            ),
            (
                "full_female_pajama.png",
                garc_slice,
                &index,
                FashionFields {
                    gender: 1,
                    skin: 1,
                    hair_color: 2,
                    hair_style: 2,
                    hair_front: 1,
                    hat: 0,
                    top: 12,
                    bottom: 21,
                    dress: 0,
                    socks: 8,
                    shoes: 10,
                    bag: 0,
                    contacts: false,
                    ..FashionFields::default()
                },
            ),
        ];

        for (fname, g_bytes, g_idx, fields) in &presets {
            let (w, h, px) =
                render_from_garc_bytes(g_bytes, g_idx, Some(&motions), fields, 220, 300, 14.0)
                    .expect("full portrait should render");
            assert_eq!((w, h), (220, 300));
            let opaque_cnt = px.iter().filter(|&&p| (p >> 24) > 200).count();
            if std::env::var_os("POKEZ_DUMP_PORTRAIT_PNG").is_some() {
                let _ = std::fs::create_dir_all(scratch_dir);
                save_argb_png(&scratch_dir.join(fname), w, h, &px);
            }
            assert!(opaque_cnt > 10000, "{fname} rendered too few pixels: {opaque_cnt}");
        }
    }
}
