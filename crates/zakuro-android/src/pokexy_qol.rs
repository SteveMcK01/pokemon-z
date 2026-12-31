//! Live in-memory Gen 6 RomFS/GARC QoL patcher for Pokémon X & Y:
//! - Trade Evolution Fixes (`a/2/1/5`, EvolutionSet6)
//! - Gotta Catch 'Em All! (`a/0/1/2`, version exclusives + starters + fossils + mythicals)

use crate::garc::{rebuild_garc_with_replacements, GarcIndex};
use crate::pokexy_bch::{compress_lz11, decompress_lz11};
use crate::pokexy_config::PokeZConfig;
use std::collections::BTreeMap;
use std::path::Path;

pub const TITLE_POKEMON_X: u64 = 0x0004_0000_0005_5D00;
pub const TITLE_POKEMON_Y: u64 = 0x0004_0000_0005_5E00;

const EVO_ENTRY_SIZE: usize = 6;
const EVO_SLOTS: usize = 8;
const EVO_FILE_SIZE: usize = EVO_ENTRY_SIZE * EVO_SLOTS; // 48 bytes

fn read_evo_slot(entry: &[u8], slot: usize) -> (u16, u16, u16) {
    let off = slot * EVO_ENTRY_SIZE;
    let method = u16::from_le_bytes([entry[off], entry[off + 1]]);
    let arg = u16::from_le_bytes([entry[off + 2], entry[off + 3]]);
    let species = u16::from_le_bytes([entry[off + 4], entry[off + 5]]);
    (method, arg, species)
}

fn write_evo_slot(entry: &mut [u8], slot: usize, method: u16, arg: u16, species: u16) {
    let off = slot * EVO_ENTRY_SIZE;
    entry[off..off + 2].copy_from_slice(&method.to_le_bytes());
    entry[off + 2..off + 4].copy_from_slice(&arg.to_le_bytes());
    entry[off + 4..off + 6].copy_from_slice(&species.to_le_bytes());
}

fn first_empty_evo_slot(entry: &[u8]) -> Option<usize> {
    (0..EVO_SLOTS).find(|&s| read_evo_slot(entry, s).0 == 0)
}

/// Replaces Pokémon X/Y trade evolution methods in `a/2/1/5` so every Pokémon is evolvable offline.
pub fn patch_trade_evolutions(garc_data: &mut [u8]) -> Result<usize, String> {
    let index = GarcIndex::parse(garc_data)?;
    let count = index.entries().len();
    let mut patched = 0usize;

    for i in 0..count {
        let Some(entry) = index.entry_slice_mut(garc_data, i) else {
            continue;
        };
        if entry.len() != EVO_FILE_SIZE {
            continue;
        }
        let mut changed = false;
        for slot in 0..EVO_SLOTS {
            let (method, arg, species) = read_evo_slot(entry, slot);
            if method == 0 || species == 0 {
                continue;
            }
            match method {
                5 => {
                    // Pure Trade -> Level Up at Lv. 36
                    write_evo_slot(entry, slot, 4, 36, species);
                    changed = true;
                }
                6 => {
                    // Trade holding item -> Level Up holding item (Day + Night) or Use Item fallback
                    if let Some(empty) = first_empty_evo_slot(entry) {
                        write_evo_slot(entry, slot, 19, arg, species);
                        write_evo_slot(entry, empty, 20, arg, species);
                    } else {
                        write_evo_slot(entry, slot, 8, arg, species);
                    }
                    changed = true;
                }
                7 => {
                    // Trade for counterpart (Karrablast <-> Shelmet) -> Level Up w/ party counterpart + Lv. 36 fallback
                    write_evo_slot(entry, slot, 22, arg, species);
                    if let Some(empty) = first_empty_evo_slot(entry) {
                        write_evo_slot(entry, empty, 4, 36, species);
                    }
                    changed = true;
                }
                28 => {
                    // Inkay 3DS upside-down gyro -> also allow regular Level Up @ Lv. 30
                    let has_lv = (0..EVO_SLOTS).any(|s| read_evo_slot(entry, s).0 == 4);
                    if !has_lv {
                        if let Some(empty) = first_empty_evo_slot(entry) {
                            write_evo_slot(entry, empty, 4, 30, species);
                            changed = true;
                        }
                    }
                }
                _ => {}
            }
        }
        if changed {
            patched += 1;
        }
    }
    Ok(patched)
}

const ENC_DATA_BYTES: usize = 0x178; // 94 slots * 4 bytes

/// Version-exclusive pairs: `(Pokemon X species, Pokemon Y species)`.
const VERSION_EXCLUSIVES: &[(u16, u16)] = &[
    (120, 90),  // Staryu <-> Shellder
    (121, 91),  // Starmie <-> Cloyster
    (127, 214), // Pinsir <-> Heracross
    (228, 309), // Houndour <-> Electrike
    (229, 310), // Houndoom <-> Manectric
    (261, 509), // Poochyena <-> Purrloin
    (262, 510), // Mightyena <-> Liepard
    (304, 246), // Aron <-> Larvitar
    (305, 247), // Lairon <-> Pupitar
    (539, 538), // Sawk <-> Throh
    (684, 682), // Swirlix <-> Spritzee
    (692, 690), // Clauncher <-> Skrelp
    (693, 691), // Clawitzer <-> Dragalge
];

const NON_HORDE_HABITATS: &[(usize, usize)] = &[
    (0, 12),  // Tall Grass
    (12, 24), // Yellow Flowers
    (24, 36), // Purple Flowers
    (36, 48), // Red Flowers
    (48, 60), // Rough Terrain / Cave / Dark Grass
    (60, 65), // Surf
    (65, 70), // Rock Smash
    (70, 73), // Old Rod
    (73, 76), // Good Rod
    (76, 79), // Super Rod
];

const HORDE_HABITATS: &[(usize, usize)] = &[(79, 84), (84, 89), (89, 94)];

fn read_enc_slot(ed: &[u8], slot: usize) -> (u16, u8, u8) {
    let off = slot * 4;
    let raw = u16::from_le_bytes([ed[off], ed[off + 1]]);
    (raw & 0x7FF, ed[off + 2], ed[off + 3])
}

fn write_enc_slot(ed: &mut [u8], slot: usize, species: u16, form: u16, min_lv: u8, max_lv: u8) {
    let off = slot * 4;
    let word = (species & 0x7FF) | ((form & 0x1F) << 11);
    ed[off..off + 2].copy_from_slice(&word.to_le_bytes());
    ed[off + 2] = min_lv;
    ed[off + 3] = max_lv;
}

fn find_enc_table_offset(buf: &[u8]) -> Option<usize> {
    if buf.starts_with(b"ZO") {
        if buf.len() < 0x18 {
            return None;
        }
        let n_sec = u16::from_le_bytes([buf[2], buf[3]]) as usize;
        if n_sec < 4 {
            return None;
        }
        let sec3_start = u32::from_le_bytes([buf[0x10], buf[0x11], buf[0x12], buf[0x13]]) as usize;
        let sec3_end = u32::from_le_bytes([buf[0x14], buf[0x15], buf[0x16], buf[0x17]]) as usize;
        if sec3_end > buf.len() || sec3_end < sec3_start.checked_add(0x10 + ENC_DATA_BYTES)? {
            return None;
        }
        return Some(sec3_start + 0x10);
    }

    // Never interpret raw LZ11 compressed bytes as an uncompressed container header.
    if buf.first() == Some(&0x11) || buf.len() < 0x14 {
        return None;
    }
    let rel = u32::from_le_bytes([buf[0x10], buf[0x11], buf[0x12], buf[0x13]]) as usize;
    let ed_off = rel.checked_add(0x10)?;
    if ed_off + ENC_DATA_BYTES > buf.len() {
        return None;
    }
    Some(ed_off)
}

/// Patches `a/0/1/2` encounter data so all X/Y exclusives, starters, fossils, and Kalos mythicals appear in-game.
pub fn patch_catch_em_all(garc_data: &mut Vec<u8>, is_pokemon_y: bool) -> Result<usize, String> {
    let mut decoded_entries: BTreeMap<usize, (Vec<u8>, bool, usize, bool)> = BTreeMap::new();
    {
        let index = GarcIndex::parse(garc_data)?;
        let count = index.entries().len();
        for i in 0..count {
            let Some(raw) = index.entry_slice(garc_data, i) else {
                continue;
            };
            if raw.first() == Some(&0x11) {
                let Some(decoded) = decompress_lz11(raw, 4 * 1024 * 1024) else {
                    continue;
                };
                if !decoded.starts_with(b"ZO") {
                    continue;
                }
                let Some(ed_off) = find_enc_table_offset(&decoded) else {
                    continue;
                };
                decoded_entries.insert(i, (decoded, true, ed_off, false));
            } else {
                // Skip master ZoneData table (multiple of 56 bytes, not a ZO container).
                if !raw.starts_with(b"ZO") && raw.len() >= 56 && raw.len() % 56 == 0 {
                    continue;
                }
                let Some(ed_off) = find_enc_table_offset(raw) else {
                    continue;
                };
                decoded_entries.insert(i, (raw.to_vec(), false, ed_off, false));
            }
        }
    }

    let mut patched_zones = 0usize;
    let mut early_zones = Vec::<usize>::new();
    let mut mid_zones = Vec::<usize>::new();
    let mut mid_rock_or_cave = Vec::<usize>::new();
    let mut late_zones = Vec::<usize>::new();

    for (&i, (buf, _is_lz11, ed_off, modified)) in &mut decoded_entries {
        let ed = &mut buf[*ed_off..*ed_off + ENC_DATA_BYTES];
        let mut zone_changed = false;

        // 1. Mirror version exclusives across all regular habitats
        for &(start, end) in NON_HORDE_HABITATS {
            for &(x_sp, y_sp) in VERSION_EXCLUSIVES {
                let (native, other) = if is_pokemon_y { (y_sp, x_sp) } else { (x_sp, y_sp) };
                let has_native = (start..end).any(|s| read_enc_slot(ed, s).0 == native);
                let has_other = (start..end).any(|s| read_enc_slot(ed, s).0 == other);
                if has_native && !has_other {
                    // Replace a duplicate of `native`, else the last non-empty slot in the habitat.
                    let native_slots: Vec<usize> = (start..end)
                        .filter(|&s| read_enc_slot(ed, s).0 == native)
                        .collect();
                    let target = if native_slots.len() >= 2 {
                        Some(*native_slots.last().unwrap())
                    } else {
                        (start..end).rev().find(|&s| read_enc_slot(ed, s).0 != 0)
                    };
                    if let Some(slot) = target {
                        let (_, lo, hi) = read_enc_slot(ed, slot);
                        write_enc_slot(ed, slot, other, 0, lo, hi);
                        zone_changed = true;
                    }
                }
            }
        }

        // 2. Mix Version-Exclusive Hordes (e.g. Seviper/Zangoose-style or Houndour/Electrike hordes)
        for &(start, end) in HORDE_HABITATS {
            for &(x_sp, y_sp) in VERSION_EXCLUSIVES {
                let (native, other) = if is_pokemon_y { (y_sp, x_sp) } else { (x_sp, y_sp) };
                let all_native = (start..end).all(|s| read_enc_slot(ed, s).0 == native);
                if all_native {
                    for s in (start + 3)..end {
                        let (_, lo, hi) = read_enc_slot(ed, s);
                        write_enc_slot(ed, s, other, 0, lo, hi);
                    }
                    zone_changed = true;
                }
            }
        }

        // Categorize zone by grass/terrain levels for Starter / Fossil / Mythical seeding
        if let Some((sp, lo, _)) = (0..60)
            .map(|s| read_enc_slot(ed, s))
            .find(|(sp, _, _)| *sp != 0)
        {
            let _ = sp;
            if lo <= 12 && read_enc_slot(ed, 11).0 != 0 {
                early_zones.push(i);
            } else if (13..=41).contains(&lo) && read_enc_slot(ed, 11).0 != 0 {
                mid_zones.push(i);
            } else if lo >= 42 && read_enc_slot(ed, 11).0 != 0 {
                late_zones.push(i);
            }
        }
        if (65..70).any(|s| read_enc_slot(ed, s).0 != 0) || read_enc_slot(ed, 59).0 != 0 {
            mid_rock_or_cave.push(i);
        }

        if zone_changed {
            *modified = true;
            patched_zones += 1;
        }
    }

    // 3. Seed Starters, Torchic, Fossils, Opposite Box Legendary, and Kalos Mythicals into rare tail slots
    let early_seeds: &[u16] = &[650, 653, 656, 1, 4, 7, 255]; // Chespin, Fennekin, Froakie, Kanto Trio, Torchic
    for (idx, &species) in early_seeds.iter().enumerate() {
        if early_zones.is_empty() {
            break;
        }
        let ei = early_zones[idx % early_zones.len()];
        if let Some((buf, _is_lz11, ed_off, modified)) = decoded_entries.get_mut(&ei) {
            let ed = &mut buf[*ed_off..*ed_off + ENC_DATA_BYTES];
            let slot = (11usize.saturating_sub(idx / early_zones.len())).max(6);
            let (_, lo, hi) = read_enc_slot(ed, slot);
            if lo > 0 {
                write_enc_slot(ed, slot, species, 0, lo, hi);
                *modified = true;
                patched_zones += 1;
            }
        }
    }

    let fossil_seeds: &[u16] = &[696, 698, 138, 140, 142, 345, 347, 408, 410, 564, 566];
    for (idx, &species) in fossil_seeds.iter().enumerate() {
        if mid_rock_or_cave.is_empty() {
            break;
        }
        let ei = mid_rock_or_cave[idx % mid_rock_or_cave.len()];
        if let Some((buf, _is_lz11, ed_off, modified)) = decoded_entries.get_mut(&ei) {
            let ed = &mut buf[*ed_off..*ed_off + ENC_DATA_BYTES];
            let candidates = [69usize, 68, 59, 58];
            if let Some(&slot) = candidates.iter().find(|&&s| read_enc_slot(ed, s).0 != 0) {
                let (_, lo, hi) = read_enc_slot(ed, slot);
                write_enc_slot(ed, slot, species, 0, lo, hi);
                *modified = true;
                patched_zones += 1;
            }
        }
    }

    let opp_box = if is_pokemon_y { 716 } else { 717 }; // Xerneas in Y, Yveltal in X
    let late_seeds: &[u16] = &[719, 720, 721, opp_box]; // Diancie, Hoopa, Volcanion, Opposite Cover Legendary
    for (idx, &species) in late_seeds.iter().enumerate() {
        if late_zones.is_empty() {
            break;
        }
        let ei = late_zones[idx % late_zones.len()];
        if let Some((buf, _is_lz11, ed_off, modified)) = decoded_entries.get_mut(&ei) {
            let ed = &mut buf[*ed_off..*ed_off + ENC_DATA_BYTES];
            let slot = (11usize.saturating_sub(idx / late_zones.len())).max(7);
            let (_, lo, hi) = read_enc_slot(ed, slot);
            if lo > 0 {
                write_enc_slot(ed, slot, species, 0, lo, hi);
                *modified = true;
                patched_zones += 1;
            }
        }
    }

    // 4. Seed Friend Safari-exclusive Gen 1–6 species across mid/late routes so every species is catchable offline
    let safari_seeds: &[u16] = &[
        35, 37, 46, 48, 56, 58, 77, 86, 88, 96, 98, 113, 114, 125, 126, 175, 177, 190, 191, 203,
        204, 231, 236, 273, 285, 322, 331, 355, 357, 361, 363, 374, 403, 422, 436, 442, 506, 517,
        519, 522, 529, 535, 540, 548, 556, 572, 585, 595, 599, 627, 629, 636,
    ];
    let safari_targets: Vec<usize> = mid_zones
        .iter()
        .chain(late_zones.iter())
        .chain(mid_rock_or_cave.iter())
        .copied()
        .collect();
    if !safari_targets.is_empty() {
        for (idx, &species) in safari_seeds.iter().enumerate() {
            let ei = safari_targets[idx % safari_targets.len()];
            if let Some((buf, _is_lz11, ed_off, modified)) = decoded_entries.get_mut(&ei) {
                let ed = &mut buf[*ed_off..*ed_off + ENC_DATA_BYTES];
                let slot = 8 + ((idx / safari_targets.len()) % 3); // slots 8..=10, preserving 11 and rare starters/legendaries
                let (_, lo, hi) = read_enc_slot(ed, slot);
                if lo > 0 {
                    write_enc_slot(ed, slot, species, 0, lo, hi);
                    *modified = true;
                    patched_zones += 1;
                }
            }
        }
    }

    let mut replacements: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    for (ei, (buf, is_lz11, _ed_off, modified)) in decoded_entries {
        if !modified {
            continue;
        }
        if is_lz11 {
            let comp = compress_lz11(&buf);
            if decompress_lz11(&comp, buf.len() + 64).as_deref() != Some(buf.as_slice()) {
                return Err(format!("LZ11 round-trip verification failed for a/0/1/2[{ei}]"));
            }
            replacements.insert(ei, comp);
        } else {
            replacements.insert(ei, buf);
        }
    }

    if !replacements.is_empty() {
        *garc_data = rebuild_garc_with_replacements(garc_data, &replacements)?;
    }

    Ok(patched_zones)
}

/// Applies active Pokémon X/Y QoL, Grayscale 3D Custom Boy, and 3D Skateboard GARC overrides directly in memory at ROM boot.
pub fn apply_romfs_qol(title: &mut zakuro_fs::Title, mod_dir: Option<&Path>, cfg: &PokeZConfig) {
    let pid = title.program_id();
    if pid != TITLE_POKEMON_X && pid != TITLE_POKEMON_Y {
        return;
    }
    let is_y = pid == TITLE_POKEMON_Y;
    let mut overrides: Vec<(String, Vec<u8>)> = Vec::new();

    if cfg.trade_evo_fixes {
        if let Some(mut evo_bytes) = title.read_romfs_file("a/2/1/5") {
            match patch_trade_evolutions(&mut evo_bytes) {
                Ok(n) => {
                    log::info!("QoL: patched {n} Trade Evolution entries in a/2/1/5");
                    overrides.push(("a/2/1/5".to_owned(), evo_bytes));
                }
                Err(e) => log::warn!("QoL: trade evolution patch skipped: {e}"),
            }
        }
    }

    if cfg.catch_em_all {
        if let Some(mut enc_bytes) = title.read_romfs_file("a/0/1/2") {
            match patch_catch_em_all(&mut enc_bytes, is_y) {
                Ok(n) => {
                    log::info!("QoL: patched {n} encounter tables in a/0/1/2 (Gotta Catch 'Em All!)");
                    overrides.push(("a/0/1/2".to_owned(), enc_bytes));
                }
                Err(e) => log::warn!("QoL: Catch 'Em All patch skipped: {e}"),
            }
        }
    }

    overrides.extend(crate::pokexy_custom_boy::apply_custom_boy_and_skateboard(title, cfg));

    if !overrides.is_empty() {
        let (paths, bufs): (Vec<String>, Vec<Vec<u8>>) = overrides.into_iter().unzip();
        let override_refs: Vec<(&str, Vec<u8>)> =
            paths.iter().map(String::as_str).zip(bufs).collect();
        match title.lay_mods_and_memory(mod_dir, &override_refs) {
            Ok(Some(changes)) => log::info!(
                "QoL: layered RomFS active ({} replaced, {} patched, {} added)",
                changes.replaced,
                changes.patched,
                changes.added
            ),
            Ok(None) => {}
            Err(e) => log::warn!("QoL: failed to install RomFS overrides: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::garc::tests::build_test_garc;

    #[test]
    fn patches_all_trade_evolution_variants() {
        // Entry 0: Pure trade (Kadabra->Alakazam 65) + empty slots
        let mut e0 = [0u8; EVO_FILE_SIZE];
        write_evo_slot(&mut e0, 0, 5, 0, 65);
        // Entry 1: Trade holding item (Spritzee->Aromatisse 683 w/ Sachet 647)
        let mut e1 = [0u8; EVO_FILE_SIZE];
        write_evo_slot(&mut e1, 0, 6, 647, 683);
        // Entry 2: Counterpart trade (Karrablast->Escavalier 589 for Shelmet 616)
        let mut e2 = [0u8; EVO_FILE_SIZE];
        write_evo_slot(&mut e2, 0, 7, 616, 589);
        // Entry 3: Inkay gyro evolution -> Malamar 687
        let mut e3 = [0u8; EVO_FILE_SIZE];
        write_evo_slot(&mut e3, 0, 28, 30, 687);

        let mut garc = build_test_garc(&[&e0, &e1, &e2, &e3]);
        let patched = patch_trade_evolutions(&mut garc).unwrap();
        assert_eq!(patched, 4);

        let idx = GarcIndex::parse(&garc).unwrap();
        assert_eq!(read_evo_slot(idx.entry_slice(&garc, 0).unwrap(), 0), (4, 36, 65));
        assert_eq!(read_evo_slot(idx.entry_slice(&garc, 1).unwrap(), 0), (19, 647, 683));
        assert_eq!(read_evo_slot(idx.entry_slice(&garc, 1).unwrap(), 1), (20, 647, 683));
        assert_eq!(read_evo_slot(idx.entry_slice(&garc, 2).unwrap(), 0), (22, 616, 589));
        assert_eq!(read_evo_slot(idx.entry_slice(&garc, 2).unwrap(), 1), (4, 36, 589));
        assert_eq!(read_evo_slot(idx.entry_slice(&garc, 3).unwrap(), 1), (4, 30, 687));
    }

    #[test]
    fn patches_version_exclusives_hordes_and_starters() {
        let mut zone = vec![0u8; 0x20 + ENC_DATA_BYTES];
        zone[0x10..0x14].copy_from_slice(&(0x10u32).to_le_bytes()); // offset 0x10 + 0x10 = 0x20
        {
            let ed = &mut zone[0x20..0x20 + ENC_DATA_BYTES];
            // Populate tall grass slots 0..12 (early Lv. 5) with X exclusive Swirlix (684) + fillers
            for s in 0..12 {
                let sp = if s < 3 { 684 } else { 16 };
                write_enc_slot(ed, s, sp, 0, 5, 6);
            }
            // Populate Horde 79..84 with all Swirlix (684)
            for s in 79..84 {
                write_enc_slot(ed, s, 684, 0, 7, 7);
            }
        }

        let mut garc = build_test_garc(&[&b"zonedata"[..], &zone[..]]);
        let touched = patch_catch_em_all(&mut garc, false).unwrap(); // Pokemon X -> adds Y's Spritzee (682)
        assert!(touched >= 1);

        let idx = GarcIndex::parse(&garc).unwrap();
        let entry = idx.entry_slice(&garc, 1).unwrap();
        let ed = &entry[0x20..0x20 + ENC_DATA_BYTES];
        // Spritzee (682) added to tall grass AND Horde mixed
        assert!((0..12).any(|s| read_enc_slot(ed, s).0 == 682));
        assert!((79..84).any(|s| read_enc_slot(ed, s).0 == 682));
        assert!((79..84).any(|s| read_enc_slot(ed, s).0 == 684));
        // Chespin starter seeded in slot 11
        assert_eq!(read_enc_slot(ed, 11).0, 650);
    }

    #[test]
    fn seeds_friend_safari_exclusives_in_mid_zones() {
        let mut mid = vec![0u8; 0x20 + ENC_DATA_BYTES];
        mid[0x10..0x14].copy_from_slice(&(0x10u32).to_le_bytes());
        {
            let ed = &mut mid[0x20..0x20 + ENC_DATA_BYTES];
            for s in 0..12 {
                write_enc_slot(ed, s, 16, 0, 22, 24);
            }
        }
        let mut garc = build_test_garc(&[&b"zonedata"[..], &mid[..]]);
        let touched = patch_catch_em_all(&mut garc, false).unwrap();
        assert!(touched >= 1);
        let idx = GarcIndex::parse(&garc).unwrap();
        let entry = idx.entry_slice(&garc, 1).unwrap();
        let ed = &entry[0x20..0x20 + ENC_DATA_BYTES];
        // At least one Friend Safari species placed into slots 8..=10 without clearing slots 0..7
        assert!((8..=10).any(|s| read_enc_slot(ed, s).0 != 16));
        assert_eq!(read_enc_slot(ed, 0).0, 16);
    }

    fn build_test_zo(sec0: &[u8], sec1: &[u8], sec2_amx: &[u8], sec3_enc: &[u8]) -> Vec<u8> {
        let s0 = 0x18usize;
        let s1 = s0 + sec0.len();
        let s2 = s1 + sec1.len();
        let s3 = s2 + sec2_amx.len();
        let s4 = s3 + sec3_enc.len();
        let mut out = Vec::with_capacity(s4);
        out.extend_from_slice(b"ZO");
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&(s0 as u32).to_le_bytes());
        out.extend_from_slice(&(s1 as u32).to_le_bytes());
        out.extend_from_slice(&(s2 as u32).to_le_bytes());
        out.extend_from_slice(&(s3 as u32).to_le_bytes());
        out.extend_from_slice(&(s4 as u32).to_le_bytes());
        out.extend_from_slice(sec0);
        out.extend_from_slice(sec1);
        out.extend_from_slice(sec2_amx);
        out.extend_from_slice(sec3_enc);
        out
    }

    #[test]
    fn patch_catch_em_all_handles_lz11_zo_and_never_corrupts_no_encounter_zones() {
        // 1. LZ11-compressed ZO entry with a real 392-byte encounter section and AMX script bytes in sec[2]
        let sec0 = vec![0x11u8; 56];
        let sec1 = vec![0x22u8; 64];
        let sec2_amx = vec![0xA5u8; 256];
        let mut sec3_enc = vec![0u8; 0x10 + ENC_DATA_BYTES];
        {
            let ed = &mut sec3_enc[0x10..0x10 + ENC_DATA_BYTES];
            for s in 0..12 {
                let sp = if s < 3 { 684 } else { 16 };
                write_enc_slot(ed, s, sp, 0, 5, 6);
            }
            for s in 79..84 {
                write_enc_slot(ed, s, 684, 0, 7, 7);
            }
        }
        let zo_with_enc = compress_lz11(&build_test_zo(&sec0, &sec1, &sec2_amx, &sec3_enc));

        // 2. LZ11-compressed ZO entry with empty sec[3] (modeled after Zone 69 Prism Tower)
        let zo_no_enc = compress_lz11(&build_test_zo(&sec0, &sec1, &sec2_amx, &[]));

        // 3. Raw 0x11 blob whose bytes at 0x10..0x14 decode as a small u32 offset (0xA03) like compressed Zone 69
        let mut fake_lz11_trap = vec![0xEEu8; 0x1000];
        fake_lz11_trap[0] = 0x11;
        fake_lz11_trap[1..4].copy_from_slice(&[0xC0, 0x1C, 0x00]); // header claims 0x1CC0 out bytes, body invalid LZ11
        fake_lz11_trap[0x10..0x14].copy_from_slice(&0x0000_0A03u32.to_le_bytes());

        let master_zd = vec![0u8; 56 * 3];
        let mut garc = build_test_garc(&[&zo_with_enc, &zo_no_enc, &fake_lz11_trap, &master_zd]);
        let orig_no_enc = zo_no_enc.clone();
        let orig_trap = fake_lz11_trap.clone();

        let touched = patch_catch_em_all(&mut garc, false).unwrap();
        assert!(touched >= 1);

        let idx = GarcIndex::parse(&garc).unwrap();
        // Entry 0: decompressed ZO must have Spritzee (682) & Chespin (650) in sec[3], and untouched sec[2] AMX
        let dec0 = decompress_lz11(idx.entry_slice(&garc, 0).unwrap(), 4 * 1024 * 1024)
            .expect("entry 0 valid lz11");
        assert!(dec0.starts_with(b"ZO"));
        let s2 = u32::from_le_bytes(dec0[0x0C..0x10].try_into().unwrap()) as usize;
        let s3 = u32::from_le_bytes(dec0[0x10..0x14].try_into().unwrap()) as usize;
        assert_eq!(&dec0[s2..s3], sec2_amx.as_slice());
        let ed0 = &dec0[s3 + 0x10..s3 + 0x10 + ENC_DATA_BYTES];
        assert!((0..12).any(|s| read_enc_slot(ed0, s).0 == 682));
        assert_eq!(read_enc_slot(ed0, 11).0, 650);

        // Entry 1 & 2: completely untouched
        assert_eq!(idx.entry_slice(&garc, 1).unwrap(), orig_no_enc.as_slice());
        assert_eq!(idx.entry_slice(&garc, 2).unwrap(), orig_trap.as_slice());
    }

    #[test]
    fn patch_catch_em_all_real_pokemon_x_preserves_all_zo_scripts_and_zone_69() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let orig_bytes = title.read_romfs_file("a/0/1/2").expect("read a/0/1/2");
        let mut patched_bytes = orig_bytes.clone();

        let patched = patch_catch_em_all(&mut patched_bytes, false).expect("patch a/0/1/2");
        assert!(patched > 0, "expected real Pokemon X wild encounter tables to be patched");

        let orig_idx = GarcIndex::parse(&orig_bytes).unwrap();
        let new_idx = GarcIndex::parse(&patched_bytes).unwrap();
        assert_eq!(orig_idx.entries().len(), new_idx.entries().len());
        assert_eq!(orig_idx.entries().len(), 361);

        // Zone 69 (Centrico Plaza / Prism Tower) has no wild encounters and MUST stay byte-for-byte identical.
        assert_eq!(
            new_idx.entry_slice(&patched_bytes, 69).unwrap(),
            orig_idx.entry_slice(&orig_bytes, 69).unwrap(),
            "a/0/1/2[69] (Zone 69) must remain untouched"
        );

        // Every single ZO entry (0..360) must decompress cleanly and preserve sec[0..3] (ZoneData, Entities, AMX Script).
        let mut changed_zones = 0usize;
        for i in 0..360 {
            let orig_raw = orig_idx.entry_slice(&orig_bytes, i).unwrap();
            let new_raw = new_idx.entry_slice(&patched_bytes, i).unwrap();
            if orig_raw != new_raw {
                changed_zones += 1;
            }
            let orig_dec = decompress_lz11(orig_raw, 4 * 1024 * 1024)
                .unwrap_or_else(|| panic!("orig a/0/1/2[{i}] decompress"));
            let new_dec = decompress_lz11(new_raw, 4 * 1024 * 1024)
                .unwrap_or_else(|| panic!("patched a/0/1/2[{i}] decompress"));
            assert!(new_dec.starts_with(b"ZO"), "entry {i} missing ZO header");
            let s3_orig = u32::from_le_bytes(orig_dec[0x10..0x14].try_into().unwrap()) as usize;
            let s3_new = u32::from_le_bytes(new_dec[0x10..0x14].try_into().unwrap()) as usize;
            assert_eq!(s3_orig, s3_new, "entry {i} script end / sec3 offset changed");
            assert_eq!(
                &new_dec[..s3_new],
                &orig_dec[..s3_orig],
                "entry {i} ZoneData/Entities/AMX script corrupted"
            );
        }
        assert!(changed_zones >= 40, "expected >= 40 wild encounter zones updated, got {changed_zones}");
    }
}
