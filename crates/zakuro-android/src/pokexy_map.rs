//! Gen 6 Kalos Overhead Cartography Map extractor (`a/0/1/2` encdata/ZO, `a/0/4/2` mapMatrix, `a/0/4/1` mapGR).
//! Uses zero-copy RomFS slicing + strict bounds checks so only the active zone's tiles and entities are decoded.

use crate::garc::GarcIndex;
use crate::pokexy_dex::{cached_zone_names, try_decompress_lz11};
use serde::Serialize;
use std::borrow::Cow;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::RwLock;

static LIVE_ZONE_MAP: RwLock<Option<ZoneMapSnapshot>> = RwLock::new(None);
static CACHED_ZONE_ID: AtomicI32 = AtomicI32::new(-1);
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

pub fn zone_map_json() -> String {
    let guard = LIVE_ZONE_MAP.read().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(snap) => serde_json::to_string(snap).unwrap_or_else(|_| "{}".to_owned()),
        None => serde_json::json!({ "zone_id": -1 }).to_string(),
    }
}

pub fn request_zone_map(zone_id: i32) {
    if zone_id >= 0 {
        REQUESTED_ZONE_ID.store(zone_id, Ordering::Release);
    }
}

pub fn clear() {
    CACHED_ZONE_ID.store(-1, Ordering::Release);
    REQUESTED_ZONE_ID.store(-1, Ordering::Release);
    *LIVE_ZONE_MAP.write().unwrap_or_else(|e| e.into_inner()) = None;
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

/// Maps 4-byte Gen 6 GR tile permission tuple `[b0, b1, b2, b3]` into compact terrain class IDs (`0..=18`).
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
        0x69 | 0x6A | 0x6C | 0x8B | 0x8C | 0x93 => 17, // Stairs / grind rail
        0xD5 | 0xDB | 0xDD => 18,                     // PC / Mart / Interactive terminal
        _ => {
            if matches!(b2, 0x0E | 0x0F | 0x3A | 0x3B) {
                8
            } else if b2 == 0x05 {
                15
            } else if (b0 & 1) != 0 {
                2 // Solid wall / obstacle
            } else {
                1 // Walkable ground / path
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
    if lower.contains("center") || lower.contains("pokémon center") {
        "Center"
    } else if lower.contains("cave")
        || lower.contains("cavern")
        || lower.contains("tunnel")
        || lower.contains("chamber")
        || lower.contains("frost")
        || lower.contains("glittering")
        || lower.contains("terminus")
    {
        "Cave"
    } else if lower.contains("route")
        || lower.contains("city")
        || lower.contains("town")
        || lower.contains("village")
        || lower.contains("league")
    {
        "Route"
    } else {
        "Door"
    }
}

fn zone_display_name(zone_id: u16, zonedata: Option<&[u8]>, zone_names: &[String]) -> String {
    if let Some(name) = zone_names.get(zone_id as usize).filter(|s| !s.is_empty()) {
        return name.clone();
    }
    if let Some(zd) = zonedata {
        let off = (zone_id as usize) * 56 + 0x1C;
        if let (Some(&lo), Some(&hi_raw)) = (zd.get(off), zd.get(off + 1)) {
            let parent = (lo as usize) | (((hi_raw & 1) as usize) << 8);
            if let Some(name) = zone_names.get(parent).filter(|s| !s.is_empty()) {
                return name.clone();
            }
        }
    }
    format!("Kalos Zone #{zone_id:03}")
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

#[allow(clippy::too_many_arguments)]
fn parse_zone_entities(
    data: &[u8],
    zonedata: Option<&[u8]>,
    zone_names: &[String],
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
        let x = u16::from_le_bytes([rec[8], rec[9]]);
        let y = u16::from_le_bytes([rec[10], rec[11]]);
        if x < 1024 && y < 1024 && script != 0 {
            let kind = if script >= 8000 { "Hidden" } else { "Interact" };
            let target = if script >= 8000 { &mut *items } else { &mut *npcs };
            target.push(MapPoint {
                x,
                y,
                script,
                model: 0,
                kind,
            });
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
        let dest_name = zone_display_name(dest_zone, zonedata, zone_names);
        let kind = classify_warp_kind(&dest_name);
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
    let enc_idx = GarcIndex::parse(encdata).ok()?;
    let zonedata = entry_decoded(encdata, &enc_idx, 0);
    let zo_raw = entry_decoded(encdata, &enc_idx, zone_id as usize + 1)?;
    let zo = unpack_mini(&zo_raw, *b"ZO")?;
    let zd_entry = zo.first()?;
    if zd_entry.len() < 0x38 {
        return None;
    }
    let matrix_id = u16::from_le_bytes([zd_entry[4], zd_entry[5]]);

    let mut warps = Vec::new();
    let mut trainers = Vec::new();
    let mut items = Vec::new();
    let mut npcs = Vec::new();
    if let Some(ent_bytes) = zo.get(1) {
        parse_zone_entities(
            ent_bytes,
            zonedata.as_deref(),
            zone_names,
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
    let mw = (u16::from_le_bytes([mm0[4], mm0[5]]) as usize).clamp(1, 16);
    let mh = (u16::from_le_bytes([mm0[6], mm0[7]]) as usize).clamp(1, 16);
    let gw = mw * 40;
    let gh = mh * 40;
    let mut grid = vec![0u8; gw * gh];

    let gr_idx = GarcIndex::parse(map_gr).ok()?;
    for cy in 0..mh {
        for cx in 0..mw {
            let pos = 8 + (cy * mw + cx) * 2;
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
                    let gx = cx * 40 + tx;
                    let gy = cy * 40 + ty;
                    grid[gy * gw + gx] = classify_xy_tile(t[0], t[1], t[2], t[3]);
                }
            }
        }
    }

    // Border wall pass: convert void cells directly adjacent to walkable terrain into solid cliff/wall outlines (2)
    let orig = grid.clone();
    for y in 0..gh {
        for x in 0..gw {
            if orig[y * gw + x] != 0 {
                continue;
            }
            let has_floor = (x > 0 && !matches!(orig[y * gw + x - 1], 0 | 2))
                || (x + 1 < gw && !matches!(orig[y * gw + x + 1], 0 | 2))
                || (y > 0 && !matches!(orig[(y - 1) * gw + x], 0 | 2))
                || (y + 1 < gh && !matches!(orig[(y + 1) * gw + x], 0 | 2));
            if has_floor {
                grid[y * gw + x] = 2;
            }
        }
    }

    // Tight crop around non-void tiles & map entities with 2-tile padding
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
    for w in &warps {
        let wx = (w.x.floor() as isize).clamp(0, (gw - 1) as isize) as usize;
        let wy = (w.y.floor() as isize).clamp(0, (gh - 1) as isize) as usize;
        min_x = min_x.min(wx);
        min_y = min_y.min(wy);
        max_x = max_x.max(wx);
        max_y = max_y.max(wy);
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

    let name = zone_display_name(zone_id, zonedata.as_deref(), zone_names);
    Some(ZoneMapSnapshot {
        zone_id,
        name,
        map_matrix: matrix_id,
        origin_x: min_x as u16,
        origin_y: min_y as u16,
        width: crop_w as u16,
        height: crop_h as u16,
        tiles_hex,
        warps,
        trainers,
        items,
        npcs,
    })
}

/// Refreshes the cached overhead cartography map when active `zone_id` changes or a zone is requested.
pub fn sync_zone_map(title: &zakuro_fs::Title, active_zone: i32) {
    let req = REQUESTED_ZONE_ID.swap(-1, Ordering::AcqRel);
    let target = if req >= 0 { req } else { active_zone };
    if target < 0 || CACHED_ZONE_ID.load(Ordering::Acquire) == target {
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
    if let Some(snap) =
        extract_zone_map_from_garcs(target as u16, encdata, map_matrix, map_gr, &zone_names)
    {
        CACHED_ZONE_ID.store(target, Ordering::Release);
        *LIVE_ZONE_MAP.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
    } else {
        CACHED_ZONE_ID.store(target, Ordering::Release);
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
}
