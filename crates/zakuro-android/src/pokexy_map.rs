//! Gen 6 Kalos Overhead Cartography Map extractor (`a/0/1/2` encdata/ZO, `a/0/4/2` mapMatrix, `a/0/4/1` mapGR).
//! Uses zero-copy RomFS slicing + strict bounds checks so only the active zone's tiles and entities are decoded.

use crate::garc::GarcIndex;
use crate::pokexy_dex::{cached_item_names, cached_loc_names, cached_zone_names, try_decompress_lz11};
use crate::pokexy_text::{parse_text_file, TEXT_ITEMS};
use serde::Serialize;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use zakuro_gpu::scene3d::Scene3DTexture;

static LIVE_ZONE_MAP: RwLock<Option<ZoneMapSnapshot>> = RwLock::new(None);
static LIVE_ZONE_MAP_JSON: RwLock<String> = RwLock::new(String::new());
static LIVE_GRASS_TEXTURES: Mutex<Option<ZoneGrassTextures>> = Mutex::new(None);
static CACHED_ZONE_ID: AtomicI32 = AtomicI32::new(-1);
static CACHED_CHUNK_KEY: AtomicI32 = AtomicI32::new(-1);
static REQUESTED_ZONE_ID: AtomicI32 = AtomicI32::new(-1);
static RENDER_SEQ_COUNTER: AtomicU32 = AtomicU32::new(1);
static FIELD_ITEM_TABLES: RwLock<Option<FieldItemTables>> = RwLock::new(None);

#[derive(Clone, Default)]
pub(crate) struct FieldItemTables {
    pub fld_items: Vec<(u16, u16, u16)>,
    pub hide_items: Vec<(u16, u16, u16)>,
}

/// Expands a Pawn AMX bytecode container (handling `AMX_FLAG_COMPACT = 0x04`) into `[0..hea]`.
fn expand_amx_compact(blob: &[u8]) -> Option<(Vec<u8>, usize, usize, usize)> {
    if blob.len() < 36 {
        return None;
    }
    let sz = u32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]) as usize;
    let magic = u16::from_le_bytes([blob[4], blob[5]]);
    let flags = u16::from_le_bytes([blob[8], blob[9]]);
    let cod = u32::from_le_bytes([blob[12], blob[13], blob[14], blob[15]]) as usize;
    let dat = u32::from_le_bytes([blob[16], blob[17], blob[18], blob[19]]) as usize;
    let hea = u32::from_le_bytes([blob[20], blob[21], blob[22], blob[23]]) as usize;
    if magic != 0xF1E0
        || sz > blob.len()
        || cod < 36
        || dat < cod
        || hea < dat
        || sz < cod
        || hea > 256 * 1024
    {
        return None;
    }
    if (flags & 0x04) == 0 {
        return Some((blob[..hea].to_vec(), cod, dat, hea));
    }
    let mut out = vec![0u8; hea];
    out[..sz].copy_from_slice(&blob[..sz]);
    let mut i = sz;
    let mut j = hea;
    while i > cod {
        let mut val: u32 = 0;
        let mut shift: u32 = 0;
        loop {
            i -= 1;
            let b = out[i];
            val |= ((b & 0x7F) as u32) << shift;
            shift += 7;
            if i <= cod || (out[i - 1] & 0x80) == 0 {
                if (b & 0x40) != 0 && shift < 32 {
                    val |= !0u32 << shift;
                }
                break;
            }
            if shift >= 32 {
                break;
            }
        }
        if j < cod + 4 {
            break;
        }
        j -= 4;
        out[j..j + 4].copy_from_slice(&val.to_le_bytes());
    }
    Some((out, cod, dat, hea))
}

fn parse_amx_item_triples(blob: &[u8]) -> Vec<(u16, u16, u16)> {
    let Some((mem, _cod, dat, hea)) = expand_amx_compact(blob) else {
        return Vec::new();
    };
    let mut cells = Vec::with_capacity((hea - dat) / 4);
    for chunk in mem[dat..hea].chunks_exact(4) {
        cells.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    let Some(sentinel) = cells.iter().position(|&c| c == u32::MAX) else {
        return Vec::new();
    };
    let start = sentinel + 3;
    if start >= cells.len() {
        return Vec::new();
    }
    cells[start..]
        .chunks_exact(3)
        .map(|tri| (tri[0] as u16, tri[1] as u16, tri[2] as u16))
        .collect()
}

pub(crate) fn parse_field_item_tables_from_garc(common_scripts_garc: &[u8]) -> Option<FieldItemTables> {
    let idx = GarcIndex::parse(common_scripts_garc).ok()?;
    let fld_blob = entry_decoded(common_scripts_garc, &idx, 17)?;
    let hide_blob = entry_decoded(common_scripts_garc, &idx, 26)?;
    Some(FieldItemTables {
        fld_items: parse_amx_item_triples(&fld_blob),
        hide_items: parse_amx_item_triples(&hide_blob),
    })
}

pub(crate) fn resolve_ground_item_label(
    script: u16,
    kind: &str,
    tables: Option<&FieldItemTables>,
    item_names: &[String],
) -> (Option<u16>, Option<String>, Option<u16>) {
    let (entry, flag_base) = if kind == "Item" && (7000..=7999).contains(&script) {
        (
            tables.and_then(|t| t.fld_items.get((script - 7000) as usize).copied()),
            1306u16,
        )
    } else if kind == "Hidden" {
        if (8000..=8999).contains(&script) {
            (
                tables.and_then(|t| t.hide_items.get((script - 8000) as usize).copied()),
                1100u16,
            )
        } else if (10530..=10544).contains(&script) {
            return (None, Some("Berry Tree".to_owned()), None);
        } else {
            (None, 0)
        }
    } else {
        (None, 0)
    };
    let Some((item_id, qty, flag_off)) = entry else {
        return (None, None, None);
    };
    let event_flag = (flag_base > 0)
        .then(|| flag_base.saturating_add(flag_off))
        .filter(|&f| f > 0 && f < 3328);
    if item_id == 0 {
        return (None, None, event_flag);
    }
    let name = item_names
        .get(item_id as usize)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "---");
    let label = name.map(|n| {
        if qty > 1 {
            format!("{n} ×{qty}")
        } else {
            n.to_owned()
        }
    });
    (Some(item_id), label, event_flag)
}

pub(crate) fn enrich_zone_items(
    items: &mut [MapPoint],
    tables: Option<&FieldItemTables>,
    item_names: &[String],
) {
    for pt in items.iter_mut() {
        let (item_id, label, resolved_flag) =
            resolve_ground_item_label(pt.script, pt.kind, tables, item_names);
        if item_id.is_some() {
            pt.item_id = item_id;
        }
        if label.is_some() {
            pt.label = label;
        }
        if pt.event_flag.is_none() && resolved_flag.is_some() {
            pt.event_flag = resolved_flag;
        }
    }
}

#[derive(Clone)]
struct ZoneGrassTextures {
    zone_id: u16,
    grass: Option<Scene3DTexture>,
    flower: Option<Scene3DTexture>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MapWarp {
    pub x: f32,
    pub y: f32,
    pub w: i16,
    pub h: i16,
    pub dest_zone: u16,
    pub dest_name: String,
    pub kind: &'static str,
    pub bldg_cx: f32,
    pub bldg_w: f32,
    pub bldg_h: f32,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MapTrainer {
    pub x: u16,
    pub y: u16,
    pub dir: u8,
    pub sight: u8,
    pub id: u16,
    pub model: u16,
    #[serde(default)]
    pub trainer_id: u16,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MapPoint {
    pub x: u16,
    pub y: u16,
    pub script: u16,
    pub model: u16,
    pub kind: &'static str,
    pub fx: f32,
    pub fy: f32,
    pub rot: u16,
    pub w: f32,
    pub h: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_flag: Option<u16>,
}

impl MapPoint {
    fn simple(x: u16, y: u16, script: u16, model: u16, kind: &'static str) -> Self {
        Self {
            x,
            y,
            script,
            model,
            kind,
            fx: x as f32,
            fy: y as f32,
            rot: 0,
            w: 0.0,
            h: 0.0,
            id: None,
            item_id: None,
            label: None,
            event_flag: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ZoneMapSnapshot {
    pub zone_id: u16,
    pub name: String,
    pub is_indoor: bool,
    pub map_matrix: u16,
    pub origin_x: u16,
    pub origin_y: u16,
    pub width: u16,
    pub height: u16,
    pub tiles_hex: String,
    pub render_seq: u32,
    pub warps: Vec<MapWarp>,
    pub trainers: Vec<MapTrainer>,
    pub items: Vec<MapPoint>,
    pub npcs: Vec<MapPoint>,
    #[serde(skip)]
    pub tile_y: Vec<f32>,
    #[serde(skip)]
    pub upper_layers: HashMap<usize, Vec<(u8, f32)>>,
    #[serde(skip)]
    pub climb_tiles: HashSet<usize>,
}

impl ZoneMapSnapshot {
    /// Decodes the compact terrain class ID (`0..=21`) at tile `(tx, ty)`, or `0` if out of bounds.
    pub fn tile_at(&self, tx: i32, ty: i32) -> u8 {
        let rx = tx - self.origin_x as i32;
        let ry = ty - self.origin_y as i32;
        if rx < 0 || ry < 0 || rx >= self.width as i32 || ry >= self.height as i32 {
            return 0;
        }
        let idx = (ry as usize) * (self.width as usize) + (rx as usize);
        let bytes = self.tiles_hex.as_bytes();
        let off = idx * 2;
        let (Some(&hi), Some(&lo)) = (bytes.get(off), bytes.get(off + 1)) else {
            return 0;
        };
        let nibble = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'A'..=b'F' => Some(b - b'A' + 10),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        match (nibble(hi), nibble(lo)) {
            (Some(h), Some(l)) => (h << 4) | l,
            _ => 0,
        }
    }

    /// Returns the sampled 3D ground elevation (`world_y`) at map tile `(tx, ty)`, if available.
    pub fn ground_y_at(&self, tx: i32, ty: i32) -> Option<f32> {
        let rx = tx - self.origin_x as i32;
        let ry = ty - self.origin_y as i32;
        if rx < 0 || ry < 0 || rx >= self.width as i32 || ry >= self.height as i32 {
            return None;
        }
        let idx = (ry as usize) * (self.width as usize) + (rx as usize);
        let y = self.tile_y.get(idx).copied()?;
        y.is_finite().then_some(y)
    }

    /// Bilinearly interpolates 3D ground elevation at world `(wx, wz)` across valid walkable neighbors.
    pub fn ground_y_at_world(&self, wx: f32, wz: f32) -> Option<f32> {
        if self.tile_y.is_empty() || !wx.is_finite() || !wz.is_finite() {
            return None;
        }
        let fx = (wx - 9.0) / 18.0;
        let fz = (wz - 9.0) / 18.0;
        let c_tx = fx.round() as i32;
        let c_tz = fz.round() as i32;
        let center_y = self.ground_y_at(c_tx, c_tz);
        let tx0 = fx.floor() as i32;
        let tz0 = fz.floor() as i32;
        let ux = (fx - tx0 as f32).clamp(0.0, 1.0);
        let uz = (fz - tz0 as f32).clamp(0.0, 1.0);
        let corners = [
            (tx0, tz0, (1.0 - ux) * (1.0 - uz)),
            (tx0 + 1, tz0, ux * (1.0 - uz)),
            (tx0, tz0 + 1, (1.0 - ux) * uz),
            (tx0 + 1, tz0 + 1, ux * uz),
        ];
        let mut sum_y = 0.0f32;
        let mut sum_w = 0.0f32;
        for (tx, ty, w) in corners {
            if w <= 1e-4 {
                continue;
            }
            if let Some(y) = self.ground_y_at(tx, ty) {
                if let Some(cy) = center_y {
                    if (y - cy).abs() > 18.0 {
                        continue;
                    }
                }
                sum_y += y * w;
                sum_w += w;
            }
        }
        if sum_w > 1e-4 {
            Some(sum_y / sum_w)
        } else {
            center_y
        }
    }

    /// Returns the terrain class ID at tile `(tx, ty)` closest to `ref_y` across base and any
    /// multi-layer overhang grids (e.g. Route 8 cliff overhang above ocean/beach).
    pub fn tile_at_elevation(&self, tx: i32, ty: i32, ref_y: f32) -> u8 {
        let base_tid = self.tile_at(tx, ty);
        if self.upper_layers.is_empty() || !ref_y.is_finite() {
            return base_tid;
        }
        let rx = tx - self.origin_x as i32;
        let ry = ty - self.origin_y as i32;
        if rx < 0 || ry < 0 || rx >= self.width as i32 || ry >= self.height as i32 {
            return base_tid;
        }
        let idx = (ry as usize) * (self.width as usize) + (rx as usize);
        let Some(entries) = self.upper_layers.get(&idx) else {
            return base_tid;
        };
        let mut best_tid = base_tid;
        let mut best_dist = self
            .ground_y_at(tx, ty)
            .map_or(f32::INFINITY, |by| (by - ref_y).abs());
        for &(utid, uy) in entries {
            if utid != 0 && uy.is_finite() {
                let d = (uy - ref_y).abs();
                if d < best_dist {
                    best_dist = d;
                    best_tid = utid;
                }
            }
        }
        best_tid
    }

    /// Returns the sampled 3D ground elevation at `(tx, ty)` closest to `ref_y` across layers.
    pub fn ground_y_at_elevation(&self, tx: i32, ty: i32, ref_y: f32) -> Option<f32> {
        let base_y = self.ground_y_at(tx, ty);
        if self.upper_layers.is_empty() || !ref_y.is_finite() {
            return base_y;
        }
        let rx = tx - self.origin_x as i32;
        let ry = ty - self.origin_y as i32;
        if rx < 0 || ry < 0 || rx >= self.width as i32 || ry >= self.height as i32 {
            return base_y;
        }
        let idx = (ry as usize) * (self.width as usize) + (rx as usize);
        let mut best_y = base_y;
        let mut best_dist = base_y.map_or(f32::INFINITY, |by| (by - ref_y).abs());
        if let Some(entries) = self.upper_layers.get(&idx) {
            for &(_, uy) in entries {
                if uy.is_finite() {
                    let d = (uy - ref_y).abs();
                    if d < best_dist {
                        best_dist = d;
                        best_y = Some(uy);
                    }
                }
            }
        }
        best_y
    }

    /// Returns `true` if `(tx, ty)` is a climbing wall face or directional climb pad.
    pub fn is_climb_tile(&self, tx: i32, ty: i32) -> bool {
        if self.climb_tiles.is_empty() {
            return false;
        }
        let rx = tx - self.origin_x as i32;
        let ry = ty - self.origin_y as i32;
        if rx < 0 || ry < 0 || rx >= self.width as i32 || ry >= self.height as i32 {
            return false;
        }
        let idx = (ry as usize) * (self.width as usize) + (rx as usize);
        self.climb_tiles.contains(&idx)
    }

    /// Returns `true` if `(tx, ty)` or any 8-connected neighbor is a climb wall/pad tile.
    pub fn is_near_climb_tile(&self, tx: i32, ty: i32) -> bool {
        if self.climb_tiles.is_empty() {
            return false;
        }
        for dy in -1..=1 {
            for dx in -1..=1 {
                if self.is_climb_tile(tx + dx, ty + dy) {
                    return true;
                }
            }
        }
        false
    }

    /// Bilinearly interpolates 3D ground elevation near `ref_y` at world `(wx, wz)` across layers.
    pub fn ground_y_at_world_near(&self, wx: f32, wz: f32, ref_y: f32) -> Option<f32> {
        if self.upper_layers.is_empty() || !ref_y.is_finite() {
            return self.ground_y_at_world(wx, wz);
        }
        if self.tile_y.is_empty() || !wx.is_finite() || !wz.is_finite() {
            return None;
        }
        let fx = (wx - 9.0) / 18.0;
        let fz = (wz - 9.0) / 18.0;
        let c_tx = fx.round() as i32;
        let c_tz = fz.round() as i32;
        let center_y = self.ground_y_at_elevation(c_tx, c_tz, ref_y);
        let tx0 = fx.floor() as i32;
        let tz0 = fz.floor() as i32;
        let ux = (fx - tx0 as f32).clamp(0.0, 1.0);
        let uz = (fz - tz0 as f32).clamp(0.0, 1.0);
        let corners = [
            (tx0, tz0, (1.0 - ux) * (1.0 - uz)),
            (tx0 + 1, tz0, ux * (1.0 - uz)),
            (tx0, tz0 + 1, (1.0 - ux) * uz),
            (tx0 + 1, tz0 + 1, ux * uz),
        ];
        let mut sum_y = 0.0f32;
        let mut sum_w = 0.0f32;
        for (tx, ty, w) in corners {
            if w <= 1e-4 {
                continue;
            }
            if let Some(y) = self.ground_y_at_elevation(tx, ty, ref_y) {
                if let Some(cy) = center_y {
                    if (y - cy).abs() > 18.0 {
                        continue;
                    }
                }
                sum_y += y * w;
                sum_w += w;
            }
        }
        if sum_w > 1e-4 {
            Some(sum_y / sum_w)
        } else {
            center_y
        }
    }

    /// Returns `false` because every Kalos walking-encounter cave and indoor dungeon
    /// (Connecting Cave, Reflection Cave, Frost Cavern, Victory Road, Terminus Cave,
    /// Lost Hotel) uses explicit `0x24`/`0x25` encounter floor tiles, whereas Glittering
    /// Cave (`z=303`) and Route 13 (`z=272`) only trigger shadow / dust / Rock Smash.
    pub fn allows_cave_floor_wilds(&self) -> bool {
        false
    }
}

pub fn with_live_zone_map<R>(f: impl FnOnce(&ZoneMapSnapshot) -> R) -> Option<R> {
    let guard = LIVE_ZONE_MAP.read().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().map(f)
}

pub fn zone_map_json() -> String {
    let cached = LIVE_ZONE_MAP_JSON.read().unwrap_or_else(|e| e.into_inner());
    if !cached.is_empty() {
        return cached.clone();
    }
    r#"{"zone_id":-1}"#.to_owned()
}

pub fn request_zone_map(zone_id: i32) {
    if zone_id >= 0 {
        REQUESTED_ZONE_ID.store(zone_id, Ordering::Release);
    }
}

pub fn clear() {
    CACHED_ZONE_ID.store(-1, Ordering::Release);
    CACHED_CHUNK_KEY.store(-1, Ordering::Release);
    REQUESTED_ZONE_ID.store(-1, Ordering::Release);
    *LIVE_ZONE_MAP.write().unwrap_or_else(|e| e.into_inner()) = None;
    LIVE_ZONE_MAP_JSON.write().unwrap_or_else(|e| e.into_inner()).clear();
    *LIVE_GRASS_TEXTURES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::pokexy_map_render::clear_cached_map_image();
}

fn has_cutout_alpha(tex: &Scene3DTexture) -> bool {
    let total = tex.texels.len();
    if total == 0 {
        return false;
    }
    let transparent = tex.texels.iter().filter(|p| p[3] < 128).count();
    let opaque = total - transparent;
    transparent * 20 >= total && opaque * 20 >= total
}

fn pick_best_foliage_texture(
    textures: &HashMap<String, Scene3DTexture>,
    priority_names: &[&str],
) -> Option<Scene3DTexture> {
    let mut best: Option<(i32, &Scene3DTexture)> = None;
    for (name, tex) in textures {
        let lower = name.to_ascii_lowercase();
        let Some((idx, _)) = priority_names
            .iter()
            .enumerate()
            .find(|&(_, kw)| lower == *kw || lower.starts_with(kw) || lower.contains(kw))
        else {
            continue;
        };
        if tex.width < 8 || tex.height < 8 || tex.texels.is_empty() {
            continue;
        }
        let cutout = has_cutout_alpha(tex);
        let non_empty = tex.texels.iter().any(|p| p[3] >= 128);
        if !non_empty {
            continue;
        }
        let mut score = 1000 - (idx as i32) * 40;
        if cutout {
            score += 500;
        }
        if lower == priority_names[idx] {
            score += 80;
        }
        if lower.ends_with("_s") || lower.ends_with("_side") {
            if lower.ends_with("_s") {
                continue;
            }
            score -= 20;
        }
        if best.is_none_or(|(bs, _)| score > bs) {
            best = Some((score, tex));
        }
    }
    best.map(|(_, t)| t.clone())
}

pub fn select_area_grass_and_flower_textures(
    textures: &HashMap<String, Scene3DTexture>,
) -> (Option<Scene3DTexture>, Option<Scene3DTexture>) {
    const GRASS_KEYS: &[&str] = &[
        "enhana",
        "su_hana01",
        "au_hana01",
        "wi_hana01",
        "tex_enkusa",
    ];
    const FLOWER_KEYS: &[&str] = &["enhana", "su_hana01", "au_hana01", "wi_hana01"];
    (
        pick_best_foliage_texture(textures, GRASS_KEYS),
        pick_best_foliage_texture(textures, FLOWER_KEYS),
    )
}

pub fn publish_live_grass_textures(zone_id: u16, textures: &HashMap<String, Scene3DTexture>) {
    let (grass, flower) = select_area_grass_and_flower_textures(textures);
    *LIVE_GRASS_TEXTURES.lock().unwrap_or_else(|e| e.into_inner()) = Some(ZoneGrassTextures {
        zone_id,
        grass,
        flower,
    });
}

pub fn live_grass_textures() -> (Option<Scene3DTexture>, Option<Scene3DTexture>) {
    LIVE_GRASS_TEXTURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|z| (z.grass.clone(), z.flower.clone()))
        .unwrap_or((None, None))
}

/// Unpacks a Gen 6 Mini container (`ZO`, `MM`, `GR`) into borrowed subfile slices.
pub fn unpack_mini(data: &[u8], expected_magic: [u8; 2]) -> Option<Vec<&[u8]>> {
    if data.len() < 8 || data[0..2] != expected_magic {
        return None;
    }
    let count = u16::from_le_bytes([data[2], data[3]]) as usize;
    let table_end = 4usize.checked_add((count + 1).checked_mul(4)?)?;
    if table_end > data.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let s_off = 4 + i * 4;
        let e_off = 4 + (i + 1) * 4;
        let start = u32::from_le_bytes([data[s_off], data[s_off + 1], data[s_off + 2], data[s_off + 3]])
            as usize;
        let end = u32::from_le_bytes([data[e_off], data[e_off + 1], data[e_off + 2], data[e_off + 3]])
            as usize;
        if start > end || end > data.len() {
            return None;
        }
        out.push(&data[start..end]);
    }
    Some(out)
}

/// Returns `true` for Gen 6 climbing wall faces (`b0=0x01, b3=0x59`) and climb pads (`b0=0x20, b3=0x51..=0x54`).
pub fn is_xy_climb_tile(b0: u8, b3: u8) -> bool {
    (b0 == 0x01 && b3 == 0x59) || (b0 == 0x20 && matches!(b3, 0x51..=0x54))
}

/// Maps 4-byte Gen 6 GR tile permission tuple `[b0, b1, b2, b3]` into compact terrain class IDs (`0..=24`).
pub fn classify_xy_tile(b0: u8, _b1: u8, b2: u8, b3: u8) -> u8 {
    if b0 == 0x21 && b3 == 0x01 {
        return 0; // Blocked/void outer (upgraded to Wall 2 when bordering walkable terrain)
    }
    match b3 {
        0x20 => 3,                                    // Tall grass
        0x27 => 4,                                    // Very tall grass / swamp
        0x21 if b0 != 0x21 => 5,                      // Yellow flowers
        0x22 => 6,                                    // Purple flowers
        0x23 => 7,                                    // Red flowers
        0x40 => 9,                                    // Waterfall
        0x3D | 0x3F => 8,                             // Surfable water
        0x75 => 10,                                   // Ledge South
        0x74 => 11,                                   // Ledge North
        0x73 => 12,                                   // Ledge West
        0x72 => 13,                                   // Ledge East
        0x24 | 0x25 => 14,                             // Cave floor / Lost Hotel encounter floor
        0x02 | 0x07 | 0x28 | 0x29 | 0x32 | 0x34 => 15, // Sand / swamp / Route 9 jagged rocks / deep snow
        0x04 | 0x2D | 0x33 | 0x91 => 16,              // Non-encounter ice / shallow snow
        0x69 | 0x6A | 0x6C | 0x8A | 0x8B | 0x8C | 0x93 => 17, // Stairs / grind rail
        0xD4 | 0xD5 | 0xDB | 0xDD => 18,              // PC / Mart / Interactive terminal
        0xE7..=0xEF => 21,                            // Street prop / wooden park bench
        _ => {
            if matches!(b2, 0x0E | 0x0F | 0x3A | 0x3B) {
                8
            } else if b2 == 0x05 {
                15
            } else if b0 == 0x28 && b3 == 0x00 {
                23 // Plaza mosaic stonework / ornamental plaza border
            } else if (b0 == 0x60 || b0 == 0x68) && b3 == 0x00 {
                20 // Elevated bridge / overpass path
            } else if (b0 & 1) != 0 {
                2 // Solid wall / obstacle
            } else {
                1 // Walkable ground / path
            }
        }
    }
}

#[inline]
fn coll_f32_at(coll: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([coll[off], coll[off + 1], coll[off + 2], coll[off + 3]])
}

fn find_coll_vertex_start(coll: &[u8]) -> Option<usize> {
    if coll.len() < 0x50 || &coll[0..4] != b"coll" {
        return None;
    }
    let mut o = 0x20usize;
    while o + 48 <= coll.len() {
        if coll_f32_at(coll, o + 12) == 1.0
            && coll_f32_at(coll, o + 28) == 1.0
            && coll_f32_at(coll, o + 44) == 1.0
        {
            return Some(o);
        }
        o += 16;
    }
    None
}

/// Scans a Gen 6 `coll` 3D collision mesh subfile (`GR sub[2]`) for sloped stair/ramp triangles
/// and marks matching walkable ground tiles as `17` (Stairs N-S) or `22` (Stairs E-W).
fn mark_coll_stairs(
    coll: &[u8],
    grid: &mut [u8],
    gw: usize,
    gh: usize,
    chunk_origin_x: usize,
    chunk_origin_y: usize,
) {
    let Some(mut cur) = find_coll_vertex_start(coll) else {
        return;
    };
    while cur + 48 <= coll.len() {
        let w0 = coll_f32_at(coll, cur + 12);
        let w1 = coll_f32_at(coll, cur + 28);
        let w2 = coll_f32_at(coll, cur + 44);
        if w0 == 1.0 && w1 == 1.0 && w2 == 1.0 {
            let (x0, y0, z0) = (
                coll_f32_at(coll, cur),
                coll_f32_at(coll, cur + 4),
                coll_f32_at(coll, cur + 8),
            );
            let (x1, y1, z1) = (
                coll_f32_at(coll, cur + 16),
                coll_f32_at(coll, cur + 20),
                coll_f32_at(coll, cur + 24),
            );
            let (x2, y2, z2) = (
                coll_f32_at(coll, cur + 32),
                coll_f32_at(coll, cur + 36),
                coll_f32_at(coll, cur + 40),
            );
            let dy = y0.max(y1).max(y2) - y0.min(y1).min(y2);
            if dy >= 16.0 && dy.is_finite() {
                let e1 = (x1 - x0, y1 - y0, z1 - z0);
                let e2 = (x2 - x0, y2 - y0, z2 - z0);
                let nx = e1.1 * e2.2 - e1.2 * e2.1;
                let ny = e1.2 * e2.0 - e1.0 * e2.2;
                let nz = e1.0 * e2.1 - e1.1 * e2.0;
                let ln = (nx * nx + ny * ny + nz * nz).sqrt();
                if ln > 1e-3 {
                    let uny = (ny / ln).abs();
                    if uny > 0.35 && uny < 0.90 {
                        let minx = x0.min(x1).min(x2);
                        let maxx = x0.max(x1).max(x2);
                        let minz = z0.min(z1).min(z2);
                        let maxz = z0.max(z1).max(z2);
                        let tx0 = (((minx + 360.0) / 18.0).floor() as isize).clamp(0, 39);
                        let tx1 = (((maxx + 360.0 - 0.01) / 18.0).floor() as isize).clamp(0, 39);
                        let tz0 = (((minz + 360.0) / 18.0).floor() as isize).clamp(0, 39);
                        let tz1 = (((maxz + 360.0 - 0.01) / 18.0).floor() as isize).clamp(0, 39);
                        let stair_tid = if nx.abs() > nz.abs() { 22 } else { 17 };
                        for tz in tz0..=tz1 {
                            for tx in tx0..=tx1 {
                                let gx = chunk_origin_x + tx as usize;
                                let gy = chunk_origin_y + tz as usize;
                                if gx < gw && gy < gh {
                                    let idx = gy * gw + gx;
                                    if matches!(grid[idx], 1 | 23) {
                                        let mut near_ledge = false;
                                        for oy in -1isize..=1 {
                                            for ox in -1isize..=1 {
                                                let nx = gx as isize + ox;
                                                let ny = gy as isize + oy;
                                                if nx >= 0
                                                    && nx < gw as isize
                                                    && ny >= 0
                                                    && ny < gh as isize
                                                    && matches!(
                                                        grid[(ny as usize) * gw + (nx as usize)],
                                                        10..=13
                                                    )
                                                {
                                                    near_ledge = true;
                                                }
                                            }
                                        }
                                        if !near_ledge {
                                            grid[idx] = stair_tid;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        cur += 48;
    }
}

/// Samples walkable 3D ground elevation (`world_y`) per tile from a chunk's `coll` mesh (`GR sub[2]`).
fn sample_coll_heights(
    coll: &[u8],
    height_grid: &mut [f32],
    grid: &[u8],
    gw: usize,
    gh: usize,
    chunk_origin_x: usize,
    chunk_origin_y: usize,
) {
    let Some(mut cur) = find_coll_vertex_start(coll) else {
        return;
    };
    let mut fallback_grid = [f32::NAN; 40 * 40];
    let merge_height = |cur_h: f32, tid: u8, y: f32| -> f32 {
        if cur_h.is_nan() {
            y
        } else if matches!(tid, 3..=8 | 14 | 15) {
            // Keep lower surface so bridges over grass/water never lift wilds up,
            // unless the vertical gap > 48 units (high cliff grass above a deep underground sea plane).
            if (cur_h - y).abs() <= 48.0 {
                cur_h.min(y)
            } else {
                cur_h.max(y)
            }
        } else {
            cur_h.max(y)
        }
    };
    while cur + 48 <= coll.len() {
        if coll_f32_at(coll, cur + 12) == 1.0
            && coll_f32_at(coll, cur + 28) == 1.0
            && coll_f32_at(coll, cur + 44) == 1.0
        {
            let (x0, y0, z0) = (
                coll_f32_at(coll, cur),
                coll_f32_at(coll, cur + 4),
                coll_f32_at(coll, cur + 8),
            );
            let (x1, y1, z1) = (
                coll_f32_at(coll, cur + 16),
                coll_f32_at(coll, cur + 20),
                coll_f32_at(coll, cur + 24),
            );
            let (x2, y2, z2) = (
                coll_f32_at(coll, cur + 32),
                coll_f32_at(coll, cur + 36),
                coll_f32_at(coll, cur + 40),
            );
            let finite_ok = [x0, y0, z0, x1, y1, z1, x2, y2, z2]
                .iter()
                .all(|v| v.is_finite() && v.abs() < 5000.0);
            if finite_ok {
                let e1 = (x1 - x0, y1 - y0, z1 - z0);
                let e2 = (x2 - x0, y2 - y0, z2 - z0);
                let nx = e1.1 * e2.2 - e1.2 * e2.1;
                let ny = e1.2 * e2.0 - e1.0 * e2.2;
                let nz = e1.0 * e2.1 - e1.1 * e2.0;
                let ln = (nx * nx + ny * ny + nz * nz).sqrt();
                let area = (x1 - x0) * (z2 - z0) - (z1 - z0) * (x2 - x0);
                if ln > 1e-3 && (ny / ln).abs() > 0.35 && area.abs() > 1e-3 {
                    let min_x = x0.min(x1).min(x2);
                    let max_x = x0.max(x1).max(x2);
                    let min_z = z0.min(z1).min(z2);
                    let max_z = z0.max(z1).max(z2);
                    // Chunk-wide 720x720 safety planes sit ~20 units below real Route 10/8 terrain
                    // so keep them as a last-resort fallback only for tiles lacking real triangles.
                    let is_full_chunk_plane = (max_x - min_x) >= 718.0 && (max_z - min_z) >= 718.0;
                    let tx0 = (((min_x + 360.0) / 18.0).floor() as isize).clamp(0, 39);
                    let tx1 = (((max_x + 360.0) / 18.0).floor() as isize).clamp(0, 39);
                    let tz0 = (((min_z + 360.0) / 18.0).floor() as isize).clamp(0, 39);
                    let tz1 = (((max_z + 360.0) / 18.0).floor() as isize).clamp(0, 39);
                    for tz in tz0..=tz1 {
                        let cz = (tz as f32 + 0.5) * 18.0 - 360.0;
                        for tx in tx0..=tx1 {
                            let cx = (tx as f32 + 0.5) * 18.0 - 360.0;
                            let w0 = ((x1 - cx) * (z2 - cz) - (z1 - cz) * (x2 - cx)) / area;
                            let w1 = ((x2 - cx) * (z0 - cz) - (z2 - cz) * (x0 - cx)) / area;
                            let w2 = 1.0 - w0 - w1;
                            if w0 >= -0.02 && w1 >= -0.02 && w2 >= -0.02 {
                                let w0c = w0.clamp(0.0, 1.0);
                                let w1c = w1.clamp(0.0, 1.0);
                                let w2c = w2.clamp(0.0, 1.0);
                                let wsum = (w0c + w1c + w2c).max(1e-5);
                                let y = (w0c * y0 + w1c * y1 + w2c * y2) / wsum;
                                let gx = chunk_origin_x + tx as usize;
                                let gy = chunk_origin_y + tz as usize;
                                if gx < gw && gy < gh {
                                    let tid = grid[gy * gw + gx];
                                    if is_full_chunk_plane {
                                        let lidx = (tz as usize) * 40 + (tx as usize);
                                        fallback_grid[lidx] =
                                            merge_height(fallback_grid[lidx], tid, y);
                                    } else {
                                        let idx = gy * gw + gx;
                                        height_grid[idx] = merge_height(height_grid[idx], tid, y);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        cur += 48;
    }
    for tz in 0..40usize {
        let gy = chunk_origin_y + tz;
        if gy >= gh {
            break;
        }
        for tx in 0..40usize {
            let gx = chunk_origin_x + tx;
            if gx >= gw {
                break;
            }
            let idx = gy * gw + gx;
            let fb = fallback_grid[tz * 40 + tx];
            if height_grid[idx].is_nan() && fb.is_finite() {
                height_grid[idx] = fb;
            }
        }
    }
}

fn entry_decoded<'a>(garc: &'a [u8], idx: &GarcIndex, entry: usize) -> Option<Cow<'a, [u8]>> {
    let raw = idx.entry_slice(garc, entry)?;
    if let Some(dec) = try_decompress_lz11(raw) {
        Some(Cow::Owned(dec))
    } else {
        Some(Cow::Borrowed(raw))
    }
}

fn classify_warp_kind(dest_name: &str) -> &'static str {
    let lower = dest_name.to_ascii_lowercase();
    if lower.contains("center")
        || lower.contains("pokémon center")
        || lower.contains("pokemon center")
    {
        "Center"
    } else if lower.contains("gym")
        || lower.contains("cathedral")
        || lower.contains("tower of mastery")
        || lower.contains("palace")
        || lower.contains("pokemon league")
        || lower.contains("pokémon league")
    {
        "Gym"
    } else if lower.contains("mart")
        || lower.contains("boutique")
        || lower.contains("shop")
        || lower.contains("salon")
        || lower.contains("coiffure")
        || lower.contains("café")
        || lower.contains("cafe")
        || lower.contains("restaurant")
        || lower.contains("juice")
        || lower.contains("emporium")
        || lower.contains("herb")
    {
        "Mart"
    } else if lower.contains("lab")
        || lower.contains("institute")
        || lower.contains("maison")
        || lower.contains("power plant")
        || lower.contains("factory")
        || lower.contains("station")
        || lower.contains("studio")
        || lower.contains("prism tower")
    {
        "Lab"
    } else if lower.contains("gate") || lower.contains("gatehouse") {
        "Gate"
    } else if lower.contains("cave")
        || lower.contains("cavern")
        || lower.contains("tunnel")
        || lower.contains("chamber")
        || lower.contains("frost")
        || lower.contains("glittering")
        || lower.contains("terminus")
        || lower.contains("mine")
        || lower.contains("den")
    {
        "Cave"
    } else if lower.contains("route")
        || lower.contains("city")
        || lower.contains("town")
        || lower.contains("village")
        || lower.contains("forest")
        || lower.contains("woods")
        || lower.contains("bay")
        || lower.contains("plaza")
        || lower.contains("boulevard")
        || lower.contains("avenue")
        || lower.contains("league")
    {
        "Route"
    } else {
        "Door"
    }
}

fn zone_display_name(
    zone_id: u16,
    zo0: Option<&[u8]>,
    zonedata: Option<&[u8]>,
    zone_names: &[String],
    loc_names: &[String],
) -> String {
    if let Some(name) = zone_names
        .get(zone_id as usize)
        .filter(|s| !s.is_empty() && !s.starts_with("Kalos Zone #"))
    {
        return name.clone();
    }
    if let Some(zd0) = zo0.filter(|b| b.len() >= 0x1E) {
        let parent = (u16::from_le_bytes([zd0[0x1C], zd0[0x1D]]) & 0x03FF) as usize;
        if let Some(name) = loc_names.get(parent).filter(|s| !s.is_empty()) {
            return name.clone();
        }
    }
    if let Some(zd) = zonedata {
        let off = (zone_id as usize) * 56 + 0x1C;
        if let (Some(&lo), Some(&hi_raw)) = (zd.get(off), zd.get(off + 1)) {
            let parent = (u16::from_le_bytes([lo, hi_raw]) & 0x03FF) as usize;
            if let Some(name) = zone_names
                .get(parent)
                .filter(|s| !s.is_empty() && !s.starts_with("Kalos Zone #"))
            {
                return name.clone();
            }
            if let Some(name) = loc_names.get(parent).filter(|s| !s.is_empty()) {
                return name.clone();
            }
        }
    }
    zone_names
        .get(zone_id as usize)
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("Kalos Zone #{zone_id:03}"))
}

fn dir_from_npc(face_dir: u16, deg: f32) -> u8 {
    // Cardinal orientation (0=N, 1=S, 2=W, 3=E); fallback to degrees if face_dir > 3
    if face_dir <= 3 {
        return face_dir as u8;
    }
    let norm = ((deg % 360.0) + 360.0) % 360.0;
    if !(45.0..315.0).contains(&norm) {
        1 // South (0 deg facing camera)
    } else if norm < 135.0 {
        3 // East
    } else if norm < 225.0 {
        0 // North
    } else {
        2 // West
    }
}

fn compass_deg_from_dir(dir: u8) -> u16 {
    match dir {
        0 => 0,   // North (-Y)
        1 => 180, // South (+Y)
        2 => 270, // West (-X)
        3 => 90,  // East (+X)
        _ => 180,
    }
}

#[derive(Debug, Clone, Copy)]
struct ZoneMeta {
    mtype: u8,
    area: u16,
    mat: u16,
    bgm0: u16,
}

fn zone_meta(zd: &[u8]) -> Option<ZoneMeta> {
    if zd.len() < 0x1E {
        return None;
    }
    Some(ZoneMeta {
        mtype: zd[0],
        area: u16::from_le_bytes([zd[2], zd[3]]),
        mat: u16::from_le_bytes([zd[4], zd[5]]),
        bgm0: u16::from_le_bytes([zd[8], zd[9]]),
    })
}

fn zone_is_indoor(zd: &[u8]) -> bool {
    let Some(m) = zone_meta(zd) else {
        return false;
    };
    m.mtype == 3
        || m.mat == 49
        || m.mat == 124
        || m.mat == 125
        || matches!(m.bgm0, 16 | 17 | 18 | 38 | 39 | 69 | 71)
}

fn zone_facility_suffix(zd: &[u8]) -> Option<&'static str> {
    let m = zone_meta(zd)?;
    if m.mat == 49 || m.bgm0 == 16 {
        Some("Pokémon Center")
    } else if m.bgm0 == 17 {
        Some("Gym")
    } else if m.area == 73 || m.bgm0 == 38 {
        Some("Boutique")
    } else if m.area == 72 || m.bgm0 == 39 {
        Some("Coiffure Clips")
    } else if m.area == 99 || m.bgm0 == 69 {
        Some("Café / Shop")
    } else if m.bgm0 == 71 || m.mat == 124 || m.mat == 125 {
        Some("Gate")
    } else if m.bgm0 == 18 || m.area == 101 {
        Some("Sycamore Pokémon Lab")
    } else if m.area == 144 {
        Some("Trainer's School")
    } else if matches!(m.area, 93 | 94 | 100 | 102) {
        Some("Hotel")
    } else if matches!(m.area, 105..=108 | 111..=118 | 121) {
        Some("House")
    } else {
        None
    }
}

fn enrich_indoor_zone_name(base: String, zd: &[u8]) -> String {
    let Some(fac) = zone_facility_suffix(zd) else {
        return base;
    };
    let lower = base.to_ascii_lowercase();
    let already = match fac {
        "Pokémon Center" => lower.contains("center"),
        "Gym" => lower.contains("gym"),
        "Boutique" => lower.contains("boutique") || lower.contains("shop"),
        "Coiffure Clips" => lower.contains("coiffure") || lower.contains("salon"),
        "Café / Shop" => lower.contains("café") || lower.contains("cafe") || lower.contains("shop"),
        "Gate" => lower.contains("gate"),
        "Sycamore Pokémon Lab" => lower.contains("lab"),
        "Trainer's School" => lower.contains("school"),
        "Hotel" => lower.contains("hotel"),
        "House" => lower.contains("house") || lower.contains("home") || lower.contains("room"),
        _ => false,
    };
    if already || base.starts_with("Kalos Zone #") {
        base
    } else {
        format!("{base} · {fac}")
    }
}

fn classify_warp_with_zonedata(
    dest_zone: u16,
    dest_name: &str,
    cur_mat: u16,
    cur_name: &str,
    zonedata: Option<&[u8]>,
) -> (&'static str, String) {
    let dz_zd = zonedata.and_then(|zd| {
        let start = (dest_zone as usize).checked_mul(56)?;
        let end = start.checked_add(56)?;
        zd.get(start..end)
    });
    let lower = dest_name.to_ascii_lowercase();
    if let Some(m) = dz_zd.and_then(zone_meta) {
        if m.mat == 49 || m.bgm0 == 16 {
            return ("Center", "Pokémon Center".to_owned());
        }
        if m.bgm0 == 17 {
            let label = if lower.contains("gym") {
                dest_name.to_owned()
            } else {
                format!("{dest_name} Gym")
            };
            let kind = if m.area == 62 || matches!(dest_zone, 55 | 56) {
                "Gym:Santalune"
            } else if m.area == 63 || dest_zone == 160 {
                "Gym:Cyllage"
            } else if m.area == 64 || dest_zone == 175 {
                "Gym:Shalour"
            } else if m.area == 65 || dest_zone == 191 {
                "Gym:Coumarine"
            } else if matches!(m.area, 66 | 155 | 158) || matches!(dest_zone, 77..=82) {
                "Gym:Lumiose"
            } else if m.area == 67 || dest_zone == 203 {
                "Gym:Laverre"
            } else if m.area == 68 || dest_zone == 215 {
                "Gym:Anistar"
            } else if m.area == 69 || dest_zone == 226 {
                "Gym:Snowbelle"
            } else {
                "Gym"
            };
            return (kind, label);
        }
        if matches!(dest_zone, 246..=256) || lower.contains("league") {
            return ("Landmark:League", dest_name.to_owned());
        }
        if matches!(dest_zone, 287..=302) || m.bgm0 == 15 || lower.contains("parfum palace") {
            return ("Landmark:ParfumPalace", dest_name.to_owned());
        }
        if matches!(dest_zone, 181..=186) || m.bgm0 == 49 || lower.contains("tower of mastery") {
            return ("Landmark:TowerOfMastery", dest_name.to_owned());
        }
        if matches!(dest_zone, 339..=342) || m.bgm0 == 65 || lower.contains("ball factory") {
            return ("Landmark:PokeBallFactory", dest_name.to_owned());
        }
        if matches!(dest_zone, 320..=328) || m.bgm0 == 66 || lower.contains("power plant") {
            return ("Landmark:PowerPlant", dest_name.to_owned());
        }
        if dest_zone == 274
            || (m.area == 152 && m.bgm0 == 44)
            || m.area == 90
            || dest_zone == 48
            || lower.contains("fossil lab")
        {
            return ("Landmark:FossilLab", dest_name.to_owned());
        }
        if dest_zone == 245 || lower.contains("battle maison") {
            return ("Landmark:BattleMaison", "Battle Maison".to_owned());
        }
        if dest_zone == 265 || lower.contains("battle chateau") {
            return ("Landmark:BattleChateau", "Battle Chateau".to_owned());
        }
        if m.area == 143 || dest_zone == 49 || lower.contains("aquarium") {
            return ("Unique:Aquarium", dest_name.to_owned());
        }
        if m.area == 144 || dest_zone == 62 || lower.contains("trainer's school") {
            return ("Unique:TrainersSchool", "Trainer's School".to_owned());
        }
        if matches!(m.area, 87 | 88)
            || matches!(dest_zone, 14..=16)
            || lower.contains("shabboneau")
        {
            return ("Unique:ShabboneauCastle", dest_name.to_owned());
        }
        if m.area == 73 || m.bgm0 == 38 {
            return ("Mart", "Boutique".to_owned());
        }
        if m.area == 72 || m.bgm0 == 39 {
            return ("Store:CoiffureClips", "Coiffure Clips".to_owned());
        }
        if m.area == 99 || m.bgm0 == 69 {
            return ("Store:Cafe", dest_name.to_owned());
        }
        if m.area == 119 || matches!(dest_zone, 104..=106) {
            return ("Store:BattleInstitute", "Battle Institute".to_owned());
        }
        if m.area == 140 || dest_zone == 135 {
            return ("Store:PRVideo", "PR Video Studio".to_owned());
        }
        if m.area == 149 || dest_zone == 257 {
            return ("Store:FriendSafari", "Friend Safari".to_owned());
        }
        if lower.contains("juice shoppe") {
            return ("Store:JuiceShoppe", dest_name.to_owned());
        }
        if m.area == 159 || matches!(dest_zone, 139 | 188) || lower.contains("station") {
            return ("Store:Station", dest_name.to_owned());
        }
        if m.bgm0 == 133 || matches!(m.area, 93 | 94 | 100 | 102) || lower.contains("hotel") {
            if lower.contains("lost hotel") {
                return ("Unique:LostHotel", dest_name.to_owned());
            }
            return ("Store:Hotel", dest_name.to_owned());
        }
        if m.bgm0 == 71 || m.mat == 124 || m.mat == 125 {
            let label = if lower.contains("gate") {
                dest_name.to_owned()
            } else {
                format!("{dest_name} Gate")
            };
            return ("Gate", label);
        }
        if m.bgm0 == 18 || m.area == 101 {
            return ("Lab", "Sycamore Pokémon Lab".to_owned());
        }
    }

    if lower.contains("windmill") {
        return ("Unique:Windmill", dest_name.to_owned());
    }
    if lower.contains("lost hotel") {
        return ("Unique:LostHotel", dest_name.to_owned());
    }
    if lower.contains("museum") {
        return ("Unique:Museum", dest_name.to_owned());
    }
    if lower.contains("scary house") {
        return ("Unique:ScaryHouse", dest_name.to_owned());
    }
    if lower.contains("sundial") {
        return ("Unique:Sundial", dest_name.to_owned());
    }
    if lower.contains("aquarium") {
        return ("Unique:Aquarium", dest_name.to_owned());
    }
    if lower.contains("trainer's school") {
        return ("Unique:TrainersSchool", dest_name.to_owned());
    }
    if lower.contains("shabboneau") {
        return ("Unique:ShabboneauCastle", dest_name.to_owned());
    }
    if lower.contains("juice shoppe") {
        return ("Store:JuiceShoppe", dest_name.to_owned());
    }
    if lower.contains("battle institute") {
        return ("Store:BattleInstitute", dest_name.to_owned());
    }
    if lower.contains("friend safari") {
        return ("Store:FriendSafari", dest_name.to_owned());
    }

    let name_kind = classify_warp_kind(dest_name);
    if matches!(name_kind, "Center" | "Gym" | "Mart" | "Lab" | "Gate" | "Cave") {
        return (name_kind, dest_name.to_owned());
    }

    if let Some(m) = dz_zd.and_then(zone_meta) {
        if m.mtype == 3 && m.mat != cur_mat {
            let label = if dest_name == cur_name {
                format!("{dest_name} House")
            } else {
                dest_name.to_owned()
            };
            return ("Door", label);
        }
    }

    (name_kind, dest_name.to_owned())
}

#[allow(clippy::too_many_arguments)]
fn parse_zone_entities(
    data: &[u8],
    cur_mat: u16,
    cur_name: &str,
    zonedata: Option<&[u8]>,
    zone_names: &[String],
    loc_names: &[String],
    warps: &mut Vec<MapWarp>,
    trainers: &mut Vec<MapTrainer>,
    items: &mut Vec<MapPoint>,
    npcs: &mut Vec<MapPoint>,
) {
    if data.len() < 12 {
        return;
    }
    let furniture_count = data[4] as usize;
    let npc_count = data[5] as usize;
    let warp_count = data[6] as usize;
    let trig1_count = data[7] as usize;
    let trig2_count = (u32::from_le_bytes([data[8], data[9], data[10], data[11]]) & 0xFF) as usize;
    let mut cur = 12usize;

    for _ in 0..furniture_count {
        let Some(rec) = data.get(cur..cur + 0x14) else {
            return;
        };
        cur += 0x14;
        let script = u16::from_le_bytes([rec[0], rec[1]]);
        let u2 = u16::from_le_bytes([rec[2], rec[3]]);
        let x = u16::from_le_bytes([rec[8], rec[9]]);
        let y = u16::from_le_bytes([rec[10], rec[11]]);
        let fw = u16::from_le_bytes([rec[12], rec[13]]).max(1);
        let fh = u16::from_le_bytes([rec[14], rec[15]]).max(1);
        if x < 1024 && y < 1024 && script != 0 {
            if script >= 8000 {
                items.push(MapPoint::simple(x, y, script, 0, "Hidden"));
            } else {
                let kind = if fw >= 2 || fh >= 2 || u2 == 4 {
                    "Billboard"
                } else {
                    "Sign"
                };
                npcs.push(MapPoint::simple(x, y, script, fw, kind));
            }
        }
    }

    for _ in 0..npc_count {
        let Some(rec) = data.get(cur..cur + 0x30) else {
            return;
        };
        cur += 0x30;
        let id = u16::from_le_bytes([rec[0], rec[1]]);
        let model = u16::from_le_bytes([rec[2], rec[3]]);
        let script = u16::from_le_bytes([rec[0x0A], rec[0x0B]]);
        let face_dir = u16::from_le_bytes([rec[0x0C], rec[0x0D]]);
        let sight = u16::from_le_bytes([rec[0x0E], rec[0x0F]]);
        let x = u16::from_le_bytes([rec[0x28], rec[0x29]]);
        let y = u16::from_le_bytes([rec[0x2A], rec[0x2B]]);
        let deg = f32::from_le_bytes([rec[0x2C], rec[0x2D], rec[0x2E], rec[0x2F]]);
        if x >= 1024 || y >= 1024 {
            continue;
        }
        if sight > 0 && sight <= 20 {
            let trainer_id = if (3001..=3999).contains(&script) {
                script - 3000
            } else if (5001..=5999).contains(&script) {
                script - 5000
            } else {
                0
            };
            trainers.push(MapTrainer {
                x,
                y,
                dir: dir_from_npc(face_dir, deg),
                sight: sight as u8,
                id,
                model,
                trainer_id,
            });
        } else if (7000..=7999).contains(&script) || model == 0x001D {
            let flag = u16::from_le_bytes([rec[0x08], rec[0x09]]);
            let mut pt = MapPoint::simple(x, y, script, model, "Item");
            pt.event_flag = (flag > 0 && flag < 3328).then_some(flag);
            items.push(pt);
        } else if model == 0x200B || script == 10002 {
            npcs.push(MapPoint::simple(x, y, script, model, "CutTree"));
        } else if model == 0x2009 || script == 10004 {
            npcs.push(MapPoint::simple(x, y, script, model, "StrengthBoulder"));
        } else if model == 0x200C || model == 0x2034 || script == 10000 || script == 10006 {
            npcs.push(MapPoint::simple(x, y, script, model, "RockSmash"));
        } else {
            let mut pt = MapPoint::simple(x, y, script, model, "NPC");
            pt.rot = compass_deg_from_dir(dir_from_npc(face_dir, deg));
            pt.id = Some(id);
            npcs.push(pt);
        }
    }

    for _ in 0..warp_count {
        let Some(rec) = data.get(cur..cur + 0x18) else {
            return;
        };
        cur += 0x18;
        let dest_zone = u16::from_le_bytes([rec[0], rec[1]]);
        let rx = i16::from_le_bytes([rec[8], rec[9]]);
        let ry = i16::from_le_bytes([rec[0x0C], rec[0x0D]]);
        let w = i16::from_le_bytes([rec[0x0E], rec[0x0F]]).clamp(1, 32);
        let h = i16::from_le_bytes([rec[0x10], rec[0x11]]).clamp(1, 32);
        let tx = (rx as f32) / 18.0;
        let ty = (ry as f32) / 18.0;
        if !(0.0..1024.0).contains(&tx) || !(0.0..1024.0).contains(&ty) {
            continue;
        }
        let raw_dest_name = zone_display_name(dest_zone, None, zonedata, zone_names, loc_names);
        let (kind, dest_name) =
            classify_warp_with_zonedata(dest_zone, &raw_dest_name, cur_mat, cur_name, zonedata);
        warps.push(MapWarp {
            x: tx,
            y: ty,
            w,
            h,
            dest_zone,
            dest_name,
            kind,
            bldg_cx: 0.0,
            bldg_w: 0.0,
            bldg_h: 0.0,
        });
    }

    let _ = cur.saturating_add((trig1_count + trig2_count) * 0x18);
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct BmPlacement {
    model_id: u32,
    tx: f32,
    tz: f32,
    rot_y_deg: u16,
    scale_x: f32,
    scale_z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct BmModelMeta {
    indoor_kind: Option<&'static str>,
    outdoor_kind: Option<&'static str>,
    is_building: bool,
    width_tiles: f32,
    depth_tiles: f32,
}

static BM_META_CACHE: OnceLock<Vec<Option<BmModelMeta>>> = OnceLock::new();

fn rotated_footprint(
    meta_w: f32,
    meta_d: f32,
    scale_x: f32,
    scale_z: f32,
    rot_y_deg: u16,
) -> (f32, f32) {
    let w = (meta_w * scale_x).clamp(0.5, 24.0);
    let d = (meta_d * scale_z).clamp(0.5, 24.0);
    if rot_y_deg == 90 || rot_y_deg == 270 {
        (d, w)
    } else {
        (w, d)
    }
}

fn classify_bm_names(names_lower: &str) -> (Option<&'static str>, Option<&'static str>, bool) {
    if names_lower.contains("matome") {
        return (None, None, false);
    }
    let contains_any = |kws: &[&str]| kws.iter().any(|k| names_lower.contains(k));

    let is_building = !names_lower.contains("door")
        && contains_any(&[
            "pokecen",
            "gymoutside",
            "boutique",
            "battlehouse",
            "castle",
            "house",
            "labo",
            "gate",
            "tower",
            "hotel",
            "museum",
            "cafe",
            "salon",
            "shop",
            "mart",
            "bldg",
            "minka",
            "school",
        ]);

    let outdoor_kind = if contains_any(&["gymstatue", "sekizou", "statue"]) {
        Some("GymStatue")
    } else if is_building {
        None
    } else if contains_any(&["lamp", "gaitou", "gaitoh"]) {
        Some("LampPost")
    } else if contains_any(&["hunsui", "fountain", "funsui"]) {
        Some("Fountain")
    } else if contains_any(&["murekanban", "kanban", "mapstand"]) {
        Some("Billboard")
    } else if contains_any(&["placesign", "roadsign"])
        || (names_lower.contains("sign") && !names_lower.contains("signb"))
    {
        Some("Sign")
    } else if contains_any(&["stbench", "bench"]) {
        Some("Bench")
    } else if contains_any(&["bm_tableset", "cafe_table"]) {
        Some("CafeTable")
    } else {
        None
    };

    let is_indoor_structural = contains_any(&["wall", "mado", "window", "door", "display", "ray", "light"]);
    let indoor_kind = if contains_any(&["fitting", "kisekae"]) {
        Some("Furn:FitRoom")
    } else if is_indoor_structural {
        None
    } else if contains_any(&["heal", "pc_cnt"]) {
        Some("Furn:HealCounter")
    } else if contains_any(&["pasocon", "bm_pc0", "_pc01", "_pc02", "_pc03"]) && !is_building {
        Some("Furn:PC")
    } else if contains_any(&["bed"]) {
        Some("Furn:Bed")
    } else if contains_any(&["tv"]) {
        Some("Furn:TV")
    } else if contains_any(&["hondana", "book"]) {
        Some("Furn:Bookshelf")
    } else if contains_any(&["cabinet", "tansu", "shelf"]) {
        Some("Furn:Cabinet")
    } else if contains_any(&["kitchen", "sink"]) {
        Some("Furn:Kitchen")
    } else if contains_any(&["reizouko", "fridge"]) {
        Some("Furn:Fridge")
    } else if contains_any(&["sofa", "couch"]) {
        Some("Furn:Sofa")
    } else if contains_any(&["chair", "isu"]) {
        Some("Furn:Chair")
    } else if contains_any(&["table", "desk"]) {
        Some("Furn:Table")
    } else if contains_any(&["plant", "kan'you", "ueki"]) {
        Some("Furn:Plant")
    } else if contains_any(&["trash", "gomi"]) {
        Some("Furn:Trash")
    } else if contains_any(&["warp"]) {
        Some("Furn:WarpPad")
    } else if contains_any(&["bench"]) {
        Some("Furn:Bench")
    } else if contains_any(&["statue"]) {
        Some("Furn:GymStatue")
    } else {
        None
    };

    (outdoor_kind, indoor_kind, is_building)
}

fn append_bch_string_table(bch: &[u8], out: &mut String) {
    if bch.get(0..4) != Some(b"BCH\0") || bch.len() < 0x30 {
        return;
    }
    let bc = bch[0x04];
    let strings_off = u32::from_le_bytes([bch[0x0C], bch[0x0D], bch[0x0E], bch[0x0F]]) as usize;
    let strings_end = if bc >= 0x21 && bch.len() >= 0x28 {
        let len = u32::from_le_bytes([bch[0x24], bch[0x25], bch[0x26], bch[0x27]]) as usize;
        strings_off.saturating_add(len)
    } else {
        u32::from_le_bytes([bch[0x10], bch[0x11], bch[0x12], bch[0x13]]) as usize
    };
    let Some(tbl) = bch.get(strings_off..strings_end.min(bch.len())) else {
        return;
    };
    for s in tbl.split(|&b| b == 0) {
        if let Ok(text) = std::str::from_utf8(s) {
            if !text.is_empty() {
                out.push(' ');
                for ch in text.chars() {
                    out.push(ch.to_ascii_lowercase());
                }
            }
        }
    }
}

fn locate_bch_slice(entry: &[u8]) -> Option<&[u8]> {
    if entry.len() < 0x38 {
        return None;
    }
    if entry.starts_with(b"BCH\0") {
        return Some(entry);
    }
    for pos in (0..=entry.len() - 0x38).step_by(4) {
        if &entry[pos..pos + 4] == b"BCH\0" {
            return Some(&entry[pos..]);
        }
    }
    None
}

fn parse_bm_model_meta(model_id: u32, entry: &[u8]) -> Option<BmModelMeta> {
    let bch = locate_bch_slice(entry)?;
    let meshes = crate::pokexy_bch::extract_bch_meshes(bch);
    let mut names = String::new();
    append_bch_string_table(bch, &mut names);
    let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
    let (mut min_z, mut max_z) = (f32::MAX, f32::MIN);
    for m in &meshes {
        if !m.material_tex_name.is_empty() {
            names.push(' ');
            for ch in m.material_tex_name.chars() {
                names.push(ch.to_ascii_lowercase());
            }
        }
        for p in &m.positions {
            if p[0].is_finite() && p[2].is_finite() {
                min_x = min_x.min(p[0]);
                max_x = max_x.max(p[0]);
                min_z = min_z.min(p[2]);
                max_z = max_z.max(p[2]);
            }
        }
    }
    let width_tiles = if max_x > min_x {
        ((max_x - min_x) / 18.0).clamp(0.5, 24.0)
    } else {
        1.0
    };
    let depth_tiles = if max_z > min_z {
        ((max_z - min_z) / 18.0).clamp(0.5, 24.0)
    } else {
        1.0
    };
    let (outdoor_kind, parsed_indoor, is_building) = classify_bm_names(&names);
    let indoor_kind = classify_indoor_bm_model(model_id).or(parsed_indoor);
    Some(BmModelMeta {
        indoor_kind,
        outdoor_kind,
        is_building,
        width_tiles,
        depth_tiles,
    })
}

fn build_bm_meta_vec(bm_garc: &[u8]) -> Vec<Option<BmModelMeta>> {
    let Ok(idx) = GarcIndex::parse(bm_garc) else {
        return Vec::new();
    };
    let n = idx.entries().len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let meta = entry_decoded(bm_garc, &idx, i)
            .and_then(|bytes| parse_bm_model_meta(i as u32, &bytes));
        out.push(meta);
    }
    out
}

fn bm_meta_table(bm_garc: &[u8]) -> Cow<'static, [Option<BmModelMeta>]> {
    if let Ok(idx) = GarcIndex::parse(bm_garc) {
        if idx.entries().len() >= 64 {
            let cached = BM_META_CACHE.get_or_init(|| build_bm_meta_vec(bm_garc));
            return Cow::Borrowed(cached.as_slice());
        }
    }
    Cow::Owned(build_bm_meta_vec(bm_garc))
}

fn parse_gr_bm_placements(sub3: &[u8], out: &mut Vec<BmPlacement>) {
    if sub3.len() < 4 {
        return;
    }
    let count = u32::from_le_bytes([sub3[0], sub3[1], sub3[2], sub3[3]]) as usize;
    let max_count = (sub3.len() - 4) / 44;
    for i in 0..count.min(max_count) {
        let o = 4 + i * 44;
        let model_id = u32::from_le_bytes([sub3[o], sub3[o + 1], sub3[o + 2], sub3[o + 3]]);
        let raw_sx = f32::from_le_bytes([sub3[o + 4], sub3[o + 5], sub3[o + 6], sub3[o + 7]]);
        let raw_sz = f32::from_le_bytes([sub3[o + 12], sub3[o + 13], sub3[o + 14], sub3[o + 15]]);
        let raw_rot = f32::from_le_bytes([sub3[o + 20], sub3[o + 21], sub3[o + 22], sub3[o + 23]]);
        let px = f32::from_le_bytes([sub3[o + 28], sub3[o + 29], sub3[o + 30], sub3[o + 31]]);
        let pz = f32::from_le_bytes([sub3[o + 36], sub3[o + 37], sub3[o + 38], sub3[o + 39]]);
        if px.is_finite() && pz.is_finite() {
            let scale_x = if raw_sx.is_finite() && raw_sx > 0.05 {
                raw_sx.clamp(0.2, 8.0)
            } else {
                1.0
            };
            let scale_z = if raw_sz.is_finite() && raw_sz > 0.05 {
                raw_sz.clamp(0.2, 8.0)
            } else {
                1.0
            };
            let rot_y_deg = if raw_rot.is_finite() {
                ((raw_rot.rem_euclid(360.0) / 90.0).round() as u16 * 90) % 360
            } else {
                0
            };
            out.push(BmPlacement {
                model_id,
                tx: (px - 9.0) / 18.0,
                tz: (pz - 9.0) / 18.0,
                rot_y_deg,
                scale_x,
                scale_z,
            });
        }
    }
}

fn is_outdoor_building_warp(kind: &str) -> bool {
    matches!(kind, "Center" | "Mart" | "Gate" | "Lab" | "Door")
        || kind.starts_with("Gym")
        || kind.starts_with("Store:")
        || kind.starts_with("Landmark:")
        || kind.starts_with("Unique:")
}

fn outdoor_building_size_spec(kind: &str) -> (f32, f32, f32, f32) {
    if kind == "Center" {
        (5.5, 6.8, 3.5, 5.2)
    } else if matches!(kind, "Mart" | "Gate" | "Lab") || kind.starts_with("Store:") {
        (4.6, 5.2, 3.0, 4.6)
    } else if kind.starts_with("Gym")
        || kind.starts_with("Landmark:")
        || kind.starts_with("Unique:")
    {
        (6.5, 8.2, 4.5, 6.0)
    } else {
        (5.2, 6.5, 3.5, 5.2)
    }
}

fn is_town_zone_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "city",
        "town",
        "village",
        "lumiose",
        "santalune",
        "cyllage",
        "shalour",
        "coumarine",
        "anistar",
        "kiloude",
        "vaniville",
        "aquacorde",
        "camphrier",
        "ambrette",
        "geosenge",
        "dendemille",
        "couriway",
        "plaza",
        "boulevard",
        "avenue",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn bg_building_model_for_zone(name: &str, near_cafe: bool) -> u16 {
    if near_cafe {
        return 8;
    }
    let lower = name.to_ascii_lowercase();
    if lower.contains("lumiose") {
        1
    } else if lower.contains("vaniville")
        || lower.contains("aquacorde")
        || lower.contains("camphrier")
    {
        2
    } else if lower.contains("ambrette")
        || lower.contains("cyllage")
        || lower.contains("shalour")
    {
        3
    } else if lower.contains("coumarine") {
        4
    } else if lower.contains("laverre") {
        5
    } else if lower.contains("dendemille") {
        6
    } else if lower.contains("snowbelle") {
        7
    } else {
        0
    }
}

fn classify_indoor_bm_model(model_id: u32) -> Option<&'static str> {
    match model_id {
        100 => Some("Furn:PC"),
        215 | 284 => Some("Furn:FitRoom"),
        115 | 258 | 266 => Some("Furn:Bed"),
        101 => Some("Furn:TV"),
        110 | 114 => Some("Furn:Bookshelf"),
        109 | 111 | 113 | 228 | 229 => Some("Furn:Cabinet"),
        116 => Some("Furn:Kitchen"),
        117 => Some("Furn:Fridge"),
        102 | 103 | 104 | 265 => Some("Furn:Table"),
        118 => Some("Furn:Plant"),
        187 | 226 | 227 | 282 => Some("Furn:Sofa"),
        105 | 106 | 107 | 169 | 170 | 219 => Some("Furn:Chair"),
        224 | 225 => Some("Furn:CafeTable"),
        222 | 223 => Some("Furn:CafeChair"),
        205 => Some("Furn:Nightstand"),
        122 => Some("Furn:Vase"),
        119 | 4 => Some("Furn:Trash"),
        123 | 124 | 108 => Some("Furn:LabMachine"),
        294 => Some("Furn:Fireplace"),
        220 => Some("Furn:Elevator"),
        126 => Some("Furn:WarpPad"),
        199 => Some("Furn:Bench"),
        201 => Some("Furn:Crate"),
        _ => None,
    }
}

fn classify_bch_material(mat_name: &str, is_indoor: bool, is_walkable_slot: bool) -> Option<(u8, u8)> {
    let lower = mat_name.to_ascii_lowercase();
    if [
        "kage", "shadow", "hikari", "light", "mado", "window", "glass", "ray", "kaze",
        "kokage", "dummy", "mirror", "fure", "smoke", "cloud",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return None;
    }

    if is_indoor {
        if !is_walkable_slot {
            return None;
        }
        if lower.contains("mat01") || lower.contains("doormat") || lower.contains("genkan") {
            Some((44, 90))
        } else if lower.contains("room01_yuka01") || lower.contains("pokeball") {
            Some((34, 85))
        } else if lower.contains("comb_carpet") {
            Some((39, 80))
        } else if lower.contains("coma_carpet") {
            Some((38, 80))
        } else if lower.contains("carpet02") {
            Some((39, 80))
        } else if lower.contains("carpet01") {
            Some((38, 80))
        } else if lower.contains("carpet") || lower.contains("juutan") || lower.contains("velvet") {
            Some((40, 75))
        } else if lower.contains("kit_yuka") || lower.contains("entyuka") || lower.contains("kitchen") {
            Some((37, 70))
        } else if lower.contains("yukawaku") {
            Some((46, 65))
        } else if lower.contains("btq_floor") || lower.contains("salon") || lower.contains("marble") {
            Some((36, 60))
        } else if lower.contains("room01_yuka") {
            Some((33, 60))
        } else if lower.contains("d15_floor")
            || lower.contains("factory")
            || lower.contains("plant")
            || lower.contains("steel")
        {
            Some((47, 60))
        } else if lower.contains("d16_floor") || lower.contains("gym") {
            Some((48, 60))
        } else if lower.contains("c02r01") || lower.contains("lab") || lower.contains("kenkyu") {
            Some((42, 60))
        } else if lower.contains("cafe") || lower.contains("rest") || lower.contains("hotel") {
            Some((43, 55))
        } else if lower.contains("coma_yuka")
            || lower.contains("flooring")
            || lower.contains("wood")
            || lower.contains("mokume")
        {
            Some((35, 50))
        } else if lower.contains("d_com_yuka")
            || lower.contains("yuka")
            || lower.contains("floor")
            || lower.contains("stone")
        {
            Some((41, 45))
        } else {
            None
        }
    } else if is_walkable_slot {
        if lower.contains("huti") || lower.contains("fuchi") || lower.contains("edge") {
            None
        } else if lower.contains("hunsuiyuka") || lower.contains("plaza") || lower.contains("mosaic") {
            Some((23, 80))
        } else if lower.contains("isidatami")
            || lower.contains("ishidatami")
            || lower.contains("brick")
            || lower.contains("pave")
            || lower.contains("hodo")
            || lower.contains("cobble")
        {
            Some((31, 70))
        } else if lower.contains("michi")
            || lower.contains("dirt")
            || lower.contains("soil")
            || lower.contains("tsuchi")
            || lower.contains("jari")
            || lower.contains("suna")
            || lower.contains("sand")
        {
            Some((32, 60))
        } else if lower.contains("kusa")
            || lower.contains("grass")
            || lower.contains("shiba")
            || lower.contains("sibafu")
            || lower.contains("lawn")
            || lower.contains("ohana")
            || lower.contains("hana")
        {
            Some((27, 50))
        } else {
            None
        }
    } else if lower.contains("fence") || lower.contains("saku") {
        Some((30, 80))
    } else if lower.contains("jouheki")
        || lower.contains("renga")
        || lower.contains("wall")
        || lower.contains("kabe")
    {
        Some((28, 75))
    } else if lower.contains("bara")
        || lower.contains("rose")
        || lower.contains("ikegaki")
        || lower.contains("hedge")
    {
        Some((29, 70))
    } else if lower.contains("tree") || lower.contains("han_tree") {
        Some((2, 40))
    } else {
        None
    }
}

fn point_to_segment_dist_sq(px: f32, pz: f32, x0: f32, z0: f32, x1: f32, z1: f32) -> f32 {
    let dx = x1 - x0;
    let dz = z1 - z0;
    let len_sq = dx * dx + dz * dz;
    if len_sq <= 1e-6 {
        return (px - x0) * (px - x0) + (pz - z0) * (pz - z0);
    }
    let t = (((px - x0) * dx + (pz - z0) * dz) / len_sq).clamp(0.0, 1.0);
    let qx = x0 + t * dx;
    let qz = z0 + t * dz;
    (px - qx) * (px - qx) + (pz - qz) * (pz - qz)
}

fn populate_rail_grid_from_bch(
    bch: &[u8],
    cx: usize,
    cy: usize,
    base_tile_x: usize,
    base_tile_y: usize,
    grid: &mut [u8],
    height_grid: &mut [f32],
    gw: usize,
    gh: usize,
    allow_multi_story: bool,
) {
    if bch.len() < 12_000 || !bch.starts_with(b"BCH\0") {
        return;
    }
    let meshes = crate::pokexy_bch::extract_bch_map_meshes(bch);
    if meshes.is_empty() {
        return;
    }
    let coord_off = crate::pokexy_map_render::detect_chunk_coord_offset(&meshes);
    let wx_off = (cx as f32) * 720.0 + coord_off;
    let wz_off = (cy as f32) * 720.0 + coord_off;

    for m in &meshes {
        if crate::pokexy_map_render::should_skip_fx_mesh(m) {
            continue;
        }
        let tex_l = m.material_tex_name.to_ascii_lowercase();
        let mat_l = m.material_name.to_ascii_lowercase();
        let base_skip = [
            "build", "mado", "kanban", "lightbord", "lamp", "plant", "taxi", "chara", "tree",
        ]
        .iter()
        .any(|kw| tex_l.contains(kw) || mat_l.contains(kw));
        let multi_skip = allow_multi_story
            && ["leaf", "wall", "tesuri", "shadow", "light"]
                .iter()
                .any(|kw| tex_l.contains(kw) || mat_l.contains(kw));
        let non_ground_asset = base_skip || multi_skip;
        let is_greenery = tex_l.contains("flower") || mat_l.contains("garetto");

        for tri in m.indices.chunks_exact(3) {
            let (Some(&v0), Some(&v1), Some(&v2)) = (
                m.positions.get(tri[0] as usize),
                m.positions.get(tri[1] as usize),
                m.positions.get(tri[2] as usize),
            ) else {
                continue;
            };
            let p0 = [v0[0] + wx_off, v0[1], v0[2] + wz_off];
            let p1 = [v1[0] + wx_off, v1[1], v1[2] + wz_off];
            let p2 = [v2[0] + wx_off, v2[1], v2[2] + wz_off];
            if !(p0[0].is_finite()
                && p0[1].is_finite()
                && p0[2].is_finite()
                && p1[0].is_finite()
                && p1[1].is_finite()
                && p1[2].is_finite()
                && p2[0].is_finite()
                && p2[1].is_finite()
                && p2[2].is_finite())
            {
                continue;
            }
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let nx = e1[1] * e2[2] - e1[2] * e2[1];
            let ny = e1[2] * e2[0] - e1[0] * e2[2];
            let nz = e1[0] * e2[1] - e1[1] * e2[0];
            let ln = (nx * nx + ny * ny + nz * nz).sqrt();
            if ln < 1e-3 || !ln.is_finite() {
                continue;
            }
            let avg_y = (p0[1] + p1[1] + p2[1]) / 3.0;
            let y_ok = if allow_multi_story {
                avg_y >= -25.0
            } else {
                (-25.0..=65.0).contains(&avg_y)
            };
            let is_floor = !non_ground_asset && (ny / ln) > 0.65 && y_ok;

            let minx = p0[0].min(p1[0]).min(p2[0]);
            let maxx = p0[0].max(p1[0]).max(p2[0]);
            let minz = p0[2].min(p1[2]).min(p2[2]);
            let maxz = p0[2].max(p1[2]).max(p2[2]);

            let lx0 = ((minx / 18.0).floor() as isize - base_tile_x as isize).max(0);
            let lx1 = ((maxx / 18.0).floor() as isize - base_tile_x as isize).min(gw as isize - 1);
            let lz0 = ((minz / 18.0).floor() as isize - base_tile_y as isize).max(0);
            let lz1 = ((maxz / 18.0).floor() as isize - base_tile_y as isize).min(gh as isize - 1);
            if lx0 > lx1 || lz0 > lz1 {
                continue;
            }

            let (ax, az) = (p0[0], p0[2]);
            let (bx, bz) = (p1[0], p1[2]);
            let (cx_v, cz) = (p2[0], p2[2]);
            let area2 = (bx - ax) * (cz - az) - (cx_v - ax) * (bz - az);

            for lz in lz0..=lz1 {
                let gz = lz as usize;
                let pz = ((base_tile_y + gz) as f32 + 0.5) * 18.0;
                for lx in lx0..=lx1 {
                    let gx = lx as usize;
                    let px = ((base_tile_x + gx) as f32 + 0.5) * 18.0;
                    let inside = if area2.abs() > 1e-2 {
                        let s0 = (bx - ax) * (pz - az) - (px - ax) * (bz - az);
                        let s1 = (cx_v - bx) * (pz - bz) - (px - bx) * (cz - bz);
                        let s2 = (ax - cx_v) * (pz - cz) - (px - cx_v) * (az - cz);
                        let sign = area2.signum();
                        let eps = area2.abs() * 0.02;
                        s0 * sign >= -eps && s1 * sign >= -eps && s2 * sign >= -eps
                    } else {
                        lx == lx0 && lz == lz0
                    };
                    if !inside {
                        continue;
                    }
                    let idx = gz * gw + gx;
                    if is_floor {
                        if grid[idx] == 0 || (allow_multi_story && avg_y > 30.0 && grid[idx] == 2) {
                            grid[idx] = if is_greenery { 27 } else { 31 };
                        }
                        let cur_h = height_grid[idx];
                        if !cur_h.is_finite() || avg_y > cur_h {
                            height_grid[idx] = avg_y;
                        }
                    } else if grid[idx] == 0 {
                        grid[idx] = 2;
                    }
                }
            }
        }
    }
}

fn rasterize_bch_materials(
    bch: &[u8],
    grid: &mut [u8],
    gw: usize,
    gh: usize,
    chunk_origin_x: usize,
    chunk_origin_y: usize,
    is_indoor: bool,
) {
    if bch.len() < 0x38 || !bch.starts_with(b"BCH\0") {
        return;
    }
    let meshes = crate::pokexy_bch::extract_bch_meshes(bch);
    rasterize_bch_mesh_slice(&meshes, grid, gw, gh, chunk_origin_x, chunk_origin_y, is_indoor);
}

fn rasterize_bch_mesh_slice(
    meshes: &[crate::pokexy_bch::ExtractedBchMesh],
    grid: &mut [u8],
    gw: usize,
    gh: usize,
    chunk_origin_x: usize,
    chunk_origin_y: usize,
    is_indoor: bool,
) {
    if meshes.is_empty() {
        return;
    }

    // Detect whether chunk meshes use centered (-360..+360) or positive (0..+720) tile coordinates
    let mut score_centered = 0i32;
    let mut score_origin = 0i32;
    let mut has_neg = false;
    for m in meshes {
        for p in &m.positions {
            if p[0] < -18.0 || p[2] < -18.0 {
                has_neg = true;
            }
            for (cand_off, score) in [(360.0f32, &mut score_centered), (0.0f32, &mut score_origin)] {
                let tx = ((p[0] + cand_off) / 18.0).floor() as isize;
                let tz = ((p[2] + cand_off) / 18.0).floor() as isize;
                if (0..40).contains(&tx) && (0..40).contains(&tz) {
                    let gx = chunk_origin_x + tx as usize;
                    let gy = chunk_origin_y + tz as usize;
                    if gx < gw && gy < gh && matches!(grid[gy * gw + gx], 1 | 20 | 23 | 25 | 26) {
                        *score += 1;
                    }
                }
            }
        }
    }
    let coord_offset = if has_neg || score_centered >= score_origin {
        360.0f32
    } else {
        0.0f32
    };

    const SAMPLE_OFFSETS: [(f32, f32); 5] = [
        (0.0, 0.0),
        (-4.5, -4.5),
        (4.5, -4.5),
        (-4.5, 4.5),
        (4.5, 4.5),
    ];
    const SAMPLE_WEIGHTS: [u8; 5] = [2, 1, 1, 1, 1];
    const EDGE_THRESH_SQ: f32 = 7.0 * 7.0;

    let mut sample_best = vec![[(0u8, 0u8); 5]; 40 * 40]; // (priority, tile_id) per tile sub-sample
    let mut wall_best = vec![(0u8, 0u8); 40 * 40]; // (priority, tile_id) for barriers
    for m in meshes {
        let walk_cls = classify_bch_material(&m.material_tex_name, is_indoor, true);
        let wall_cls = classify_bch_material(&m.material_tex_name, is_indoor, false);
        if walk_cls.is_none() && wall_cls.is_none() {
            continue;
        }
        for tri in m.indices.chunks_exact(3) {
            let (Some(&p0), Some(&p1), Some(&p2)) = (
                m.positions.get(tri[0] as usize),
                m.positions.get(tri[1] as usize),
                m.positions.get(tri[2] as usize),
            ) else {
                continue;
            };
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let nx = e1[1] * e2[2] - e1[2] * e2[1];
            let ny = e1[2] * e2[0] - e1[0] * e2[2];
            let nz = e1[0] * e2[1] - e1[1] * e2[0];
            let ln = (nx * nx + ny * ny + nz * nz).sqrt();
            if ln < 1e-3 || !ln.is_finite() {
                continue;
            }
            let horiz = (ny / ln).abs() > 0.25;

            let minx = p0[0].min(p1[0]).min(p2[0]);
            let maxx = p0[0].max(p1[0]).max(p2[0]);
            let minz = p0[2].min(p1[2]).min(p2[2]);
            let maxz = p0[2].max(p1[2]).max(p2[2]);
            let tx0 = (((minx + coord_offset) / 18.0).floor() as isize).clamp(0, 39);
            let tx1 = (((maxx + coord_offset - 0.01) / 18.0).floor() as isize).clamp(0, 39);
            let tz0 = (((minz + coord_offset) / 18.0).floor() as isize).clamp(0, 39);
            let tz1 = (((maxz + coord_offset - 0.01) / 18.0).floor() as isize).clamp(0, 39);

            let cent_x = (p0[0] + p1[0] + p2[0]) / 3.0;
            let cent_z = (p0[2] + p1[2] + p2[2]) / 3.0;
            let ctx = (((cent_x + coord_offset) / 18.0).floor() as isize).clamp(0, 39);
            let ctz = (((cent_z + coord_offset) / 18.0).floor() as isize).clamp(0, 39);

            let (ax, az) = (p0[0], p0[2]);
            let (bx, bz) = (p1[0], p1[2]);
            let (cx_v, cz) = (p2[0], p2[2]);
            let area2 = (bx - ax) * (cz - az) - (cx_v - ax) * (bz - az);

            let pt_in_tri = |sx: f32, sz: f32| -> bool {
                if area2.abs() <= 1e-2 {
                    return false;
                }
                let s0 = (bx - ax) * (sz - az) - (sx - ax) * (bz - az);
                let s1 = (cx_v - bx) * (sz - bz) - (sx - bx) * (cz - bz);
                let s2 = (ax - cx_v) * (sz - cz) - (sx - cx_v) * (az - cz);
                let sign = area2.signum();
                let eps = area2.abs() * 0.015;
                s0 * sign >= -eps && s1 * sign >= -eps && s2 * sign >= -eps
            };

            for tz in tz0..=tz1 {
                for tx in tx0..=tx1 {
                    let gx = chunk_origin_x + tx as usize;
                    let gy = chunk_origin_y + tz as usize;
                    if gx >= gw || gy >= gh {
                        continue;
                    }
                    let slot = grid[gy * gw + gx];
                    let px = (tx as f32 + 0.5) * 18.0 - coord_offset;
                    let pz = (tz as f32 + 0.5) * 18.0 - coord_offset;
                    let bidx = (tz as usize) * 40 + (tx as usize);

                    if slot == 1 && horiz {
                        if let Some((tid, prio)) = walk_cls {
                            let mut any_sample = false;
                            for (si, &(ox, oz)) in SAMPLE_OFFSETS.iter().enumerate() {
                                if pt_in_tri(px + ox, pz + oz) {
                                    any_sample = true;
                                    if prio >= sample_best[bidx][si].0 {
                                        sample_best[bidx][si] = (prio, tid);
                                    }
                                }
                            }
                            if !any_sample && tx == ctx && tz == ctz && sample_best[bidx][0].0 == 0 {
                                sample_best[bidx][0] = (prio.saturating_sub(1).max(1), tid);
                            }
                        }
                    } else if slot == 2 {
                        if let Some((tid, prio)) = wall_cls {
                            let hit = (area2.abs() > 1e-2 && (pt_in_tri(px, pz) || (tx == ctx && tz == ctz)))
                                || point_to_segment_dist_sq(px, pz, ax, az, bx, bz) <= EDGE_THRESH_SQ
                                || point_to_segment_dist_sq(px, pz, bx, bz, cx_v, cz) <= EDGE_THRESH_SQ
                                || point_to_segment_dist_sq(px, pz, cx_v, cz, ax, az) <= EDGE_THRESH_SQ;
                            if hit && prio >= wall_best[bidx].0 {
                                wall_best[bidx] = (prio, tid);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut wrote_outdoor_walk = false;
    for tz in 0..40usize {
        for tx in 0..40usize {
            let gx = chunk_origin_x + tx;
            let gy = chunk_origin_y + tz;
            if gx >= gw || gy >= gh {
                continue;
            }
            let bidx = tz * 40 + tx;
            let idx = gy * gw + gx;
            if grid[idx] == 1 {
                let mut candidates: [(u8, u8, u8); 5] = [(0, 0, 0); 5]; // (tid, weight, max_prio)
                let mut n_cand = 0usize;
                for (si, &(prio, tid)) in sample_best[bidx].iter().enumerate() {
                    if prio == 0 || tid == 0 {
                        continue;
                    }
                    let w = SAMPLE_WEIGHTS[si];
                    if let Some(c) = candidates[..n_cand].iter_mut().find(|c| c.0 == tid) {
                        c.1 = c.1.saturating_add(w);
                        c.2 = c.2.max(prio);
                    } else {
                        candidates[n_cand] = (tid, w, prio);
                        n_cand += 1;
                    }
                }
                if let Some(&(best_tid, _, _)) = candidates[..n_cand]
                    .iter()
                    .max_by_key(|&&(_, weight, max_prio)| (weight, max_prio))
                {
                    grid[idx] = best_tid;
                    if !is_indoor && matches!(best_tid, 23 | 27 | 31 | 32) {
                        wrote_outdoor_walk = true;
                    }
                }
            } else if grid[idx] == 2 {
                let (prio, tid) = wall_best[bidx];
                if prio > 0 && tid != 0 {
                    grid[idx] = tid;
                }
            }
        }
    }

    if !is_indoor && wrote_outdoor_walk {
        let min_votes = [2u8, 1u8];
        for &req in &min_votes {
            let mut next_chunk = vec![0u8; 40 * 40];
            for tz in 0..40usize {
                for tx in 0..40usize {
                    let gx = chunk_origin_x + tx;
                    let gy = chunk_origin_y + tz;
                    if gx >= gw || gy >= gh {
                        continue;
                    }
                    next_chunk[tz * 40 + tx] = grid[gy * gw + gx];
                }
            }
            for tz in 0..40usize {
                for tx in 0..40usize {
                    let gx = chunk_origin_x + tx;
                    let gy = chunk_origin_y + tz;
                    if gx >= gw || gy >= gh || grid[gy * gw + gx] != 1 {
                        continue;
                    }
                    // Counts for [32 Dirt, 27 Grass, 31 Brick, 23 Mosaic]
                    let mut counts = [0u8; 4];
                    for (nx, ny) in [
                        (gx.wrapping_sub(1), gy),
                        (gx + 1, gy),
                        (gx, gy.wrapping_sub(1)),
                        (gx, gy + 1),
                    ] {
                        if nx >= gw || ny >= gh {
                            continue;
                        }
                        let nt = if nx >= chunk_origin_x
                            && nx < chunk_origin_x + 40
                            && ny >= chunk_origin_y
                            && ny < chunk_origin_y + 40
                        {
                            next_chunk[(ny - chunk_origin_y) * 40 + (nx - chunk_origin_x)]
                        } else {
                            grid[ny * gw + nx]
                        };
                        match nt {
                            32 => counts[0] += 1,
                            27 => counts[1] += 1,
                            31 => counts[2] += 1,
                            23 => counts[3] += 1,
                            _ => {}
                        }
                    }
                    const ORDER: [u8; 4] = [32, 27, 31, 23];
                    let mut best_c = 0u8;
                    let mut best_t = 0u8;
                    for (i, &c) in counts.iter().enumerate() {
                        if c > best_c {
                            best_c = c;
                            best_t = ORDER[i];
                        }
                    }
                    if best_c >= req {
                        grid[gy * gw + gx] = best_t;
                    }
                }
            }
        }
    }
}

/// Extracts a compact, tight-cropped `ZoneMapSnapshot` from X/Y GARC archives.
pub fn extract_zone_map_from_garcs(
    zone_id: u16,
    encdata: &[u8],
    map_matrix: &[u8],
    map_gr: &[u8],
    zone_names: &[String],
) -> Option<ZoneMapSnapshot> {
    extract_zone_map_from_garcs_full(zone_id, encdata, map_matrix, map_gr, None, zone_names, None)
}

/// Extracts a `ZoneMapSnapshot` using the true `MapMatrix` stride (never clamped to 16) and,
/// for large seamless Kalos overworld matrices, a 5×5 chunk window centered near `player_tile`.
pub fn extract_zone_map_from_garcs_centered(
    zone_id: u16,
    encdata: &[u8],
    map_matrix: &[u8],
    map_gr: &[u8],
    zone_names: &[String],
    player_tile: Option<(f32, f32)>,
) -> Option<ZoneMapSnapshot> {
    extract_zone_map_from_garcs_full(
        zone_id,
        encdata,
        map_matrix,
        map_gr,
        None,
        zone_names,
        player_tile,
    )
}

pub fn extract_zone_map_from_garcs_full(
    zone_id: u16,
    encdata: &[u8],
    map_matrix: &[u8],
    map_gr: &[u8],
    bm_garc: Option<&[u8]>,
    zone_names: &[String],
    player_tile: Option<(f32, f32)>,
) -> Option<ZoneMapSnapshot> {
    let enc_idx = GarcIndex::parse(encdata).ok()?;
    let n_entries = enc_idx.entries().len();
    let is_master_zd = |b: &[u8]| !b.starts_with(b"ZO") && b.len() >= 56 && b.len() % 56 == 0;
    let zd_at_0 = entry_decoded(encdata, &enc_idx, 0).filter(|b| is_master_zd(b));
    let (zonedata, zo_offset) = if zd_at_0.is_some() {
        (zd_at_0, 1usize)
    } else {
        let last = n_entries
            .checked_sub(1)
            .and_then(|i| entry_decoded(encdata, &enc_idx, i))
            .filter(|b| is_master_zd(b));
        (last, 0usize)
    };
    let zo_raw = entry_decoded(encdata, &enc_idx, zone_id as usize + zo_offset)?;
    let zo = unpack_mini(&zo_raw, *b"ZO")?;
    let zd_entry = zo.first()?;
    if zd_entry.len() < 0x38 {
        return None;
    }
    let matrix_id = u16::from_le_bytes([zd_entry[4], zd_entry[5]]);
    let cur_is_indoor = zone_is_indoor(zd_entry);
    let loc_names = cached_loc_names();
    let base_name = zone_display_name(zone_id, Some(zd_entry), zonedata.as_deref(), zone_names, &loc_names);
    let name = if cur_is_indoor {
        enrich_indoor_zone_name(base_name, zd_entry)
    } else {
        base_name
    };

    let mut warps = Vec::new();
    let mut trainers = Vec::new();
    let mut items = Vec::new();
    let mut npcs = Vec::new();
    if let Some(ent_bytes) = zo.get(1) {
        parse_zone_entities(
            ent_bytes,
            matrix_id,
            &name,
            zonedata.as_deref(),
            zone_names,
            &loc_names,
            &mut warps,
            &mut trainers,
            &mut items,
            &mut npcs,
        );
    }

    let mm_idx = GarcIndex::parse(map_matrix).ok()?;
    let mm_raw = entry_decoded(map_matrix, &mm_idx, matrix_id as usize)?;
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

    let is_rail_matrix = matches!(matrix_id, 128..=131);
    let max_tile_x = (real_mw * 40) as f32;
    let max_tile_y = (real_mh * 40) as f32;
    let (cx0, cx1, cy0, cy1) = if real_mw <= 5 && real_mh <= 5 {
        (0, real_mw - 1, 0, real_mh - 1)
    } else {
        let valid_player = player_tile.filter(|(px, py)| {
            px.is_finite()
                && py.is_finite()
                && *px >= -20.0
                && *px < max_tile_x
                && *py >= -20.0
                && *py < max_tile_y
                && !(is_rail_matrix && *px < 20.0 && *py < 20.0)
        });
        let focus = if let Some((px, py)) = valid_player {
            (px, py)
        } else {
            let mut sum_x = 0.0f32;
            let mut sum_y = 0.0f32;
            let mut cnt = 0usize;
            if !is_rail_matrix {
                for w in &warps {
                    if (0.0..max_tile_x).contains(&w.x) && (0.0..max_tile_y).contains(&w.y) {
                        sum_x += w.x;
                        sum_y += w.y;
                        cnt += 1;
                    }
                }
                for t in &trainers {
                    let (tx, ty) = (t.x as f32, t.y as f32);
                    if tx < max_tile_x && ty < max_tile_y {
                        sum_x += tx;
                        sum_y += ty;
                        cnt += 1;
                    }
                }
                for it in &items {
                    let (ix, iy) = (it.x as f32, it.y as f32);
                    if ix < max_tile_x && iy < max_tile_y {
                        sum_x += ix;
                        sum_y += iy;
                        cnt += 1;
                    }
                }
                for n in &npcs {
                    let (nx, ny) = (n.x as f32, n.y as f32);
                    if nx < max_tile_x && ny < max_tile_y {
                        sum_x += nx;
                        sum_y += ny;
                        cnt += 1;
                    }
                }
            }
            if cnt > 0 {
                (sum_x / cnt as f32, sum_y / cnt as f32)
            } else {
                let gr_scan_idx = GarcIndex::parse(map_gr).ok();
                let mut first_valid: Option<(f32, f32)> = None;
                let mut bch_sum_x = 0.0f32;
                let mut bch_sum_y = 0.0f32;
                let mut bch_cnt = 0usize;
                for cy in 0..real_mh {
                    for cx in 0..real_mw {
                        let pos = 8 + (cy * real_mw + cx) * 2;
                        if let Some(id_bytes) = mm0.get(pos..pos + 2) {
                            let gr_id = u16::from_le_bytes([id_bytes[0], id_bytes[1]]);
                            if gr_id != 0xFFFF {
                                let tile_cx = cx as f32 * 40.0 + 20.0;
                                let tile_cy = cy as f32 * 40.0 + 20.0;
                                if first_valid.is_none() {
                                    first_valid = Some((tile_cx, tile_cy));
                                }
                                if let Some(ref g_idx) = gr_scan_idx {
                                    if let Some(gr_raw) = entry_decoded(map_gr, g_idx, gr_id as usize) {
                                        if let Some(gr) = unpack_mini(&gr_raw, *b"GR") {
                                            if gr.get(1).is_some_and(|b| b.len() >= 16_000) {
                                                bch_sum_x += tile_cx;
                                                bch_sum_y += tile_cy;
                                                bch_cnt += 1;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if bch_cnt > 0 {
                    (bch_sum_x / bch_cnt as f32, bch_sum_y / bch_cnt as f32)
                } else {
                    first_valid.unwrap_or((20.0, 20.0))
                }
            }
        };
        let pcx = ((focus.0.max(0.0) as usize) / 40).min(real_mw - 1);
        let pcy = ((focus.1.max(0.0) as usize) / 40).min(real_mh - 1);
        (
            pcx.saturating_sub(2),
            (pcx + 2).min(real_mw - 1),
            pcy.saturating_sub(2),
            (pcy + 2).min(real_mh - 1),
        )
    };

    let win_chunks_x = cx1 - cx0 + 1;
    let win_chunks_y = cy1 - cy0 + 1;
    let gw = win_chunks_x * 40;
    let gh = win_chunks_y * 40;
    let base_tile_x = cx0 * 40;
    let base_tile_y = cy0 * 40;
    let mut grid = vec![0u8; gw * gh];
    let mut height_grid = vec![f32::NAN; gw * gh];
    let mut raw_upper_layers: HashMap<usize, Vec<(u8, f32)>> = HashMap::new();
    let mut raw_climb_tiles: HashSet<usize> = HashSet::new();

    let mut bm_placements: Vec<BmPlacement> = Vec::new();
    let mut bch_chunks: Vec<(usize, usize, u16)> = Vec::new();
    let mut empty_sub0_chunks: Vec<(usize, usize, u16)> = Vec::new();
    let mut sub0_non_void = 0usize;
    let gr_idx = GarcIndex::parse(map_gr).ok()?;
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
            let Some(tile_hdr) = gr.first() else {
                continue;
            };
            if tile_hdr.len() < 4 {
                continue;
            }
            let tw = (u16::from_le_bytes([tile_hdr[0], tile_hdr[1]]) as usize).min(40);
            let th = (u16::from_le_bytes([tile_hdr[2], tile_hdr[3]]) as usize).min(40);
            let mut chunk_non_void = 0usize;
            for ty in 0..th {
                for tx in 0..tw {
                    let t_off = 4 + (ty * tw + tx) * 4;
                    let Some(t) = tile_hdr.get(t_off..t_off + 4) else {
                        continue;
                    };
                    let gx = (cx - cx0) * 40 + tx;
                    let gy = (cy - cy0) * 40 + ty;
                    let mut tid = classify_xy_tile(t[0], t[1], t[2], t[3]);
                    if cur_is_indoor {
                        tid = match t[3] {
                            0xD4 | 0xD5 | 0xD7 | 0xD8 | 0xD9 | 0xDA | 0xDC | 0xDD | 0xDE => 25,
                            0xE7..=0xEF => 26,
                            _ if tid == 23 => 1,
                            _ => tid,
                        };
                    }
                    if tid != 0 {
                        chunk_non_void += 1;
                    }
                    if is_xy_climb_tile(t[0], t[3]) {
                        raw_climb_tiles.insert(gy * gw + gx);
                    }
                    grid[gy * gw + gx] = tid;
                }
            }
            sub0_non_void += chunk_non_void;
            if let Some(coll) = gr.get(2) {
                mark_coll_stairs(
                    coll,
                    &mut grid,
                    gw,
                    gh,
                    (cx - cx0) * 40,
                    (cy - cy0) * 40,
                );
                sample_coll_heights(
                    coll,
                    &mut height_grid,
                    &grid,
                    gw,
                    gh,
                    (cx - cx0) * 40,
                    (cy - cy0) * 40,
                );
            }
            if let Some(bch) = gr.get(1) {
                let is_rail_hybrid = gr.get(4).is_some_and(|s| s.len() > 1000)
                    && (chunk_non_void < 200 || is_rail_matrix);
                if bch.len() >= 12_000 && (chunk_non_void == 0 || is_rail_hybrid) {
                    empty_sub0_chunks.push((cx, cy, gr_id));
                }
                bch_chunks.push(((cx - cx0) * 40, (cy - cy0) * 40, gr_id));
            }
            if let Some(sub3) = gr.get(3) {
                parse_gr_bm_placements(sub3, &mut bm_placements);
            }
            // Gen 6 dual-layer overhang chunks (`gr.len() >= 8`, e.g., Route 8 cliff overhang):
            // pair extra tile-grid subfiles (`gr[6..]`) with their matching extra `coll` meshes.
            if gr.len() >= 8 {
                let extra_tiles: Vec<&[u8]> = gr[6..]
                    .iter()
                    .copied()
                    .filter(|s| {
                        if s.starts_with(b"coll") || s.len() < 6404 {
                            return false;
                        }
                        let etw = u16::from_le_bytes([s[0], s[1]]) as usize;
                        let eth = u16::from_le_bytes([s[2], s[3]]) as usize;
                        etw > 0 && eth > 0 && etw <= 40 && eth <= 40 && s.len() >= 4 + etw * eth * 4
                    })
                    .collect();
                let extra_colls: Vec<&[u8]> = gr[6..]
                    .iter()
                    .copied()
                    .filter(|s| s.starts_with(b"coll"))
                    .collect();
                for (ltiles, lcoll) in extra_tiles.into_iter().zip(extra_colls.into_iter()) {
                    let ltw = u16::from_le_bytes([ltiles[0], ltiles[1]]) as usize;
                    let lth = u16::from_le_bytes([ltiles[2], ltiles[3]]) as usize;
                    let cx_off = (cx - cx0) * 40;
                    let cy_off = (cy - cy0) * 40;
                    let mut lgrid = vec![0u8; 1600];
                    for ly in 0..lth {
                        for lx in 0..ltw {
                            let off = 4 + (ly * ltw + lx) * 4;
                            let b = &ltiles[off..off + 4];
                            if is_xy_climb_tile(b[0], b[3]) {
                                raw_climb_tiles.insert((cy_off + ly) * gw + (cx_off + lx));
                            }
                            let mut tid = classify_xy_tile(b[0], b[1], b[2], b[3]);
                            if cur_is_indoor {
                                tid = match b[3] {
                                    0xD4 | 0xD5 | 0xD7 | 0xD8 | 0xD9 | 0xDA | 0xDC | 0xDD
                                    | 0xDE => 25,
                                    0xE7..=0xEF => 26,
                                    _ if tid == 23 => 1,
                                    _ => tid,
                                };
                            }
                            lgrid[ly * 40 + lx] = tid;
                        }
                    }
                    let mut ly_grid = vec![f32::NAN; 1600];
                    sample_coll_heights(lcoll, &mut ly_grid, &lgrid, 40, 40, 0, 0);
                    let mut sum_y = 0.0f32;
                    let mut cnt_y = 0usize;
                    for &v in &ly_grid {
                        if v.is_finite() {
                            sum_y += v;
                            cnt_y += 1;
                        }
                    }
                    let fallback_y = if cnt_y > 0 {
                        sum_y / cnt_y as f32
                    } else {
                        f32::NAN
                    };
                    for ly in 0..lth {
                        for lx in 0..ltw {
                            let idx_local = ly * 40 + lx;
                            let tid = lgrid[idx_local];
                            if tid == 0 {
                                continue;
                            }
                            let mut y = ly_grid[idx_local];
                            if !y.is_finite() {
                                for (dx, dy) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
                                    let nx = lx as isize + dx;
                                    let ny = ly as isize + dy;
                                    if (0..40).contains(&nx) && (0..40).contains(&ny) {
                                        let cand = ly_grid[(ny as usize) * 40 + nx as usize];
                                        if cand.is_finite() {
                                            y = cand;
                                            break;
                                        }
                                    }
                                }
                            }
                            if !y.is_finite() {
                                y = fallback_y;
                            }
                            if y.is_finite() {
                                let g_idx = (cy_off + ly) * gw + (cx_off + lx);
                                raw_upper_layers.entry(g_idx).or_default().push((tid, y));
                            }
                        }
                    }
                }
            }
        }
    }

    // For rail maps (e.g., Lumiose City MM[128..=131]) whose GR chunks extend beyond a single 40x40 slot,
    // also gather any margin chunks with empty sub[0] whose 3D BCH protrudes into this window.
    if is_rail_matrix {
        for cy in 0..real_mh {
            for cx in 0..real_mw {
                if (cx0..=cx1).contains(&cx) && (cy0..=cy1).contains(&cy) {
                    continue;
                }
                let pos = 8 + (cy * real_mw + cx) * 2;
                let Some(id_bytes) = mm0.get(pos..pos + 2) else {
                    continue;
                };
                let gr_id = u16::from_le_bytes([id_bytes[0], id_bytes[1]]);
                if gr_id == 0xFFFF {
                    continue;
                }
                if let Some(gr_raw) = entry_decoded(map_gr, &gr_idx, gr_id as usize) {
                    if let Some(gr) = unpack_mini(&gr_raw, *b"GR") {
                        if gr.get(1).is_some_and(|b| b.len() >= 12_000) {
                            empty_sub0_chunks.push((cx, cy, gr_id));
                        }
                    }
                }
            }
        }
    }

    let is_rail_bch_only = matches!(matrix_id, 128 | 129 | 131) || (sub0_non_void == 0 && !empty_sub0_chunks.is_empty());
    if is_rail_bch_only {
        // Rail-mode zones store `(rail_id, front, side)` in ZO entities instead of grid `(x, y)` tiles.
        warps.clear();
        trainers.clear();
        items.clear();
        npcs.clear();
    }

    // Border & outdoor forest/cliff dilation pass BEFORE BCH rasterization so town walls,
    // rose hedges, and wrought-iron fences around walkable ground already occupy Wall (`2`) slots.
    if sub0_non_void > 0 {
        let rings = if cur_is_indoor { 1 } else { 5 };
        for _ in 0..rings {
            let snap_grid = grid.clone();
            for y in 0..gh {
                for x in 0..gw {
                    if snap_grid[y * gw + x] != 0 {
                        continue;
                    }
                    let has_neighbor = (x > 0 && snap_grid[y * gw + x - 1] != 0)
                        || (x + 1 < gw && snap_grid[y * gw + x + 1] != 0)
                        || (y > 0 && snap_grid[(y - 1) * gw + x] != 0)
                        || (y + 1 < gh && snap_grid[(y + 1) * gw + x] != 0);
                    if has_neighbor {
                        grid[y * gw + x] = 2;
                    }
                }
            }
        }
    }

    for (chunk_cx, chunk_cy, gr_id) in empty_sub0_chunks {
        let Some(gr_raw) = entry_decoded(map_gr, &gr_idx, gr_id as usize) else {
            continue;
        };
        let Some(gr) = unpack_mini(&gr_raw, *b"GR") else {
            continue;
        };
        if let Some(bch) = gr.get(1) {
            populate_rail_grid_from_bch(
                bch,
                chunk_cx,
                chunk_cy,
                base_tile_x,
                base_tile_y,
                &mut grid,
                &mut height_grid,
                gw,
                gh,
                cur_is_indoor || !is_rail_matrix,
            );
        }
    }

    for (chunk_ox, chunk_oy, gr_id) in bch_chunks {
        let Some(gr_raw) = entry_decoded(map_gr, &gr_idx, gr_id as usize) else {
            continue;
        };
        let Some(gr) = unpack_mini(&gr_raw, *b"GR") else {
            continue;
        };
        if let Some(bch) = gr.get(1) {
            rasterize_bch_materials(
                bch,
                &mut grid,
                gw,
                gh,
                chunk_ox,
                chunk_oy,
                cur_is_indoor,
            );
        }
    }

    // Outdoor Café Table (BTB = 21, 18, 21) detection before Lamp Post / Fountain / dilation pass
    if !cur_is_indoor {
        for y in 0..gh {
            for x in 1..gw.saturating_sub(1) {
                let idx = y * gw + x;
                if grid[idx] == 18 && grid[idx - 1] == 21 && grid[idx + 1] == 21 {
                    let under = if y + 1 < gh && matches!(grid[(y + 1) * gw + x], 1 | 23 | 27 | 31 | 32) {
                        grid[(y + 1) * gw + x]
                    } else {
                        1
                    };
                    grid[idx - 1] = under;
                    grid[idx] = under;
                    grid[idx + 1] = under;
                    npcs.push(MapPoint::simple(
                        (base_tile_x + x) as u16,
                        (base_tile_y + y) as u16,
                        0,
                        3,
                        "CafeTable",
                    ));
                }
            }
        }
    }

    // Outdoor Lamp Post & Plaza Fountain detection (before 5-ring tree dilation)
    if !cur_is_indoor {
        let raw_grid = grid.clone();
        let is_walkable_plaza = |v: u8| matches!(v, 1 | 20 | 23 | 21 | 24 | 27 | 31 | 32);
        let is_walkable_cardinal = |v: u8| matches!(v, 1 | 20 | 23 | 27 | 31 | 32);
        let is_blocked_tile = |v: u8| matches!(v, 0 | 2 | 28 | 29 | 30);
        let mut visited = vec![false; gw * gh];
        let mut queue = Vec::new();
        let mut comp = Vec::new();
        let mut border_seen = Vec::new();

        for sy in 1..gh.saturating_sub(1) {
            for sx in 1..gw.saturating_sub(1) {
                let start = sy * gw + sx;
                if visited[start] || !is_blocked_tile(raw_grid[start]) {
                    continue;
                }
                let n = raw_grid[(sy - 1) * gw + sx];
                let s = raw_grid[(sy + 1) * gw + sx];
                let w = raw_grid[sy * gw + sx - 1];
                let e = raw_grid[sy * gw + sx + 1];
                if is_walkable_cardinal(n)
                    && is_walkable_cardinal(s)
                    && is_walkable_cardinal(w)
                    && is_walkable_cardinal(e)
                {
                    visited[start] = true;
                    grid[start] = 24; // Isolated 1x1 town lamp post
                    continue;
                }

                // BFS blocked island for Plaza Fountain detection
                queue.clear();
                comp.clear();
                border_seen.clear();
                queue.push((sx, sy));
                visited[start] = true;
                let mut touches_edge = false;
                let mut surrounded = true;
                let mut mosaic_borders = 0usize;
                let mut min_cx = sx;
                let mut max_cx = sx;
                let mut min_cy = sy;
                let mut max_cy = sy;

                let mut head = 0usize;
                while head < queue.len() {
                    let (cx, cy) = queue[head];
                    head += 1;
                    comp.push((cx, cy));
                    min_cx = min_cx.min(cx);
                    max_cx = max_cx.max(cx);
                    min_cy = min_cy.min(cy);
                    max_cy = max_cy.max(cy);
                    if cx == 0 || cy == 0 || cx + 1 >= gw || cy + 1 >= gh {
                        touches_edge = true;
                        continue;
                    }
                    for (nx, ny) in [(cx - 1, cy), (cx + 1, cy), (cx, cy - 1), (cx, cy + 1)] {
                        let nidx = ny * gw + nx;
                        let nv = raw_grid[nidx];
                        if is_blocked_tile(nv) {
                            if !visited[nidx] {
                                visited[nidx] = true;
                                queue.push((nx, ny));
                            }
                        } else if !is_walkable_plaza(nv) {
                            surrounded = false;
                        }
                    }
                    for dy in -1..=1isize {
                        for dx in -1..=1isize {
                            let nidx = ((cy as isize + dy) as usize) * gw + ((cx as isize + dx) as usize);
                            if raw_grid[nidx] == 23 && !border_seen.contains(&nidx) {
                                border_seen.push(nidx);
                                mosaic_borders += 1;
                            }
                        }
                    }
                }

                if !touches_edge
                    && surrounded
                    && (9..=36).contains(&comp.len())
                    && mosaic_borders >= 2
                {
                    for &(fx, fy) in &comp {
                        grid[fy * gw + fx] = 23;
                    }
                    let span = ((max_cx - min_cx + 1).max(max_cy - min_cy + 1)) as u16;
                    let center_x = (base_tile_x + (min_cx + max_cx) / 2) as u16;
                    let center_y = (base_tile_y + (min_cy + max_cy) / 2) as u16;
                    npcs.push(MapPoint::simple(
                        center_x,
                        center_y,
                        span,
                        0,
                        "Fountain",
                    ));
                }
            }
        }

        // Trim the square 10x10 alpha-masked fountain plaza decal corners so the plaza matches the round radial basin
        let fountain_centers: Vec<(f32, f32)> = npcs
            .iter()
            .filter(|n| n.kind == "Fountain")
            .map(|n| (n.fx, n.fy))
            .collect();
        if !fountain_centers.is_empty() {
            let snap_mosaic = grid.clone();
            for gy in 0..gh {
                for gx in 0..gw {
                    if snap_mosaic[gy * gw + gx] != 23 {
                        continue;
                    }
                    let wx = base_tile_x as f32 + gx as f32;
                    let wy = base_tile_y as f32 + gy as f32;
                    let min_d2 = fountain_centers
                        .iter()
                        .map(|&(fx, fy)| (wx - fx) * (wx - fx) + (wy - fy) * (wy - fy))
                        .fold(f32::MAX, f32::min);
                    if min_d2 > 4.65 * 4.65 && min_d2 <= 7.5 * 7.5 {
                        let mut c_brick = 0u8;
                        let mut c_grass = 0u8;
                        let mut c_dirt = 0u8;
                        for (nx, ny) in [
                            (gx.wrapping_sub(1), gy),
                            (gx + 1, gy),
                            (gx, gy.wrapping_sub(1)),
                            (gx, gy + 1),
                        ] {
                            if nx < gw && ny < gh {
                                match snap_mosaic[ny * gw + nx] {
                                    31 => c_brick += 1,
                                    27 => c_grass += 1,
                                    32 => c_dirt += 1,
                                    _ => {}
                                }
                            }
                        }
                        if c_grass > 0 || c_brick > 0 || c_dirt > 0 {
                            grid[gy * gw + gx] = if c_brick >= c_grass && c_brick >= c_dirt {
                                31
                            } else if c_dirt > c_grass {
                                32
                            } else {
                                27
                            };
                        }
                    }
                }
            }
        }
    }

    let bm_meta = bm_garc.map(bm_meta_table);

    // Measure real footprints for outdoor enterable buildings & detect non-enterable town buildings
    if !cur_is_indoor {
        let is_walkable_street = |v: u8| matches!(v, 1 | 20 | 23 | 21 | 24 | 27 | 31 | 32);
        let is_wall_tile = |v: u8| matches!(v, 2 | 28 | 29 | 30);
        let mut covered = vec![false; gw * gh];
        let mut bldg_meta: Vec<Option<(f32, f32, f32, f32, f32)>> = vec![None; warps.len()];

        for (i, w) in warps.iter().enumerate() {
            if !is_outdoor_building_warp(w.kind) {
                continue;
            }
            let (min_w, mut def_w, mut max_half, mut def_h) = outdoor_building_size_spec(w.kind);
            let mut cx = w.x;
            let mut best_score = f32::MAX;
            for &bm in &bm_placements {
                let meta = bm_meta
                    .as_deref()
                    .and_then(|t| t.get(bm.model_id as usize))
                    .and_then(|o| o.as_ref());
                if let Some(m) = meta {
                    if m.outdoor_kind.is_some() && !m.is_building {
                        continue;
                    }
                }
                let dy = w.y - bm.tz;
                let dx = (bm.tx - w.x).abs();
                if (0.8..=4.0).contains(&dy) && dx <= 2.2 {
                    let bldg_bonus = if meta.is_some_and(|m| m.is_building) { 0.0 } else { 1.0 };
                    let score = bldg_bonus * 4.0 + dx;
                    if score < best_score {
                        best_score = score;
                        cx = bm.tx;
                        if let Some(m) = meta.filter(|m| m.is_building) {
                            let (bw_bch, bh_bch) = rotated_footprint(
                                m.width_tiles,
                                m.depth_tiles,
                                bm.scale_x,
                                bm.scale_z,
                                bm.rot_y_deg,
                            );
                            if bw_bch >= 2.5 {
                                def_w = bw_bch.clamp(min_w, 12.0);
                                def_h = bh_bch.clamp(3.2, 10.0);
                                max_half = max_half.max(def_w * 0.55);
                            }
                        }
                    }
                }
            }
            bldg_meta[i] = Some((cx, min_w, def_w, max_half, def_h));
        }

        for i in 0..warps.len() {
            let Some((cx, min_w, def_w, max_half, def_h)) = bldg_meta[i] else {
                continue;
            };
            let wy = warps[i].y;
            let mut bound_l = cx - max_half;
            let mut bound_r = cx + max_half;
            for j in 0..warps.len() {
                if i == j {
                    continue;
                }
                let Some((cx_j, _, _, max_half_j, _)) = bldg_meta[j] else {
                    continue;
                };
                if (warps[j].y - wy).abs() > 2.5 {
                    continue;
                }
                let mid = cx + (cx_j - cx) * (max_half / (max_half + max_half_j));
                if cx_j < cx {
                    bound_l = bound_l.max(mid);
                } else if cx_j > cx {
                    bound_r = bound_r.min(mid);
                }
            }
            if bound_r < bound_l {
                bound_l = cx - 2.0;
                bound_r = cx + 2.0;
            }

            let mut y_wall = wy.floor() as isize - base_tile_y as isize - 1;
            let cx_local = cx - base_tile_x as f32;
            let min_tx = (bound_l.floor() as isize - base_tile_x as isize).max(0);
            let max_tx = ((bound_r.ceil() as isize - 1) - base_tile_x as isize).min(gw as isize - 1);
            let start_tx = (cx_local.floor() as isize).clamp(0, gw as isize - 1);

            // Detect recessed doorways (e.g. Santalune Gym) whose door sits 1 tile inside the front facade row
            let y_door_front = y_wall + 2;
            if y_door_front >= 0
                && y_door_front + 1 < gh as isize
                && start_tx > 0
                && start_tx + 1 < gw as isize
                && is_walkable_street(grid[(y_door_front as usize) * gw + (start_tx as usize)])
                && is_wall_tile(grid[(y_door_front as usize) * gw + ((start_tx - 1) as usize)])
                && is_wall_tile(grid[(y_door_front as usize) * gw + ((start_tx + 1) as usize)])
                && is_walkable_street(grid[((y_door_front + 1) as usize) * gw + (start_tx as usize)])
            {
                y_wall += 1;
                warps[i].y += 1.0;
            }

            let is_col_valid = |tx: isize| -> bool {
                if tx < 0 || tx >= gw as isize || y_wall < 1 || y_wall >= gh as isize {
                    return false;
                }
                let v0 = grid[(y_wall as usize) * gw + (tx as usize)];
                let v1 = grid[((y_wall - 1) as usize) * gw + (tx as usize)];
                if !matches!(v0, 0 | 2 | 19 | 28 | 29 | 30) || !matches!(v1, 0 | 2 | 19 | 28 | 29 | 30) {
                    return false;
                }
                for yf in (y_wall + 1)..=(y_wall + 3) {
                    if yf >= 0
                        && yf < gh as isize
                        && is_walkable_street(grid[(yf as usize) * gw + (tx as usize)])
                    {
                        return true;
                    }
                }
                false
            };

            let (mut left_w, mut right_w) = if is_col_valid(start_tx) && min_tx <= max_tx {
                let mut lx = start_tx;
                while lx > min_tx && is_col_valid(lx - 1) {
                    lx -= 1;
                }
                let mut rx = start_tx;
                while rx < max_tx && is_col_valid(rx + 1) {
                    rx += 1;
                }
                (
                    (base_tile_x as isize + lx) as f32,
                    (base_tile_x as isize + rx + 1) as f32,
                )
            } else {
                (cx - def_w * 0.5, cx + def_w * 0.5)
            };

            left_w = left_w.clamp(bound_l, bound_r);
            right_w = right_w.clamp(bound_l, bound_r);
            if right_w - left_w < min_w {
                let center_mid = (left_w + right_w) * 0.5;
                left_w = (center_mid - min_w * 0.5).max(bound_l);
                right_w = (left_w + min_w).min(bound_r);
                left_w = (right_w - min_w).max(bound_l);
            }

            let bw = (right_w - left_w).max(3.8);
            let bh = (def_h * (bw / def_w).clamp(0.88, 1.15)).clamp(4.4, 6.4);
            warps[i].bldg_cx = (left_w + right_w) * 0.5 - 0.5;
            warps[i].bldg_w = bw;
            warps[i].bldg_h = bh;

            let gx0 = (left_w.floor() as isize - base_tile_x as isize).clamp(0, gw as isize);
            let gx1 = (right_w.ceil() as isize - base_tile_x as isize).clamp(0, gw as isize);
            let gy0 = (y_wall - 3).clamp(0, gh as isize);
            let gy1 = (y_wall + 1).clamp(0, gh as isize - 1);
            for gy in gy0..=gy1 {
                for gx in gx0..gx1 {
                    let idx = (gy as usize) * gw + (gx as usize);
                    covered[idx] = true;
                    if matches!(grid[idx], 0 | 2 | 28 | 29 | 30) {
                        grid[idx] = 19;
                    }
                }
            }
            if warps[i].kind.starts_with("Gym") && y_wall + 1 >= 0 && y_wall + 2 < gh as isize {
                // Convert isolated 1x1 pillar tiles directly in front of Gyms into GymStatue markers
                let sy = (y_wall + 1) as usize;
                let scan_x0 = (gx0 - 1).max(1) as usize;
                let scan_x1 = (gx1 + 1).min(gw as isize - 2) as usize;
                for sx in scan_x0..=scan_x1 {
                    let idx = sy * gw + sx;
                    if is_wall_tile(grid[idx]) {
                        let lw = grid[idx - 1];
                        let rw = grid[idx + 1];
                        let sw = grid[(sy + 1) * gw + sx];
                        if !(is_wall_tile(lw) && is_wall_tile(rw))
                            && (is_walkable_street(sw) || is_walkable_street(lw) || is_walkable_street(rw))
                        {
                            covered[idx] = true;
                            grid[idx] = 19;
                            npcs.push(MapPoint::simple(
                                (base_tile_x + sx) as u16,
                                (base_tile_y + sy) as u16,
                                0,
                                0,
                                "GymStatue",
                            ));
                        }
                    }
                }
            }
        }

        if is_town_zone_name(&name) && gh > 5 {
            let cafe_tables: Vec<(isize, isize)> = npcs
                .iter()
                .filter(|n| n.kind == "CafeTable")
                .map(|n| (n.x as isize, n.y as isize))
                .collect();

            for y in 4..gh.saturating_sub(1) {
                let mut x = 0usize;
                while x < gw {
                    let is_run_col = |cx_loc: usize| -> bool {
                        let idx = y * gw + cx_loc;
                        grid[idx] == 2
                            && !covered[idx]
                            && is_walkable_street(grid[(y + 1) * gw + cx_loc])
                            && matches!(grid[(y - 1) * gw + cx_loc], 0 | 2)
                            && !covered[(y - 1) * gw + cx_loc]
                            && matches!(grid[(y - 2) * gw + cx_loc], 0 | 2)
                            && matches!(grid[(y - 3) * gw + cx_loc], 0 | 2)
                    };
                    if !is_run_col(x) {
                        x += 1;
                        continue;
                    }
                    let x0 = x;
                    while x + 1 < gw && is_run_col(x + 1) {
                        x += 1;
                    }
                    let x1 = x;
                    x += 1;

                    let len = x1 - x0 + 1;
                    if len < 5 {
                        continue;
                    }

                    let mut top_street_cols = 0usize;
                    for cx_loc in x0..=x1 {
                        let has_top = (y >= 5 && is_walkable_street(grid[(y - 5) * gw + cx_loc]))
                            || (y >= 6 && is_walkable_street(grid[(y - 6) * gw + cx_loc]));
                        if has_top {
                            top_street_cols += 1;
                        }
                    }
                    let top_bounded = top_street_cols * 2 >= len;
                    let attached = (x0 > 0 && covered[y * gw + x0 - 1])
                        || (x1 + 1 < gw && covered[y * gw + x1 + 1]);
                    let mut touches_barrier = false;
                    'barrier_scan: for by in y.saturating_sub(1)..=(y + 1).min(gh - 1) {
                        for bx in x0.saturating_sub(1)..=(x1 + 1).min(gw - 1) {
                            if matches!(grid[by * gw + bx], 28 | 29 | 30) {
                                touches_barrier = true;
                                break 'barrier_scan;
                            }
                        }
                    }
                    let wy_world = base_tile_y as isize + y as isize;
                    if !top_bounded && !(attached && !touches_barrier) {
                        continue;
                    }

                    let sub_count = if len >= 12 { (len + 3) / 6 } else { 1 };
                    for s in 0..sub_count {
                        let sx0 = x0 + (s * len) / sub_count;
                        let sx1 = x0 + ((s + 1) * len) / sub_count - 1;
                        let sub_len = sx1.saturating_sub(sx0) + 1;
                        if sub_len < 3 {
                            continue;
                        }
                        let swx0 = base_tile_x as isize + sx0 as isize;
                        let swx1 = base_tile_x as isize + sx1 as isize;
                        let near_cafe = cafe_tables.iter().any(|&(cx_t, cy_t)| {
                            cx_t >= swx0 - 5
                                && cx_t <= swx1 + 5
                                && cy_t >= wy_world - 4
                                && cy_t <= wy_world + 4
                        });
                        let model = bg_building_model_for_zone(&name, near_cafe);
                        for gy in y.saturating_sub(4)..=y {
                            for gx in sx0..=sx1 {
                                let idx = gy * gw + gx;
                                covered[idx] = true;
                                if matches!(grid[idx], 0 | 2 | 28 | 29 | 30) {
                                    grid[idx] = 19;
                                }
                            }
                        }
                        npcs.push(MapPoint::simple(
                            swx0 as u16,
                            wy_world as u16,
                            sub_len as u16,
                            model,
                            "BgBldg",
                        ));
                    }
                }
            }
        }

        // Enrich outdoor props from GR sub[3] BM placements & a/0/2/4 BCH footprints
        if let Some(meta_tbl) = bm_meta.as_deref() {
            for &bm in &bm_placements {
                let Some(Some(meta)) = meta_tbl.get(bm.model_id as usize) else {
                    continue;
                };
                let Some(okind) = meta.outdoor_kind else {
                    continue;
                };
                let tx = bm.tx.floor() as isize;
                let ty = bm.tz.floor() as isize;
                if tx < base_tile_x as isize
                    || tx >= (base_tile_x + gw) as isize
                    || ty < base_tile_y as isize
                    || ty >= (base_tile_y + gh) as isize
                {
                    continue;
                }
                let gx = (tx - base_tile_x as isize) as usize;
                let gy = (ty - base_tile_y as isize) as usize;
                if okind == "LampPost" {
                    let idx = gy * gw + gx;
                    if matches!(grid[idx], 0 | 2 | 28 | 29 | 30) && grid[idx] != 24 {
                        grid[idx] = 24;
                    }
                    continue;
                }
                if !matches!(
                    okind,
                    "Fountain" | "Billboard" | "Sign" | "Bench" | "CafeTable" | "GymStatue"
                ) {
                    continue;
                }
                let (fw, fh) = rotated_footprint(
                    meta.width_tiles,
                    meta.depth_tiles,
                    bm.scale_x,
                    bm.scale_z,
                    bm.rot_y_deg,
                );
                let mut existing_idx: Option<usize> = None;
                let mut best_d2 = 2.2f32 * 2.2f32;
                for (ni, pt) in npcs.iter().enumerate() {
                    if pt.kind == okind {
                        let dx = pt.fx - bm.tx;
                        let dy = pt.fy - bm.tz;
                        let d2 = dx * dx + dy * dy;
                        if d2 <= best_d2 {
                            best_d2 = d2;
                            existing_idx = Some(ni);
                        }
                    }
                }
                if let Some(ni) = existing_idx {
                    let pt = &mut npcs[ni];
                    pt.fx = bm.tx;
                    pt.fy = bm.tz;
                    pt.rot = bm.rot_y_deg;
                    pt.w = fw;
                    pt.h = fh;
                } else {
                    npcs.push(MapPoint {
                        x: bm.tx.round().clamp(0.0, 65535.0) as u16,
                        y: bm.tz.round().clamp(0.0, 65535.0) as u16,
                        script: fw.round().clamp(1.0, 12.0) as u16,
                        model: bm.model_id as u16,
                        kind: okind,
                        fx: bm.tx,
                        fy: bm.tz,
                        rot: bm.rot_y_deg,
                        w: fw,
                        h: fh,
                        id: None,
                        item_id: None,
                        label: None,
                        event_flag: None,
                    });
                }
            }
        }
    } else {
        let floor_tid = if name.contains("Pokémon Center") {
            33u8
        } else if name.contains("Boutique") || name.contains("Coiffure") || name.contains("Salon") {
            36u8
        } else if name.contains("Lab")
            || name.contains("Power Plant")
            || name.contains("Factory")
            || name.contains("Lysandre")
        {
            42u8
        } else if name.contains("Gym") {
            48u8
        } else if name.contains("House")
            || name.contains("Home")
            || name.contains("Villa")
            || name.contains("School")
            || name.contains("Hotel")
            || name.contains("Café")
            || name.contains("Cafe")
            || name.contains("Restaurant")
        {
            35u8
        } else {
            41u8
        };

        // 1. Place explicit interior BM furniture first & clear raw tile 25/26 cells under each footprint
        if name.contains("Boutique") {
            for point in &mut npcs {
                if matches!(point.kind, "Sign" | "Billboard") && point.script == 10708 {
                    point.kind = "Furn:Display";
                }
            }
        }
        // Outdoor route Sign / Billboard records do not apply inside interiors (e.g. Trainer's School blackboard)
        npcs.retain(|p| !matches!(p.kind, "Sign" | "Billboard"));
        for &bm in &bm_placements {
            let meta = bm_meta
                .as_deref()
                .and_then(|t| t.get(bm.model_id as usize))
                .and_then(|o| o.as_ref());
            let Some(fkind) = classify_indoor_bm_model(bm.model_id)
                .or_else(|| meta.and_then(|m| m.indoor_kind))
            else {
                continue;
            };
            let tx = bm.tx.floor() as isize;
            let ty = bm.tz.floor() as isize;
            if tx >= base_tile_x as isize
                && tx < (base_tile_x + gw) as isize
                && ty >= base_tile_y as isize
                && ty < (base_tile_y + gh) as isize
            {
                let rx = bm.tx.round().max(0.0) as u16;
                let ry = bm.tz.round().max(0.0) as u16;
                let (fw, fh) = meta
                    .map(|m| {
                        rotated_footprint(
                            m.width_tiles,
                            m.depth_tiles,
                            bm.scale_x,
                            bm.scale_z,
                            bm.rot_y_deg,
                        )
                    })
                    .unwrap_or((0.0, 0.0));
                let (rad_x, rad_y) = if fkind == "Furn:PC" {
                    (0isize, 0isize)
                } else {
                    (
                        ((fw * 0.5).ceil() as isize).clamp(1, 3),
                        ((fh * 0.5).ceil() as isize).clamp(1, 3),
                    )
                };
                let gx0 = (tx - base_tile_x as isize - rad_x).max(0) as usize;
                let gx1 = (tx - base_tile_x as isize + rad_x).min(gw as isize - 1) as usize;
                let gy0 = (ty - base_tile_y as isize - rad_y).max(0) as usize;
                let gy1 = (ty - base_tile_y as isize + rad_y).min(gh as isize - 1) as usize;
                for gy in gy0..=gy1 {
                    for gx in gx0..=gx1 {
                        if matches!(grid[gy * gw + gx], 25 | 26) {
                            grid[gy * gw + gx] = floor_tid;
                        }
                    }
                }
                if fkind == "Furn:HealCounter" {
                    let med_x = (tx - base_tile_x as isize).clamp(0, gw as isize - 1) as usize;
                    let med_y = (ty - base_tile_y as isize + 4).clamp(0, gh as isize - 1) as usize;
                    if !grid.contains(&34) && matches!(grid[med_y * gw + med_x], 1 | 33 | 41) {
                        grid[med_y * gw + med_x] = 34;
                    }
                }
                npcs.push(MapPoint {
                    x: rx,
                    y: ry,
                    script: 0,
                    model: bm.model_id as u16,
                    kind: fkind,
                    fx: bm.tx,
                    fy: bm.tz,
                    rot: bm.rot_y_deg,
                    w: fw,
                    h: fh,
                    id: None,
                    item_id: None,
                    label: None,
                    event_flag: None,
                });
            }
        }

        // 2. Cluster connected tile-25 fixtures across all indoor zones (counters/tables/desks)
        // wall_mask bits: 1 = North, 2 = South, 4 = West, 8 = East
        let cluster_grid_tiles =
            |grid: &mut [u8], target_tid: u8, diag: bool| -> Vec<(usize, f32, f32, f32, f32, u8)> {
                let mut visited = vec![false; gw * gh];
                let mut clusters = Vec::new();
                let mut queue = Vec::new();
                for sy in 0..gh {
                    for sx in 0..gw {
                        let start = sy * gw + sx;
                        if visited[start] || grid[start] != target_tid {
                            continue;
                        }
                        visited[start] = true;
                        queue.clear();
                        queue.push((sx, sy));
                        let mut head = 0usize;
                        let (mut min_cx, mut max_cx, mut min_cy, mut max_cy) = (sx, sx, sy, sy);
                        let mut wall_mask = 0u8;
                        while head < queue.len() {
                            let (cx, cy) = queue[head];
                            head += 1;
                            min_cx = min_cx.min(cx);
                            max_cx = max_cx.max(cx);
                            min_cy = min_cy.min(cy);
                            max_cy = max_cy.max(cy);
                            let is_wall = |nx: usize, ny: usize| matches!(grid[ny * gw + nx], 0 | 2);
                            if cy > 0 && is_wall(cx, cy - 1) {
                                wall_mask |= 1;
                            }
                            if cy + 1 < gh && is_wall(cx, cy + 1) {
                                wall_mask |= 2;
                            }
                            if cx > 0 && is_wall(cx - 1, cy) {
                                wall_mask |= 4;
                            }
                            if cx + 1 < gw && is_wall(cx + 1, cy) {
                                wall_mask |= 8;
                            }
                            let nbrs = [
                                (cx.wrapping_sub(1), cy),
                                (cx + 1, cy),
                                (cx, cy.wrapping_sub(1)),
                                (cx, cy + 1),
                                (cx.wrapping_sub(1), cy.wrapping_sub(1)),
                                (cx + 1, cy.wrapping_sub(1)),
                                (cx.wrapping_sub(1), cy + 1),
                                (cx + 1, cy + 1),
                            ];
                            let n_count = if diag { 8 } else { 4 };
                            for &(nx, ny) in &nbrs[..n_count] {
                                if nx < gw && ny < gh {
                                    let nidx = ny * gw + nx;
                                    if !visited[nidx] && grid[nidx] == target_tid {
                                        visited[nidx] = true;
                                        queue.push((nx, ny));
                                    }
                                }
                            }
                        }
                        if queue.len() >= 2 {
                            for &(fx, fy) in &queue {
                                grid[fy * gw + fx] = floor_tid;
                            }
                            let cx_f = base_tile_x as f32 + (min_cx + max_cx) as f32 * 0.5;
                            let cy_f = base_tile_y as f32 + (min_cy + max_cy) as f32 * 0.5;
                            let cw = (max_cx - min_cx + 1) as f32;
                            let ch = (max_cy - min_cy + 1) as f32;
                            clusters.push((queue.len(), cx_f, cy_f, cw, ch, wall_mask));
                        }
                    }
                }
                clusters
            };

        let clusters_25 = cluster_grid_tiles(&mut grid, 25, name.contains("Pokémon Center"));
        if !clusters_25.is_empty() {
            let mut heal_idx: Option<usize> = None;
            let mut mart_idx: Option<usize> = None;
            if name.contains("Pokémon Center") {
                let (ref_x, ref_y) = warps
                    .first()
                    .map(|w| (w.x, w.y - 6.0))
                    .unwrap_or((
                        base_tile_x as f32 + (gw as f32) * 0.5,
                        base_tile_y as f32 + (gh as f32) * 0.5,
                    ));
                let mut best_d2 = f32::MAX;
                for (ci, &(cnt, cx_f, cy_f, _, _, _)) in clusters_25.iter().enumerate() {
                    if cnt >= 3 {
                        let d2 = (cx_f - ref_x).powi(2) + (cy_f - ref_y).powi(2);
                        if d2 < best_d2 {
                            best_d2 = d2;
                            heal_idx = Some(ci);
                        }
                    }
                }
                let mut best_mart = f32::NEG_INFINITY;
                for (ci, &(cnt, cx_f, cy_f, _, _, _)) in clusters_25.iter().enumerate() {
                    if Some(ci) != heal_idx && cnt >= 3 {
                        let score = cx_f - cy_f;
                        if score > best_mart {
                            best_mart = score;
                            mart_idx = Some(ci);
                        }
                    }
                }
            } else if name.contains("Boutique") {
                let mut north_y = f32::MAX;
                for (ci, &(_, _, cy_f, cw, _, _)) in clusters_25.iter().enumerate() {
                    if cw >= 2.5 && cy_f < north_y {
                        north_y = cy_f;
                        mart_idx = Some(ci);
                    }
                }
            }
            for (ci, (_cnt, cx_f, cy_f, cw, ch, wall_mask)) in
                clusters_25.into_iter().enumerate()
            {
                let has_north_wall = (wall_mask & 1) != 0;
                let kind = if name.contains("Pokémon Center") {
                    if Some(ci) == heal_idx {
                        let lx0 = ((cx_f - cw * 0.5).ceil() as isize - base_tile_x as isize)
                            .clamp(0, gw as isize - 1) as usize;
                        let lx1 = ((cx_f + cw * 0.5).floor() as isize - base_tile_x as isize)
                            .clamp(0, gw as isize - 1) as usize;
                        let ly0 = (((cy_f - ch * 0.5).ceil() as isize - 1) - base_tile_y as isize)
                            .clamp(0, gh as isize - 1) as usize;
                        let ly1 = ((cy_f + ch * 0.5).floor() as isize - base_tile_y as isize)
                            .clamp(0, gh as isize - 1) as usize;
                        for gy in ly0..=ly1 {
                            for gx in lx0..=lx1 {
                                if grid[gy * gw + gx] == 2 {
                                    grid[gy * gw + gx] = floor_tid;
                                }
                            }
                        }
                        let med_x = ((cx_f.round() as isize) - base_tile_x as isize)
                            .clamp(0, gw as isize - 1) as usize;
                        let med_y = (((cy_f + ch * 0.5 + 1.5).round() as isize) - base_tile_y as isize)
                            .clamp(0, gh as isize - 1) as usize;
                        if !grid.contains(&34) && matches!(grid[med_y * gw + med_x], 1 | 33 | 41) {
                            grid[med_y * gw + med_x] = 34;
                        }
                        "Furn:HealCounter"
                    } else if Some(ci) == mart_idx {
                        "Furn:MartCounter"
                    } else {
                        "Furn:Table"
                    }
                } else if name.contains("Boutique") {
                    if Some(ci) == mart_idx {
                        "Furn:MartCounter"
                    } else {
                        "Furn:Display"
                    }
                } else if name.contains("School") {
                    "Furn:Desk"
                } else if name.contains("Lab")
                    || name.contains("Lysandre")
                    || name.contains("Factory")
                {
                    "Furn:LabMachine"
                } else if name.contains("Café")
                    || name.contains("Cafe")
                    || name.contains("Restaurant")
                {
                    "Furn:CafeTable"
                } else if ch <= 1.1 && has_north_wall {
                    "Furn:Bookshelf"
                } else {
                    "Furn:Table"
                };
                let rot = if ch > cw + 0.1
                    && matches!(kind, "Furn:Table" | "Furn:Desk" | "Furn:CafeTable")
                {
                    90
                } else {
                    0
                };
                npcs.push(MapPoint {
                    x: cx_f.round().clamp(0.0, 65535.0) as u16,
                    y: cy_f.round().clamp(0.0, 65535.0) as u16,
                    script: 0,
                    model: 0,
                    kind,
                    fx: cx_f,
                    fy: cy_f,
                    rot,
                    w: cw,
                    h: ch,
                    id: None,
                    item_id: None,
                    label: None,
                    event_flag: None,
                });
            }
        }

        // 3. Cluster connected tile-26 seating cells across all indoor zones -> Benches / Sofas
        let seat_kind = if name.contains("Pokémon Center")
            || name.contains("Gym")
            || name.contains("Lab")
            || name.contains("Gate")
            || name.contains("Station")
        {
            "Furn:Bench"
        } else {
            "Furn:Sofa"
        };
        for (_cnt, cx_f, cy_f, cw, ch, wall_mask) in cluster_grid_tiles(&mut grid, 26, false) {
            let rot = if ch > cw + 0.1 {
                let w_wall = (wall_mask & 4) != 0;
                let e_wall = (wall_mask & 8) != 0;
                if w_wall && !e_wall {
                    90
                } else if e_wall && !w_wall {
                    270
                } else {
                    90
                }
            } else {
                0
            };
            npcs.push(MapPoint {
                x: cx_f.round().clamp(0.0, 65535.0) as u16,
                y: cy_f.round().clamp(0.0, 65535.0) as u16,
                script: 0,
                model: 0,
                kind: seat_kind,
                fx: cx_f,
                fy: cy_f,
                rot,
                w: cw,
                h: ch,
                id: None,
                item_id: None,
                label: None,
                event_flag: None,
            });
        }
        // Sort indoor fixtures north-to-south so foreground props (e.g. PC at y=23.5) draw over background desks (y=22.0)
        npcs.sort_by(|a, b| a.fy.partial_cmp(&b.fy).unwrap_or(std::cmp::Ordering::Equal));
    }

    // Tight crop around non-void tiles, player tile (if inside window), & warps inside window
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (gw, gh, 0usize, 0usize);
    for y in 0..gh {
        for x in 0..gw {
            if grid[y * gw + x] != 0 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if let Some((px, py)) = player_tile {
        if px.is_finite() && py.is_finite() {
            let lpx = px.floor() as isize - base_tile_x as isize;
            let lpy = py.floor() as isize - base_tile_y as isize;
            if lpx >= 0 && lpx < gw as isize && lpy >= 0 && lpy < gh as isize {
                min_x = min_x.min(lpx as usize);
                min_y = min_y.min(lpy as usize);
                max_x = max_x.max(lpx as usize);
                max_y = max_y.max(lpy as usize);
            }
        }
    }
    for w in &warps {
        let lwx = w.x.floor() as isize - base_tile_x as isize;
        let lwy = w.y.floor() as isize - base_tile_y as isize;
        if lwx >= 0 && lwx < gw as isize && lwy >= 0 && lwy < gh as isize {
            min_x = min_x.min(lwx as usize);
            min_y = min_y.min(lwy as usize);
            max_x = max_x.max(lwx as usize);
            max_y = max_y.max(lwy as usize);
        }
    }
    if min_x > max_x || min_y > max_y {
        min_x = 0;
        min_y = 0;
        max_x = gw.saturating_sub(1).min(39);
        max_y = gh.saturating_sub(1).min(39);
    } else {
        min_x = min_x.saturating_sub(2);
        min_y = min_y.saturating_sub(2);
        max_x = (max_x + 2).min(gw - 1);
        max_y = (max_y + 2).min(gh - 1);
    }

    let crop_w = max_x - min_x + 1;
    let crop_h = max_y - min_y + 1;
    let mut tiles_hex = String::with_capacity(crop_w * crop_h * 2);
    let mut tile_y = Vec::with_capacity(crop_w * crop_h);
    let mut upper_layers: HashMap<usize, Vec<(u8, f32)>> = HashMap::new();
    let mut climb_tiles: HashSet<usize> = HashSet::new();
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let src_idx = y * gw + x;
            let v = grid[src_idx];
            tiles_hex.push(HEX[(v >> 4) as usize] as char);
            tiles_hex.push(HEX[(v & 0x0F) as usize] as char);
            if let Some(entries) = raw_upper_layers.remove(&src_idx) {
                upper_layers.insert(tile_y.len(), entries);
            }
            if raw_climb_tiles.contains(&src_idx) {
                climb_tiles.insert(tile_y.len());
            }
            tile_y.push(height_grid[src_idx]);
        }
    }

    Some(ZoneMapSnapshot {
        zone_id,
        name,
        is_indoor: cur_is_indoor,
        map_matrix: matrix_id,
        origin_x: (base_tile_x + min_x) as u16,
        origin_y: (base_tile_y + min_y) as u16,
        width: crop_w as u16,
        height: crop_h as u16,
        tiles_hex,
        render_seq: 0,
        warps,
        trainers,
        items,
        npcs,
        tile_y,
        upper_layers,
        climb_tiles,
    })
}

/// Refreshes the cached overhead cartography map when active `zone_id` or player 40×40 chunk changes.
pub fn sync_zone_map(title: &zakuro_fs::Title, active_zone: i32, player_tile: Option<(f32, f32)>) {
    let req = REQUESTED_ZONE_ID.swap(-1, Ordering::AcqRel);
    let target = if req >= 0 { req } else { active_zone };
    if target < 0 {
        return;
    }
    let chunk_key = match player_tile {
        Some((px, py)) if px.is_finite() && py.is_finite() && px >= -20.0 && py >= -20.0 => {
            let cx = ((px.max(0.0) as i32) / 40).clamp(0, 255);
            let cy = ((py.max(0.0) as i32) / 40).clamp(0, 255);
            (cx << 8) | cy
        }
        _ => -1,
    };
    if req < 0
        && CACHED_ZONE_ID.load(Ordering::Acquire) == target
        && (chunk_key < 0 || CACHED_CHUNK_KEY.load(Ordering::Acquire) == chunk_key)
    {
        return;
    }
    let Some(encdata) = title.romfs_file_slice("a/0/1/2") else {
        return;
    };
    let Some(map_matrix) = title.romfs_file_slice("a/0/4/2") else {
        return;
    };
    let Some(map_gr) = title.romfs_file_slice("a/0/4/1") else {
        return;
    };
    let area_garc = title.romfs_file_slice("a/0/1/3");
    let bm_garc = title.romfs_file_slice("a/0/2/4");
    let zone_names = cached_zone_names();
    if let Some(mut snap) = extract_zone_map_from_garcs_full(
        target as u16,
        encdata,
        map_matrix,
        map_gr,
        bm_garc,
        &zone_names,
        player_tile,
    ) {
        let rendered = crate::pokexy_map_render::render_zone_map_orthographic(
            &snap,
            encdata,
            map_matrix,
            map_gr,
            area_garc,
            bm_garc,
        );
        if rendered.is_some() {
            let seq = RENDER_SEQ_COUNTER
                .fetch_add(1, Ordering::AcqRel)
                .wrapping_add(1)
                .max(1);
            snap.render_seq = seq;
        }
        let need_tables = FIELD_ITEM_TABLES
            .read()
            .map(|g| g.is_none())
            .unwrap_or(true);
        if need_tables {
            if let Some(cs_garc) = title.romfs_file_slice("a/0/3/1") {
                if let Some(parsed) = parse_field_item_tables_from_garc(cs_garc) {
                    *FIELD_ITEM_TABLES.write().unwrap_or_else(|e| e.into_inner()) = Some(parsed);
                }
            }
        }
        let mut item_names = cached_item_names();
        if item_names.is_empty() {
            if let Some(gt) = title
                .romfs_file_slice("a/0/7/4")
                .or_else(|| title.romfs_file_slice("a/0/7/2"))
            {
                if let Ok(idx) = GarcIndex::parse(gt) {
                    if let Some(raw) = entry_decoded(gt, &idx, TEXT_ITEMS) {
                        item_names = parse_text_file(&raw).unwrap_or_default();
                    }
                }
            }
        }
        {
            let guard = FIELD_ITEM_TABLES.read().unwrap_or_else(|e| e.into_inner());
            enrich_zone_items(&mut snap.items, guard.as_ref(), &item_names);
        }
        crate::pokexy_map_render::publish_live_map_image(rendered);
        let json = serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_owned());
        CACHED_ZONE_ID.store(target, Ordering::Release);
        CACHED_CHUNK_KEY.store(chunk_key, Ordering::Release);
        *LIVE_ZONE_MAP.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
        *LIVE_ZONE_MAP_JSON.write().unwrap_or_else(|e| e.into_inner()) = json;
    } else {
        CACHED_ZONE_ID.store(target, Ordering::Release);
        CACHED_CHUNK_KEY.store(chunk_key, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::garc::tests::build_test_garc;

    fn pack_mini(ident: [u8; 2], files: &[&[u8]]) -> Vec<u8> {
        let count = files.len();
        let data_start = 4 + (count + 1) * 4;
        let mut out = Vec::new();
        out.extend_from_slice(&ident);
        out.extend_from_slice(&(count as u16).to_le_bytes());
        let mut payload = Vec::new();
        let mut offsets = Vec::new();
        for f in files {
            offsets.push((data_start + payload.len()) as u32);
            payload.extend_from_slice(f);
            while payload.len() % 4 != 0 {
                payload.push(0);
            }
        }
        offsets.push((data_start + payload.len()) as u32);
        for off in offsets {
            out.extend_from_slice(&off.to_le_bytes());
        }
        out.extend_from_slice(&payload);
        out
    }

    #[test]
    fn extracts_tight_cropped_kalos_zone_map_with_entities_and_borders() {
        // Synthetic GR 40x40 map with tall grass + surf water around (5,5)..(7,7)
        let mut gr0 = Vec::with_capacity(4 + 40 * 40 * 4);
        gr0.extend_from_slice(&40u16.to_le_bytes());
        gr0.extend_from_slice(&40u16.to_le_bytes());
        for y in 0..40usize {
            for x in 0..40usize {
                if (5..=7).contains(&x) && y == 5 {
                    gr0.extend_from_slice(&[0x04, 0x20, 0x00, 0x20]); // Tall grass
                } else if (5..=7).contains(&x) && y == 6 {
                    gr0.extend_from_slice(&[0x20, 0x00, 0x00, 0x00]); // Walkable ground
                } else if (5..=7).contains(&x) && y == 7 {
                    gr0.extend_from_slice(&[0x06, 0x00, 0x1A, 0x3D]); // Surf water
                } else {
                    gr0.extend_from_slice(&[0x21, 0x00, 0x00, 0x01]); // Void/Blocked
                }
            }
        }
        let gr_mini = pack_mini(*b"GR", &[&gr0]);
        let map_gr = build_test_garc(&[&gr_mini]);

        let mut mm0 = vec![0u8; 10];
        mm0[4..6].copy_from_slice(&1u16.to_le_bytes());
        mm0[6..8].copy_from_slice(&1u16.to_le_bytes());
        mm0[8..10].copy_from_slice(&0u16.to_le_bytes()); // GR #0
        let mm_mini = pack_mini(*b"MM", &[&mm0]);
        let map_matrix = build_test_garc(&[&mm_mini]);

        // ZoneData #0 + #1 (Santalune Forest)
        let mut zd0 = [0u8; 0x38];
        zd0[4..6].copy_from_slice(&0u16.to_le_bytes()); // matrix 0
        // ZoneEntities: 1 furniture hidden item, 1 trainer NPC, 1 Route warp
        let mut ent = Vec::new();
        ent.extend_from_slice(&0u32.to_le_bytes());
        ent.extend_from_slice(&[1, 1, 1, 0]);
        ent.extend_from_slice(&0u32.to_le_bytes());
        // Furniture hidden item @ (6,6), script 8005
        let mut furn = [0u8; 0x14];
        furn[0..2].copy_from_slice(&8005u16.to_le_bytes());
        furn[8..10].copy_from_slice(&6u16.to_le_bytes());
        furn[10..12].copy_from_slice(&6u16.to_le_bytes());
        ent.extend_from_slice(&furn);
        // Trainer NPC @ (7,6), sight 4
        let mut npc = [0u8; 0x30];
        npc[0..2].copy_from_slice(&12u16.to_le_bytes());
        npc[0x0C..0x0E].copy_from_slice(&2u16.to_le_bytes()); // West
        npc[0x0E..0x10].copy_from_slice(&4u16.to_le_bytes());
        npc[0x28..0x2A].copy_from_slice(&7u16.to_le_bytes());
        npc[0x2A..0x2C].copy_from_slice(&6u16.to_le_bytes());
        ent.extend_from_slice(&npc);
        // Warp to Route 3 (zone 1) @ (5,6) -> 5*18=90, 6*18=108
        let mut warp = [0u8; 0x18];
        warp[0..2].copy_from_slice(&1u16.to_le_bytes());
        warp[8..10].copy_from_slice(&90i16.to_le_bytes());
        warp[0x0C..0x0E].copy_from_slice(&108i16.to_le_bytes());
        warp[0x0E..0x10].copy_from_slice(&1i16.to_le_bytes());
        warp[0x10..0x12].copy_from_slice(&2i16.to_le_bytes());
        ent.extend_from_slice(&warp);

        let zo = pack_mini(*b"ZO", &[&zd0, &ent]);
        let zonedata = vec![0u8; 0x38 * 2];
        let encdata = build_test_garc(&[&zonedata, &zo]);

        let names = vec!["Santalune City".to_owned(), "Route 3".to_owned()];
        let snap = extract_zone_map_from_garcs(0, &encdata, &map_matrix, &map_gr, &names)
            .expect("extract map");
        assert_eq!(snap.name, "Santalune City");
        assert_eq!(snap.warps.len(), 1);
        assert_eq!(snap.warps[0].kind, "Route");
        assert_eq!(snap.warps[0].dest_name, "Route 3");
        assert_eq!(snap.trainers.len(), 1);
        assert_eq!(snap.trainers[0].sight, 4);
        assert_eq!(snap.items.len(), 1);
        assert_eq!(snap.items[0].kind, "Hidden");

        // Verify crop bounds & tile decoding at (6,5)=Tall Grass(3), (6,6)=Ground(1), (6,7)=Water(8)
        let gx = (6 - snap.origin_x) as usize;
        let gy_grass = (5 - snap.origin_y) as usize;
        let gy_walk = (6 - snap.origin_y) as usize;
        let gy_water = (7 - snap.origin_y) as usize;
        let tile_at = |x: usize, y: usize| -> u8 {
            let i = (y * snap.width as usize + x) * 2;
            u8::from_str_radix(&snap.tiles_hex[i..i + 2], 16).unwrap()
        };
        assert_eq!(tile_at(gx, gy_grass), 3);
        assert_eq!(tile_at(gx, gy_walk), 1);
        assert_eq!(tile_at(gx, gy_water), 8);
        // Adjacent border cell at (6,4) upgraded from void 0 -> wall 2
        assert_eq!(tile_at(gx, gy_grass - 1), 2);
    }

    #[test]
    fn extracts_windowed_map_from_large_overworld_matrix_with_true_stride() {
        // Large 20x20 Kalos-scale MapMatrix (real_mw = 20 > 16) with active chunk at (11, 12)
        // covering tile (461, 484) = chunk local (21, 4)
        let mut gr0 = Vec::with_capacity(4 + 40 * 40 * 4);
        gr0.extend_from_slice(&40u16.to_le_bytes());
        gr0.extend_from_slice(&40u16.to_le_bytes());
        for y in 0..40usize {
            for x in 0..40usize {
                if (19..=23).contains(&x) && (2..=6).contains(&y) {
                    gr0.extend_from_slice(&[0x20, 0x00, 0x00, 0x00]); // Walkable ground
                } else {
                    gr0.extend_from_slice(&[0x21, 0x00, 0x00, 0x01]); // Void
                }
            }
        }
        let gr_mini = pack_mini(*b"GR", &[&gr0]);
        let map_gr = build_test_garc(&[&gr_mini]);

        let mw = 20usize;
        let mh = 20usize;
        let mut mm0 = vec![0xFFu8; 8 + mw * mh * 2];
        mm0[4..6].copy_from_slice(&(mw as u16).to_le_bytes());
        mm0[6..8].copy_from_slice(&(mh as u16).to_le_bytes());
        let target_pos = 8 + (12 * mw + 11) * 2;
        mm0[target_pos..target_pos + 2].copy_from_slice(&0u16.to_le_bytes());
        let mm_mini = pack_mini(*b"MM", &[&mm0]);
        let map_matrix = build_test_garc(&[&mm_mini]);

        let mut zd0 = [0u8; 0x38];
        zd0[4..6].copy_from_slice(&0u16.to_le_bytes());
        let ent = vec![0u8; 12];
        let zo = pack_mini(*b"ZO", &[&zd0, &ent]);
        let zonedata = vec![0u8; 0x38 * 2];
        let encdata = build_test_garc(&[&zonedata, &zo]);

        let names = vec!["Lumiose City".to_owned()];
        let snap = extract_zone_map_from_garcs_centered(
            0,
            &encdata,
            &map_matrix,
            &map_gr,
            &names,
            Some((461.0, 484.0)),
        )
        .expect("extract large matrix map");

        assert!(snap.origin_x <= 461 && 461 < snap.origin_x + snap.width);
        assert!(snap.origin_y <= 484 && 484 < snap.origin_y + snap.height);
        let lx = (461 - snap.origin_x) as usize;
        let ly = (484 - snap.origin_y) as usize;
        let idx = (ly * snap.width as usize + lx) * 2;
        let tile = u8::from_str_radix(&snap.tiles_hex[idx..idx + 2], 16).unwrap();
        assert_eq!(tile, 1);
    }

    #[test]
    fn indexes_real_xy_encdata_zo_at_zone_id_and_zonedata_at_last_entry() {
        let mut gr0 = Vec::with_capacity(4 + 40 * 40 * 4);
        gr0.extend_from_slice(&40u16.to_le_bytes());
        gr0.extend_from_slice(&40u16.to_le_bytes());
        for y in 0..40usize {
            for x in 0..40usize {
                if (10..=12).contains(&x) && (10..=12).contains(&y) {
                    gr0.extend_from_slice(&[0x20, 0x00, 0x00, 0x00]); // Ground
                } else {
                    gr0.extend_from_slice(&[0x21, 0x00, 0x00, 0x01]);
                }
            }
        }
        let gr_mini = pack_mini(*b"GR", &[&gr0]);
        let map_gr = build_test_garc(&[&gr_mini]);

        let mut mm0 = vec![0u8; 10];
        mm0[4..6].copy_from_slice(&1u16.to_le_bytes());
        mm0[6..8].copy_from_slice(&1u16.to_le_bytes());
        let map_matrix = build_test_garc(&[&pack_mini(*b"MM", &[&mm0])]);

        // Real XY layout: ZO[0] (zone 0) -> entry 0, ZO[1] (zone 1) -> entry 1, master ZoneData -> LAST entry (2)
        let mut zd0 = [0u8; 0x38];
        zd0[0x1C] = 1; // metlist[1] = "Aquacorde Town"
        let zo0 = pack_mini(*b"ZO", &[&zd0, &vec![0u8; 12]]);
        let zo1 = pack_mini(*b"ZO", &[&[0u8; 0x38], &vec![0u8; 12]]);
        let master_zd = vec![0u8; 0x38 * 2];
        let encdata = build_test_garc(&[&zo0, &zo1, &master_zd]);

        let names = vec!["Aquacorde Town".to_owned(), "Route 2".to_owned()];
        let snap = extract_zone_map_from_garcs_centered(0, &encdata, &map_matrix, &map_gr, &names, None)
            .expect("extract zone 0 in real XY encdata order");
        assert_eq!(snap.zone_id, 0);
        assert_eq!(snap.name, "Aquacorde Town");
    }

    #[test]
    fn classifies_kalos_warp_destinations_for_map_buildings() {
        assert_eq!(classify_warp_kind("Pokémon Center"), "Center");
        assert_eq!(classify_warp_kind("Santalune City Gym"), "Gym");
        assert_eq!(classify_warp_kind("Lumiose Boutique"), "Mart");
        assert_eq!(classify_warp_kind("Sycamore Pokémon Lab"), "Lab");
        assert_eq!(classify_warp_kind("Route 2 Gate"), "Gate");
        assert_eq!(classify_warp_kind("Glittering Cave"), "Cave");
        assert_eq!(classify_warp_kind("Route 3"), "Route");
        assert_eq!(classify_warp_kind("Aquacorde Town"), "Route");
        assert_eq!(classify_warp_kind("Player's House"), "Door");
    }

    #[test]
    fn classifies_santalune_building_warps_from_zonedata_bgm_and_matrix() {
        let mut master = vec![0u8; 56 * 8];
        let mut set_zd = |idx: usize, mtype: u8, area: u16, mat: u16, bgm0: u16| {
            let s = idx * 56;
            master[s] = mtype;
            master[s + 2..s + 4].copy_from_slice(&area.to_le_bytes());
            master[s + 4..s + 6].copy_from_slice(&mat.to_le_bytes());
            master[s + 8..s + 10].copy_from_slice(&bgm0.to_le_bytes());
        };
        set_zd(1, 0, 61, 49, 16);   // Pokémon Center
        set_zd(2, 3, 62, 50, 17);   // Santalune Gym
        set_zd(3, 3, 73, 52, 38);   // Boutique
        set_zd(4, 0, 153, 124, 71); // Route Gatehouse
        set_zd(5, 3, 101, 132, 18); // Sycamore Lab
        set_zd(6, 3, 111, 118, 8);  // Kalos House

        assert_eq!(
            classify_warp_with_zonedata(1, "Santalune City", 1, "Santalune City", Some(&master)),
            ("Center", "Pokémon Center".to_owned())
        );
        assert_eq!(
            classify_warp_with_zonedata(2, "Santalune City", 1, "Santalune City", Some(&master)),
            ("Gym:Santalune", "Santalune City Gym".to_owned())
        );
        assert_eq!(
            classify_warp_with_zonedata(3, "Santalune City", 1, "Santalune City", Some(&master)),
            ("Mart", "Boutique".to_owned())
        );
        assert_eq!(
            classify_warp_with_zonedata(4, "Santalune City", 1, "Santalune City", Some(&master)),
            ("Gate", "Santalune City Gate".to_owned())
        );
        assert_eq!(
            classify_warp_with_zonedata(5, "Lumiose City", 1, "Lumiose City", Some(&master)),
            ("Lab", "Sycamore Pokémon Lab".to_owned())
        );
        assert_eq!(
            classify_warp_with_zonedata(6, "Santalune City", 1, "Santalune City", Some(&master)),
            ("Door", "Santalune City House".to_owned())
        );

        assert!(zone_is_indoor(&master[56..112]));
        assert!(zone_is_indoor(&master[6 * 56..7 * 56]));
        assert_eq!(classify_xy_tile(0x21, 0x00, 0x00, 0xEE), 21);
        assert_eq!(classify_xy_tile(0x60, 0x00, 0x00, 0x00), 20);
        assert_eq!(classify_xy_tile(0x28, 0x00, 0x00, 0x00), 23);
    }

    #[test]
    fn detects_coll_stairs_lamp_posts_plaza_fountains_and_billboards() {
        // Synthetic coll subfile with 1 sloped E-W stair triangle, 1 flat triangle, and 1 wall triangle
        let mut coll = Vec::new();
        coll.extend_from_slice(b"coll");
        coll.extend_from_slice(&vec![0u8; 0x20 - 4]); // 0x20 header
        let push_tri = |buf: &mut Vec<u8>, v: [[f32; 3]; 3]| {
            for p in v {
                for &c in &p {
                    buf.extend_from_slice(&c.to_le_bytes());
                }
                buf.extend_from_slice(&1.0f32.to_le_bytes());
            }
        };
        // E-W stair spanning local tiles x=11..12, z=4..6 (cx = -162..-126, y rises 0..36)
        push_tri(&mut coll, [[-162.0, 0.0, -288.0], [-126.0, 36.0, -288.0], [-126.0, 36.0, -252.0]]);
        // Flat floor (ignored)
        push_tri(&mut coll, [[-108.0, 0.0, -288.0], [-72.0, 0.0, -288.0], [-72.0, 0.0, -252.0]]);
        // Vertical wall (ignored: uny == 0)
        push_tri(&mut coll, [[-54.0, 0.0, -288.0], [-54.0, 36.0, -288.0], [-54.0, 36.0, -252.0]]);
        // Shallow ledge bevel (ignored: dy = 9.0 < 16.0 and uny = 0.95 >= 0.90)
        push_tri(&mut coll, [[-36.0, 0.0, -288.0], [-36.0, 9.0, -252.0], [0.0, 9.0, -252.0]]);
        // Sloped triangle adjacent to a jumpable ledge tile (10) (ignored)
        push_tri(&mut coll, [[36.0, 0.0, -288.0], [72.0, 36.0, -288.0], [72.0, 36.0, -252.0]]);

        let mut grid = vec![1u8; 40 * 40];
        grid[5 * 40 + 23] = 10; // jumpable ledge next to x=22..23, z=4..5
        mark_coll_stairs(&coll, &mut grid, 40, 40, 0, 0);
        assert_eq!(grid[4 * 40 + 11], 22);
        assert_eq!(grid[5 * 40 + 12], 22);
        assert_eq!(grid[4 * 40 + 14], 1);
        assert_eq!(grid[4 * 40 + 17], 1);
        assert_eq!(grid[4 * 40 + 18], 1);
        assert_eq!(grid[4 * 40 + 22], 1);

        // Synthetic 40x40 Santalune plaza with 1x1 lamp post (10,10), 3x3 fountain ringed by mosaic (28,0,0,0),
        // plus Billboard (w=2, h=1) and Sign (w=1, h=1) furniture
        let mut gr0 = Vec::with_capacity(4 + 40 * 40 * 4);
        gr0.extend_from_slice(&40u16.to_le_bytes());
        gr0.extend_from_slice(&40u16.to_le_bytes());
        for y in 0..40usize {
            for x in 0..40usize {
                if (6..=22).contains(&x) && (6..=22).contains(&y) {
                    if x == 10 && y == 10 {
                        gr0.extend_from_slice(&[0x21, 0x00, 0x00, 0x01]); // Isolated 1x1 lamp post
                    } else if (15..=17).contains(&x) && (15..=17).contains(&y) {
                        gr0.extend_from_slice(&[0x21, 0x00, 0x00, 0x01]); // 3x3 Fountain island
                    } else if (x == 14 || x == 18) && (y == 14 || y == 18) {
                        gr0.extend_from_slice(&[0x28, 0x00, 0x00, 0x00]); // Plaza mosaic corners
                    } else {
                        gr0.extend_from_slice(&[0x20, 0x00, 0x00, 0x00]); // Walkable street
                    }
                } else {
                    gr0.extend_from_slice(&[0x21, 0x00, 0x00, 0x01]);
                }
            }
        }
        let map_gr = build_test_garc(&[&pack_mini(*b"GR", &[&gr0])]);
        let mut mm0 = vec![0u8; 10];
        mm0[4..6].copy_from_slice(&1u16.to_le_bytes());
        mm0[6..8].copy_from_slice(&1u16.to_le_bytes());
        let map_matrix = build_test_garc(&[&pack_mini(*b"MM", &[&mm0])]);

        let mut ent = Vec::new();
        ent.extend_from_slice(&0u32.to_le_bytes());
        ent.extend_from_slice(&[2, 0, 0, 0]);
        ent.extend_from_slice(&0u32.to_le_bytes());
        // Furn 0: Billboard (script 11, w=2, h=1)
        let mut f0 = [0u8; 0x14];
        f0[0..2].copy_from_slice(&11u16.to_le_bytes());
        f0[2..4].copy_from_slice(&4u16.to_le_bytes());
        f0[8..10].copy_from_slice(&12u16.to_le_bytes());
        f0[10..12].copy_from_slice(&12u16.to_le_bytes());
        f0[12..14].copy_from_slice(&2u16.to_le_bytes());
        f0[14..16].copy_from_slice(&1u16.to_le_bytes());
        ent.extend_from_slice(&f0);
        // Furn 1: Sign (script 14, w=1, h=1)
        let mut f1 = [0u8; 0x14];
        f1[0..2].copy_from_slice(&14u16.to_le_bytes());
        f1[8..10].copy_from_slice(&13u16.to_le_bytes());
        f1[10..12].copy_from_slice(&12u16.to_le_bytes());
        f1[12..14].copy_from_slice(&1u16.to_le_bytes());
        f1[14..16].copy_from_slice(&1u16.to_le_bytes());
        ent.extend_from_slice(&f1);

        let zd0 = [0u8; 0x38];
        let zo0 = pack_mini(*b"ZO", &[&zd0, &ent]);
        let encdata = build_test_garc(&[&zo0, &vec![0u8; 0x38]]);
        let names = vec!["Santalune City".to_owned()];
        let snap = extract_zone_map_from_garcs_centered(0, &encdata, &map_matrix, &map_gr, &names, None)
            .expect("extract plaza");

        assert_eq!(snap.tile_at(10, 10), 24);
        assert_eq!(snap.tile_at(16, 16), 23);
        assert!(snap.npcs.iter().any(|n| n.kind == "Fountain" && n.x == 16 && n.y == 16));
        assert!(snap.npcs.iter().any(|n| n.kind == "Billboard" && n.model == 2));
        assert!(snap.npcs.iter().any(|n| n.kind == "Sign" && n.model == 1));
    }

    #[test]
    fn detects_cafe_tables_and_unenterable_town_buildings_with_measured_footprints() {
        // Synthetic 40x40 Santalune-like town chunk:
        // - Exterior border wall at y=0..4 (must NOT trigger BgBldg)
        // - Interior 7x5 unenterable block at x=6..=12, y=10..=14 with street above (y=9) and below (y=15)
        // - Nearby BTB cafe table at (9, 17)
        // - Two side-by-side enterable houses at wall row y=25..=29, x=18..=31 (warps at 21.5, 29.5 and 28.5, 29.5)
        let mut gr0 = Vec::with_capacity(4 + 40 * 40 * 4);
        gr0.extend_from_slice(&40u16.to_le_bytes());
        gr0.extend_from_slice(&40u16.to_le_bytes());
        for y in 0..40usize {
            for x in 0..40usize {
                let is_ext_wall = y <= 4 || y >= 35 || x <= 2 || x >= 37;
                let is_bg_block = (6..=12).contains(&x) && (10..=14).contains(&y);
                let is_houses = (18..=31).contains(&x) && (25..=28).contains(&y);
                if y == 17 && (x == 8 || x == 10) {
                    gr0.extend_from_slice(&[0x21, 0x00, 0x00, 0xEA]); // Cafe chair
                } else if y == 17 && x == 9 {
                    gr0.extend_from_slice(&[0x01, 0x00, 0x00, 0xD4]); // Cafe table center
                } else if is_ext_wall || is_bg_block || is_houses {
                    gr0.extend_from_slice(&[0x21, 0x00, 0x00, 0x01]);
                } else {
                    gr0.extend_from_slice(&[0x20, 0x00, 0x00, 0x00]);
                }
            }
        }
        let map_gr = build_test_garc(&[&pack_mini(*b"GR", &[&gr0])]);
        let mut mm0 = vec![0u8; 10];
        mm0[4..6].copy_from_slice(&1u16.to_le_bytes());
        mm0[6..8].copy_from_slice(&1u16.to_le_bytes());
        let map_matrix = build_test_garc(&[&pack_mini(*b"MM", &[&mm0])]);

        let mut ent = Vec::new();
        ent.extend_from_slice(&0u32.to_le_bytes());
        ent.extend_from_slice(&[0, 0, 2, 0]);
        ent.extend_from_slice(&0u32.to_le_bytes());
        let push_warp = |buf: &mut Vec<u8>, dz: u16, wx: f32, wy: f32| {
            let mut rec = [0u8; 0x18];
            rec[0..2].copy_from_slice(&dz.to_le_bytes());
            let rx = (wx * 18.0).round() as i16;
            let ry = (wy * 18.0).round() as i16;
            rec[8..10].copy_from_slice(&rx.to_le_bytes());
            rec[0x0C..0x0E].copy_from_slice(&ry.to_le_bytes());
            rec[0x0E..0x10].copy_from_slice(&1i16.to_le_bytes());
            rec[0x10..0x12].copy_from_slice(&1i16.to_le_bytes());
            buf.extend_from_slice(&rec);
        };
        push_warp(&mut ent, 1, 21.5, 29.5);
        push_warp(&mut ent, 1, 28.5, 29.5);

        let zd0 = [0u8; 0x38];
        let mut zd1 = [0u8; 0x38];
        zd1[0] = 3; // mtype = indoor house
        zd1[4..6].copy_from_slice(&118u16.to_le_bytes()); // mat != 0
        let zo0 = pack_mini(*b"ZO", &[&zd0, &ent]);
        let zo1 = pack_mini(*b"ZO", &[&zd1, &[0u8; 12]]);
        let mut master = Vec::new();
        master.extend_from_slice(&zd0);
        master.extend_from_slice(&zd1);
        let encdata = build_test_garc(&[&zo0, &zo1, &master]);
        let names = vec!["Santalune City".to_owned(), "House".to_owned()];

        let snap = extract_zone_map_from_garcs_centered(0, &encdata, &map_matrix, &map_gr, &names, None)
            .expect("extract town buildings");

        assert!(snap.npcs.iter().any(|n| n.kind == "CafeTable" && n.x == 9 && n.y == 17));
        assert_eq!(snap.tile_at(8, 17), 1);
        assert_eq!(snap.tile_at(9, 17), 1);
        assert_eq!(snap.tile_at(10, 17), 1);

        let bg: Vec<&MapPoint> = snap.npcs.iter().filter(|n| n.kind == "BgBldg").collect();
        assert_eq!(bg.len(), 1);
        assert_eq!((bg[0].x, bg[0].y, bg[0].script, bg[0].model), (6, 14, 7, 8));

        assert_eq!(snap.warps.len(), 2);
        let left_r = snap.warps[0].bldg_cx + 0.5 + snap.warps[0].bldg_w * 0.5;
        let right_l = snap.warps[1].bldg_cx + 0.5 - snap.warps[1].bldg_w * 0.5;
        assert!((left_r - right_l).abs() < 0.05);
        assert!(snap.warps[0].bldg_w >= 6.5 && snap.warps[1].bldg_w >= 6.5);
    }

    #[test]
    fn classifies_indoor_furniture_bm_models_and_zone_suffixes() {
        assert_eq!(classify_indoor_bm_model(9), None);
        assert_eq!(classify_indoor_bm_model(100), Some("Furn:PC"));
        assert_eq!(classify_indoor_bm_model(115), Some("Furn:Bed"));
        assert_eq!(classify_indoor_bm_model(118), Some("Furn:Plant"));
        assert_eq!(classify_indoor_bm_model(99999), None);

        let mut zd = [0u8; 0x38];
        zd[0] = 3;
        zd[2..4].copy_from_slice(&144u16.to_le_bytes()); // Trainer's School
        assert_eq!(zone_facility_suffix(&zd), Some("Trainer's School"));
        zd[2..4].copy_from_slice(&93u16.to_le_bytes()); // Hotel
        assert_eq!(zone_facility_suffix(&zd), Some("Hotel"));
        zd[2..4].copy_from_slice(&111u16.to_le_bytes()); // House
        assert_eq!(zone_facility_suffix(&zd), Some("House"));

        // Outdoor BCH material classifications
        assert_eq!(classify_bch_material("c01_isidatami01", false, true), Some((31, 70)));
        assert_eq!(classify_bch_material("c01_isidatamihuti", false, true), None);
        assert_eq!(classify_bch_material("r02_michi01", false, true), Some((32, 60)));
        assert_eq!(classify_bch_material("kusa01", false, true), Some((27, 50)));
        assert_eq!(classify_bch_material("c01_jouheki01", false, false), Some((28, 75)));
        assert_eq!(classify_bch_material("c01_bara01", false, false), Some((29, 70)));
        assert_eq!(classify_bch_material("c_fence1", false, false), Some((30, 80)));

        // Indoor BCH material classifications
        assert_eq!(classify_bch_material("room01_yuka", true, true), Some((33, 60)));
        assert_eq!(classify_bch_material("room01_yuka01", true, true), Some((34, 85)));
        assert_eq!(classify_bch_material("coma_yuka01", true, true), Some((35, 50)));
        assert_eq!(classify_bch_material("c01_btq_floor_00", true, true), Some((36, 60)));
        assert_eq!(classify_bch_material("com_kit_yuka01", true, true), Some((37, 70)));
        assert_eq!(classify_bch_material("coma_carpet01", true, true), Some((38, 80)));
        assert_eq!(classify_bch_material("comb_carpet01", true, true), Some((39, 80)));
        assert_eq!(classify_bch_material("coma_mat01", true, true), Some((44, 90)));
        assert_eq!(classify_bch_material("c01_kage", false, true), None);
    }

    #[test]
    fn parses_44byte_gr_bm_placements_with_center_offset_scale_and_rotation() {
        let mut sub3 = Vec::new();
        sub3.extend_from_slice(&4u32.to_le_bytes());
        let push_rec = |buf: &mut Vec<u8>, mid: u32, sx: f32, sz: f32, rot: f32, px: f32, pz: f32| {
            let mut rec = [0u8; 44];
            rec[0..4].copy_from_slice(&mid.to_le_bytes());
            rec[4..8].copy_from_slice(&sx.to_le_bytes());
            rec[8..12].copy_from_slice(&1.0f32.to_le_bytes());
            rec[12..16].copy_from_slice(&sz.to_le_bytes());
            rec[20..24].copy_from_slice(&rot.to_le_bytes());
            rec[28..32].copy_from_slice(&px.to_le_bytes());
            rec[36..40].copy_from_slice(&pz.to_le_bytes());
            buf.extend_from_slice(&rec);
        };
        push_rec(&mut sub3, 10, 1.0, 1.0, 0.0, 10.0 * 18.0 + 9.0, 20.0 * 18.0 + 9.0);
        push_rec(&mut sub3, 11, 1.5, 2.0, 90.0, 5.5 * 18.0 + 9.0, 7.5 * 18.0 + 9.0);
        push_rec(&mut sub3, 12, 1.0, 1.0, 180.0, 2.0 * 18.0 + 9.0, 3.0 * 18.0 + 9.0);
        push_rec(&mut sub3, 13, 1.0, 1.0, -90.0, 4.0 * 18.0 + 9.0, 8.0 * 18.0 + 9.0);

        let mut out = Vec::new();
        parse_gr_bm_placements(&sub3, &mut out);
        assert_eq!(out.len(), 4);
        assert!((out[0].tx - 10.0).abs() < 1e-4 && (out[0].tz - 20.0).abs() < 1e-4);
        assert_eq!(out[0].rot_y_deg, 0);
        assert!((out[1].tx - 5.5).abs() < 1e-4 && (out[1].tz - 7.5).abs() < 1e-4);
        assert_eq!(out[1].rot_y_deg, 90);
        assert!((out[1].scale_x - 1.5).abs() < 1e-4 && (out[1].scale_z - 2.0).abs() < 1e-4);
        assert_eq!(out[2].rot_y_deg, 180);
        assert_eq!(out[3].rot_y_deg, 270);
    }

    #[test]
    fn swaps_rotated_footprint_for_90_and_270_degrees() {
        assert_eq!(rotated_footprint(4.0, 2.0, 1.0, 1.0, 0), (4.0, 2.0));
        assert_eq!(rotated_footprint(4.0, 2.0, 1.0, 1.0, 90), (2.0, 4.0));
        assert_eq!(rotated_footprint(4.0, 2.0, 1.0, 1.0, 180), (4.0, 2.0));
        assert_eq!(rotated_footprint(4.0, 2.0, 1.5, 1.0, 270), (2.0, 6.0));
    }

    #[test]
    fn classifies_bch_bm_prop_names() {
        assert_eq!(classify_bm_names(" c01_murekanban "), (Some("Billboard"), None, false));
        assert_eq!(classify_bm_names(" stand_flam@com_bm_mapstand01 "), (Some("Billboard"), None, false));
        assert_eq!(classify_bm_names(" placesign01@com_bm_placesign "), (Some("Sign"), None, false));
        assert_eq!(classify_bm_names(" stbench_01 "), (Some("Bench"), Some("Furn:Bench"), false));
        assert_eq!(classify_bm_names(" c01_hunsui "), (Some("Fountain"), None, false));
        assert_eq!(classify_bm_names(" t02_bm_funsui "), (Some("Fountain"), None, false));
        assert_eq!(classify_bm_names(" c01_lamp01 "), (Some("LampPost"), None, false));
        assert_eq!(classify_bm_names(" com_bm_gaitoh3 "), (Some("LampPost"), None, false));
        assert_eq!(classify_bm_names(" pokecen_s "), (None, None, true));
        assert_eq!(classify_bm_names(" c01_bm_minka1 "), (None, None, true));
        assert_eq!(classify_bm_names(" c01_bm_boutiquemdoor "), (None, None, false));
        assert_eq!(classify_bm_names(" c01_bm_benchmatome "), (None, None, false));
        assert_eq!(classify_bm_names(" t02_bm_gaitohmatomes "), (None, None, false));
        assert_eq!(classify_bm_names(" room_bed01 "), (None, Some("Furn:Bed"), false));
        // Wall / structural BMs must NOT match loose "pc" or furniture substrings
        assert_eq!(classify_bm_names(" pc_bm_hk01@room01_bm_wall "), (None, None, false));
        assert_eq!(classify_bm_names(" com_bm_pc01 "), (None, Some("Furn:PC"), false));
        assert_eq!(classify_bm_names(" room01_bm_kisekaedoor "), (None, Some("Furn:FitRoom"), false));
        // NW4C shader token LookupTableSetContentCtrName on Gym exterior must NOT classify as CafeTable
        assert_eq!(
            classify_bm_names(" LookupTableSetContentCtrName c01_bm_gymmark@c01_bm_gymoutside "),
            (None, None, true)
        );
    }

    #[test]
    fn clusters_indoor_tile_25_and_26_and_skips_pokecenter_mart_confusion() {
        // Synthetic 40x40 Pokémon Center room:
        // - Top-center curved U-shaped Healing Counter (diagonally connected at corners around # desk inside)
        // - Top-right 3x2 tile 25 counter (mart counter maximizing cx - cy)
        // - Left 2x1 tile 25 table (small cluster -> Furn:Table, not MartCounter!)
        // - Right 1x3 tile 26 waiting bench (-> single Furn:Bench, rot=270 facing West away from East wall)
        // - Diagonal/curved collision cell (0x28, 0x00) at (6, 8) must stay floor 1, NOT outdoor mosaic 23
        let mut gr0 = Vec::with_capacity(4 + 40 * 40 * 4);
        gr0.extend_from_slice(&40u16.to_le_bytes());
        gr0.extend_from_slice(&40u16.to_le_bytes());
        for y in 0..40usize {
            for x in 0..40usize {
                let b = if (x == 6 && (4..=5).contains(&y))
                    || (y == 6 && (7..=9).contains(&x))
                    || (x == 10 && (4..=5).contains(&y))
                {
                    [0x21, 0x00, 0x00, 0xD4] // Curved U-shaped Heal counter (diagonally linked at (6,5)-(7,6))
                } else if y == 4 && (7..=9).contains(&x) {
                    [0x21, 0x00, 0x00, 0x01] // Inner desk collision inside U-counter (cleared to 33)
                } else if (2..=3).contains(&y) && (12..=14).contains(&x) {
                    [0x21, 0x00, 0x00, 0xD4] // Mart counter (6 cells)
                } else if y == 9 && (2..=3).contains(&x) {
                    [0x21, 0x00, 0x00, 0xD4] // Small lounge table (2 cells)
                } else if (9..=11).contains(&y) && x == 14 {
                    [0x21, 0x00, 0x00, 0xEA] // Waiting bench (3 cells of tile 26)
                } else if x == 6 && y == 8 {
                    [0x28, 0x00, 0x00, 0x00] // Indoor diagonal/curved floor collision (not tile 23)
                } else if y == 0 || x == 0 || x >= 15 || y >= 15 {
                    [0x21, 0x00, 0x00, 0x01]
                } else {
                    [0x20, 0x00, 0x00, 0x00]
                };
                gr0.extend_from_slice(&b);
            }
        }
        // Adjacent Furn:PC (mid=100) right next to HealCounter at (10.5, 6.5) — must NOT shatter HealCounter
        let mut sub3 = Vec::new();
        sub3.extend_from_slice(&1u32.to_le_bytes());
        let mut bm_rec = [0u8; 44];
        bm_rec[0..4].copy_from_slice(&100u32.to_le_bytes());
        bm_rec[4..8].copy_from_slice(&1.0f32.to_le_bytes());
        bm_rec[8..12].copy_from_slice(&1.0f32.to_le_bytes());
        bm_rec[12..16].copy_from_slice(&1.0f32.to_le_bytes());
        bm_rec[28..32].copy_from_slice(&(10.0f32 * 18.0 + 9.0).to_le_bytes());
        bm_rec[36..40].copy_from_slice(&(6.0f32 * 18.0 + 9.0).to_le_bytes());
        sub3.extend_from_slice(&bm_rec);

        let map_gr = build_test_garc(&[&pack_mini(*b"GR", &[&gr0, &[], &[], &sub3])]);
        let mut mm0 = vec![0u8; 10];
        mm0[4..6].copy_from_slice(&1u16.to_le_bytes());
        mm0[6..8].copy_from_slice(&1u16.to_le_bytes());
        let map_matrix = build_test_garc(&[&pack_mini(*b"MM", &[&mm0])]);

        let mut ent = Vec::new();
        ent.extend_from_slice(&0u32.to_le_bytes());
        ent.extend_from_slice(&[1, 0, 1, 0]); // 1 furniture trigger (whiteboard/sign), 0 NPCs, 1 warp, 0 triggers
        ent.extend_from_slice(&0u32.to_le_bytes());
        // 20-byte indoor furniture sign record (script=1 -> Sign; must be suppressed indoors!)
        let mut furn = [0u8; 0x14];
        furn[0..2].copy_from_slice(&1u16.to_le_bytes()); // script = 1
        furn[0x0C..0x0E].copy_from_slice(&7u16.to_le_bytes());
        furn[0x10..0x12].copy_from_slice(&4u16.to_le_bytes());
        ent.extend_from_slice(&furn);
        let mut rec = [0u8; 0x18];
        rec[0..2].copy_from_slice(&1u16.to_le_bytes());
        rec[8..10].copy_from_slice(&((8 * 18i16).to_le_bytes()));
        rec[0x0C..0x0E].copy_from_slice(&((12 * 18i16).to_le_bytes()));
        rec[0x0E..0x10].copy_from_slice(&1i16.to_le_bytes());
        rec[0x10..0x12].copy_from_slice(&1i16.to_le_bytes());
        ent.extend_from_slice(&rec);

        let mut zd0 = [0u8; 0x38];
        zd0[0] = 3; // indoor (matrix_id = 0)
        let zo0 = pack_mini(*b"ZO", &[&zd0, &ent]);
        let encdata = build_test_garc(&[&zo0, &zd0]);
        let names = vec!["Santalune City — Pokémon Center".to_owned(), "City".to_owned()];

        let snap = extract_zone_map_from_garcs_centered(0, &encdata, &map_matrix, &map_gr, &names, None)
            .expect("extract pokecenter");

        assert_eq!(snap.npcs.iter().filter(|n| n.kind == "Furn:HealCounter").count(), 1);
        assert_eq!(snap.npcs.iter().filter(|n| n.kind == "Furn:PC").count(), 1);
        assert_eq!(snap.npcs.iter().filter(|n| n.kind == "Furn:MartCounter").count(), 1);
        assert_eq!(snap.npcs.iter().filter(|n| n.kind == "Furn:Table").count(), 1);
        // HealCounter (fy=5.0) is sorted before PC (fy=6.0)
        let heal_pos = snap.npcs.iter().position(|n| n.kind == "Furn:HealCounter").unwrap();
        let pc_pos = snap.npcs.iter().position(|n| n.kind == "Furn:PC").unwrap();
        assert!(heal_pos < pc_pos);
        // Poké Ball medallion (34) placed cleanly in front of HealCounter, and inner wall (8,4) cleared to 33
        assert_eq!(snap.tile_at(8, 4), 33);
        assert_eq!(snap.tile_at(8, 8), 34);
        let benches: Vec<&MapPoint> = snap.npcs.iter().filter(|n| n.kind == "Furn:Bench").collect();
        assert_eq!(benches.len(), 1);
        assert_eq!(benches[0].rot, 270);
        // No outdoor wooden signs leaked indoors
        assert_eq!(snap.npcs.iter().filter(|n| matches!(n.kind, "Sign" | "Billboard")).count(), 0);
        // Raw tile 25/26 cleared to ice-white floor (33), and 0x28 indoor cells normalized to 1 (not outdoor mosaic 23)
        assert_eq!(snap.tile_at(6, 5), 33);
        assert_eq!(snap.tile_at(14, 10), 33);
        assert_eq!(snap.tile_at(6, 8), 1);
    }

    #[test]
    fn rasterizes_vertical_bch_walls_votes_tile_coverage_and_fills_neighbors() {
        use crate::pokexy_bch::ExtractedBchMesh;

        let mut grid = vec![0u8; 40 * 40];
        // Walkable ground patch at (5..=7, 5..=7) and barrier columns at x=3..=4, y=5..=7
        for y in 5..=7 {
            grid[y * 40 + 3] = 2;
            grid[y * 40 + 4] = 2;
            for x in 5..=7 {
                grid[y * 40 + x] = 1;
            }
        }

        // Tile (4,5) spans world x=[72,90], z=[90,108] (center 81).
        // Tile (5,5) spans world x=[90,108], z=[90,108].
        let meshes = vec![
            // Vertical stone wall at x=78 (inside tile x=4 centered at x=81, dist=3.0 <= 7.0; far from tile x=3 dist=15.0)
            ExtractedBchMesh {
                material_tex_name: "c01_jouheki01".to_owned(),
                is_fx_overlay: false,
                positions: vec![
                    [78.0, 0.0, 90.0],
                    [78.0, 20.0, 90.0],
                    [78.0, 0.0, 144.0],
                ],
                normals: vec![[1.0, 0.0, 0.0]; 3],
                uvs: vec![[0.0, 0.0]; 3],
                indices: vec![0, 1, 2],
                wrap_s: 0,
                wrap_t: 0,
                alpha_blend: false,
                alpha_mask_tex_name: String::new(),
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            },
            // Full grass tile covering (5,5) and all 5 sample points
            ExtractedBchMesh {
                material_tex_name: "kusa01".to_owned(),
                is_fx_overlay: false,
                positions: vec![
                    [90.0, 0.0, 90.0],
                    [108.0, 0.0, 90.0],
                    [90.0, 0.0, 108.0],
                    [108.0, 0.0, 108.0],
                ],
                normals: vec![[0.0, 1.0, 0.0]; 4],
                uvs: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 1, 3, 2],
                wrap_s: 0,
                wrap_t: 0,
                alpha_blend: false,
                alpha_mask_tex_name: String::new(),
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            },
            // Small brick sliver touching only the NE sub-sample (103.5, 94.5) of (5,5)
            ExtractedBchMesh {
                material_tex_name: "c01_isidatami01".to_owned(),
                is_fx_overlay: false,
                positions: vec![
                    [102.0, 0.0, 92.0],
                    [107.0, 0.0, 92.0],
                    [104.5, 0.0, 97.0],
                ],
                normals: vec![[0.0, 1.0, 0.0]; 3],
                uvs: vec![[0.0, 0.0]; 3],
                indices: vec![0, 1, 2],
                wrap_s: 0,
                wrap_t: 0,
                alpha_blend: false,
                alpha_mask_tex_name: String::new(),
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            },
            // Dirt path tiles around (6,6): cover (6,5), (7,6), (6,7), leaving (6,6) missed for neighbor fill
            ExtractedBchMesh {
                material_tex_name: "r02_michi01".to_owned(),
                is_fx_overlay: false,
                positions: vec![
                    [108.0, 0.0, 90.0],
                    [126.0, 0.0, 90.0],
                    [108.0, 0.0, 108.0],
                    [126.0, 0.0, 108.0],
                    [126.0, 0.0, 108.0],
                    [144.0, 0.0, 108.0],
                    [126.0, 0.0, 126.0],
                    [144.0, 0.0, 126.0],
                    [108.0, 0.0, 126.0],
                    [126.0, 0.0, 126.0],
                    [108.0, 0.0, 144.0],
                    [126.0, 0.0, 144.0],
                ],
                normals: vec![[0.0, 1.0, 0.0]; 12],
                uvs: vec![[0.0, 0.0]; 12],
                indices: vec![0, 1, 2, 1, 3, 2, 4, 5, 6, 5, 7, 6, 8, 9, 10, 9, 11, 10],
                wrap_s: 0,
                wrap_t: 0,
                alpha_blend: false,
                alpha_mask_tex_name: String::new(),
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            },
        ];

        rasterize_bch_mesh_slice(&meshes, &mut grid, 40, 40, 0, 0, false);

        // Vertical stone wall triangle (area2 == 0) rasterized on slot==2 column x=4, does NOT bleed into x=3
        assert_eq!(grid[5 * 40 + 4], 28);
        assert_eq!(grid[6 * 40 + 4], 28);
        assert_eq!(grid[5 * 40 + 3], 2);
        assert_eq!(grid[6 * 40 + 3], 2);
        // 5-point voting preserves grass (27) on (5,5) over corner brick sliver (31)
        assert_eq!(grid[5 * 40 + 5], 27);
        // Missed tile (6,6) surrounded by dirt path (32) inherits dirt (32) via neighbor fill
        assert_eq!(grid[6 * 40 + 6], 32);
    }

    #[test]
    fn skips_hedge_wall_phantom_buildings_and_clears_recessed_gym_front_trees() {
        let mut gr0 = Vec::with_capacity(4 + 40 * 40 * 4);
        gr0.extend_from_slice(&40u16.to_le_bytes());
        gr0.extend_from_slice(&40u16.to_le_bytes());
        for y in 0..40usize {
            for x in 0..40usize {
                // Forest/garden edge (10..=16, 8..=15) next to cafe table at (13, 17): !top_bounded & !attached -> NO BgBldg
                // Recessed Gym doorway at (22.5, 14.5) with front pillars at y=15, x=18..=26 (door at x=22)
                let blocked = (y <= 15 && (18..=26).contains(&x) && !(y == 15 && x == 22))
                    || ((8..=15).contains(&y) && (10..=16).contains(&x));
                let b = if y == 17 && (x == 12 || x == 14) {
                    [0x21, 0x00, 0x00, 0xEA] // Cafe chair
                } else if y == 17 && x == 13 {
                    [0x01, 0x00, 0x00, 0xD4] // Cafe table
                } else if blocked {
                    [0x21, 0x00, 0x00, 0x01]
                } else {
                    [0x20, 0x00, 0x00, 0x00]
                };
                gr0.extend_from_slice(&b);
            }
        }
        let map_gr = build_test_garc(&[&pack_mini(*b"GR", &[&gr0])]);
        let mut mm0 = vec![0u8; 10];
        mm0[4..6].copy_from_slice(&1u16.to_le_bytes());
        mm0[6..8].copy_from_slice(&1u16.to_le_bytes());
        let map_matrix = build_test_garc(&[&pack_mini(*b"MM", &[&mm0])]);

        let mut ent = Vec::new();
        ent.extend_from_slice(&0u32.to_le_bytes());
        ent.extend_from_slice(&[0, 0, 1, 0]);
        ent.extend_from_slice(&0u32.to_le_bytes());
        let mut wrec = [0u8; 0x18];
        wrec[0..2].copy_from_slice(&1u16.to_le_bytes());
        wrec[8..10].copy_from_slice(&((22.5f32 * 18.0) as i16).to_le_bytes());
        wrec[0x0C..0x0E].copy_from_slice(&((14.5f32 * 18.0) as i16).to_le_bytes());
        wrec[0x0E..0x10].copy_from_slice(&1i16.to_le_bytes());
        wrec[0x10..0x12].copy_from_slice(&1i16.to_le_bytes());
        ent.extend_from_slice(&wrec);

        let zd0 = [0u8; 0x38];
        let mut zd1 = [0u8; 0x38];
        zd1[0] = 3;
        let zo0 = pack_mini(*b"ZO", &[&zd0, &ent]);
        let zo1 = pack_mini(*b"ZO", &[&zd1, &[0u8; 12]]);
        let mut master = Vec::new();
        master.extend_from_slice(&zd0);
        master.extend_from_slice(&zd1);
        let encdata = build_test_garc(&[&zo0, &zo1, &master]);
        let names = vec!["Santalune City".to_owned(), "Santalune Gym".to_owned()];

        let snap = extract_zone_map_from_garcs_centered(0, &encdata, &map_matrix, &map_gr, &names, None)
            .expect("extract gym town");
        assert_eq!(snap.warps.len(), 1);
        // Nearby cafe table must NOT spawn a phantom BgBldg on the forest border
        assert_eq!(snap.npcs.iter().filter(|n| n.kind == "BgBldg").count(), 0);
        // Front facade row y=15 at x=21 & x=23 cleared to building lawn (19), not left as trees (2)
        assert_eq!(snap.tile_at(21, 15), 19);
        assert_eq!(snap.tile_at(23, 15), 19);
        // Warp y advanced flush with street
        assert!((snap.warps[0].y - 15.5).abs() < 0.05);
    }

    #[test]
    fn samples_coll_ground_heightmap_and_real_santalune_forest() {
        let mut coll = Vec::new();
        coll.extend_from_slice(b"coll");
        coll.extend_from_slice(&vec![0u8; 0x20 - 4]);
        let push_tri = |buf: &mut Vec<u8>, v: [[f32; 3]; 3]| {
            for p in v {
                for &c in &p {
                    buf.extend_from_slice(&c.to_le_bytes());
                }
                buf.extend_from_slice(&1.0f32.to_le_bytes());
            }
        };
        // Grass floor spanning tiles x=10..12, z=10..12 at y = -2.0 (centered around [-180..-126])
        push_tri(&mut coll, [[-180.0, -2.0, -180.0], [-126.0, -2.0, -180.0], [-126.0, -2.0, -126.0]]);
        push_tri(&mut coll, [[-180.0, -2.0, -180.0], [-126.0, -2.0, -126.0], [-180.0, -2.0, -126.0]]);
        // Overpass bridge at y = +36.0 overlapping the same grass tiles: must NOT lift grass tile_y!
        push_tri(&mut coll, [[-180.0, 36.0, -180.0], [-126.0, 36.0, -180.0], [-126.0, 36.0, -126.0]]);
        // Chunk-wide 720x720 underground safety plane below real grass: must be ignored for real tiles,
        // while still filling otherwise empty edge tiles (e.g. (2, 2))!
        push_tri(&mut coll, [[-360.0, -22.0, -360.0], [360.0, -22.0, -360.0], [360.0, -22.0, 360.0]]);
        push_tri(&mut coll, [[-360.0, -22.0, -360.0], [360.0, -22.0, 360.0], [-360.0, -22.0, 360.0]]);

        let mut grid = vec![1u8; 40 * 40];
        grid[11 * 40 + 11] = 3; // tall grass
        let mut heights = vec![f32::NAN; 40 * 40];
        sample_coll_heights(&coll, &mut heights, &grid, 40, 40, 0, 0);
        assert!((heights[11 * 40 + 11] - (-2.0)).abs() < 0.05, "grass kept lower surface: {}", heights[11 * 40 + 11]);
        assert!((heights[2 * 40 + 2] - (-22.0)).abs() < 0.05, "empty tile fell back to chunk plane: {}", heights[2 * 40 + 2]);

        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if std::path::Path::new(rom_path).exists() {
            let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
            let enc = title.romfs_file_slice("a/0/1/2").unwrap();
            let mm = title.romfs_file_slice("a/0/4/2").unwrap();
            let gr = title.romfs_file_slice("a/0/4/1").unwrap();
            let snap = extract_zone_map_from_garcs_centered(285, enc, mm, gr, &[], None)
                .expect("extract Santalune Forest");
            let valid_ys: Vec<f32> = snap.tile_y.iter().copied().filter(|y| y.is_finite()).collect();
            assert!(!valid_ys.is_empty(), "Santalune Forest should have sampled coll tile_y");
            let mut santalune_grass_ys = Vec::new();
            let mut santalune_safety_ys = Vec::new();
            for ty in snap.origin_y as i32..(snap.origin_y + snap.height) as i32 {
                for tx in snap.origin_x as i32..(snap.origin_x + snap.width) as i32 {
                    if matches!(snap.tile_at(tx, ty), 3..=7) {
                        if let Some(y) = snap.ground_y_at(tx, ty) {
                            if (30.0..=40.0).contains(&y) {
                                santalune_grass_ys.push(y);
                            } else if (-6.0..=2.0).contains(&y) {
                                santalune_safety_ys.push(y);
                            }
                        }
                    }
                }
            }
            assert!(
                !santalune_grass_ys.is_empty(),
                "expected Santalune Forest grass/flower coll heights in 30..=40, got valid_ys={}..{}",
                valid_ys.iter().copied().fold(f32::INFINITY, f32::min),
                valid_ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            );
            assert!(
                santalune_safety_ys.is_empty(),
                "Santalune Forest grass/flower tiles fell onto -3.0 safety plane: {:?}",
                santalune_safety_ys,
            );
        }
    }

    #[test]
    fn classifies_hm_cut_strength_rocksmash_and_route3_cut_tree() {
        let mut zo = vec![0u8; 12];
        let push_npc = |buf: &mut Vec<u8>, model: u16, script: u16, x: u16, y: u16| {
            let mut rec = [0u8; 0x30];
            rec[2..4].copy_from_slice(&model.to_le_bytes());
            rec[0x0A..0x0C].copy_from_slice(&script.to_le_bytes());
            rec[0x28..0x2A].copy_from_slice(&x.to_le_bytes());
            rec[0x2A..0x2C].copy_from_slice(&y.to_le_bytes());
            buf.extend_from_slice(&rec);
        };
        let push_facing_npc = |buf: &mut Vec<u8>, model: u16, face_dir: u16, x: u16, y: u16| {
            let mut rec = [0u8; 0x30];
            rec[2..4].copy_from_slice(&model.to_le_bytes());
            rec[0x0C..0x0E].copy_from_slice(&face_dir.to_le_bytes());
            rec[0x28..0x2A].copy_from_slice(&x.to_le_bytes());
            rec[0x2A..0x2C].copy_from_slice(&y.to_le_bytes());
            buf.extend_from_slice(&rec);
        };
        zo[5] = 6; // npc_count = 6
        push_npc(&mut zo, 0x200B, 10002, 12, 34); // Cut tree
        push_npc(&mut zo, 0x2009, 10004, 14, 34); // Strength boulder
        push_npc(&mut zo, 0x200C, 10000, 16, 34); // Rock Smash rock
        push_npc(&mut zo, 0x2034, 10006, 18, 34); // Rock Smash wall/rock
        push_facing_npc(&mut zo, 0x0003, 0, 20, 34); // NPC facing North
        push_facing_npc(&mut zo, 0x0004, 2, 22, 34); // NPC facing West

        let mut warps = Vec::new();
        let mut trainers = Vec::new();
        let mut items = Vec::new();
        let mut npcs = Vec::new();
        parse_zone_entities(&zo, 1, "Route 3", None, &[], &[], &mut warps, &mut trainers, &mut items, &mut npcs);
        assert!(npcs.iter().any(|p| p.kind == "CutTree" && p.x == 12 && p.y == 34));
        assert!(npcs.iter().any(|p| p.kind == "StrengthBoulder" && p.x == 14 && p.y == 34));
        assert!(npcs.iter().any(|p| p.kind == "RockSmash" && p.x == 16 && p.y == 34));
        assert!(npcs.iter().any(|p| p.kind == "RockSmash" && p.x == 18 && p.y == 34));
        assert!(npcs.iter().any(|p| p.kind == "NPC" && p.x == 20 && p.rot == 0));
        assert!(npcs.iter().any(|p| p.kind == "NPC" && p.x == 22 && p.rot == 270));

        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if std::path::Path::new(rom_path).exists() {
            let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
            let enc = title.romfs_file_slice("a/0/1/2").unwrap();
            let mm = title.romfs_file_slice("a/0/4/2").unwrap();
            let gr = title.romfs_file_slice("a/0/4/1").unwrap();
            let snap = extract_zone_map_from_garcs_centered(260, enc, mm, gr, &[], Some((500.0, 600.0)))
                .expect("extract Route 3");
            assert!(
                snap.npcs.iter().any(|p| p.kind == "CutTree" && p.x == 501 && p.y == 600),
                "expected Route 3 CutTree at (501, 600), npcs={:?}",
                snap.npcs.iter().map(|n| (n.kind, n.x, n.y)).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn real_rom_extracts_alpha_cutout_grass_texture_for_kalos_route() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let area_garc = title.romfs_file_slice("a/0/1/3").expect("read a/0/1/3");
        let enc_garc = title.romfs_file_slice("a/0/1/2").expect("read a/0/1/2");
        let enc_idx = GarcIndex::parse(enc_garc).unwrap();
        let mut found_cutout = false;
        // Check Route 2 (zone 259), Route 3 (zone 260), and Santalune Forest (zone 285).
        for zone_id in [259usize, 260, 285] {
            if let Some(raw) = enc_idx.entry_slice(enc_garc, zone_id + 1) {
                let dec = try_decompress_lz11(raw).unwrap_or_else(|| raw.to_vec());
                if let Some(zo) = unpack_mini(&dec, *b"ZO") {
                    if let Some(zd) = zo.first().filter(|b| b.len() >= 6) {
                        let area_id = u16::from_le_bytes([zd[2], zd[3]]);
                        let tex_bank = crate::pokexy_map_render::load_area_textures_for_test(area_garc, area_id);
                        let (grass, _flower) = select_area_grass_and_flower_textures(&tex_bank);
                        if let Some(g) = grass.filter(has_cutout_alpha) {
                            found_cutout = true;
                            assert!(g.width >= 16 && g.height >= 16);
                        }
                    }
                }
            }
        }
        assert!(found_cutout, "expected alpha-cutout grass texture from a/0/1/3");
    }

    #[test]
    fn allows_cave_floor_wilds_blocks_outdoor_routes_and_keeps_true_caves() {
        let mk = |is_indoor: bool, map_matrix: u16, tiles: &[u8]| ZoneMapSnapshot {
            zone_id: 285,
            name: String::new(),
            is_indoor,
            map_matrix,
            origin_x: 0,
            origin_y: 0,
            width: tiles.len() as u16,
            height: 1,
            tiles_hex: tiles.iter().map(|t| format!("{t:02X}")).collect(),
            render_seq: 1,
            warps: Vec::new(),
            trainers: Vec::new(),
            items: Vec::new(),
            npcs: Vec::new(),
            tile_y: Vec::new(),
            upper_layers: HashMap::new(),
            climb_tiles: HashSet::new(),
        };

        assert!(!mk(false, 1, &[1, 1, 1, 1]).allows_cave_floor_wilds());
        assert!(!mk(false, 70, &[1, 1, 0, 1]).allows_cave_floor_wilds());
        assert!(!mk(true, 76, &[1, 14, 1, 1]).allows_cave_floor_wilds());
        assert!(!mk(true, 76, &[1, 1, 1, 1]).allows_cave_floor_wilds());

        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if std::path::Path::new(rom_path).exists() {
            let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
            let enc = title.romfs_file_slice("a/0/1/2").unwrap();
            let mm = title.romfs_file_slice("a/0/4/2").unwrap();
            let gr = title.romfs_file_slice("a/0/4/1").unwrap();
            // Route 22 entrance chunk (12, 14) -> tile (500, 580) has zero local grass
            let r22 = extract_zone_map_from_garcs_centered(285, enc, mm, gr, &[], Some((500.0, 580.0)))
                .expect("extract Route 22");
            assert!(!r22.allows_cave_floor_wilds(), "Route 22 must never allow cave-floor fallback");

            // Glittering Cave (zone 303 & 304) only has shadow / Rock Smash encounters, zero walking tiles
            for z in [303u16, 304u16] {
                let cave = extract_zone_map_from_garcs_centered(z, enc, mm, gr, &[], None)
                    .expect("extract Glittering Cave");
                assert!(!cave.allows_cave_floor_wilds(), "Glittering Cave z={z} must not allow cave-floor fallback");
                for ty in 0..cave.height as i32 {
                    for tx in 0..cave.width as i32 {
                        let t = cave.tile_at(cave.origin_x as i32 + tx, cave.origin_y as i32 + ty);
                        assert!(
                            !matches!(t, 14 | 15),
                            "Glittering Cave z={z} must have no walking encounter tiles, found {t} at ({tx},{ty})"
                        );
                    }
                }
            }

            // Route 9 (zone 267): upper path (14, 56) & flat Rhyhorn pad (14, 62) stay tile 1;
            // (14, 59) is the stone stairs row (tile 17), while jagged Rhyhorn rocks
            // (32, 58) & (24, 60) are Rough Terrain tile 15.
            let r9 = extract_zone_map_from_garcs_centered(267, enc, mm, gr, &[], Some((21.0, 60.0)))
                .expect("extract Route 9");
            assert!(!r9.allows_cave_floor_wilds());
            assert_eq!(r9.tile_at(14, 56), 1);
            assert_eq!(r9.tile_at(14, 59), 17);
            assert!(matches!(r9.tile_at(14, 62), 1 | 27 | 31 | 32));
            assert_eq!(r9.tile_at(32, 58), 15);
            assert_eq!(r9.tile_at(24, 60), 15);

            // Route 13 (zone 272) only uses dust cloud & Rock Smash encounters
            let r13 = extract_zone_map_from_garcs_centered(272, enc, mm, gr, &[], None)
                .expect("extract Route 13");
            assert!(!r13.allows_cave_floor_wilds());

            // Walking-encounter caves & Lost Hotel all expose explicit tile 14 floors
            for z in [305u16, 314, 322, 334, 343, 349] {
                let snap = extract_zone_map_from_garcs_centered(z, enc, mm, gr, &[], None)
                    .unwrap_or_else(|| panic!("extract zone {z}"));
                let has_14 = (0..snap.height as i32).any(|dy| {
                    (0..snap.width as i32)
                        .any(|dx| snap.tile_at(snap.origin_x as i32 + dx, snap.origin_y as i32 + dy) == 14)
                });
                assert!(has_14, "zone {z} should expose explicit tile == 14 encounter tiles");
            }
        }
    }

    #[test]
    fn parses_trainer_ids_and_real_rom_ground_item_names() {
        let mut zo = vec![0u8; 12];
        zo[5] = 2; // npc_count = 2
        let mut tr1 = [0u8; 0x30];
        tr1[0..2].copy_from_slice(&10u16.to_le_bytes()); // id
        tr1[2..4].copy_from_slice(&0x0044u16.to_le_bytes()); // model
        tr1[0x0A..0x0C].copy_from_slice(&3049u16.to_le_bytes()); // script -> trainer 49
        tr1[0x0E..0x10].copy_from_slice(&4u16.to_le_bytes()); // sight
        tr1[0x28..0x2A].copy_from_slice(&486u16.to_le_bytes());
        tr1[0x2A..0x2C].copy_from_slice(&617u16.to_le_bytes());
        zo.extend_from_slice(&tr1);

        let mut tr2 = [0u8; 0x30];
        tr2[0..2].copy_from_slice(&24u16.to_le_bytes());
        tr2[2..4].copy_from_slice(&0x0064u16.to_le_bytes());
        tr2[0x0A..0x0C].copy_from_slice(&5404u16.to_le_bytes()); // double trainer 404
        tr2[0x0E..0x10].copy_from_slice(&3u16.to_le_bytes());
        tr2[0x28..0x2A].copy_from_slice(&485u16.to_le_bytes());
        tr2[0x2A..0x2C].copy_from_slice(&570u16.to_le_bytes());
        zo.extend_from_slice(&tr2);

        let mut warps = Vec::new();
        let mut trainers = Vec::new();
        let mut items = Vec::new();
        let mut npcs = Vec::new();
        parse_zone_entities(&zo, 1, "Route 3", None, &[], &[], &mut warps, &mut trainers, &mut items, &mut npcs);
        assert_eq!(trainers.len(), 2);
        assert_eq!(trainers[0].trainer_id, 49);
        assert_eq!(trainers[1].trainer_id, 404);

        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if std::path::Path::new(rom_path).exists() {
            let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
            let enc = title.romfs_file_slice("a/0/1/2").unwrap();
            let mm = title.romfs_file_slice("a/0/4/2").unwrap();
            let gr = title.romfs_file_slice("a/0/4/1").unwrap();
            let cs = title.romfs_file_slice("a/0/3/1").unwrap();
            let gt = title.romfs_file_slice("a/0/7/4").unwrap();
            let gt_idx = GarcIndex::parse(gt).unwrap();
            let item_names = parse_text_file(&entry_decoded(gt, &gt_idx, TEXT_ITEMS).unwrap()).unwrap();
            let tables = parse_field_item_tables_from_garc(cs).expect("parse a/0/3/1 item tables");

            let mut r3 = extract_zone_map_from_garcs_centered(260, enc, mm, gr, &[], None).unwrap();
            enrich_zone_items(&mut r3.items, Some(&tables), &item_names);
            assert!(r3.items.iter().any(|i| i.script == 7002 && i.label.as_deref() == Some("Super Potion") && i.event_flag == Some(1308)));
            assert!(r3.items.iter().any(|i| i.script == 7003 && i.label.as_deref() == Some("Revive") && i.event_flag == Some(1309)));

            let mut r4 = extract_zone_map_from_garcs_centered(261, enc, mm, gr, &[], None).unwrap();
            enrich_zone_items(&mut r4.items, Some(&tables), &item_names);
            assert!(r4.items.iter().any(|i| i.script == 7008 && i.label.as_deref() == Some("Great Ball") && i.event_flag == Some(1314)));
            assert!(r4.items.iter().any(|i| i.script == 7009 && i.label.as_deref() == Some("Antidote") && i.event_flag == Some(1315)));
            assert!(r4.items.iter().any(|i| i.script == 7010 && i.label.as_deref() == Some("Super Potion") && i.event_flag == Some(1316)));
            assert!(r4.items.iter().any(|i| i.script == 7011 && i.label.as_deref() == Some("Repel") && i.event_flag == Some(1317)));
            assert!(r4.items.iter().any(|i| i.script == 7012 && i.label.as_deref() == Some("Poison Barb") && i.event_flag == Some(1318)));
            assert!(r4.items.iter().any(|i| i.script == 7013 && i.label.as_deref() == Some("Net Ball") && i.event_flag == Some(1319)));
            assert!(r4.items.iter().any(|i| i.script == 7014 && i.label.as_deref() == Some("Ether") && i.event_flag == Some(1320)));
            for hi in r3.items.iter().chain(r4.items.iter()).filter(|i| i.kind == "Hidden" && (8000..=8999).contains(&i.script)) {
                assert!(hi.event_flag.is_some_and(|f| (1101..=1251).contains(&f)), "unexpected hidden flag {:?}", hi.event_flag);
            }
        }
    }

    #[test]
    fn real_rom_route8_overhang_separates_cliff_and_ocean_layers() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let r8 = extract_zone_map_from_garcs_centered(
            266,
            enc,
            mm,
            gr,
            &[],
            Some((536.0, 705.0)),
        )
        .expect("extract Route 8 centered on cliff overhang");

        let check_tile = |tx: i32, ref_y: f32, expected_tid: u8, expected_y: f32, tol: f32| {
            let wx = tx as f32 * 18.0 + 9.0;
            let wz = 705.0 * 18.0 + 9.0;
            assert_eq!(r8.tile_at_elevation(tx, 705, ref_y), expected_tid);
            let y = r8
                .ground_y_at_world_near(wx, wz, ref_y)
                .expect("expected sampled ground y");
            assert!(
                (y - expected_y).abs() <= tol,
                "tile ({tx}, 705) near {ref_y}: expected y near {expected_y}, got {y}"
            );
        };
        check_tile(535, 15.0, 1, 15.0, 2.0);
        check_tile(535, -237.5, 8, -237.55, 3.0);
        check_tile(536, 15.0, 1, 15.0, 2.0);
        check_tile(536, -239.5, 15, -239.50, 3.0);
    }

    #[test]
    fn real_rom_cyllage_gym_marks_climbing_wall_and_pads() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let cg = extract_zone_map_from_garcs_centered(160, enc, mm, gr, &[], None)
            .expect("extract Cyllage City Gym (zone 160)");

        assert!(!cg.climb_tiles.is_empty(), "Cyllage Gym should mark climb tiles");
        // Climbing wall faces (0x59) and blue climb pads (0x51..=0x54)
        for &(tx, ty) in &[(30, 32), (31, 31), (25, 31), (27, 29), (28, 28)] {
            assert!(
                cg.is_climb_tile(tx, ty),
                "expected ({tx}, {ty}) to be marked as climb tile in Cyllage Gym"
            );
        }
        // Normal stone stairs (0x8A -> 17) and flat gym floor (20/00) must NOT be marked as climb tiles
        assert!(!cg.is_climb_tile(32, 30), "stone stairs (32, 30) must not be climb tile");
        assert!(!cg.is_climb_tile(28, 32), "normal gym floor (28, 32) must not be climb tile");
    }

    #[test]
    fn real_rom_route10_yellow_flowers_ignore_underground_safety_plane() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let r10 = extract_zone_map_from_garcs_centered(268, enc, mm, gr, &[], Some((500.0, 543.0)))
            .expect("extract Route 10 (zone 268)");

        let road_y = r10.ground_y_at(500, 543).expect("road ground_y");
        assert!(
            (road_y - (-219.0)).abs() <= 2.5,
            "Route 10 road (500, 543) expected near -219.0, got {road_y}"
        );
        for &(tx, ty) in &[(502, 542), (503, 542)] {
            assert_eq!(r10.tile_at(tx, ty), 5, "expected Yellow Flowers (5) at ({tx}, {ty})");
            let fy = r10.ground_y_at(tx, ty).expect("yellow flower ground_y");
            assert!(
                (fy - (-217.0)).abs() <= 2.5,
                "Route 10 yellow flowers ({tx}, {ty}) expected near -217.0 (not -237.0 underground), got {fy}"
            );
            assert!(
                (fy - road_y).abs() <= 3.0,
                "Route 10 flowers ({fy}) and road ({road_y}) should align within 3 units"
            );
        }
    }

    #[test]
    fn real_rom_coumarine_gym_covers_upper_platforms() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let snap = extract_zone_map_from_garcs_centered(191, enc, mm, gr, &[], Some((46.0, 64.0)))
            .expect("extract Coumarine City Gym (zone 191)");

        assert!(snap.is_indoor);
        assert!(
            snap.width >= 20 && snap.height >= 20,
            "Coumarine Gym too small: {}x{}",
            snap.width,
            snap.height
        );
        let mut nearby_non_void = 0usize;
        for ty in 60..=68 {
            for tx in 42..=50 {
                if snap.tile_at(tx, ty) != 0 {
                    nearby_non_void += 1;
                }
            }
        }
        assert!(
            nearby_non_void > 0,
            "Coumarine Gym around (46, 64) must have extracted tiles (origin=({}, {}), size={}x{})",
            snap.origin_x,
            snap.origin_y,
            snap.width,
            snap.height
        );
        let max_y = snap
            .tile_y
            .iter()
            .copied()
            .filter(|y| y.is_finite())
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_y > 65.0,
            "Coumarine Gym must include upper multi-story platforms (max_y={max_y})"
        );
    }

    #[test]
    fn real_rom_lumiose_avenues_ignores_bogus_near_origin_rail_coords() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let bm = title.romfs_file_slice("a/0/2/4");

        let snap = extract_zone_map_from_garcs_full(67, enc, mm, gr, bm, &[], Some((0.0, 7.0)))
            .expect("extract Lumiose Avenues with bogus rail coords");
        assert_eq!((snap.origin_x, snap.origin_y), (40, 40));
        assert!(snap.width >= 160 && snap.height >= 160);
        let non_void = snap.tiles_hex.as_bytes().iter().filter(|&&b| b != b'0').count();
        assert!(non_void > 2000, "expected real Lumiose Avenues tiles, got {non_void}");
    }
}
