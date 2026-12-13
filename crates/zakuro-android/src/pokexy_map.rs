//! Gen 6 Kalos Overhead Cartography Map extractor (`a/0/1/2` encdata/ZO, `a/0/4/2` mapMatrix, `a/0/4/1` mapGR).
//! Uses zero-copy RomFS slicing + strict bounds checks so only the active zone's tiles and entities are decoded.

use crate::garc::GarcIndex;
use crate::pokexy_dex::{cached_loc_names, cached_zone_names, try_decompress_lz11};
use serde::Serialize;
use std::borrow::Cow;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::RwLock;

static LIVE_ZONE_MAP: RwLock<Option<ZoneMapSnapshot>> = RwLock::new(None);
static LIVE_ZONE_MAP_JSON: RwLock<String> = RwLock::new(String::new());
static CACHED_ZONE_ID: AtomicI32 = AtomicI32::new(-1);
static CACHED_CHUNK_KEY: AtomicI32 = AtomicI32::new(-1);
static REQUESTED_ZONE_ID: AtomicI32 = AtomicI32::new(-1);

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MapWarp {
    pub x: f32,
    pub y: f32,
    pub w: i16,
    pub h: i16,
    pub dest_zone: u16,
    pub dest_name: String,
    pub kind: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MapTrainer {
    pub x: u16,
    pub y: u16,
    pub dir: u8,
    pub sight: u8,
    pub id: u16,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MapPoint {
    pub x: u16,
    pub y: u16,
    pub script: u16,
    pub model: u16,
    pub kind: &'static str,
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
    pub warps: Vec<MapWarp>,
    pub trainers: Vec<MapTrainer>,
    pub items: Vec<MapPoint>,
    pub npcs: Vec<MapPoint>,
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
        0x24 => 14,                                   // Cave floor
        0x02 | 0x07 => 15,                            // Sand / deep sand
        0x04 | 0x2D | 0x33 | 0x34 | 0x91 => 16,       // Ice / snow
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
    if coll.len() < 0x50 || &coll[0..4] != b"coll" {
        return;
    }
    let f32_at = |off: usize| -> f32 {
        f32::from_le_bytes([coll[off], coll[off + 1], coll[off + 2], coll[off + 3]])
    };
    let mut v_start = None;
    let mut o = 0x20usize;
    while o + 48 <= coll.len() {
        if f32_at(o + 12) == 1.0 && f32_at(o + 28) == 1.0 && f32_at(o + 44) == 1.0 {
            v_start = Some(o);
            break;
        }
        o += 16;
    }
    let Some(mut cur) = v_start else {
        return;
    };
    while cur + 48 <= coll.len() {
        let w0 = f32_at(cur + 12);
        let w1 = f32_at(cur + 28);
        let w2 = f32_at(cur + 44);
        if w0 == 1.0 && w1 == 1.0 && w2 == 1.0 {
            let (x0, y0, z0) = (f32_at(cur), f32_at(cur + 4), f32_at(cur + 8));
            let (x1, y1, z1) = (f32_at(cur + 16), f32_at(cur + 20), f32_at(cur + 24));
            let (x2, y2, z2) = (f32_at(cur + 32), f32_at(cur + 36), f32_at(cur + 40));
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
                items.push(MapPoint {
                    x,
                    y,
                    script,
                    model: 0,
                    kind: "Hidden",
                });
            } else {
                let kind = if fw >= 2 || fh >= 2 || u2 == 4 {
                    "Billboard"
                } else {
                    "Sign"
                };
                npcs.push(MapPoint {
                    x,
                    y,
                    script,
                    model: fw,
                    kind,
                });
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
            trainers.push(MapTrainer {
                x,
                y,
                dir: dir_from_npc(face_dir, deg),
                sight: sight as u8,
                id,
            });
        } else if (7000..=7999).contains(&script) || model == 0x001D {
            items.push(MapPoint {
                x,
                y,
                script,
                model,
                kind: "Item",
            });
        } else {
            npcs.push(MapPoint {
                x,
                y,
                script,
                model,
                kind: "NPC",
            });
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
        });
    }

    let _ = cur.saturating_add((trig1_count + trig2_count) * 0x18);
}

/// Extracts a compact, tight-cropped `ZoneMapSnapshot` from X/Y GARC archives.
pub fn extract_zone_map_from_garcs(
    zone_id: u16,
    encdata: &[u8],
    map_matrix: &[u8],
    map_gr: &[u8],
    zone_names: &[String],
) -> Option<ZoneMapSnapshot> {
    extract_zone_map_from_garcs_centered(zone_id, encdata, map_matrix, map_gr, zone_names, None)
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

    let max_tile_x = (real_mw * 40) as f32;
    let max_tile_y = (real_mh * 40) as f32;
    let (cx0, cx1, cy0, cy1) = if real_mw <= 5 && real_mh <= 5 {
        (0, real_mw - 1, 0, real_mh - 1)
    } else {
        let valid_player = player_tile.filter(|(px, py)| {
            px.is_finite()
                && py.is_finite()
                && *px >= 0.0
                && *px < max_tile_x
                && *py >= 0.0
                && *py < max_tile_y
        });
        let focus = if let Some((px, py)) = valid_player {
            (px, py)
        } else {
            let mut sum_x = 0.0f32;
            let mut sum_y = 0.0f32;
            let mut cnt = 0usize;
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
            if cnt > 0 {
                (sum_x / cnt as f32, sum_y / cnt as f32)
            } else {
                let mut first_valid = (20.0f32, 20.0f32);
                'outer: for cy in 0..real_mh {
                    for cx in 0..real_mw {
                        let pos = 8 + (cy * real_mw + cx) * 2;
                        if let Some(id_bytes) = mm0.get(pos..pos + 2) {
                            let gr_id = u16::from_le_bytes([id_bytes[0], id_bytes[1]]);
                            if gr_id != 0xFFFF {
                                first_valid = (cx as f32 * 40.0 + 20.0, cy as f32 * 40.0 + 20.0);
                                break 'outer;
                            }
                        }
                    }
                }
                first_valid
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
            for ty in 0..th {
                for tx in 0..tw {
                    let t_off = 4 + (ty * tw + tx) * 4;
                    let Some(t) = tile_hdr.get(t_off..t_off + 4) else {
                        continue;
                    };
                    let gx = (cx - cx0) * 40 + tx;
                    let gy = (cy - cy0) * 40 + ty;
                    grid[gy * gw + gx] = classify_xy_tile(t[0], t[1], t[2], t[3]);
                }
            }
            if let Some(coll) = gr.get(2) {
                mark_coll_stairs(
                    coll,
                    &mut grid,
                    gw,
                    gh,
                    (cx - cx0) * 40,
                    (cy - cy0) * 40,
                );
            }
        }
    }

    // Outdoor Lamp Post & Plaza Fountain detection (before 5-ring tree dilation)
    if !cur_is_indoor {
        let raw_grid = grid.clone();
        let is_walkable_plaza = |v: u8| matches!(v, 1 | 20 | 23 | 21 | 24);
        let is_walkable_cardinal = |v: u8| matches!(v, 1 | 20 | 23);
        let mut visited = vec![false; gw * gh];
        let mut queue = Vec::new();
        let mut comp = Vec::new();
        let mut border_seen = Vec::new();

        for sy in 1..gh.saturating_sub(1) {
            for sx in 1..gw.saturating_sub(1) {
                let start = sy * gw + sx;
                if visited[start] || !matches!(raw_grid[start], 0 | 2) {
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
                        if matches!(nv, 0 | 2) {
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
                    npcs.push(MapPoint {
                        x: center_x,
                        y: center_y,
                        script: span,
                        model: 0,
                        kind: "Fountain",
                    });
                }
            }
        }
    }

    // Border & outdoor forest/cliff dilation pass:
    // - Indoor maps: 1-tile boundary wall around walkable space
    // - Outdoor towns/routes/caves: 5-ring BFS dilation so surrounding walls/forests fill naturally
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

    // Paint green lawn foundations (19) matching true outdoor building footprints
    if !cur_is_indoor {
        for w in &warps {
            let (rx, ry_top) = if matches!(w.kind, "Center" | "Mart" | "Gate" | "Lab")
                || w.kind.starts_with("Store:")
            {
                (2isize, -3isize)
            } else if w.kind == "Door"
                || w.kind.starts_with("Gym")
                || w.kind.starts_with("Landmark:")
                || w.kind.starts_with("Unique:")
            {
                (3isize, -4isize)
            } else {
                continue;
            };
            let lwx = w.x.floor() as isize - base_tile_x as isize;
            let lwy = w.y.floor() as isize - base_tile_y as isize;
            for dy in ry_top..=0isize {
                for dx in -rx..=rx {
                    let gx = lwx + dx;
                    let gy = lwy + dy;
                    if gx >= 0 && gx < gw as isize && gy >= 0 && gy < gh as isize {
                        let cell = &mut grid[(gy as usize) * gw + (gx as usize)];
                        if matches!(*cell, 0 | 2) {
                            *cell = 19;
                        }
                    }
                }
            }
        }
        if zone_id == 53 {
            let lcx = 443isize - base_tile_x as isize;
            let lcy = 569isize - base_tile_y as isize;
            if lcx >= 0 && lcx < gw as isize && lcy >= 0 && lcy < gh as isize {
                for dy in -3isize..=0isize {
                    for dx in -2isize..=2isize {
                        let gx = lcx + dx;
                        let gy = lcy + dy;
                        if gx >= 0 && gx < gw as isize && gy >= 0 && gy < gh as isize {
                            let cell = &mut grid[(gy as usize) * gw + (gx as usize)];
                            if matches!(*cell, 0 | 2) {
                                *cell = 19;
                            }
                        }
                    }
                }
                npcs.push(MapPoint {
                    x: 443,
                    y: 569,
                    kind: "BgBldg",
                    model: 8,
                    script: 0,
                });
            }
        }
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
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let v = grid[y * gw + x];
            tiles_hex.push(HEX[(v >> 4) as usize] as char);
            tiles_hex.push(HEX[(v & 0x0F) as usize] as char);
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
        warps,
        trainers,
        items,
        npcs,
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
        Some((px, py)) if px.is_finite() && py.is_finite() && px >= 0.0 && py >= 0.0 => {
            let cx = ((px as i32) / 40).clamp(0, 255);
            let cy = ((py as i32) / 40).clamp(0, 255);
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
    let zone_names = cached_zone_names();
    if let Some(snap) = extract_zone_map_from_garcs_centered(
        target as u16,
        encdata,
        map_matrix,
        map_gr,
        &zone_names,
        player_tile,
    ) {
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
}
