//! True-3D Top-Down Orthographic & Traceable Cartography Map Renderer for Pokémon X/Y.
//!
//! Renders an authentic top-down orthographic ARGB bitmap directly from the ROM's real 3D
//! `GR sub[1]` chunk terrain/interior meshes, `GR sub[3]` placed `BM` (`a/0/2/4`) 3D buildings
//! and furniture models, and `AD[area_id]` (`a/0/1/3`) PICA200 texture banks — aligned 1:1 with
//! `ZoneMapSnapshot` tile space `(origin_x..origin_x+width, origin_y..origin_y+height)`.
//!
//! To keep every map 100% traceable as well as visually faithful:
//! - Volumetric light shafts / additive FX / shadow-caster planes are filtered out.
//! - Indoor ceilings & high upper-wall caps above room floor height are sliced open.
//! - Outdoor overhanging forest canopy foliage floating >34 world units above walkable paths,
//!   tall grass, or ledges is sliced away so every walkable route remains unobstructed.
//! - A 3D height-step ambient-occlusion contour pass accents wall, counter, cliff, and roof edges.

use crate::garc::GarcIndex;
use crate::pokexy_bch::{
    decompress_lz11, extract_bch_all_textures, extract_bch_map_meshes, extract_bch_textures,
    trs_to_3x4, ExtractedMapBchMesh,
};
use crate::pokexy_map::{unpack_mini, ZoneMapSnapshot};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use zakuro_gpu::scene3d::Scene3DTexture;

#[derive(Clone)]
pub struct RenderedZoneMapImage {
    pub zone_id: u16,
    pub origin_x: u16,
    pub origin_y: u16,
    pub tile_w: u16,
    pub tile_h: u16,
    pub px_w: u32,
    pub px_h: u32,
    pub argb: Arc<Vec<u32>>,
}

static LIVE_MAP_IMAGE: RwLock<Option<RenderedZoneMapImage>> = RwLock::new(None);
static AREA_TEX_CACHE: Mutex<Option<(u16, Arc<HashMap<String, Scene3DTexture>>)>> =
    Mutex::new(None);
static BM_MODEL_CACHE: Mutex<Option<HashMap<u32, Arc<CachedBmModel>>>> = Mutex::new(None);

struct CachedBmModel {
    meshes: Vec<ExtractedMapBchMesh>,
    local_textures: HashMap<String, Scene3DTexture>,
}

pub fn clear_cached_map_image() {
    *LIVE_MAP_IMAGE.write().unwrap_or_else(|e| e.into_inner()) = None;
    *AREA_TEX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *BM_MODEL_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn publish_live_map_image(img: Option<RenderedZoneMapImage>) {
    *LIVE_MAP_IMAGE.write().unwrap_or_else(|e| e.into_inner()) = img;
}

pub fn get_live_map_image() -> Option<RenderedZoneMapImage> {
    LIVE_MAP_IMAGE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn entry_decoded<'a>(garc: &'a [u8], idx: &GarcIndex, entry: usize) -> Option<Cow<'a, [u8]>> {
    let raw = idx.entry_slice(garc, entry)?;
    if let Some(dec) = decompress_lz11(raw, 16 * 1024 * 1024) {
        Some(Cow::Owned(dec))
    } else {
        Some(Cow::Borrowed(raw))
    }
}

fn load_area_textures(area_garc: Option<&[u8]>, area_id: u16) -> Arc<HashMap<String, Scene3DTexture>> {
    let Some(garc) = area_garc else {
        return Arc::new(HashMap::new());
    };
    {
        let guard = AREA_TEX_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_id, tex_arc)) = guard.as_ref() {
            if *cached_id == area_id {
                return Arc::clone(tex_arc);
            }
        }
    }
    let mut merged = HashMap::new();
    if let Ok(idx) = GarcIndex::parse(garc) {
        if let Some(ad_raw) = entry_decoded(garc, &idx, area_id as usize) {
            if ad_raw.len() >= 8 && &ad_raw[0..2] == b"AD" {
                if let Some(subs) = unpack_mini(&ad_raw, *b"AD") {
                    for sub in subs {
                        if sub.starts_with(b"BCH\0") {
                            for (k, v) in extract_bch_textures(sub) {
                                merged.insert(k, v);
                            }
                            for (k, v) in extract_bch_all_textures(sub) {
                                merged.entry(k).or_insert(v);
                            }
                        }
                    }
                }
            } else if ad_raw.starts_with(b"BCH\0") {
                merged.extend(extract_bch_textures(&ad_raw));
                for (k, v) in extract_bch_all_textures(&ad_raw) {
                    merged.entry(k).or_insert(v);
                }
            }
        }
    }
    let arc = Arc::new(merged);
    *AREA_TEX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((area_id, Arc::clone(&arc)));
    arc
}

#[cfg(test)]
pub(crate) fn load_area_textures_for_test(area_garc: &[u8], area_id: u16) -> HashMap<String, Scene3DTexture> {
    load_area_textures(Some(area_garc), area_id).as_ref().clone()
}

fn load_bm_model(bm_garc: &[u8], bm_idx: &GarcIndex, model_id: u32) -> Option<Arc<CachedBmModel>> {
    {
        let guard = BM_MODEL_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = guard.as_ref() {
            if let Some(found) = map.get(&model_id) {
                return Some(Arc::clone(found));
            }
        }
    }
    let raw = entry_decoded(bm_garc, bm_idx, model_id as usize)?;
    let mut meshes = Vec::new();
    let mut local_textures = HashMap::new();
    if raw.len() >= 8 && &raw[0..2] == b"BM" {
        if let Some(subs) = unpack_mini(&raw, *b"BM") {
            if let Some(sub0) = subs.first() {
                if sub0.starts_with(b"BCH\0") {
                    meshes = extract_bch_map_meshes(sub0);
                }
            }
            for sub in subs {
                if sub.starts_with(b"BCH\0") {
                    for (k, v) in extract_bch_textures(sub) {
                        local_textures.insert(k, v);
                    }
                    for (k, v) in extract_bch_all_textures(sub) {
                        local_textures.entry(k).or_insert(v);
                    }
                }
            }
        }
    } else if raw.starts_with(b"BCH\0") {
        meshes = extract_bch_map_meshes(&raw);
        local_textures.extend(extract_bch_textures(&raw));
        for (k, v) in extract_bch_all_textures(&raw) {
            local_textures.entry(k).or_insert(v);
        }
    }
    let built = Arc::new(CachedBmModel {
        meshes,
        local_textures,
    });
    let mut guard = BM_MODEL_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if map.len() >= 192 {
        map.clear();
    }
    map.insert(model_id, Arc::clone(&built));
    Some(built)
}

pub(crate) fn should_skip_fx_mesh(mesh: &ExtractedMapBchMesh) -> bool {
    if mesh.is_additive || mesh.is_subtractive {
        return true;
    }
    let tex_l = mesh.material_tex_name.to_ascii_lowercase();
    let mat_l = mesh.material_name.to_ascii_lowercase();

    // Unambiguous FX / shadow / helper textures.
    let tex_is_fx = [
        "ray",
        "beam",
        "hikari",
        "gaitoh_lg",
        "lamp_lg",
        "_light",
        "light0",
        "light.",
        "kemuri",
        "smoke",
        "fog",
        "mist",
        "kage",
        "kokage",
        "shadow",
        "_sdw",
        "dummy",
        "enc_pointer",
        "flare",
        "halo",
        "aura",
        "sky",
        "cloud",
        "sora",
        "lens",
        "mask",
        "alpha",
        "_nrm",
        "normal",
    ]
    .iter()
    .any(|kw| tex_l.contains(kw));
    if tex_is_fx {
        return true;
    }

    // Unambiguous FX / shadow material names (note: "light" and "shadow" alone on depth-writing or tall
    // architectural meshes like `com_bcgate01` are sunlit/shaded building faces, NOT volumetric FX!).
    let mat_is_strict_fx = [
        "ray",
        "beam",
        "hikari",
        "gaitoh_lg",
        "lamp_lg",
        "kemuri",
        "smoke",
        "fog",
        "mist",
        "kage",
        "kokage",
        "_sdw",
        "dummy",
        "flare",
        "halo",
        "aura",
        "sora",
        "cloud",
        "lens",
    ]
    .iter()
    .any(|kw| mat_l.contains(kw));
    if mat_is_strict_fx {
        return true;
    }

    if !mesh.depth_write && (mat_l.contains("shadow") || mat_l.contains("light")) {
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for p in &mesh.positions {
            if p[1].is_finite() {
                min_y = min_y.min(p[1]);
                max_y = max_y.max(p[1]);
            }
        }
        if !min_y.is_finite() || (max_y - min_y) < 4.0 {
            return true;
        }
    }
    false
}

fn is_foliage_canopy_mesh(mesh: &ExtractedMapBchMesh) -> bool {
    let check = |s: &str| {
        let l = s.to_ascii_lowercase();
        [
            "nutree",
            "tree",
            "ork",
            "kinoha",
            "platan",
            "itosugi",
            "kazariki",
            "mori",
            "leaf",
            "kusa",
            "sigemi",
            "forest",
            "eda",
        ]
        .iter()
        .any(|kw| l.contains(kw))
    };
    check(&mesh.material_tex_name) || check(&mesh.material_name)
}

#[inline]
fn is_blocked_or_structure_tid(tid: u8) -> bool {
    matches!(tid, 0 | 2 | 19 | 24 | 25 | 28 | 29 | 30 | 45)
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
fn sample_tex_bilinear(
    tex: Option<&Scene3DTexture>,
    u: f32,
    v: f32,
    wrap_s: u8,
    wrap_t: u8,
) -> [f32; 4] {
    let Some(t) = tex else {
        return [0.82, 0.84, 0.88, 1.0];
    };
    if t.width == 0 || t.height == 0 || t.texels.is_empty() {
        return [0.82, 0.84, 0.88, 1.0];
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
                p[0] as f32 * (1.0 / 255.0),
                p[1] as f32 * (1.0 / 255.0),
                p[2] as f32 * (1.0 / 255.0),
                p[3] as f32 * (1.0 / 255.0),
            ]
        } else {
            [1.0, 1.0, 1.0, 1.0]
        }
    };

    let c00 = fetch(x0, y0);
    let c10 = fetch(x0 + 1, y0);
    let c01 = fetch(x0, y0 + 1);
    let c11 = fetch(x0 + 1, y0 + 1);
    let mut out = [0.0f32; 4];
    for c in 0..4 {
        let top = c00[c] + (c10[c] - c00[c]) * tx;
        let bot = c01[c] + (c11[c] - c01[c]) * tx;
        out[c] = top + (bot - top) * ty;
    }
    out
}

fn fallback_tile_rgb(tid: u8, is_indoor: bool) -> [u8; 3] {
    match tid {
        0 => [11, 19, 36],
        2 => {
            if is_indoor {
                [38, 46, 66]
            } else {
                [36, 74, 48]
            }
        }
        3 | 4 => [42, 132, 68],
        5 => [212, 184, 56],
        6 => [146, 84, 208],
        7 => [206, 66, 72],
        8 | 9 => [46, 118, 214],
        10..=13 => [138, 98, 54],
        14 => [96, 92, 86],
        15 | 32 => [186, 152, 108],
        16 => [204, 232, 248],
        17 | 22 => [148, 160, 176],
        23 | 31 => [196, 166, 138],
        _ => {
            if is_indoor {
                [214, 222, 234]
            } else {
                [92, 158, 96]
            }
        }
    }
}

struct PreparedMesh<'a> {
    mesh: &'a ExtractedMapBchMesh,
    xform: [f32; 12],
    tex: Option<&'a Scene3DTexture>,
    is_foliage_canopy: bool,
}

pub(crate) fn detect_chunk_coord_offset(meshes: &[ExtractedMapBchMesh]) -> f32 {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    for m in meshes {
        for p in &m.positions {
            if p[0].is_finite() && p[2].is_finite() {
                min_x = min_x.min(p[0]);
                max_x = max_x.max(p[0]);
                min_z = min_z.min(p[2]);
                max_z = max_z.max(p[2]);
            }
        }
    }
    if !min_x.is_finite() {
        return 360.0;
    }
    if min_x < -18.0 || min_z < -18.0 || (max_x <= 396.0 && max_z <= 396.0 && (min_x + max_x).abs() < 220.0) {
        360.0
    } else {
        0.0
    }
}

/// Renders a top-down true-3D orthographic `RenderedZoneMapImage` aligned 1:1 with `snap`.
pub fn render_zone_map_orthographic(
    snap: &ZoneMapSnapshot,
    encdata: &[u8],
    map_matrix: &[u8],
    map_gr: &[u8],
    area_garc: Option<&[u8]>,
    bm_garc: Option<&[u8]>,
) -> Option<RenderedZoneMapImage> {
    if snap.width == 0 || snap.height == 0 {
        return None;
    }
    // Extract `area_id` from `ZO[0]` (`zd_entry[2..4]`).
    let enc_idx = GarcIndex::parse(encdata).ok()?;
    let n_entries = enc_idx.entries().len();
    let is_master_zd = |b: &[u8]| !b.starts_with(b"ZO") && b.len() >= 56 && b.len() % 56 == 0;
    let zo_offset = if entry_decoded(encdata, &enc_idx, 0)
        .filter(|b| is_master_zd(b))
        .is_some()
    {
        1usize
    } else {
        let _ = n_entries;
        0usize
    };
    let zo_raw = entry_decoded(encdata, &enc_idx, snap.zone_id as usize + zo_offset)?;
    let zo = unpack_mini(&zo_raw, *b"ZO")?;
    let zd_entry = zo.first()?;
    if zd_entry.len() < 6 {
        return None;
    }
    let area_id = u16::from_le_bytes([zd_entry[2], zd_entry[3]]);
    let area_textures = load_area_textures(area_garc, area_id);
    crate::pokexy_map::publish_live_grass_textures(snap.zone_id, &area_textures);

    let mm_idx = GarcIndex::parse(map_matrix).ok()?;
    let mm_raw = entry_decoded(map_matrix, &mm_idx, snap.map_matrix as usize)?;
    let mm = unpack_mini(&mm_raw, *b"MM")?;
    let mm0 = mm.first()?;
    if mm0.len() < 8 {
        return None;
    }
    let real_mw = u16::from_le_bytes([mm0[4], mm0[5]]) as usize;
    let real_mh = u16::from_le_bytes([mm0[6], mm0[7]]) as usize;
    if real_mw == 0 || real_mh == 0 || real_mw > 64 || real_mh > 64 {
        return None;
    }

    let max_tiles = snap.width.max(snap.height) as u32;
    let ppt: u32 = if max_tiles <= 48 {
        24
    } else if max_tiles <= 96 {
        16
    } else {
        (1440 / max_tiles).clamp(8, 14)
    };
    let px_w = (snap.width as u32) * ppt;
    let px_h = (snap.height as u32) * ppt;
    if px_w == 0 || px_h == 0 || px_w > 2048 || px_h > 2048 {
        return None;
    }

    let world_min_x = (snap.origin_x as f32) * 18.0;
    let world_min_z = (snap.origin_y as f32) * 18.0;
    let world_max_x = ((snap.origin_x + snap.width) as f32) * 18.0;
    let world_max_z = ((snap.origin_y + snap.height) as f32) * 18.0;
    let px_per_world = (ppt as f32) / 18.0;

    // Distinguish natural sub-matrices (Forests, Caves, Gardens, Victory Road, Safari) from architectural rooms
    // so forests/caves keep their surrounding 3D trees/cliffs, tall-grass tufts, and local canopy cutaway.
    let is_cave_like = {
        let lower = snap.name.to_ascii_lowercase();
        [
            "cave",
            "cavern",
            "tunnel",
            "victory road",
            "terminus",
            "chamber",
            "den",
            "mine",
        ]
        .iter()
        .any(|kw| lower.contains(kw))
    };
    let is_natural_zone = !snap.is_indoor || is_cave_like || {
        let lower = snap.name.to_ascii_lowercase();
        let name_natural = [
            "forest",
            "woods",
            "garden",
            "safari",
            "park",
            "bay",
            "sea",
            "island",
            "village",
            "valley",
            "trail",
        ]
        .iter()
        .any(|kw| lower.contains(kw));
        let mut has_nature_tiles = false;
        'scan_nat: for ty in 0..snap.height as i32 {
            for tx in 0..snap.width as i32 {
                if matches!(
                    snap.tile_at(snap.origin_x as i32 + tx, snap.origin_y as i32 + ty),
                    3..=15
                ) {
                    has_nature_tiles = true;
                    break 'scan_nat;
                }
            }
        }
        name_natural || has_nature_tiles
    };
    let is_room_interior = !is_natural_zone;

    // Estimate indoor floor reference Y (median & max) from sampled `coll` heights.
    let (indoor_floor_y, max_floor_y) = {
        let mut ys: Vec<f32> = snap
            .tile_y
            .iter()
            .copied()
            .filter(|y| y.is_finite())
            .collect();
        if ys.is_empty() {
            (0.0, 0.0)
        } else {
            ys.sort_by(|a, b| a.total_cmp(b));
            let med = ys[ys.len() / 2];
            let hi = ys[ys.len() - 1];
            (med, hi)
        }
    };
    let is_multi_story_interior = is_room_interior
        && (max_floor_y - indoor_floor_y > 70.0 || matches!(snap.map_matrix, 61 | 64 | 68));

    let chunk_margin = if matches!(snap.map_matrix, 128..=131) { 2 } else { 1 };
    let cx0 = ((snap.origin_x as usize) / 40).saturating_sub(chunk_margin);
    let cy0 = ((snap.origin_y as usize) / 40).saturating_sub(chunk_margin);
    let cx1 = (((snap.origin_x + snap.width) as usize) / 40 + chunk_margin).min(real_mw - 1);
    let cy1 = (((snap.origin_y + snap.height) as usize) / 40 + chunk_margin).min(real_mh - 1);

    let gr_idx = GarcIndex::parse(map_gr).ok()?;
    let bm_parsed_idx = bm_garc.and_then(|g| GarcIndex::parse(g).ok());

    struct ChunkData {
        meshes: Vec<ExtractedMapBchMesh>,
        local_tex: HashMap<String, Scene3DTexture>,
        xform: [f32; 12],
    }
    struct PlacedBmInstance {
        model: Arc<CachedBmModel>,
        xform: [f32; 12],
    }

    let mut chunks_loaded: Vec<ChunkData> = Vec::new();
    let mut placed_bms: Vec<PlacedBmInstance> = Vec::new();

    for cy in cy0..=cy1 {
        for cx in cx0..=cx1 {
            let pos = 8 + (cy * real_mw + cx) * 2;
            let Some(id_bytes) = mm0.get(pos..pos + 2) else {
                continue;
            };
            let gr_id = u16::from_le_bytes([id_bytes[0], id_bytes[1]]);
            if gr_id == 0xFFFF {
                continue;
            }
            let Some(gr_raw) = entry_decoded(map_gr, &gr_idx, gr_id as usize) else {
                continue;
            };
            let Some(gr) = unpack_mini(&gr_raw, *b"GR") else {
                continue;
            };

            if let Some(sub1) = gr.get(1) {
                if sub1.starts_with(b"BCH\0") {
                    let meshes = extract_bch_map_meshes(sub1);
                    if !meshes.is_empty() {
                        let off = detect_chunk_coord_offset(&meshes);
                        let wx_off = (cx as f32) * 720.0 + off;
                        let wz_off = (cy as f32) * 720.0 + off;
                        let mut local_tex = extract_bch_textures(sub1);
                        for (k, v) in extract_bch_all_textures(sub1) {
                            local_tex.entry(k).or_insert(v);
                        }
                        chunks_loaded.push(ChunkData {
                            meshes,
                            local_tex,
                            xform: [
                                1.0, 0.0, 0.0, wx_off, //
                                0.0, 1.0, 0.0, 0.0, //
                                0.0, 0.0, 1.0, wz_off,
                            ],
                        });
                    }
                }
            }

            if let (Some(sub3), Some(b_garc), Some(b_idx)) =
                (gr.get(3), bm_garc, bm_parsed_idx.as_ref())
            {
                if sub3.len() >= 4 {
                    let count = u32::from_le_bytes([sub3[0], sub3[1], sub3[2], sub3[3]]) as usize;
                    let max_c = (sub3.len() - 4) / 44;
                    for i in 0..count.min(max_c) {
                        let o = 4 + i * 44;
                        let model_id =
                            u32::from_le_bytes([sub3[o], sub3[o + 1], sub3[o + 2], sub3[o + 3]]);
                        let rd = |k: usize| {
                            f32::from_le_bytes([
                                sub3[o + k],
                                sub3[o + k + 1],
                                sub3[o + k + 2],
                                sub3[o + k + 3],
                            ])
                        };
                        let (sx, sy, sz) = (rd(4), rd(8), rd(12));
                        let (rx_d, ry_d, rz_d) = (rd(16), rd(20), rd(24));
                        let (mut px, py, mut pz) = (rd(28), rd(32), rd(36));
                        if !px.is_finite() || !py.is_finite() || !pz.is_finite() {
                            continue;
                        }
                        if real_mw == 1 && real_mh == 1 && (px < -9.0 || pz < -9.0) {
                            px += 360.0;
                            pz += 360.0;
                        }
                        if px < world_min_x - 360.0
                            || px > world_max_x + 360.0
                            || pz < world_min_z - 360.0
                            || pz > world_max_z + 360.0
                        {
                            continue;
                        }
                        let scale = [
                            if sx.is_finite() && sx.abs() > 0.02 { sx } else { 1.0 },
                            if sy.is_finite() && sy.abs() > 0.02 { sy } else { 1.0 },
                            if sz.is_finite() && sz.abs() > 0.02 { sz } else { 1.0 },
                        ];
                        let rot = [
                            if rx_d.is_finite() { rx_d.to_radians() } else { 0.0 },
                            if ry_d.is_finite() { ry_d.to_radians() } else { 0.0 },
                            if rz_d.is_finite() { rz_d.to_radians() } else { 0.0 },
                        ];
                        if let Some(bm_model) = load_bm_model(b_garc, b_idx, model_id) {
                            let xform = trs_to_3x4(scale, rot, [px, py, pz]);
                            placed_bms.push(PlacedBmInstance {
                                model: bm_model,
                                xform,
                            });
                        }
                    }
                }
            }
        }
    }

    if chunks_loaded.is_empty() && placed_bms.is_empty() {
        return None;
    }

    let mut prepared: Vec<PreparedMesh<'_>> = Vec::new();
    for ch in &chunks_loaded {
        for m in &ch.meshes {
            if should_skip_fx_mesh(m) {
                continue;
            }
            let key = m.material_tex_name.to_ascii_lowercase();
            let tex = ch
                .local_tex
                .get(&key)
                .or_else(|| area_textures.get(&key));
            prepared.push(PreparedMesh {
                mesh: m,
                xform: ch.xform,
                tex,
                is_foliage_canopy: is_foliage_canopy_mesh(m),
            });
        }
    }
    for bm in &placed_bms {
        for m in &bm.model.meshes {
            if should_skip_fx_mesh(m) {
                continue;
            }
            let key = m.material_tex_name.to_ascii_lowercase();
            let tex = bm
                .model
                .local_textures
                .get(&key)
                .or_else(|| area_textures.get(&key));
            prepared.push(PreparedMesh {
                mesh: m,
                xform: bm.xform,
                tex,
                is_foliage_canopy: is_foliage_canopy_mesh(m),
            });
        }
    }

    let n_px = (px_w as usize) * (px_h as usize);
    let mut color_buf: Vec<[u8; 3]> = vec![[11, 19, 36]; n_px];
    let mut z_buf: Vec<f32> = vec![f32::NEG_INFINITY; n_px];

    let light_dir = {
        let lx = 0.24f32;
        let ly = 0.91f32;
        let lz = 0.33f32;
        let l = (lx * lx + ly * ly + lz * lz).sqrt();
        [lx / l, ly / l, lz / l]
    };

    // Pass 0 = depth-writing solid/cutout geometry; Pass 1 = non-depth-writing coplanar floor decals/overlays.
    let mut w_pos: Vec<[f32; 3]> = Vec::new();
    let mut w_shade: Vec<f32> = Vec::new();

    for pass in 0..2u8 {
        let is_decal_pass = pass == 1;
        for pm in &prepared {
            if pm.mesh.depth_write == is_decal_pass {
                continue;
            }
            let m = pm.mesh;
            let xf = &pm.xform;
            w_pos.clear();
            w_shade.clear();
            w_pos.reserve(m.positions.len());
            w_shade.reserve(m.positions.len());

            for (vi, &p) in m.positions.iter().enumerate() {
                let wx = xf[0] * p[0] + xf[1] * p[1] + xf[2] * p[2] + xf[3];
                let wy = xf[4] * p[0] + xf[5] * p[1] + xf[6] * p[2] + xf[7];
                let wz = xf[8] * p[0] + xf[9] * p[1] + xf[10] * p[2] + xf[11];
                w_pos.push([wx, wy, wz]);

                let n0 = m.normals.get(vi).copied().unwrap_or([0.0, 1.0, 0.0]);
                let nx = xf[0] * n0[0] + xf[1] * n0[1] + xf[2] * n0[2];
                let ny = xf[4] * n0[0] + xf[5] * n0[1] + xf[6] * n0[2];
                let nz = xf[8] * n0[0] + xf[9] * n0[1] + xf[10] * n0[2];
                let nl = (nx * nx + ny * ny + nz * nz).sqrt();
                let ndl = if nl > 1e-5 {
                    ((nx * light_dir[0] + ny * light_dir[1] + nz * light_dir[2]) / nl).max(0.0)
                } else {
                    1.0
                };
                w_shade.push(0.80 + 0.20 * ndl);
            }

            for tri in m.indices.chunks_exact(3) {
                let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                if i0 >= w_pos.len() || i1 >= w_pos.len() || i2 >= w_pos.len() {
                    continue;
                }
                let (p0, p1, p2) = (w_pos[i0], w_pos[i1], w_pos[i2]);
                if !p0[0].is_finite()
                    || !p0[1].is_finite()
                    || !p0[2].is_finite()
                    || !p1[0].is_finite()
                    || !p1[1].is_finite()
                    || !p1[2].is_finite()
                    || !p2[0].is_finite()
                    || !p2[1].is_finite()
                    || !p2[2].is_finite()
                {
                    continue;
                }

                // Indoor ceiling cutaway: skip high ceilings/rafters well above the highest floor in the room.
                if is_room_interior {
                    let min_ty = p0[1].min(p1[1]).min(p2[1]);
                    if min_ty > max_floor_y + 62.0 {
                        continue;
                    }
                }

                // Project world (wx, wz) into orthographic bitmap pixel coordinates.
                let sx0 = (p0[0] - world_min_x) * px_per_world;
                let sy0 = (p0[2] - world_min_z) * px_per_world;
                let sx1 = (p1[0] - world_min_x) * px_per_world;
                let sy1 = (p1[2] - world_min_z) * px_per_world;
                let sx2 = (p2[0] - world_min_x) * px_per_world;
                let sy2 = (p2[2] - world_min_z) * px_per_world;

                let area = (sx1 - sx0) * (sy2 - sy0) - (sy1 - sy0) * (sx2 - sx0);
                if area.abs() < 1e-3 {
                    continue;
                }

                let min_px = sx0.min(sx1).min(sx2).floor().max(0.0) as i32;
                let max_px = sx0.max(sx1).max(sx2).ceil().min(px_w as f32 - 1.0) as i32;
                let min_py = sy0.min(sy1).min(sy2).floor().max(0.0) as i32;
                let max_py = sy0.max(sy1).max(sy2).ceil().min(px_h as f32 - 1.0) as i32;
                if min_px > max_px || min_py > max_py {
                    continue;
                }

                let inv_area = 1.0 / area;
                let uv0 = m.uvs.get(i0).copied().unwrap_or([0.5, 0.5]);
                let uv1 = m.uvs.get(i1).copied().unwrap_or([0.5, 0.5]);
                let uv2 = m.uvs.get(i2).copied().unwrap_or([0.5, 0.5]);
                let vc0 = m.colors.get(i0).copied().unwrap_or([1.0; 4]);
                let vc1 = m.colors.get(i1).copied().unwrap_or([1.0; 4]);
                let vc2 = m.colors.get(i2).copied().unwrap_or([1.0; 4]);
                let (sh0, sh1, sh2) = (w_shade[i0], w_shade[i1], w_shade[i2]);

                for py in min_py..=max_py {
                    let cy = py as f32 + 0.5;
                    let tile_y = snap.origin_y as i32 + (py as u32 / ppt) as i32;
                    let row_off = (py as usize) * (px_w as usize);

                    for px in min_px..=max_px {
                        let cx = px as f32 + 0.5;
                        let w0 = ((sx1 - cx) * (sy2 - cy) - (sy1 - cy) * (sx2 - cx)) * inv_area;
                        let w1 = ((sx2 - cx) * (sy0 - cy) - (sy2 - cy) * (sx0 - cx)) * inv_area;
                        let w2 = 1.0 - w0 - w1;
                        if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                            continue;
                        }

                        let wy = w0 * p0[1] + w1 * p1[1] + w2 * p2[1];
                        let tile_x = snap.origin_x as i32 + (px as u32 / ppt) as i32;
                        let tid = snap.tile_at(tile_x, tile_y);

                        // Outdoor / forest / cavern canopy cutaway ONLY slices overhanging tree/foliage meshes
                        // directly above walkable non-bridge tiles (`!is_blocked_or_structure_tid`), so 100% of
                        // building roofs, eaves, bridges, roads, stairs, and multi-elevation cliffs stay intact!
                        if is_natural_zone {
                            if pm.is_foliage_canopy
                                && !is_blocked_or_structure_tid(tid)
                                && tid != 20
                            {
                                if let Some(gy) = snap.ground_y_at(tile_x, tile_y) {
                                    if wy > gy + 28.0 {
                                        continue;
                                    }
                                }
                            } else if is_cave_like && wy > max_floor_y + 48.0 {
                                continue;
                            }
                        } else {
                            let fallback = if is_multi_story_interior {
                                max_floor_y
                            } else {
                                indoor_floor_y
                            };
                            let ref_y = snap.ground_y_at(tile_x, tile_y).unwrap_or(fallback);
                            if wy > ref_y + 58.0 {
                                continue;
                            }
                        }

                        // Skip untextured pure-black helper quads (e.g. Route 22 soil/shadow markers).
                        if pm.tex.is_none()
                            && vc0[0] < 0.05
                            && vc0[1] < 0.05
                            && vc0[2] < 0.05
                        {
                            continue;
                        }

                        let idx = row_off + (px as usize);
                        let cur_z = z_buf[idx];
                        if is_decal_pass {
                            if wy + 0.45 < cur_z {
                                continue;
                            }
                        } else if wy < cur_z - 0.02 {
                            continue;
                        }

                        let u = w0 * uv0[0] + w1 * uv1[0] + w2 * uv2[0];
                        let v = w0 * uv0[1] + w1 * uv1[1] + w2 * uv2[1];
                        let tex_rgba = sample_tex_bilinear(pm.tex, u, v, m.wrap_s, m.wrap_t);
                        let v_alpha = (w0 * vc0[3] + w1 * vc1[3] + w2 * vc2[3]).clamp(0.0, 1.0);
                        let alpha = tex_rgba[3] * (if v_alpha > 0.02 { v_alpha } else { 1.0 });

                        if !is_decal_pass && alpha < 0.35 {
                            continue;
                        }
                        if is_decal_pass && alpha < 0.05 {
                            continue;
                        }

                        let vr = (w0 * vc0[0] + w1 * vc1[0] + w2 * vc2[0]).clamp(0.0, 1.0);
                        let vg = (w0 * vc0[1] + w1 * vc1[1] + w2 * vc2[1]).clamp(0.0, 1.0);
                        let vb = (w0 * vc0[2] + w1 * vc1[2] + w2 * vc2[2]).clamp(0.0, 1.0);
                        // Gentle vertex-color modulation preserves grass/flower tinting & baked AO without crushing dark vertex masks.
                        let shade = w0 * sh0 + w1 * sh1 + w2 * sh2;
                        let mr = (0.30 + 0.70 * vr) * shade;
                        let mg = (0.30 + 0.70 * vg) * shade;
                        let mb = (0.30 + 0.70 * vb) * shade;

                        let sr = (tex_rgba[0] * mr * 255.0).clamp(0.0, 255.0);
                        let sg = (tex_rgba[1] * mg * 255.0).clamp(0.0, 255.0);
                        let sb = (tex_rgba[2] * mb * 255.0).clamp(0.0, 255.0);

                        if is_decal_pass || alpha < 0.96 {
                            let dst = if z_buf[idx].is_finite() {
                                color_buf[idx]
                            } else if is_cave_like && tid == 1 {
                                [96, 92, 86]
                            } else {
                                fallback_tile_rgb(tid, is_room_interior)
                            };
                            let a = alpha.clamp(0.0, 1.0);
                            let inv_a = 1.0 - a;
                            color_buf[idx] = [
                                (sr * a + (dst[0] as f32) * inv_a).round().clamp(0.0, 255.0) as u8,
                                (sg * a + (dst[1] as f32) * inv_a).round().clamp(0.0, 255.0) as u8,
                                (sb * a + (dst[2] as f32) * inv_a).round().clamp(0.0, 255.0) as u8,
                            ];
                            if !is_decal_pass && alpha >= 0.65 {
                                z_buf[idx] = wy;
                            }
                        } else {
                            color_buf[idx] = [sr.round() as u8, sg.round() as u8, sb.round() as u8];
                            z_buf[idx] = wy;
                        }
                    }
                }
            }
        }
    }

    // Post-Pass:
    // 1) Fill uncovered walkable tiles cleanly while keeping uncovered Void/Wall as sleek #0b1324.
    // 2) Overlay authentic procedural Tall-Grass / Wildflower patterns (instanced at runtime by XY).
    // 3) Stamp crisp walkable-corridor collision rims & one-way jumpable ledge chevrons for 100% traceability.
    // 4) Apply 3D height-step Ambient Occlusion contours around buildings, counters, cliffs & furniture.
    let w_usize = px_w as usize;
    let h_usize = px_h as usize;
    let ppt_i = ppt as i32;
    let is_walkable_tid = |t: u8| !is_blocked_or_structure_tid(t);
    let mut argb = Vec::with_capacity(n_px);

    for y in 0..h_usize {
        let ty_rel = (y as u32 / ppt) as i32;
        let sub_y = (y as u32 % ppt) as i32;
        let tile_y = snap.origin_y as i32 + ty_rel;

        for x in 0..w_usize {
            let idx = y * w_usize + x;
            let tx_rel = (x as u32 / ppt) as i32;
            let sub_x = (x as u32 % ppt) as i32;
            let tile_x = snap.origin_x as i32 + tx_rel;
            let tid = snap.tile_at(tile_x, tile_y);
            let cz = z_buf[idx];

            let mut rgb = if !cz.is_finite() {
                if is_walkable_tid(tid) {
                    if is_cave_like && tid == 1 {
                        [96, 92, 86]
                    } else {
                        fallback_tile_rgb(tid, is_room_interior)
                    }
                } else {
                    [11, 19, 36]
                }
            } else if is_room_interior && tid == 0 {
                [11, 19, 36]
            } else {
                color_buf[idx]
            };

            let near_ground = !cz.is_finite()
                || snap
                    .ground_y_at(tile_x, tile_y)
                    .map_or(true, |gy| (cz - gy).abs() <= 12.0);

            // Procedural Tall Grass & Flower habitat tufts (since XY spawns grass blades dynamically from GR sub[0])
            if is_natural_zone && near_ground && matches!(tid, 3..=7) {
                let u_f = (sub_x as f32 + 0.5) / (ppt as f32);
                let v_f = (sub_y as f32 + 0.5) / (ppt as f32);
                if matches!(tid, 3 | 4) {
                    // Richer emerald encounter tint + crisp staggered V-blade grass tufts + patch border
                    let deep = tid == 4;
                    rgb[0] = ((rgb[0] as u16 * 72) / 100) as u8;
                    rgb[1] = ((rgb[1] as u16 * (if deep { 92 } else { 104 })).min(24500) / 100) as u8;
                    rgb[2] = ((rgb[2] as u16 * 74) / 100) as u8;

                    // 2x2 staggered grass blade pattern per tile
                    let gx = ((u_f * 2.0).fract() - 0.5) * 2.0; // -1..1
                    let row_idx = (v_f * 2.0).floor() as i32;
                    let gx_s = if row_idx == 1 {
                        (((u_f + 0.25) * 2.0).fract() - 0.5) * 2.0
                    } else {
                        gx
                    };
                    let gy_s = (v_f * 2.0).fract(); // 0..1 top to bottom of blade
                    let v_blade = (gx_s.abs() - (1.0 - gy_s) * 0.62).abs();
                    if gy_s > 0.18 && gy_s < 0.88 && v_blade < 0.16 {
                        let blade = if deep { [20u8, 98, 48] } else { [28u8, 134, 62] };
                        rgb[0] = ((rgb[0] as u16 + blade[0] as u16) / 2) as u8;
                        rgb[1] = ((rgb[1] as u16 + blade[1] as u16) / 2) as u8;
                        rgb[2] = ((rgb[2] as u16 + blade[2] as u16) / 2) as u8;
                    }
                } else {
                    let petal = match tid {
                        5 => [246u8, 204, 52], // Yellow flowers
                        6 => [182u8, 108, 236], // Purple flowers
                        _ => [236u8, 78, 86],   // Red flowers
                    };
                    for &(cx_p, cy_p, rad_p) in &[
                        (0.28f32, 0.30f32, 0.13f32),
                        (0.72, 0.36, 0.12),
                        (0.46, 0.72, 0.13),
                    ] {
                        let dx = u_f - cx_p;
                        let dy = v_f - cy_p;
                        let d2 = dx * dx + dy * dy;
                        if d2 < rad_p * rad_p * 0.25 {
                            rgb = [252, 238, 156]; // Flower center
                        } else if d2 < rad_p * rad_p {
                            rgb[0] = ((rgb[0] as u16 + petal[0] as u16 * 2) / 3) as u8;
                            rgb[1] = ((rgb[1] as u16 + petal[1] as u16 * 2) / 3) as u8;
                            rgb[2] = ((rgb[2] as u16 + petal[2] as u16 * 2) / 3) as u8;
                        }
                    }
                }
                // Subtle 1px habitat patch perimeter outline so encounter borders are razor-clear
                let edge_n = sub_y == 0 && snap.tile_at(tile_x, tile_y - 1) != tid;
                let edge_s = sub_y == ppt_i - 1 && snap.tile_at(tile_x, tile_y + 1) != tid;
                let edge_w = sub_x == 0 && snap.tile_at(tile_x - 1, tile_y) != tid;
                let edge_e = sub_x == ppt_i - 1 && snap.tile_at(tile_x + 1, tile_y) != tid;
                if edge_n || edge_s || edge_w || edge_e {
                    rgb[0] = ((rgb[0] as u16 * 76) / 100) as u8;
                    rgb[1] = ((rgb[1] as u16 * 86) / 100) as u8;
                    rgb[2] = ((rgb[2] as u16 * 76) / 100) as u8;
                }
            }

            // One-way jumpable ledge directional chevrons (`10`=South, `11`=North, `12`=West, `13`=East)
            if is_natural_zone && near_ground && matches!(tid, 10..=13) {
                let u_f = (sub_x as f32 + 0.5) / (ppt as f32) - 0.5;
                let v_f = (sub_y as f32 + 0.5) / (ppt as f32) - 0.5;
                let (along, across) = match tid {
                    10 => (v_f, u_f.abs()),  // Jump South (+Y)
                    11 => (-v_f, u_f.abs()), // Jump North (-Y)
                    12 => (-u_f, v_f.abs()), // Jump West (-X)
                    _ => (u_f, v_f.abs()),   // Jump East (+X)
                };
                if along > 0.28 {
                    // Crisp dark cliff lip along jump edge
                    rgb[0] = ((rgb[0] as u16 * 64) / 100) as u8;
                    rgb[1] = ((rgb[1] as u16 * 58) / 100) as u8;
                    rgb[2] = ((rgb[2] as u16 * 50) / 100) as u8;
                } else if across < 0.26 && (along - (0.14 - across * 0.85)).abs() < 0.075 {
                    // Warm gold-cream directional chevron
                    rgb[0] = ((rgb[0] as u16 + 250 * 2) / 3) as u8;
                    rgb[1] = ((rgb[1] as u16 + 224 * 2) / 3) as u8;
                    rgb[2] = ((rgb[2] as u16 + 130 * 2) / 3) as u8;
                }
            }

            // Crisp traceable walkable-vs-blocked boundary rim (1px dark edge along walls/forest boundaries)
            if is_walkable_tid(tid) {
                let block_n = sub_y == 0 && !is_walkable_tid(snap.tile_at(tile_x, tile_y - 1));
                let block_s = sub_y == ppt_i - 1 && !is_walkable_tid(snap.tile_at(tile_x, tile_y + 1));
                let block_w = sub_x == 0 && !is_walkable_tid(snap.tile_at(tile_x - 1, tile_y));
                let block_e = sub_x == ppt_i - 1 && !is_walkable_tid(snap.tile_at(tile_x + 1, tile_y));
                if block_n || block_s || block_w || block_e {
                    rgb[0] = ((rgb[0] as u16 * 72) / 100) as u8;
                    rgb[1] = ((rgb[1] as u16 * 74) / 100) as u8;
                    rgb[2] = ((rgb[2] as u16 * 78) / 100) as u8;
                }
            }

            // 3D height-step Ambient Occlusion around roofs, counters, furniture & cliffs
            if cz.is_finite() && x > 0 && x + 1 < w_usize && y > 0 && y + 1 < h_usize {
                let mut max_dz = 0.0f32;
                for nidx in [idx - 1, idx + 1, idx - w_usize, idx + w_usize] {
                    let nz = z_buf[nidx];
                    if nz.is_finite() {
                        max_dz = max_dz.max(nz - cz);
                    }
                }
                if max_dz > 4.0 {
                    let ao = (1.0 - ((max_dz - 4.0) / 36.0).clamp(0.0, 1.0) * 0.24).clamp(0.74, 1.0);
                    rgb[0] = ((rgb[0] as f32) * ao) as u8;
                    rgb[1] = ((rgb[1] as f32) * ao) as u8;
                    rgb[2] = ((rgb[2] as f32) * ao) as u8;
                }
            }

            argb.push(
                0xFF00_0000
                    | ((rgb[0] as u32) << 16)
                    | ((rgb[1] as u32) << 8)
                    | (rgb[2] as u32),
            );
        }
    }

    Some(RenderedZoneMapImage {
        zone_id: snap.zone_id,
        origin_x: snap.origin_x,
        origin_y: snap.origin_y,
        tile_w: snap.width,
        tile_h: snap.height,
        px_w,
        px_h,
        argb: Arc::new(argb),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokexy_map::extract_zone_map_from_garcs_full;

    fn write_argb_png(path: &std::path::Path, w: u32, h: u32, argb: &[u32]) {
        fn crc32(data: &[u8]) -> u32 {
            let mut c = 0xFFFF_FFFFu32;
            for &b in data {
                c ^= b as u32;
                for _ in 0..8 {
                    c = if (c & 1) != 0 {
                        (c >> 1) ^ 0xEDB8_8320
                    } else {
                        c >> 1
                    };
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
                raw.push(0xFF);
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

    #[test]
    fn renders_real_pokemon_x_zones_orthographic_and_verifies_coverage() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let ad = title.romfs_file_slice("a/0/1/3");
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let bm = title.romfs_file_slice("a/0/2/4");

        for (tag, zone_id, focus) in [
            ("santalune_center", 54u16, None),
            ("santalune_boutique", 57u16, None),
            ("santalune_gym", 55u16, None),
            ("santalune_gym_arena", 56u16, None),
            ("vaniville_town", 0u16, None),
            ("aquacorde_town", 8u16, None),
            ("santalune_city", 53u16, Some((485.0f32, 575.0f32))),
            ("camphrier_town", 12u16, None),
            ("cyllage_city", 45u16, None),
            ("route3", 260u16, Some((500.0f32, 600.0f32))),
            ("santalune_forest", 286u16, None),
        ] {
            let snap = extract_zone_map_from_garcs_full(zone_id, enc, mm, gr, bm, &[], focus)
                .unwrap_or_else(|| panic!("extract {tag}"));
            let t0 = std::time::Instant::now();
            let img = render_zone_map_orthographic(&snap, enc, mm, gr, ad, bm)
                .unwrap_or_else(|| panic!("render {tag}"));
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(img.argb.len(), (img.px_w * img.px_h) as usize);
            if std::env::var_os("PZ_DUMP_ORTHO_MAPS").is_some() {
                let out_path = std::path::PathBuf::from(format!("/tmp/pz_ortho_{tag}.png"));
                write_argb_png(&out_path, img.px_w, img.px_h, &img.argb);
            }
            let non_void = img.argb.iter().filter(|&&p| p != 0xFF0B_1324).count();
            let mut walkable_tiles = 0usize;
            for ty in 0..snap.height as i32 {
                for tx in 0..snap.width as i32 {
                    let t = snap.tile_at(snap.origin_x as i32 + tx, snap.origin_y as i32 + ty);
                    if !is_blocked_or_structure_tid(t) {
                        walkable_tiles += 1;
                    }
                }
            }
            let ppt = (img.px_w / img.tile_w as u32) as usize;
            assert!(
                non_void >= walkable_tiles * ppt * ppt * 9 / 10,
                "{tag} non_void={non_void} walkable_px={}",
                walkable_tiles * ppt * ppt
            );
            eprintln!(
                "Rendered {tag}: {}x{} tiles -> {}x{} px in {:.1} ms (non_void={}/{})",
                img.tile_w,
                img.tile_h,
                img.px_w,
                img.px_h,
                elapsed_ms,
                non_void,
                img.argb.len()
            );
        }
    }

    #[test]
    fn renders_real_lumiose_city_rail_zones_orthographic() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let ad = title.romfs_file_slice("a/0/1/3");
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let bm = title.romfs_file_slice("a/0/2/4");

        for (tag, zone_id, focus) in [
            ("lumiose_south", 63u16, Some((100.0f32, 180.0f32))),
            ("lumiose_north", 65u16, Some((100.0f32, 100.0f32))),
            ("lumiose_avenues", 67u16, None),
            ("lumiose_centrico", 69u16, Some((60.0f32, 60.0f32))),
        ] {
            let snap = extract_zone_map_from_garcs_full(zone_id, enc, mm, gr, bm, &[], focus)
                .unwrap_or_else(|| panic!("extract {tag}"));
            assert!(
                snap.width >= 40 && snap.height >= 40,
                "{tag} unexpectedly tiny: {}x{} (origin={}, {})",
                snap.width,
                snap.height,
                snap.origin_x,
                snap.origin_y
            );
            let t0 = std::time::Instant::now();
            let img = render_zone_map_orthographic(&snap, enc, mm, gr, ad, bm)
                .unwrap_or_else(|| panic!("render {tag}"));
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(img.argb.len(), (img.px_w * img.px_h) as usize);
            if std::env::var_os("PZ_DUMP_ORTHO_MAPS").is_some() {
                let out_path = std::path::PathBuf::from(format!("/tmp/pz_ortho_{tag}.png"));
                write_argb_png(&out_path, img.px_w, img.px_h, &img.argb);
            }
            let non_void = img.argb.iter().filter(|&&p| p != 0xFF0B_1324).count();
            let cov = non_void as f64 / img.argb.len().max(1) as f64;
            eprintln!(
                "Rendered {tag}: origin=({}, {}) {}x{} tiles -> {}x{} px in {:.1} ms (non_void={}/{} = {:.1}%)",
                img.origin_x,
                img.origin_y,
                img.tile_w,
                img.tile_h,
                img.px_w,
                img.px_h,
                elapsed_ms,
                non_void,
                img.argb.len(),
                cov * 100.0
            );
            assert!(
                cov >= 0.20,
                "{tag} too blank: coverage {:.1}% ({non_void}/{})",
                cov * 100.0,
                img.argb.len()
            );
        }
    }

    #[test]
    fn renders_real_coumarine_gym_orthographic() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let ad = title.romfs_file_slice("a/0/1/3");
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let bm = title.romfs_file_slice("a/0/2/4");

        let snap =
            extract_zone_map_from_garcs_full(191, enc, mm, gr, bm, &[], Some((46.0, 64.0)))
                .expect("extract Coumarine Gym (191)");
        let img = render_zone_map_orthographic(&snap, enc, mm, gr, ad, bm)
            .expect("render Coumarine Gym (191)");
        let non_void = img.argb.iter().filter(|&&p| p != 0xFF0B_1324).count();
        let cov = non_void as f64 / img.argb.len().max(1) as f64;
        assert!(
            cov >= 0.20,
            "Coumarine Gym too blank: coverage {:.1}% ({non_void}/{})",
            cov * 100.0,
            img.argb.len()
        );
        // Verify non-background geometry specifically around upper platform coordinate (46, 64)
        let ppt = (img.px_w / img.tile_w.max(1) as u32).max(1) as i32;
        let lx = (46 - img.origin_x as i32).clamp(0, img.tile_w as i32 - 1);
        let ly = (64 - img.origin_y as i32).clamp(0, img.tile_h as i32 - 1);
        let mut local_non_void = 0usize;
        for py in ((ly - 3).max(0) * ppt)..(((ly + 4).min(img.tile_h as i32)) * ppt) {
            for px in ((lx - 3).max(0) * ppt)..(((lx + 4).min(img.tile_w as i32)) * ppt) {
                if img.argb[py as usize * img.px_w as usize + px as usize] != 0xFF0B_1324 {
                    local_non_void += 1;
                }
            }
        }
        assert!(
            local_non_void > 0,
            "Coumarine Gym (46, 64) neighborhood rendered blank around player!"
        );
    }
}
