//! Live in-memory Gen 6 RomFS/GARC QoL patcher for Pokémon X & Y:
//! - Trade Evolution Fixes (`a/2/1/5`, EvolutionSet6)
//! - Gotta Catch 'Em All! (`a/0/1/2`, version exclusives + starters + fossils + mythicals)

use crate::garc::GarcIndex;
use crate::pokexy_config::PokeZConfig;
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

/// Patches `a/0/1/2` encounter data so all X/Y exclusives, starters, fossils, and Kalos mythicals appear in-game.
pub fn patch_catch_em_all(garc_data: &mut [u8], is_pokemon_y: bool) -> Result<usize, String> {
    let index = GarcIndex::parse(garc_data)?;
    let count = index.entries().len();
    let mut patched_zones = 0usize;

    let mut early_zones = Vec::<(usize, usize)>::new(); // (garc_entry_idx, ed_offset)
    let mut mid_zones = Vec::<(usize, usize)>::new();
    let mut mid_rock_or_cave = Vec::<(usize, usize)>::new();
    let mut late_zones = Vec::<(usize, usize)>::new();

    for i in 1..count {
        let Some(entry) = index.entry_slice_mut(garc_data, i) else {
            continue;
        };
        if entry.len() < 0x14 {
            continue;
        }
        let rel = u32::from_le_bytes([entry[0x10], entry[0x11], entry[0x12], entry[0x13]]) as usize;
        let Some(ed_off) = rel.checked_add(0x10) else {
            continue;
        };
        if entry.len() < ed_off + ENC_DATA_BYTES {
            continue;
        }
        let ed = &mut entry[ed_off..ed_off + ENC_DATA_BYTES];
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
                early_zones.push((i, ed_off));
            } else if (13..=41).contains(&lo) && read_enc_slot(ed, 11).0 != 0 {
                mid_zones.push((i, ed_off));
            } else if lo >= 42 && read_enc_slot(ed, 11).0 != 0 {
                late_zones.push((i, ed_off));
            }
        }
        if (65..70).any(|s| read_enc_slot(ed, s).0 != 0) || read_enc_slot(ed, 59).0 != 0 {
            mid_rock_or_cave.push((i, ed_off));
        }

        if zone_changed {
            patched_zones += 1;
        }
    }

    // 3. Seed Starters, Torchic, Fossils, Opposite Box Legendary, and Kalos Mythicals into rare tail slots
    let early_seeds: &[u16] = &[650, 653, 656, 1, 4, 7, 255]; // Chespin, Fennekin, Froakie, Kanto Trio, Torchic
    for (idx, &species) in early_seeds.iter().enumerate() {
        if early_zones.is_empty() {
            break;
        }
        let (ei, ed_off) = early_zones[idx % early_zones.len()];
        if let Some(entry) = index.entry_slice_mut(garc_data, ei) {
            let ed = &mut entry[ed_off..ed_off + ENC_DATA_BYTES];
            let slot = (11usize.saturating_sub(idx / early_zones.len())).max(6);
            let (_, lo, hi) = read_enc_slot(ed, slot);
            if lo > 0 {
                write_enc_slot(ed, slot, species, 0, lo, hi);
                patched_zones += 1;
            }
        }
    }

    let fossil_seeds: &[u16] = &[696, 698, 138, 140, 142, 345, 347, 408, 410, 564, 566];
    for (idx, &species) in fossil_seeds.iter().enumerate() {
        if mid_rock_or_cave.is_empty() {
            break;
        }
        let (ei, ed_off) = mid_rock_or_cave[idx % mid_rock_or_cave.len()];
        if let Some(entry) = index.entry_slice_mut(garc_data, ei) {
            let ed = &mut entry[ed_off..ed_off + ENC_DATA_BYTES];
            let candidates = [69usize, 68, 59, 58];
            if let Some(&slot) = candidates.iter().find(|&&s| read_enc_slot(ed, s).0 != 0) {
                let (_, lo, hi) = read_enc_slot(ed, slot);
                write_enc_slot(ed, slot, species, 0, lo, hi);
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
        let (ei, ed_off) = late_zones[idx % late_zones.len()];
        if let Some(entry) = index.entry_slice_mut(garc_data, ei) {
            let ed = &mut entry[ed_off..ed_off + ENC_DATA_BYTES];
            let slot = (11usize.saturating_sub(idx / late_zones.len())).max(7);
            let (_, lo, hi) = read_enc_slot(ed, slot);
            if lo > 0 {
                write_enc_slot(ed, slot, species, 0, lo, hi);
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
    let safari_targets: Vec<(usize, usize)> = mid_zones
        .iter()
        .chain(late_zones.iter())
        .chain(mid_rock_or_cave.iter())
        .copied()
        .collect();
    if !safari_targets.is_empty() {
        for (idx, &species) in safari_seeds.iter().enumerate() {
            let (ei, ed_off) = safari_targets[idx % safari_targets.len()];
            if let Some(entry) = index.entry_slice_mut(garc_data, ei) {
                let ed = &mut entry[ed_off..ed_off + ENC_DATA_BYTES];
                let slot = 8 + ((idx / safari_targets.len()) % 3); // slots 8..=10, preserving 11 and rare starters/legendaries
                let (_, lo, hi) = read_enc_slot(ed, slot);
                if lo > 0 {
                    write_enc_slot(ed, slot, species, 0, lo, hi);
                    patched_zones += 1;
                }
            }
        }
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
}
