//! BYOD in-game ROM sprite decoder (`a/0/9/3` Pokémon mini-sprites & `a/0/9/4` Item icons).
//!
//! Reads straight from `Title::read_romfs_file(...)` on boot with zero copyrighted assets
//! bundled in the APK, decompresses LZ11 containers when present, parses 3DS `BCLIM` (`CLIM`/
//! `imag`) footers, and decodes PICA200 tiled textures into `ARGB_8888` pixel arrays.

use crate::garc::GarcIndex;
use crate::pokexy_dex::try_decompress_lz11;
use crate::pokexy_qol::{TITLE_POKEMON_X, TITLE_POKEMON_Y};
use std::borrow::Cow;
use std::sync::RwLock;
use zakuro_gpu::texture::{decode_etc1_texture, decode_texture, TextureFormat};

const MAX_XY_SPECIES: usize = 721;
const MAX_XY_ITEM_ID: usize = 717;
const UNMAPPED_ENTRY: u16 = 0xFFFF;

#[derive(Default)]
struct SpriteArchive {
    raw: Vec<u8>,
    index: Option<GarcIndex>,
}

#[derive(Default)]
struct SpriteArchives {
    pokemon_icons: SpriteArchive, // a/0/9/3 (40x30 mini-sprites)
    item_icons: SpriteArchive,    // a/0/9/4 (30x30 item icons)
    pokemon_map: Vec<u16>,        // [species_id] -> a/0/9/3 entry index (UNMAPPED_ENTRY if none)
    item_map: Vec<u16>,           // [item_id] -> a/0/9/4 entry index (UNMAPPED_ENTRY if none)
    status: String,
}

static SPRITE_ARCHIVES: RwLock<Option<SpriteArchives>> = RwLock::new(None);

/// Returns a concise diagnostic summary of mounted sprite archives and index resolvers.
pub fn status_summary() -> String {
    let guard = SPRITE_ARCHIVES.read().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(a) if !a.status.is_empty() => a.status.clone(),
        Some(_) => "Mounted (no diagnostics)".to_owned(),
        None => "Waiting for ROM".to_owned(),
    }
}

fn parse_archive(raw: Vec<u8>, label: &str) -> SpriteArchive {
    match GarcIndex::parse(&raw) {
        Ok(index) => {
            log::info!(
                "PokéZ Sprites: mounted {label} ({} entries, {} KiB)",
                index.entries().len(),
                raw.len() / 1024
            );
            SpriteArchive {
                raw,
                index: Some(index),
            }
        }
        Err(e) => {
            log::warn!("PokéZ Sprites: failed to parse {label} GARC: {e}");
            SpriteArchive::default()
        }
    }
}

fn decompress_entry_if_lz11(slice: &[u8]) -> Cow<'_, [u8]> {
    if slice.first() == Some(&0x11) {
        if let Some(dec) = try_decompress_lz11(slice) {
            return Cow::Owned(dec);
        }
    }
    Cow::Borrowed(slice)
}

#[inline]
fn read_u16_at(blob: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([blob[off], blob[off + 1]])
}

#[inline]
fn xy_leading_mega_offset(species: usize) -> u16 {
    match species {
        6 | 150 => 2,
        3 | 9 | 65 | 94 | 115 | 127 | 130 | 142 | 181 | 212 | 214 | 229 | 248 | 257 | 282 | 303
        | 306 | 308 | 310 | 354 | 359 | 380 | 381 | 445 | 448 | 460 => 1,
        _ => 0,
    }
}

fn scan_pokemon_cum_table_pass(
    blob: &[u8],
    archive_len: usize,
    stride: usize,
    step: usize,
    extract: impl Fn(u16) -> u16,
    first_entry_fallback: &mut Option<Vec<u16>>,
) -> Option<Vec<u16>> {
    let span = (MAX_XY_SPECIES - 1) * stride + 2;
    if blob.len() < span {
        return None;
    }
    let max_off = blob.len() - span;
    for off in (0..=max_off).step_by(step) {
        let r100 = extract(read_u16_at(blob, off + 99 * stride)) as i32;
        let r101 = extract(read_u16_at(blob, off + 100 * stride)) as i32;
        let scale = r101 - r100;
        if !(1..=8).contains(&scale) {
            continue;
        }
        let at = |s: usize| -> Option<i32> {
            let raw = extract(read_u16_at(blob, off + (s - 1) * stride)) as i32;
            let diff = raw - r100;
            if diff % scale != 0 {
                None
            } else {
                Some(113 + diff / scale)
            }
        };
        if at(524) != Some(653) {
            continue;
        }
        if at(1) != Some(1) || at(2) != Some(2) {
            continue;
        }
        let Some(v3) = at(3) else {
            continue;
        };
        if !(3..=4).contains(&v3) || at(4) != Some(5) || at(5) != Some(6) {
            continue;
        }
        let Some(v6) = at(6) else {
            continue;
        };
        if !(7..=9).contains(&v6) || at(7) != Some(10) || at(8) != Some(11) {
            continue;
        }
        let Some(v9) = at(9) else {
            continue;
        };
        if !(12..=13).contains(&v9) || at(10) != Some(14) {
            continue;
        }
        let (Some(v35), Some(v36), Some(v61), Some(v62)) = (at(35), at(36), at(61), at(62)) else {
            continue;
        };
        if !(39..=40).contains(&v35)
            || !(41..=42).contains(&v36)
            || !(69..=70).contains(&v61)
            || !(71..=72).contains(&v62)
        {
            continue;
        }
        if at(98) != Some(110) || !at(99).is_some_and(|v| (111..=112).contains(&v)) {
            continue;
        }
        if at(525) != Some(654) {
            continue;
        }
        let mut valid = true;
        for s in 100..=107 {
            if at(s) != Some((s as i32) + 13) {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }
        let mut prev = 0i32;
        let mut seen = vec![false; archive_len];
        let mut distinct_count = 0usize;
        let mut map = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
        for s in 1..=718 {
            let Some(mapped) = at(s) else {
                valid = false;
                break;
            };
            if mapped < 0 || (mapped as usize) >= archive_len {
                valid = false;
                break;
            }
            if s <= 107 {
                if mapped <= prev {
                    valid = false;
                    break;
                }
                prev = mapped;
            }
            if !seen[mapped as usize] {
                seen[mapped as usize] = true;
                distinct_count += 1;
            }
            map[s] = mapped as u16;
        }
        if !valid || distinct_count < 600 {
            continue;
        }
        for s in 719..=MAX_XY_SPECIES {
            if let Some(mapped) = at(s) {
                if mapped > 0 && (mapped as usize) < archive_len {
                    map[s] = mapped as u16;
                    continue;
                }
            }
            map[s] = UNMAPPED_ENTRY;
        }
        if v3 == 4 && v6 == 9 {
            return Some(map);
        }
        if v3 == 3 && v6 == 7 {
            if first_entry_fallback.is_none() {
                let mut adjusted = map;
                for s in 1..=MAX_XY_SPECIES {
                    let shifted = (adjusted[s] as usize + xy_leading_mega_offset(s) as usize)
                        .min(archive_len - 1);
                    adjusted[s] = shifted as u16;
                }
                *first_entry_fallback = Some(adjusted);
            }
        } else if first_entry_fallback.is_none() {
            *first_entry_fallback = Some(map);
        }
    }
    None
}

/// Scans a binary blob for a strided `u16_le` Pokémon index table (`species = 1..=721`)
/// anchored by `#1..#7`, `#98..#107` (`111..=120`), and `#524..#525` (`653..=654`),
/// supporting raw `u16`, bitfield-masked (`0x0FFF`/`0x07FF`/`0x03FF`), and right-shifted (`>> 1..=6`) tables.
fn scan_pokemon_cum_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len <= 678 {
        return None;
    }
    let mut first_entry_fallback: Option<Vec<u16>> = None;
    let raw_strides: &[usize] = &[
        2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 24, 28, 32, 36, 40, 44, 48, 52, 56, 60, 64, 72, 76,
        80, 84, 88, 96, 104, 112, 120, 128,
    ];
    let masked_strides: &[usize] = &[2, 4, 6, 8, 12, 16, 20, 24, 28, 32, 40, 48, 64];
    let passes: &[(u16, &[usize], usize)] = &[
        (0xFFFF, raw_strides, 2),
        (0x0FFF, masked_strides, 1),
        (0x07FF, masked_strides, 1),
        (0x03FF, masked_strides, 1),
    ];

    for &(mask, strides, step) in passes {
        if mask != 0xFFFF && first_entry_fallback.is_some() {
            break;
        }
        for &stride in strides {
            if let Some(map) = scan_pokemon_cum_table_pass(
                blob,
                archive_len,
                stride,
                step,
                |raw| raw & mask,
                &mut first_entry_fallback,
            ) {
                return Some(map);
            }
        }
    }

    if first_entry_fallback.is_none() {
        for shift in 1..=6u32 {
            if first_entry_fallback.is_some() {
                break;
            }
            for &stride in masked_strides {
                if let Some(map) = scan_pokemon_cum_table_pass(
                    blob,
                    archive_len,
                    stride,
                    1,
                    |raw| raw >> shift,
                    &mut first_entry_fallback,
                ) {
                    return Some(map);
                }
            }
        }
    }
    first_entry_fallback
}

fn scan_pokemon_extra_offset_pass(
    blob: &[u8],
    archive_len: usize,
    strides: &[usize],
    elem_bytes: usize,
    first_entry_fallback: &mut Option<Vec<u16>>,
) -> Option<Vec<u16>> {
    for &stride in strides {
        let span = (MAX_XY_SPECIES - 1) * stride + elem_bytes;
        if blob.len() < span {
            continue;
        }
        let max_off = blob.len() - span;
        for off in (0..=max_off).step_by(elem_bytes) {
            let raw = |s: usize| -> usize {
                let p = off + (s - 1) * stride;
                if elem_bytes == 1 {
                    blob[p] as usize
                } else {
                    read_u16_at(blob, p) as usize
                }
            };
            if raw(100) != 13 || raw(524) != 129 || raw(1) != 0 || raw(2) != 0 {
                continue;
            }
            let direct_base = raw(3) == 1
                && raw(4) == 1
                && raw(5) == 1
                && raw(6) == 3
                && raw(7) == 3
                && raw(8) == 3
                && raw(9) == 4
                && raw(10) == 4;
            let first_entry = raw(3) == 0
                && raw(4) == 1
                && raw(5) == 1
                && raw(6) == 1
                && raw(7) == 3
                && raw(8) == 3
                && raw(9) == 3
                && raw(10) == 4;
            if !direct_base && !first_entry {
                continue;
            }
            if raw(98) != 12 || !(12..=13).contains(&raw(99)) || raw(525) != 129 {
                continue;
            }
            let mut valid = true;
            for s in 100..=107 {
                if raw(s) != 13 {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            for s in 1..718 {
                if raw(s + 1) < raw(s) {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            let mut map = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
            for s in 1..=718 {
                let mapped = s + raw(s);
                if mapped >= archive_len {
                    valid = false;
                    break;
                }
                map[s] = mapped as u16;
            }
            if !valid {
                continue;
            }
            for s in 719..=MAX_XY_SPECIES {
                let mapped = s + raw(s);
                if raw(s) >= raw(s - 1) && mapped < archive_len {
                    map[s] = mapped as u16;
                } else {
                    map[s] = ((map[718] as usize) + (s - 718)).min(archive_len - 1) as u16;
                }
            }
            if direct_base {
                return Some(map);
            }
            if first_entry_fallback.is_none() {
                for s in 1..=MAX_XY_SPECIES {
                    let shifted = (map[s] as usize + xy_leading_mega_offset(s) as usize)
                        .min(archive_len - 1);
                    map[s] = shifted as u16;
                }
                *first_entry_fallback = Some(map);
            }
        }
    }
    None
}

/// Scans a binary blob for a non-decreasing cumulative extra-icon offset table (`entry(s) = s + raw(s)`),
/// accepting both direct base-icon offsets and first-entry offsets (adjusted via `xy_leading_mega_offset`),
/// stored as `u8` at any stride (`1..=64`, 1-byte steps) or `u16_le` (`2..=64`, 2-byte steps).
fn scan_pokemon_extra_offset_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len <= 678 {
        return None;
    }
    let mut first_entry_fallback: Option<Vec<u16>> = None;
    let u8_strides = [1usize, 2, 3, 4, 6, 8, 10, 12, 16, 20, 24, 28, 32, 40, 48, 64];
    if let Some(map) = scan_pokemon_extra_offset_pass(
        blob,
        archive_len,
        &u8_strides,
        1,
        &mut first_entry_fallback,
    ) {
        return Some(map);
    }
    let u16_strides = [2usize, 4, 6, 8, 10, 12, 16, 20, 24, 32, 48, 64];
    if let Some(map) = scan_pokemon_extra_offset_pass(
        blob,
        archive_len,
        &u16_strides,
        2,
        &mut first_entry_fallback,
    ) {
        return Some(map);
    }
    first_entry_fallback
}

fn scan_pokemon_reverse_table_pass(
    blob: &[u8],
    archive_len: usize,
    stride: usize,
    extract: impl Fn(u16) -> u16,
    meta_bits: impl Fn(u16) -> u16,
) -> Option<Vec<u16>> {
    let span = (archive_len - 1) * stride + 2;
    if blob.len() < span {
        return None;
    }
    let max_off = blob.len() - span;
    for off in (0..=max_off).step_by(2) {
        let raw_at = |e: usize| -> u16 { read_u16_at(blob, off + e * stride) };
        let spec = |e: usize| -> u16 { extract(raw_at(e)) };
        if spec(113) != 100 || spec(653) != 524 {
            continue;
        }
        if spec(1) != 1
            || spec(2) != 2
            || spec(3) != 3
            || spec(4) != 3
            || spec(5) != 4
            || spec(6) != 5
            || spec(7) != 6
            || spec(8) != 6
            || spec(9) != 6
            || spec(10) != 7
            || spec(11) != 8
            || spec(12) != 9
            || spec(13) != 9
            || spec(14) != 10
        {
            continue;
        }
        if spec(39) != 35
            || spec(40) != 35
            || spec(41) != 36
            || spec(42) != 36
            || spec(69) != 61
            || spec(70) != 61
            || spec(71) != 62
            || spec(72) != 62
        {
            continue;
        }
        if spec(110) != 98 || spec(111) != 99 || spec(112) != 99 || spec(654) != 525 {
            continue;
        }
        let mut valid = true;
        for e in 113..=120 {
            if spec(e) as usize != e - 13 {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }

        let base_meta = meta_bits(raw_at(1));
        let meta_distinguishes = meta_bits(raw_at(4)) == base_meta
            && meta_bits(raw_at(3)) != base_meta
            && meta_bits(raw_at(9)) == base_meta
            && meta_bits(raw_at(7)) != base_meta;

        let mut first = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
        let mut first_base = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
        let mut last = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
        for e in 1..archive_len {
            let rw = raw_at(e);
            let sp = extract(rw) as usize;
            if sp > 800 {
                valid = false;
                break;
            }
            if (1..=MAX_XY_SPECIES).contains(&sp) {
                if first[sp] == UNMAPPED_ENTRY {
                    first[sp] = e as u16;
                }
                if meta_distinguishes
                    && first_base[sp] == UNMAPPED_ENTRY
                    && meta_bits(rw) == base_meta
                {
                    first_base[sp] = e as u16;
                }
                last[sp] = e as u16;
            }
        }
        if !valid {
            continue;
        }
        if (1..=MAX_XY_SPECIES).all(|s| first[s] != UNMAPPED_ENTRY) {
            let mut map = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
            for sp in 1..=MAX_XY_SPECIES {
                if meta_distinguishes && first_base[sp] != UNMAPPED_ENTRY {
                    map[sp] = first_base[sp];
                    continue;
                }
                let off_mega = xy_leading_mega_offset(sp) as usize;
                if off_mega > 0 {
                    let cand = (first[sp] as usize) + off_mega;
                    map[sp] = if cand < archive_len && spec(cand) as usize == sp {
                        cand as u16
                    } else {
                        last[sp]
                    };
                } else {
                    map[sp] = first[sp];
                }
            }
            return Some(map);
        }
    }
    None
}

/// Scans a binary blob for an `archive_len`-entry reverse table (`a/0/9/3 entry -> species_id`),
/// supporting raw `u16`, bitfield-masked (`0x03FF`/`0x07FF`/`0x0FFF`), and shifted (`>> 1..=6`) tables,
/// verified by `#1..#7` at entries `1..=10`, `#98..#107` at `111..=120`, and `#524..#525` at `653..=654`.
fn scan_pokemon_reverse_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len <= 678 {
        return None;
    }
    let strides = [2usize, 4, 6, 8, 12, 16];
    for &stride in &strides {
        if let Some(map) =
            scan_pokemon_reverse_table_pass(blob, archive_len, stride, |w| w, |_| 0)
        {
            return Some(map);
        }
    }
    for &mask in &[0x03FFu16, 0x07FF, 0x0FFF] {
        for &stride in &strides {
            if let Some(map) = scan_pokemon_reverse_table_pass(
                blob,
                archive_len,
                stride,
                |w| w & mask,
                |w| w & !mask,
            ) {
                return Some(map);
            }
        }
    }
    for shift in 1..=6u32 {
        let low_mask = (1u16 << shift) - 1;
        for &stride in &strides {
            if let Some(map) = scan_pokemon_reverse_table_pass(
                blob,
                archive_len,
                stride,
                |w| (w >> shift) & 0x03FF,
                |w| w & low_mask,
            ) {
                return Some(map);
            }
        }
    }
    None
}

fn scan_pokemon_count_pass(
    blob: &[u8],
    archive_len: usize,
    strides: &[usize],
    elem_bytes: usize,
) -> Option<Vec<u16>> {
    for &stride in strides {
        let span = (MAX_XY_SPECIES - 1) * stride + elem_bytes;
        if blob.len() < span {
            continue;
        }
        let max_off = blob.len() - span;
        for off in (0..=max_off).step_by(elem_bytes) {
            let read_raw = |s: usize| -> usize {
                let p = off + (s - 1) * stride;
                if elem_bytes == 1 {
                    blob[p] as usize
                } else {
                    read_u16_at(blob, p) as usize
                }
            };
            let raw1 = read_raw(1);
            let raw2 = read_raw(2);
            let raw3 = read_raw(3);
            let raw4 = read_raw(4);
            let raw5 = read_raw(5);
            let raw6 = read_raw(6);
            let bias = if raw1 == 1
                && raw2 == 1
                && raw3 == 2
                && raw4 == 1
                && raw5 == 1
                && raw6 == 3
            {
                0usize
            } else if raw1 == 0
                && raw2 == 0
                && raw3 == 1
                && raw4 == 0
                && raw5 == 0
                && raw6 == 2
            {
                1usize
            } else {
                continue;
            };
            let read_c = |s: usize| -> usize { read_raw(s).saturating_add(bias) };
            let target_single = 1usize - bias;
            if read_raw(524) != target_single
                || read_raw(525) != target_single
                || read_c(7) != 1
                || read_c(8) != 1
                || read_c(9) != 2
                || read_c(10) != 1
                || read_c(35) != 2
                || read_c(36) != 2
                || read_c(39) != 2
                || read_c(40) != 2
                || read_c(61) != 2
                || read_c(62) != 2
                || read_c(98) != 1
                || read_c(99) != 2
            {
                continue;
            }
            let mut valid = true;
            for s in 100..=107 {
                if read_raw(s) != target_single {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            let mut prefix_98 = 0usize;
            for s in 1..98 {
                let c = read_c(s);
                if !(1..=64).contains(&c) {
                    valid = false;
                    break;
                }
                prefix_98 += c;
            }
            if !valid {
                continue;
            }
            let mut prefix_524 = prefix_98;
            for s in 98..524 {
                let c = read_c(s);
                if !(1..=64).contains(&c) {
                    valid = false;
                    break;
                }
                prefix_524 += c;
            }
            if !valid {
                continue;
            }
            let base = 653i32 - prefix_524 as i32;
            if !(0..=8).contains(&base) || (base as usize + prefix_98 != 110) {
                continue;
            }
            let mut sum = base as usize;
            let mut map = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
            for s in 1..=MAX_XY_SPECIES {
                let c = read_c(s);
                if !(1..=64).contains(&c) || sum >= archive_len {
                    valid = false;
                    break;
                }
                let shifted = (sum + xy_leading_mega_offset(s) as usize).min(archive_len - 1);
                map[s] = shifted as u16;
                sum += c;
            }
            if valid && sum <= archive_len {
                return Some(map);
            }
        }
    }
    None
}

/// Scans a binary blob for a strided per-species icon count table (`1..=721`, `u8` at any stride or `u16_le`)
/// supporting both `bias = 0` (`raw = total icons`: `1,1,2,1,1,3`) and `bias = 1`
/// (`raw = extra icons`: `0,0,1,0,0,2`), anchored at `#98..#107 -> 111..120` and `#524..#525 -> 653..654`.
fn scan_pokemon_count_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len <= 678 {
        return None;
    }
    let u8_strides = [1usize, 2, 3, 4, 6, 8, 10, 12, 16, 20, 24, 28, 32, 40, 48, 64];
    if let Some(map) = scan_pokemon_count_pass(blob, archive_len, &u8_strides, 1) {
        return Some(map);
    }
    let u16_strides = [2usize, 4, 6, 8, 12, 16, 20, 24, 32, 40, 48, 64];
    scan_pokemon_count_pass(blob, archive_len, &u16_strides, 2)
}

fn build_map_from_sparse_extras(extra: &[usize], archive_len: usize) -> Option<Vec<u16>> {
    let mut sum = 1usize;
    let mut map = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
    for s in 1..=MAX_XY_SPECIES {
        let ex = extra[s];
        if sum >= archive_len {
            return None;
        }
        let off = xy_leading_mega_offset(s) as usize;
        let shifted = (sum + off.min(ex)).min(archive_len - 1);
        map[s] = shifted as u16;
        sum += 1 + ex;
    }
    if sum > archive_len {
        return None;
    }
    if map[1] == 1
        && map[2] == 2
        && map[3] == 4
        && map[4] == 5
        && map[5] == 6
        && map[6] == 9
        && map[7] == 10
        && map[98] == 110
        && (111..=112).contains(&map[99])
        && map[100] == 113
        && map[524] == 653
        && map[525] == 654
    {
        Some(map)
    } else {
        None
    }
}

fn check_sparse_field(
    blob: &[u8],
    rows: &[usize],
    val_off: usize,
    is_u16: bool,
    archive_len: usize,
) -> Option<Vec<u16>> {
    let sp_of = |i: usize| -> usize { read_u16_at(blob, rows[i]) as usize };
    let val_of = |i: usize| -> usize {
        let p = rows[i] + val_off;
        if is_u16 {
            read_u16_at(blob, p) as usize
        } else {
            blob[p] as usize
        }
    };
    let max_extra = archive_len.saturating_sub(722);
    let v0 = val_of(0);
    let v1 = val_of(1);
    let v2 = val_of(2);

    // Mode A: per-species extra (bias=0: 1,2,1) or total count (bias=1: 2,3,2)
    for bias in [0usize, 1] {
        if v0 == 1 + bias && v1 == 2 + bias && v2 == 1 + bias {
            let mut extra = vec![0usize; MAX_XY_SPECIES + 1];
            let mut ex_lt_98 = 0usize;
            let mut ex_lt_100 = 0usize;
            let mut ex_lt_524 = 0usize;
            let mut ex_total = 0usize;
            let mut ok = true;
            for i in 0..rows.len() {
                let sp = sp_of(i);
                let Some(ex) = val_of(i).checked_sub(bias) else {
                    ok = false;
                    break;
                };
                if !(1..=64).contains(&ex)
                    || (100..=107).contains(&sp)
                    || (524..=525).contains(&sp)
                {
                    ok = false;
                    break;
                }
                extra[sp] = ex;
                if sp < 98 {
                    ex_lt_98 += ex;
                }
                if sp < 100 {
                    ex_lt_100 += ex;
                }
                if sp < 524 {
                    ex_lt_524 += ex;
                }
                ex_total += ex;
            }
            if ok && ex_lt_98 == 12 && ex_lt_100 == 13 && ex_lt_524 == 129 && ex_total <= max_extra
            {
                if let Some(map) = build_map_from_sparse_extras(&extra, archive_len) {
                    return Some(map);
                }
            }
        }
    }

    // Mode B1: post-species cumulative extra (v(3)=1, v(6)=3, v(9)=4)
    if v0 == 1 && v1 == 3 && v2 == 4 {
        let mut extra = vec![0usize; MAX_XY_SPECIES + 1];
        let mut prev_cum = 0usize;
        let mut ex_lt_98 = 0usize;
        let mut ex_lt_100 = 0usize;
        let mut ex_lt_524 = 0usize;
        let mut ok = true;
        for i in 0..rows.len() {
            let sp = sp_of(i);
            let v = val_of(i);
            let Some(ex) = v.checked_sub(prev_cum) else {
                ok = false;
                break;
            };
            if !(1..=64).contains(&ex) || (100..=107).contains(&sp) || (524..=525).contains(&sp)
            {
                ok = false;
                break;
            }
            extra[sp] = ex;
            prev_cum = v;
            if sp < 98 {
                ex_lt_98 = v;
            }
            if sp < 100 {
                ex_lt_100 = v;
            }
            if sp < 524 {
                ex_lt_524 = v;
            }
        }
        if ok && ex_lt_98 == 12 && ex_lt_100 == 13 && ex_lt_524 == 129 && prev_cum <= max_extra {
            if let Some(map) = build_map_from_sparse_extras(&extra, archive_len) {
                return Some(map);
            }
        }
    }

    // Mode B2: pre-species cumulative extra (v(3)=0, v(6)=1, v(9)=3)
    if v0 == 0 && v1 == 1 && v2 == 3 {
        let mut extra = vec![0usize; MAX_XY_SPECIES + 1];
        let mut seen_98 = None;
        let mut seen_100 = None;
        let mut seen_524 = None;
        let mut ok = true;
        for i in 0..rows.len() - 1 {
            let sp = sp_of(i);
            let cur = val_of(i);
            let next = val_of(i + 1);
            let Some(ex) = next.checked_sub(cur) else {
                ok = false;
                break;
            };
            if !(1..=64).contains(&ex) || (100..=107).contains(&sp) || (524..=525).contains(&sp)
            {
                ok = false;
                break;
            }
            extra[sp] = ex;
            if sp >= 98 && seen_98.is_none() {
                seen_98 = Some(cur);
            }
            if sp >= 100 && seen_100.is_none() {
                seen_100 = Some(cur);
            }
            if sp >= 524 && seen_524.is_none() {
                seen_524 = Some(cur);
            }
        }
        let last_sp = sp_of(rows.len() - 1);
        if (100..=107).contains(&last_sp) || (524..=525).contains(&last_sp) {
            ok = false;
        }
        if seen_98.is_none() && last_sp >= 98 {
            seen_98 = Some(val_of(rows.len() - 1));
        }
        if seen_100.is_none() && last_sp >= 100 {
            seen_100 = Some(val_of(rows.len() - 1));
        }
        if seen_524.is_none() && last_sp >= 524 {
            seen_524 = Some(val_of(rows.len() - 1));
        }
        let last_val = val_of(rows.len() - 1);
        if ok
            && seen_98 == Some(12)
            && seen_100 == Some(13)
            && seen_524 == Some(129)
            && last_val < max_extra
        {
            extra[last_sp] = 1.min(max_extra - last_val);
            if let Some(map) = build_map_from_sparse_extras(&extra, archive_len) {
                return Some(map);
            }
        }
    }

    // Mode C: direct a/0/9/3 entry index (u16 only)
    if is_u16 && (3..=4).contains(&v0) && (7..=9).contains(&v1) && (12..=13).contains(&v2) {
        let is_direct_base = v0 == 4 && v1 == 9 && v2 == 13;
        let is_first_entry = v0 == 3 && v1 == 7 && v2 == 12;
        if is_direct_base || is_first_entry {
            let first_idx_of = |i: usize| -> Option<usize> {
                let sp = sp_of(i);
                let raw = val_of(i);
                if is_direct_base {
                    raw.checked_sub(xy_leading_mega_offset(sp) as usize)
                } else {
                    Some(raw)
                }
            };
            let mut extra = vec![0usize; MAX_XY_SPECIES + 1];
            let mut ok = true;
            let mut seen_98 = None;
            let mut seen_100 = None;
            let mut seen_524 = None;
            for i in 0..rows.len() - 1 {
                let sp = sp_of(i);
                let next_sp = sp_of(i + 1);
                let Some(f0) = first_idx_of(i) else {
                    ok = false;
                    break;
                };
                let Some(f1) = first_idx_of(i + 1) else {
                    ok = false;
                    break;
                };
                let d_sp = next_sp - sp;
                let Some(d_idx) = f1.checked_sub(f0) else {
                    ok = false;
                    break;
                };
                let Some(ex) = d_idx.checked_sub(d_sp) else {
                    ok = false;
                    break;
                };
                if !(1..=64).contains(&ex)
                    || (100..=107).contains(&sp)
                    || (524..=525).contains(&sp)
                {
                    ok = false;
                    break;
                }
                extra[sp] = ex;
                if sp >= 98 && seen_98.is_none() {
                    seen_98 = f0.checked_sub(sp);
                }
                if sp >= 100 && seen_100.is_none() {
                    seen_100 = f0.checked_sub(sp);
                }
                if sp >= 524 && seen_524.is_none() {
                    seen_524 = f0.checked_sub(sp);
                }
            }
            let last_sp = sp_of(rows.len() - 1);
            if (100..=107).contains(&last_sp) || (524..=525).contains(&last_sp) {
                ok = false;
            }
            if let Some(f_last) = first_idx_of(rows.len() - 1) {
                if seen_98.is_none() && last_sp >= 98 {
                    seen_98 = f_last.checked_sub(last_sp);
                }
                if seen_100.is_none() && last_sp >= 100 {
                    seen_100 = f_last.checked_sub(last_sp);
                }
                if seen_524.is_none() && last_sp >= 524 {
                    seen_524 = f_last.checked_sub(last_sp);
                }
                let last_cum = f_last.saturating_sub(last_sp);
                if ok
                    && seen_98 == Some(12)
                    && seen_100 == Some(13)
                    && seen_524 == Some(129)
                    && last_cum < max_extra
                {
                    extra[last_sp] = 1.min(max_extra - last_cum);
                    if let Some(map) = build_map_from_sparse_extras(&extra, archive_len) {
                        return Some(map);
                    }
                }
            }
        }
    }

    None
}

/// Scans a binary blob for a sparse multi-form species table (`species = 3, 6, 9, ...`)
/// recording per-species extra/total counts, cumulative extras, or direct `a/0/9/3` indices.
fn scan_pokemon_sparse_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len <= 722 {
        return None;
    }
    for stride in [3usize, 4, 6, 8, 10, 12, 16] {
        let min_span = stride * 10;
        if blob.len() < min_span {
            continue;
        }
        let step = if stride == 3 { 1 } else { 2 };
        let max_off = blob.len() - min_span;
        for off in (0..=max_off).step_by(step) {
            if read_u16_at(blob, off) != 3
                || read_u16_at(blob, off + stride) != 6
                || read_u16_at(blob, off + 2 * stride) != 9
            {
                continue;
            }
            let mut rows = Vec::with_capacity(64);
            let mut prev_sp = 0usize;
            let mut pos = off;
            while pos + stride <= blob.len() && rows.len() < 256 {
                let sp = read_u16_at(blob, pos) as usize;
                if sp <= prev_sp || sp > MAX_XY_SPECIES {
                    break;
                }
                rows.push(pos);
                prev_sp = sp;
                pos += stride;
            }
            if rows.len() < 10 {
                continue;
            }
            for val_off in 2..stride {
                if let Some(map) = check_sparse_field(blob, &rows, val_off, false, archive_len) {
                    return Some(map);
                }
            }
            if stride >= 4 {
                for val_off in 2..=(stride - 2) {
                    if let Some(map) = check_sparse_field(blob, &rows, val_off, true, archive_len) {
                        return Some(map);
                    }
                }
            }
        }
    }
    None
}

/// Derives the `species_id -> a/0/9/3 entry` icon map from `a/0/0/7` entry `0` by filtering out
/// per-model 3D-only entries (such as Female Venusaur at `m=3`, flagged in the `e0[2888..]` tail)
/// and verifying all visually confirmed anchors (`#1..#7`, `#98..#100`, `#524..#525`).
fn try_a007_tail_filtered_map(
    e0: &[u8],
    archive_len: usize,
) -> (Option<(Vec<u16>, String)>, String) {
    if e0.len() < 2890 || archive_len <= 678 {
        return (None, String::new());
    }
    let tail_off = 2888usize;
    let tail_len = (e0.len() - tail_off) / 2;
    let preds: &[(&str, fn(u16) -> bool)] = &[
        ("a007_t0", |w| w == 0),
        ("a007_t1", |w| (w & 1) == 0),
        ("a007_t3", |w| (w & 3) == 0),
        ("a007_tff", |w| (w & 0x00FF) == 0),
    ];

    let mut summary_t0 = String::new();
    let mut summary_t1 = String::new();
    for &(tag, pred) in preds {
        let mut next_icon_idx = 1usize;
        let mut kept_before_98 = 0usize;
        let mut kept_before_524 = 0usize;
        let mut map = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
        for s in 1..=MAX_XY_SPECIES {
            if s == 98 {
                kept_before_98 = next_icon_idx - 1;
            } else if s == 524 {
                kept_before_524 = next_icon_idx - 1;
            }
            let start = read_u16_at(e0, (s - 1) * 4) as usize;
            let cnt = e0[(s - 1) * 4 + 2] as usize;
            let end = if s < MAX_XY_SPECIES {
                (read_u16_at(e0, s * 4) as usize).min(tail_len)
            } else {
                (start + cnt.max(1)).min(tail_len)
            };
            let mut kept_for_sp: Vec<u16> = Vec::new();
            if start < tail_len && end > start {
                for m in start..end {
                    let w = read_u16_at(e0, tail_off + m * 2);
                    if pred(w) {
                        kept_for_sp.push(next_icon_idx.min(archive_len - 1) as u16);
                        next_icon_idx += 1;
                    }
                }
            }
            if kept_for_sp.is_empty() {
                map[s] = next_icon_idx.min(archive_len - 1) as u16;
            } else {
                let off = xy_leading_mega_offset(s) as usize;
                map[s] = kept_for_sp
                    .get(off)
                    .copied()
                    .unwrap_or_else(|| *kept_for_sp.last().unwrap());
            }
        }
        let total_kept = next_icon_idx - 1;
        if tag == "a007_t0" {
            summary_t0 = format!("{kept_before_98}/{kept_before_524}/{total_kept}");
        } else if tag == "a007_t1" {
            summary_t1 = format!("{kept_before_98}/{kept_before_524}/{total_kept}");
        }
        let verified = map[1] == 1
            && map[2] == 2
            && map[3] == 4
            && map[4] == 5
            && map[5] == 6
            && map[6] == 9
            && map[7] == 10
            && map[98] == 110
            && (111..=112).contains(&map[99])
            && map[100] == 113
            && map[524] == 653
            && map[525] == 654
            && (1..=MAX_XY_SPECIES).all(|s| (map[s] as usize) < archive_len);
        if verified {
            return (Some((map, tag.to_owned())), format!("t0={summary_t0}"));
        }
    }

    let mut tvals: Vec<u16> = Vec::new();
    for m in 0..tail_len {
        let w = read_u16_at(e0, tail_off + m * 2);
        if !tvals.contains(&w) {
            tvals.push(w);
            if tvals.len() >= 8 {
                break;
            }
        }
    }
    let mut fvals: Vec<u8> = Vec::new();
    for s in 1..=MAX_XY_SPECIES {
        let f = e0[(s - 1) * 4 + 3];
        if !fvals.contains(&f) {
            fvals.push(f);
            if fvals.len() >= 8 {
                break;
            }
        }
    }
    let th = tvals
        .iter()
        .map(|w| format!("{w:04X}"))
        .collect::<Vec<_>>()
        .join("/");
    let fh = fvals
        .iter()
        .map(|f| format!("{f:02X}"))
        .collect::<Vec<_>>()
        .join("/");
    (
        None,
        format!("t0={summary_t0},t1={summary_t1},tvals={th},fvals={fh}"),
    )
}

/// Checks `a/0/0/7` entry `0` using tail-filtered icon derivation and Pokémon icon table scanners zero-copy via mmap.
fn try_a007_pokemon_map(
    title: &zakuro_fs::Title,
    archive_len: usize,
) -> (Option<(Vec<u16>, String)>, String) {
    let Some((img, garc_off, garc_len)) = title.romfs_file_location("a/0/0/7") else {
        return (None, "no_a007".to_owned());
    };
    let Some(garc_slice) = img.data().get(garc_off..garc_off + garc_len) else {
        return (None, "bad_slice".to_owned());
    };
    let Ok(idx) = GarcIndex::parse(garc_slice) else {
        return (None, "bad_garc".to_owned());
    };
    let Some(raw0) = idx.entry_slice(garc_slice, 0) else {
        return (None, "no_e0".to_owned());
    };
    let e0 = decompress_entry_if_lz11(raw0);
    let sample = |k: usize| -> String {
        let byte_off = k * 4;
        if byte_off + 2 <= e0.len() {
            read_u16_at(&e0, byte_off).to_string()
        } else {
            "-".to_owned()
        }
    };
    let diag = format!(
        "{}:{},{},{},{},{},{},{}",
        e0.len(),
        sample(0),
        sample(1),
        sample(2),
        sample(3),
        sample(4),
        sample(98),
        sample(524)
    );
    if e0.len() < MAX_XY_SPECIES * 2 {
        return (None, diag);
    }
    let (tail_res, tail_diag) = try_a007_tail_filtered_map(&e0, archive_len);
    if let Some(hit) = tail_res {
        return (Some(hit), diag);
    }
    if let Some((map, src)) = scan_blob_for_pokemon_map(&e0, archive_len, "a007") {
        return (Some((map, src)), diag);
    }
    let full_diag = if tail_diag.is_empty() {
        diag
    } else {
        format!("{diag},{tail_diag}")
    };
    (None, full_diag)
}

/// Scans a binary blob for Pokémon X/Y's strided `u16_le` item-icon lookup table (`item_id = 1..=717`)
/// anchored by items `#1..#54` (`0..53`), Wings `#565..#571` hitting entry `442`, and valid bounds `< 579`.
fn scan_item_icon_table(blob: &[u8], archive_len: usize) -> Option<(Vec<u16>, usize, usize)> {
    if archive_len == 0 {
        return None;
    }
    for stride in [2usize, 4, 6, 8, 12, 16, 20, 24] {
        let span = (MAX_XY_ITEM_ID - 1) * stride + 2;
        if blob.len() < span {
            continue;
        }
        let max_off = blob.len() - span;
        for off in (0..=max_off).step_by(2) {
            let v1 = read_u16_at(blob, off);
            if v1 > 16 {
                continue;
            }
            let delta = -(v1 as i32);
            if read_u16_at(blob, off + 3 * stride) as i32 + delta != 3 {
                continue;
            }
            if read_u16_at(blob, off + 16 * stride) as i32 + delta != 16 {
                continue;
            }
            if read_u16_at(blob, off + 53 * stride) as i32 + delta != 53 {
                continue;
            }
            let mut wing_hits_442 = false;
            for w in 565..=571 {
                if read_u16_at(blob, off + (w - 1) * stride) as i32 + delta == 442 {
                    wing_hits_442 = true;
                    break;
                }
            }
            if !wing_hits_442 {
                continue;
            }
            let mut valid = true;
            for id in 1..=54 {
                if read_u16_at(blob, off + (id - 1) * stride) as i32 + delta != (id as i32) - 1 {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            for w in 565..571 {
                let a = read_u16_at(blob, off + (w - 1) * stride);
                let b = read_u16_at(blob, off + w * stride);
                if b != a + 1 {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            let mut map = vec![UNMAPPED_ENTRY; MAX_XY_ITEM_ID + 1];
            for id in 1..=MAX_XY_ITEM_ID {
                let raw = read_u16_at(blob, off + (id - 1) * stride);
                if raw == UNMAPPED_ENTRY {
                    map[id] = UNMAPPED_ENTRY;
                } else {
                    let mapped = raw as i32 + delta;
                    if mapped < 0 || (mapped as usize) >= archive_len {
                        valid = false;
                        break;
                    }
                    map[id] = mapped as u16;
                }
            }
            if valid {
                return Some((map, off, stride));
            }
        }
    }
    None
}

fn read_romfs_owned_or_slice<'a>(
    title: &'a zakuro_fs::Title,
    path: &str,
    scratch: &'a mut Option<Vec<u8>>,
) -> Option<&'a [u8]> {
    if let Some(s) = title.romfs_file_slice(path) {
        return Some(s);
    }
    *scratch = title.read_romfs_file(path);
    scratch.as_deref()
}

fn is_non_table_binary_header(dec: &[u8]) -> bool {
    if dec.len() >= 4 {
        let m4 = &dec[..4];
        if matches!(
            m4,
            b"CLIM"
                | b"BCH\0"
                | b"CGFX"
                | b"CSAR"
                | b"FLYT"
                | b"FLIM"
                | b"FLAN"
                | b"CFNT"
                | b"CWAV"
                | b"CSEQ"
        ) {
            return true;
        }
    }
    if dec.len() >= 2 {
        let m2 = &dec[..2];
        if matches!(m2, b"ZO" | b"PC" | b"PT") {
            return true;
        }
    }
    false
}

fn scan_blob_for_pokemon_map(
    blob: &[u8],
    archive_len: usize,
    tag: &str,
) -> Option<(Vec<u16>, String)> {
    if let Some(map) = scan_pokemon_cum_table(blob, archive_len) {
        return Some((map, format!("{tag}_cum")));
    }
    if let Some(map) = scan_pokemon_extra_offset_table(blob, archive_len) {
        return Some((map, format!("{tag}_extra")));
    }
    if let Some(map) = scan_pokemon_reverse_table(blob, archive_len) {
        return Some((map, format!("{tag}_rev")));
    }
    if let Some(map) = scan_pokemon_count_table(blob, archive_len) {
        return Some((map, format!("{tag}_cnt")));
    }
    if let Some(map) = scan_pokemon_sparse_table(blob, archive_len) {
        return Some((map, format!("{tag}_sparse")));
    }
    None
}

fn resolve_pokemon_icon_map(
    title: &zakuro_fs::Title,
    pokemon_icons: &SpriteArchive,
    code_bin: Option<&[u8]>,
) -> (Vec<u16>, String, String, usize, usize) {
    let archive_len = pokemon_icons
        .index
        .as_ref()
        .map_or(0, |i| i.entries().len());
    let (a007_map, a007_diag) = try_a007_pokemon_map(title, archive_len);
    let mut cro_files: Vec<String> = title
        .list_romfs_dir("")
        .into_iter()
        .filter(|name| name.to_ascii_lowercase().ends_with(".cro"))
        .collect();
    let cro_count = cro_files.len();

    if let Some((map, src)) = a007_map {
        return (map, src, a007_diag, cro_count, 0);
    }

    let mut nb093 = 0usize;
    if let Some(idx) = pokemon_icons.index.as_ref() {
        for ent in 0..archive_len {
            if let Some(raw) = idx.entry_slice(&pokemon_icons.raw, ent) {
                if raw.len() > 128 * 1024 {
                    continue;
                }
                let dec = decompress_entry_if_lz11(raw);
                if dec.len() <= 512 * 1024 && find_bclim_footer(&dec).is_none() {
                    nb093 += 1;
                    if let Some((map, src)) =
                        scan_blob_for_pokemon_map(&dec, archive_len, &format!("a093_e{ent}"))
                    {
                        return (map, src, a007_diag, cro_count, 0);
                    }
                }
            }
        }
    }

    if let Some(code) = code_bin {
        if let Some((map, src)) = scan_blob_for_pokemon_map(code, archive_len, "code") {
            return (map, src, a007_diag, cro_count, 0);
        }
    }

    if cro_files.is_empty() {
        cro_files = [
            "DllPokeList.cro",
            "DllBox.cro",
            "DllZukan.cro",
            "DllStatus.cro",
            "DllBag.cro",
            "DllField.cro",
            "DllBattle.cro",
            "DllMenu.cro",
            "DllPss.cro",
            "DllGts.cro",
            "DllTrade.cro",
            "DllHallOfFame.cro",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    }
    for cro_name in &cro_files {
        let mut scratch = None;
        if let Some(cro) = read_romfs_owned_or_slice(title, cro_name, &mut scratch) {
            let tag = cro_name
                .strip_suffix(".cro")
                .or_else(|| cro_name.strip_suffix(".CRO"))
                .unwrap_or(cro_name);
            if let Some((map, src)) = scan_blob_for_pokemon_map(cro, archive_len, tag) {
                return (map, src, a007_diag, cro_count, 0);
            }
        }
    }

    let mut romfs_files = 0usize;
    let mut garc_count = 0usize;
    let mut inner_gents = 0usize;
    let mut total_inner_decomp_bytes = 0usize;
    const INNER_DECOMP_BUDGET: usize = 24 * 1024 * 1024;

    let mut romfs_paths = title.list_romfs_files_recursive("", 5);
    romfs_paths.sort_by_key(|p| {
        let lp = p.to_ascii_lowercase();
        let prio = if lp.starts_with("a/0/9/")
            || lp.starts_with("a/1/4/")
            || lp.starts_with("a/2/1/")
        {
            0u8
        } else {
            1u8
        };
        (prio, lp)
    });

    for rel_path in romfs_paths {
        romfs_files += 1;
        let lower = rel_path.to_ascii_lowercase();
        if lower == "a/0/9/3"
            || lower == "a/0/9/4"
            || lower == "a/0/0/7"
            || (!lower.contains('/') && lower.ends_with(".cro"))
        {
            continue;
        }
        let mut owned_scratch = None;
        let loc = title.romfs_file_location(&rel_path);
        let data: &[u8] = if let Some((ref img, off, len)) = loc {
            let Some(s) = img.data().get(off..off + len) else {
                continue;
            };
            s
        } else if lower.ends_with(".crs") {
            let Some(s) = read_romfs_owned_or_slice(title, &rel_path, &mut owned_scratch) else {
                continue;
            };
            s
        } else {
            continue;
        };

        let tag = rel_path.replace('/', "");
        if data.len() <= 2 * 1024 * 1024 && find_bclim_footer(data).is_none() {
            if let Some((map, src)) = scan_blob_for_pokemon_map(data, archive_len, &tag) {
                return (map, src, a007_diag, cro_count, inner_gents);
            }
        }
        if data.len() >= 16 && &data[..4] == b"CRAG" {
            if let Ok(idx) = GarcIndex::parse(data) {
                garc_count += 1;
                let n = idx.entries().len();
                if n > 0 {
                    let endpoints = if n == 1 { vec![0usize] } else { vec![0usize, n - 1] };
                    for ent in endpoints {
                        if let Some(raw_e) = idx.entry_slice(data, ent) {
                            if raw_e.len() > 128 * 1024 {
                                continue;
                            }
                            let dec = decompress_entry_if_lz11(raw_e);
                            if dec.len() <= 512 * 1024 && find_bclim_footer(&dec).is_none() {
                                if let Some((map, src)) = scan_blob_for_pokemon_map(
                                    &dec,
                                    archive_len,
                                    &format!("{tag}_e{ent}"),
                                ) {
                                    return (map, src, a007_diag, cro_count, inner_gents);
                                }
                            }
                        }
                    }
                    if n > 2 && total_inner_decomp_bytes < INNER_DECOMP_BUDGET {
                        let inner_end = (n - 1).min(257);
                        for ent in 1..inner_end {
                            if total_inner_decomp_bytes >= INNER_DECOMP_BUDGET {
                                break;
                            }
                            let Some(raw_e) = idx.entry_slice(data, ent) else {
                                continue;
                            };
                            if !(100..=65536).contains(&raw_e.len()) {
                                continue;
                            }
                            let dec = decompress_entry_if_lz11(raw_e);
                            if !(100..=512 * 1024).contains(&dec.len()) {
                                continue;
                            }
                            total_inner_decomp_bytes += dec.len();
                            if is_non_table_binary_header(&dec)
                                || find_bclim_footer(&dec).is_some()
                            {
                                continue;
                            }
                            inner_gents += 1;
                            if let Some((map, src)) = scan_blob_for_pokemon_map(
                                &dec,
                                archive_len,
                                &format!("{tag}_e{ent}"),
                            ) {
                                return (map, src, a007_diag, cro_count, inner_gents);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut fallback = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
    for s in 1..=MAX_XY_SPECIES {
        if s < archive_len {
            fallback[s] = s as u16;
        }
    }
    let ext_diag = format!("{a007_diag},romfs={romfs_files}/{garc_count},nb093={nb093}");
    (fallback, "fallback".to_owned(), ext_diag, cro_count, inner_gents)
}

fn probe_personal_218(title: &zakuro_fs::Title) -> String {
    let Some((img, garc_off, garc_len)) = title.romfs_file_location("a/2/1/8") else {
        return "-".to_owned();
    };
    let Some(garc_slice) = img.data().get(garc_off..garc_off + garc_len) else {
        return "-".to_owned();
    };
    let Ok(idx) = GarcIndex::parse(garc_slice) else {
        return "-".to_owned();
    };
    let n = idx.entries().len();
    if n == 0 {
        return "-".to_owned();
    }
    let last_dec = idx
        .entry_slice(garc_slice, n - 1)
        .map(decompress_entry_if_lz11);
    let combined = last_dec
        .as_deref()
        .filter(|b| b.len() >= 0x40 * (MAX_XY_SPECIES + 1) && b.len() % 0x40 == 0);

    let mut fc98 = 0usize;
    let mut fc524 = 0usize;
    let mut fc721 = 0usize;
    let mut fs3 = 0u16;
    let mut fs6 = 0u16;
    let mut fs9 = 0u16;
    for s in 1..=MAX_XY_SPECIES {
        let owned;
        let rec: Option<&[u8]> = if let Some(tbl) = combined {
            tbl.get(s * 0x40..s * 0x40 + 0x40)
        } else {
            owned = idx
                .entry_slice(garc_slice, s)
                .map(decompress_entry_if_lz11);
            owned.as_deref().filter(|b| b.len() >= 0x40)
        };
        let Some(r) = rec else {
            continue;
        };
        let fc = r[0x20] as usize;
        if s < 98 {
            fc98 += fc;
        }
        if s < 524 {
            fc524 += fc;
        }
        fc721 += fc;
        let fs = read_u16_at(r, 0x1E);
        match s {
            3 => fs3 = fs,
            6 => fs6 = fs,
            9 => fs9 = fs,
            _ => {}
        }
    }
    format!("{fc98}/{fc524}/{fc721}:{fs3},{fs6},{fs9}")
}

fn probe_garc_sizes(title: &zakuro_fs::Title, path: &str) -> String {
    let Some((img, garc_off, garc_len)) = title.romfs_file_location(path) else {
        return "-".to_owned();
    };
    let Some(garc_slice) = img.data().get(garc_off..garc_off + garc_len) else {
        return "-".to_owned();
    };
    let Ok(idx) = GarcIndex::parse(garc_slice) else {
        return "-".to_owned();
    };
    let n = idx.entries().len();
    let lens = (0..n.min(4))
        .map(|e| {
            idx.entry_slice(garc_slice, e)
                .map(|r| decompress_entry_if_lz11(r).len().to_string())
                .unwrap_or_else(|| "-".to_owned())
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{n}({lens})")
}

fn probe_fallback_diag(
    title: &zakuro_fs::Title,
    pokemon_icons: &SpriteArchive,
    code_bin: Option<&[u8]>,
    item_loc: Option<(usize, usize)>,
    inner_gents: usize,
) -> String {
    let archive_len = pokemon_icons
        .index
        .as_ref()
        .map_or(0, |i| i.entries().len());
    let (e0_len, e0_bclim) = pokemon_icons
        .index
        .as_ref()
        .and_then(|idx| idx.entry_slice(&pokemon_icons.raw, 0))
        .map(|raw0| {
            let dec = decompress_entry_if_lz11(raw0);
            (dec.len(), usize::from(find_bclim_footer(&dec).is_some()))
        })
        .unwrap_or((0, 0));

    let item_str = item_loc
        .map(|(off, stride)| format!("{off:X}:{stride}"))
        .unwrap_or_else(|| "-".to_owned());
    let p218 = probe_personal_218(title);
    let a142 = probe_garc_sizes(title, "a/1/4/2");

    let mut sp36935_cnt = 0usize;
    let mut sp36935_first = String::from("-");
    let mut p113_cnt = 0usize;
    let mut p113_first = String::from("-");
    let mut p113_rej = String::from("-");
    if let Some(code) = code_bin {
        for stride in [4usize, 6, 8, 12] {
            let span = 3 * stride + 4;
            if code.len() < span {
                continue;
            }
            for off in (0..=(code.len() - span)).step_by(2) {
                if read_u16_at(code, off) == 3
                    && read_u16_at(code, off + stride) == 6
                    && read_u16_at(code, off + 2 * stride) == 9
                    && read_u16_at(code, off + 3 * stride) == 35
                {
                    sp36935_cnt += 1;
                    if sp36935_cnt == 1 {
                        let v3 = read_u16_at(code, off + 2);
                        let v6 = read_u16_at(code, off + stride + 2);
                        let v9 = read_u16_at(code, off + 2 * stride + 2);
                        sp36935_first = format!("{off:X}:{stride}:{v3},{v6},{v9}");
                    }
                }
            }
        }
        for stride in [2usize, 4, 6, 8, 10, 12, 16, 20, 24, 32, 48, 64] {
            let span = (524 - 100) * stride + 2;
            if code.len() < span {
                continue;
            }
            for off in (0..=(code.len() - span)).step_by(2) {
                let r0 = read_u16_at(code, off);
                if r0 > 1024 {
                    continue;
                }
                let mut ok = true;
                for k in 1..8usize {
                    if read_u16_at(code, off + k * stride) != r0 + k as u16 {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                let v524 = read_u16_at(code, off + (524 - 100) * stride);
                if v524 == r0 + 540 {
                    p113_cnt += 1;
                    if p113_cnt == 1 {
                        let fmt_opt = |delta_back: usize| -> String {
                            off.checked_sub(delta_back * stride)
                                .map(|o| read_u16_at(code, o).to_string())
                                .unwrap_or_else(|| "-".to_owned())
                        };
                        p113_first = format!(
                            "{off:X}:{stride}:{},{},{},{r0},{v524}",
                            fmt_opt(99),
                            fmt_opt(97),
                            fmt_opt(2)
                        );
                        if let Some(base_off) = off.checked_sub(99 * stride) {
                            let val = |s: usize| -> Option<i32> {
                                code.get(base_off + (s - 1) * stride..base_off + (s - 1) * stride + 2)
                                    .map(|b| (u16::from_le_bytes([b[0], b[1]]) as i32) - (r0 as i32) + 113)
                            };
                            p113_rej = if val(1) != Some(1) || val(2) != Some(2) {
                                format!("1_2={:?},{:?}", val(1), val(2))
                            } else if !val(3).is_some_and(|v| (3..=4).contains(&v)) || val(4) != Some(5) || val(5) != Some(6) {
                                format!("3_5={:?},{:?},{:?}", val(3), val(4), val(5))
                            } else if !val(6).is_some_and(|v| (7..=9).contains(&v)) || val(7) != Some(10) || val(8) != Some(11) {
                                format!("6_8={:?},{:?},{:?}", val(6), val(7), val(8))
                            } else if !val(9).is_some_and(|v| (12..=13).contains(&v)) || val(10) != Some(14) {
                                format!("9_10={:?},{:?}", val(9), val(10))
                            } else if !val(35).is_some_and(|v| (39..=40).contains(&v)) || !val(36).is_some_and(|v| (41..=42).contains(&v)) || !val(61).is_some_and(|v| (69..=70).contains(&v)) || !val(62).is_some_and(|v| (71..=72).contains(&v)) {
                                format!("asym={:?},{:?},{:?},{:?}", val(35), val(36), val(61), val(62))
                            } else if val(98) != Some(110) || !val(99).is_some_and(|v| (111..=112).contains(&v)) || val(525) != Some(654) {
                                format!("98_525={:?},{:?},{:?}", val(98), val(99), val(525))
                            } else {
                                let mut prev = 0i32;
                                let mut rej = String::from("ok");
                                for s in 1..=718 {
                                    let v = val(s).unwrap_or(-1);
                                    if v < 0 || (v as usize) >= archive_len {
                                        rej = format!("oob_s{s}={v}");
                                        break;
                                    }
                                    if s <= 107 && v <= prev {
                                        rej = format!("mono_s{s}={v}<={prev}");
                                        break;
                                    }
                                    if s <= 107 {
                                        prev = v;
                                    }
                                }
                                rej
                            };
                        } else {
                            p113_rej = "no_base".to_owned();
                        }
                    }
                }
            }
        }
    }

    format!(
        "item={item_str},p218={p218},a142={a142},gents={inner_gents},sp36935={sp36935_cnt}@{sp36935_first},p113={p113_cnt}@{p113_first},p113r={p113_rej},a093={archive_len}(e0={e0_len},bclim={e0_bclim})"
    )
}

fn resolve_item_icon_map(
    title: &zakuro_fs::Title,
    item_icons: &SpriteArchive,
    code_bin: Option<&[u8]>,
) -> (Vec<u16>, String, Option<(usize, usize)>) {
    let archive_len = item_icons.index.as_ref().map_or(0, |i| i.entries().len());
    if let Some(raw0) = item_icons
        .index
        .as_ref()
        .and_then(|idx| idx.entry_slice(&item_icons.raw, 0))
    {
        let e0 = decompress_entry_if_lz11(raw0);
        if find_bclim_footer(&e0).is_none() {
            if let Some((map, off, stride)) = scan_item_icon_table(&e0, archive_len) {
                return (map, "a094_e0".to_owned(), Some((off, stride)));
            }
        }
    }

    if let Some(code) = code_bin {
        if let Some((map, off, stride)) = scan_item_icon_table(code, archive_len) {
            return (map, "code".to_owned(), Some((off, stride)));
        }
    }

    for cro_name in ["DllBag.cro", "DllBattle.cro", "DllField.cro", "DllShop.cro"] {
        let mut scratch = None;
        if let Some(cro) = read_romfs_owned_or_slice(title, cro_name, &mut scratch) {
            if let Some((map, off, stride)) = scan_item_icon_table(cro, archive_len) {
                return (
                    map,
                    cro_name.trim_end_matches(".cro").to_owned(),
                    Some((off, stride)),
                );
            }
        }
    }

    let mut fallback = vec![UNMAPPED_ENTRY; MAX_XY_ITEM_ID + 1];
    for id in 1..=112usize {
        if id - 1 < archive_len {
            fallback[id] = (id - 1) as u16;
        }
    }
    (fallback, "fallback".to_owned(), None)
}

/// Attaches `a/0/9/3` and `a/0/9/4` GARC archives from the user's BYOD X/Y RomFS at boot.
pub fn attach_title(title: &zakuro_fs::Title) {
    let pid = title.program_id();
    if pid != TITLE_POKEMON_X && pid != TITLE_POKEMON_Y {
        return;
    }
    let pokemon_icons = title
        .read_romfs_file("a/0/9/3")
        .map(|b| parse_archive(b, "a/0/9/3"))
        .unwrap_or_default();
    let item_icons = title
        .read_romfs_file("a/0/9/4")
        .map(|b| parse_archive(b, "a/0/9/4"))
        .unwrap_or_default();

    let code_bin = title.code().ok();
    let (pokemon_map, mon_src, a007_524, cro_count, inner_gents) =
        resolve_pokemon_icon_map(title, &pokemon_icons, code_bin.as_deref());
    let (item_map, item_src, item_loc) =
        resolve_item_icon_map(title, &item_icons, code_bin.as_deref());
    let fallback_diag = if mon_src == "fallback" {
        format!(
            ",{}",
            probe_fallback_diag(
                title,
                &pokemon_icons,
                code_bin.as_deref(),
                item_loc,
                inner_gents,
            )
        )
    } else {
        String::new()
    };
    drop(code_bin);

    let m1 = pokemon_map.get(1).copied().unwrap_or(UNMAPPED_ENTRY);
    let m3 = pokemon_map.get(3).copied().unwrap_or(UNMAPPED_ENTRY);
    let m4 = pokemon_map.get(4).copied().unwrap_or(UNMAPPED_ENTRY);
    let m6 = pokemon_map.get(6).copied().unwrap_or(UNMAPPED_ENTRY);
    let m7 = pokemon_map.get(7).copied().unwrap_or(UNMAPPED_ENTRY);
    let m98 = pokemon_map.get(98).copied().unwrap_or(UNMAPPED_ENTRY);
    let m99 = pokemon_map.get(99).copied().unwrap_or(UNMAPPED_ENTRY);
    let m100 = pokemon_map.get(100).copied().unwrap_or(UNMAPPED_ENTRY);
    let m524 = pokemon_map.get(524).copied().unwrap_or(UNMAPPED_ENTRY);
    let m653 = pokemon_map.get(653).copied().unwrap_or(UNMAPPED_ENTRY);
    let i4 = item_map.get(4).copied().unwrap_or(UNMAPPED_ENTRY);
    let i17 = item_map.get(17).copied().unwrap_or(UNMAPPED_ENTRY);
    let i442 = item_map.get(442).copied().unwrap_or(UNMAPPED_ENTRY);
    let i637 = item_map.get(637).copied().unwrap_or(UNMAPPED_ENTRY);

    let status = format!(
        "mon={mon_src} (#1->{m1},#3->{m3},#4->{m4},#6->{m6},#7->{m7},#98->{m98},#99->{m99},#100->{m100},#524->{m524},#653->{m653},a007={a007_524},cros={cro_count}{fallback_diag}) · item={item_src} (#4->{i4},#17->{i17},#442->{i442},#637->{i637})"
    );
    log::info!("PokéZ Sprites: {status}");

    *SPRITE_ARCHIVES.write().unwrap_or_else(|e| e.into_inner()) = Some(SpriteArchives {
        pokemon_icons,
        item_icons,
        pokemon_map,
        item_map,
        status,
    });
}

/// Releases cached RomFS sprite archives on game restart or exit.
pub fn clear() {
    *SPRITE_ARCHIVES.write().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Maps Nintendo 3DS `BCLIM` format byte (`0..=13`) to `zakuro_gpu::texture::TextureFormat`.
pub fn bclim_format_to_texture(fmt: u8) -> Option<TextureFormat> {
    match fmt {
        0 => Some(TextureFormat::L8),
        1 => Some(TextureFormat::A8),
        2 => Some(TextureFormat::La4),
        3 => Some(TextureFormat::La8),
        4 => Some(TextureFormat::Hilo8),
        5 => Some(TextureFormat::Rgb565),
        6 => Some(TextureFormat::Rgb8),
        7 => Some(TextureFormat::Rgba5551),
        8 => Some(TextureFormat::Rgba4),
        9 => Some(TextureFormat::Rgba8),
        10 => Some(TextureFormat::Etc1),
        11 => Some(TextureFormat::Etc1A4),
        12 => Some(TextureFormat::L4),
        13 => Some(TextureFormat::A4),
        _ => None,
    }
}

fn find_bclim_footer(data: &[u8]) -> Option<usize> {
    if data.len() < 0x28 {
        return None;
    }
    let tail_off = data.len() - 0x28;
    if data.get(tail_off..tail_off + 4) == Some(b"CLIM")
        && data.get(tail_off + 0x14..tail_off + 0x18) == Some(b"imag")
    {
        return Some(tail_off);
    }
    let scan_start = data.len().saturating_sub(256);
    for off in (scan_start..=tail_off).rev() {
        if data.get(off..off + 4) == Some(b"CLIM")
            && data.get(off + 0x14..off + 0x18) == Some(b"imag")
        {
            return Some(off);
        }
    }
    None
}

#[inline]
const fn expand5(v: u8) -> u8 {
    (v << 3) | (v >> 2)
}

#[inline]
fn decode_rgba5551_argb(v: u16) -> u32 {
    if (v & 1) == 0 {
        return 0;
    }
    let r = expand5(((v >> 11) & 0x1F) as u8) as u32;
    let g = expand5(((v >> 6) & 0x1F) as u8) as u32;
    let b = expand5(((v >> 1) & 0x1F) as u8) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

#[inline]
const fn d2xy_8x8(d: u32) -> (u32, u32) {
    let x = (d & 1) | ((d >> 1) & 2) | ((d >> 2) & 4);
    let y = ((d >> 1) & 1) | ((d >> 2) & 2) | ((d >> 3) & 4);
    (x, y)
}

/// Decodes Pokémon X/Y's custom paletted `BCLIM` variant (format `7` with leading `u16_le == 2` header).
fn decode_xy7_palette_bclim(pixel_slice: &[u8], width: u32, height: u32) -> Option<(u32, u32, Vec<u32>)> {
    if pixel_slice.len() < 4 || u16::from_le_bytes([pixel_slice[0], pixel_slice[1]]) != 2 {
        return None;
    }
    let colors = u16::from_le_bytes([pixel_slice[2], pixel_slice[3]]) as usize;
    let palette_end = 4 + colors * 2;
    if colors == 0 || colors > 256 || palette_end > pixel_slice.len() {
        return None;
    }

    let mut palette = Vec::with_capacity(colors);
    for idx in 0..colors {
        let off = 4 + idx * 2;
        let raw = u16::from_le_bytes([pixel_slice[off], pixel_slice[off + 1]]);
        palette.push(decode_rgba5551_argb(raw));
    }

    let base_w = (width as usize).max(8).next_power_of_two();
    let base_h = (height as usize).max(8).next_power_of_two();
    let base_size = base_w.max(base_h) as u32;
    let tiles_per_row = (base_size / 8).max(1);
    let mut argb = vec![0u32; (width * height) as usize];
    let indices = &pixel_slice[palette_end..];
    let total = base_size * base_size;

    if colors <= 0x10 {
        for i in (0..total).step_by(2) {
            let Some(&b) = indices.get((i / 2) as usize) else {
                break;
            };
            let (lx, ly) = d2xy_8x8(i & 63);
            let tile = i / 64;
            let x = (tile % tiles_per_row) * 8 + lx;
            let y = (tile / tiles_per_row) * 8 + ly;
            if x < width && y < height {
                argb[(y * width + x) as usize] = palette.get((b >> 4) as usize).copied().unwrap_or(0);
            }
            if x + 1 < width && y < height {
                argb[(y * width + x + 1) as usize] =
                    palette.get((b & 0x0F) as usize).copied().unwrap_or(0);
            }
        }
    } else {
        for i in 0..total {
            let Some(&b) = indices.get(i as usize) else {
                break;
            };
            let (lx, ly) = d2xy_8x8(i & 63);
            let tile = i / 64;
            let x = (tile % tiles_per_row) * 8 + lx;
            let y = (tile / tiles_per_row) * 8 + ly;
            if x < width && y < height {
                argb[(y * width + x) as usize] = palette.get(b as usize).copied().unwrap_or(0);
            }
        }
    }

    Some((width, height, argb))
}

/// Decodes a 3DS `BCLIM` buffer (optionally LZ11-compressed) into `(width, height, argb8888)`.
pub fn decode_bclim_argb(raw: &[u8]) -> Option<(u32, u32, Vec<u32>)> {
    let data: Cow<'_, [u8]> = if raw.first() == Some(&0x11) {
        if let Some(dec) = try_decompress_lz11(raw) {
            Cow::Owned(dec)
        } else {
            Cow::Borrowed(raw)
        }
    } else {
        Cow::Borrowed(raw)
    };

    let footer_off = find_bclim_footer(&data)?;
    let footer = &data[footer_off..footer_off + 0x28];
    let width = u16::from_le_bytes([footer[0x1C], footer[0x1D]]) as u32;
    let height = u16::from_le_bytes([footer[0x1E], footer[0x1F]]) as u32;
    let raw_fmt = footer[0x20];
    let fmt = bclim_format_to_texture(raw_fmt)?;
    let flags = footer[0x21];

    if width == 0 || height == 0 || width > 512 || height > 512 {
        return None;
    }
    let data_len =
        u32::from_le_bytes([footer[0x24], footer[0x25], footer[0x26], footer[0x27]]) as usize;
    let pixel_slice = if data_len > 0 && data_len <= footer_off {
        &data[footer_off - data_len..footer_off]
    } else {
        &data[..footer_off]
    };

    if raw_fmt == 7
        && pixel_slice.len() >= 4
        && u16::from_le_bytes([pixel_slice[0], pixel_slice[1]]) == 2
    {
        if let Some(decoded) = decode_xy7_palette_bclim(pixel_slice, width, height) {
            return Some(decoded);
        }
    }

    let mut pw = (width as usize).max(8).next_power_of_two() as u32;
    let mut ph = (height as usize).max(8).next_power_of_two() as u32;
    if fmt == TextureFormat::Rgba8 && ((pw * ph) as usize) * 4 > pixel_slice.len() {
        pw = ((width + 7) & !7).max(8);
        ph = ((height + 7) & !7).max(8);
    }

    let rotate90 = (flags & 4) != 0;
    let transpose = (flags & 8) != 0;
    let (decode_w, decode_h) = if rotate90 || transpose {
        (ph, pw)
    } else {
        (pw, ph)
    };

    let rgba = match fmt {
        TextureFormat::Etc1 | TextureFormat::Etc1A4 => {
            decode_etc1_texture(pixel_slice, fmt, decode_w, decode_h)?
        }
        _ => decode_texture(pixel_slice, fmt, decode_w, decode_h)?,
    };

    let mut argb = vec![0u32; (width * height) as usize];
    for sy in 0..decode_h {
        for sx in 0..decode_w {
            let (mut tx, mut ty) = (sx, sy);
            if rotate90 {
                let tmp = tx;
                tx = ty;
                ty = ph - 1 - tmp;
            }
            if transpose {
                std::mem::swap(&mut tx, &mut ty);
            }
            if tx < width && ty < height {
                let [r, g, b, a] = rgba[(sy * decode_w + sx) as usize];
                let px =
                    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                argb[(ty * width + tx) as usize] = px;
            }
        }
    }
    Some((width, height, argb))
}

fn decode_archive_entry(archive: &SpriteArchive, entry_idx: usize) -> Option<(u32, u32, Vec<u32>)> {
    let idx = archive.index.as_ref()?;
    let slice = idx.entry_slice(&archive.raw, entry_idx)?;
    decode_bclim_argb(slice)
}

/// Decodes a Pokémon mini-sprite (`40×30`) from `a/0/9/3` by National Pokédex `species_id`.
pub fn decode_pokemon_icon_argb(species_id: u16) -> Option<(u32, u32, Vec<u32>)> {
    if species_id == 0 {
        return None;
    }
    let guard = SPRITE_ARCHIVES.read().unwrap_or_else(|e| e.into_inner());
    let archives = guard.as_ref()?;
    let entry_idx = archives
        .pokemon_map
        .get(species_id as usize)
        .copied()
        .unwrap_or(UNMAPPED_ENTRY);
    if entry_idx == UNMAPPED_ENTRY {
        return None;
    }
    decode_archive_entry(&archives.pokemon_icons, entry_idx as usize)
}

/// Renders a 30×30 Key Item sprite for the custom 3D Skateboard (matching Gen 6 item proportions
/// and colored using the active `SkateboardStyle` deck and urethane wheel colors).
pub fn render_skateboard_item_icon_30x30(
    style: crate::pokexy_bch::SkateboardStyle,
) -> (u32, u32, Vec<u32>) {
    const ART: [&[u8; 30]; 30] = [
        b"..............................",
        b"..............................",
        b"..............................",
        b".....................OOOO.....",
        b"...................OOHHHHO....",
        b"..................OHGGGGHHO...",
        b".................OHGGLGGGBO...",
        b"................OHGGLGGGBBO...",
        b"...............OHGGLGGGBBSO...",
        b"..............OHGGLGGGBBSOO...",
        b".............OHGGLGGGBBSOWWO..",
        b"............OHGGLGGGBBSOWAWO..",
        b"...........OHGGLGGGBBSOOTWO...",
        b"..........OHGGLGGGBBSOOTMO....",
        b".........OHGGLGGGBBSOOWWO.....",
        b"........OHGGLGGGBBSOOWDO......",
        b".......OHGGLGGGBBSO..OO.......",
        b"......OHGGLGGGBBSOO...........",
        b".....OHGGLGGGBBSOWWO..........",
        b"....OHGGLGGGBBSOWAWO..........",
        b"....OHGGGGGBBSOOTWO...........",
        b"....OBBBBGBBSOOTMO............",
        b".....OBBBBBSOOWWO.............",
        b"......OSSSSOOWDO..............",
        b".......OOOO..OO...............",
        b"..............................",
        b"..............................",
        b"..............................",
        b"..............................",
        b"..............................",
    ];
    let pack = |rgb: [u8; 3]| -> u32 {
        0xFF00_0000 | ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[2] as u32)
    };
    let (board_p, board_s, board_h) = style.board_rgb();
    let (wheel_p, wheel_s, wheel_h) = style.wheel_rgb();
    let c_outline = pack([0x1D, 0x22, 0x2A]);
    let c_grip = pack([0x2B, 0x30, 0x3A]);
    let c_grip_hi = pack([0x49, 0x51, 0x62]);
    let c_truck = pack([0xD8, 0xDE, 0xE9]);
    let c_truck_sh = pack([0x7D, 0x85, 0x90]);
    let c_board_p = pack(board_p);
    let c_board_s = pack(board_s);
    let c_board_h = pack(board_h);
    let c_wheel_p = pack(wheel_p);
    let c_wheel_s = pack(wheel_s);
    let c_wheel_h = pack(wheel_h);

    let mut argb = Vec::with_capacity(30 * 30);
    for row in ART {
        for &px in row {
            let color = match px {
                b'O' => c_outline,
                b'G' => c_grip,
                b'L' => c_grip_hi,
                b'B' => c_board_p,
                b'S' => c_board_s,
                b'H' => c_board_h,
                b'T' => c_truck,
                b'M' => c_truck_sh,
                b'W' => c_wheel_p,
                b'D' => c_wheel_s,
                b'A' => c_wheel_h,
                _ => 0,
            };
            argb.push(color);
        }
    }
    (30, 30, argb)
}

/// Decodes an Item sprite (`30×30`) from `a/0/9/4` by Gen 6 `item_id`.
pub fn decode_item_icon_argb(item_id: u16) -> Option<(u32, u32, Vec<u32>)> {
    if item_id == 0 {
        return None;
    }
    if matches!(item_id, 450 | 713) {
        if let Some(style) = crate::pokexy_custom_boy::active_skateboard_style() {
            return Some(render_skateboard_item_icon_30x30(style));
        }
    }
    let guard = SPRITE_ARCHIVES.read().unwrap_or_else(|e| e.into_inner());
    let archives = guard.as_ref()?;
    let entry_idx = archives
        .item_map
        .get(item_id as usize)
        .copied()
        .unwrap_or(UNMAPPED_ENTRY);
    if entry_idx == UNMAPPED_ENTRY {
        return None;
    }
    decode_archive_entry(&archives.item_icons, entry_idx as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_ctr_bclim_format_ids() {
        assert_eq!(bclim_format_to_texture(0), Some(TextureFormat::L8));
        assert_eq!(bclim_format_to_texture(7), Some(TextureFormat::Rgba5551));
        assert_eq!(bclim_format_to_texture(9), Some(TextureFormat::Rgba8));
        assert_eq!(bclim_format_to_texture(10), Some(TextureFormat::Etc1));
        assert_eq!(bclim_format_to_texture(11), Some(TextureFormat::Etc1A4));
        assert_eq!(bclim_format_to_texture(13), Some(TextureFormat::A4));
        assert_eq!(bclim_format_to_texture(14), None);
    }

    #[test]
    fn decodes_synthetic_rgba8_and_rgba5551_bclim_sprites() {
        // 8x8 tile for padded 16x16 texture representing 10x10 cropped RGBA8 sprite
        // Fill all 16x16 texels with opaque orange [A=0xFF, B=0x11, G=0x88, R=0xEE] in PICA order
        let pw = 16usize;
        let ph = 16usize;
        let mut pixels = Vec::with_capacity(pw * ph * 4);
        for _ in 0..(pw * ph) {
            pixels.extend_from_slice(&[0xFF, 0x11, 0x88, 0xEE]);
        }
        let data_len = pixels.len() as u32;
        let mut bclim = pixels;
        let mut footer = [0u8; 0x28];
        footer[0x00..0x04].copy_from_slice(b"CLIM");
        footer[0x04..0x06].copy_from_slice(&0xFEFFu16.to_le_bytes());
        footer[0x06..0x08].copy_from_slice(&0x0014u16.to_le_bytes());
        footer[0x08..0x0C].copy_from_slice(&0x0202_0000u32.to_le_bytes());
        footer[0x0C..0x10].copy_from_slice(&(data_len + 0x28).to_le_bytes());
        footer[0x10..0x14].copy_from_slice(&1u32.to_le_bytes());
        footer[0x14..0x18].copy_from_slice(b"imag");
        footer[0x18..0x1C].copy_from_slice(&0x10u32.to_le_bytes());
        footer[0x1C..0x1E].copy_from_slice(&10u16.to_le_bytes());
        footer[0x1E..0x20].copy_from_slice(&10u16.to_le_bytes());
        footer[0x20] = 9; // RGBA8
        footer[0x24..0x28].copy_from_slice(&data_len.to_le_bytes());
        bclim.extend_from_slice(&footer);

        let (w, h, argb) = decode_bclim_argb(&bclim).expect("valid RGBA8 BCLIM");
        assert_eq!((w, h), (10, 10));
        assert_eq!(argb.len(), 100);
        assert_eq!(argb[0], 0xFFEE_8811);
        assert_eq!(argb[99], 0xFFEE_8811);

        // Synthetic 8x8 RGBA5551 sprite filled with pure white+opaque (0xFFFF)
        let mut p16 = vec![0xFFu8; 8 * 8 * 2];
        let mut f16 = [0u8; 0x28];
        f16[0x00..0x04].copy_from_slice(b"CLIM");
        f16[0x14..0x18].copy_from_slice(b"imag");
        f16[0x1C..0x1E].copy_from_slice(&8u16.to_le_bytes());
        f16[0x1E..0x20].copy_from_slice(&8u16.to_le_bytes());
        f16[0x20] = 7; // RGBA5551
        f16[0x24..0x28].copy_from_slice(&(p16.len() as u32).to_le_bytes());
        p16.extend_from_slice(&f16);
        let (w2, h2, argb2) = decode_bclim_argb(&p16).expect("valid RGBA5551 BCLIM");
        assert_eq!((w2, h2), (8, 8));
        assert_eq!(argb2[0], 0xFFFF_FFFF);
    }

    fn append_clim_footer(buf: &mut Vec<u8>, width: u16, height: u16, fmt: u8, data_len: u32) {
        let mut footer = [0u8; 0x28];
        footer[0x00..0x04].copy_from_slice(b"CLIM");
        footer[0x04..0x06].copy_from_slice(&0xFEFFu16.to_le_bytes());
        footer[0x06..0x08].copy_from_slice(&0x0014u16.to_le_bytes());
        footer[0x08..0x0C].copy_from_slice(&0x0202_0000u32.to_le_bytes());
        footer[0x0C..0x10].copy_from_slice(&(data_len + 0x28).to_le_bytes());
        footer[0x10..0x14].copy_from_slice(&1u32.to_le_bytes());
        footer[0x14..0x18].copy_from_slice(b"imag");
        footer[0x18..0x1C].copy_from_slice(&0x10u32.to_le_bytes());
        footer[0x1C..0x1E].copy_from_slice(&width.to_le_bytes());
        footer[0x1E..0x20].copy_from_slice(&height.to_le_bytes());
        footer[0x20] = fmt;
        footer[0x24..0x28].copy_from_slice(&data_len.to_le_bytes());
        buf.extend_from_slice(&footer);
    }

    fn encode_rgba5551(r5: u16, g5: u16, b5: u16, a: bool) -> u16 {
        ((r5 & 0x1F) << 11) | ((g5 & 0x1F) << 6) | ((b5 & 0x1F) << 1) | u16::from(a)
    }

    fn morton_index_in_square(base: u32, x: u32, y: u32) -> usize {
        let tiles_per_row = base / 8;
        let tile = (y / 8) * tiles_per_row + (x / 8);
        let lx = x & 7;
        let ly = y & 7;
        let d = (lx & 1)
            | ((ly & 1) << 1)
            | ((lx & 2) << 1)
            | ((ly & 2) << 2)
            | ((lx & 4) << 2)
            | ((ly & 4) << 3);
        (tile * 64 + d) as usize
    }

    #[test]
    fn decodes_xy7_4bpp_paletted_40x30_sprite() {
        let (width, height, base) = (40u32, 30u32, 64u32);
        let mut payload = Vec::new();
        payload.extend_from_slice(&2u16.to_le_bytes()); // XY7 marker
        payload.extend_from_slice(&16u16.to_le_bytes()); // 16 colors -> 4bpp

        let mut palette_raw = vec![0u16; 16];
        palette_raw[0] = encode_rgba5551(31, 31, 31, false); // transparent
        palette_raw[1] = encode_rgba5551(31, 0, 0, true); // red
        palette_raw[2] = encode_rgba5551(0, 31, 0, true); // green
        palette_raw[3] = encode_rgba5551(0, 0, 31, true); // blue
        palette_raw[15] = encode_rgba5551(31, 31, 0, true); // yellow
        for c in palette_raw {
            payload.extend_from_slice(&c.to_le_bytes());
        }

        let mut nibbles = vec![0u8; (base * base) as usize];
        nibbles[morton_index_in_square(base, 0, 0)] = 1;
        nibbles[morton_index_in_square(base, 1, 0)] = 2;
        nibbles[morton_index_in_square(base, 8, 8)] = 3;
        nibbles[morton_index_in_square(base, 39, 29)] = 15;
        for pair in nibbles.chunks_exact(2) {
            payload.push((pair[0] << 4) | (pair[1] & 0x0F));
        }

        let data_len = payload.len() as u32;
        append_clim_footer(&mut payload, width as u16, height as u16, 7, data_len);

        let (w, h, argb) = decode_bclim_argb(&payload).expect("valid XY7 4bpp BCLIM");
        assert_eq!((w, h), (40, 30));
        assert_eq!(argb.len(), 1200);
        assert_eq!(argb[0], 0xFFFF_0000);
        assert_eq!(argb[1], 0xFF00_FF00);
        assert_eq!(argb[8 * 40 + 8], 0xFF00_00FF);
        assert_eq!(argb[29 * 40 + 39], 0xFFFF_FF00);
        assert_eq!(argb[2], 0x0000_0000);
    }

    #[test]
    fn decodes_xy7_8bpp_paletted_30x30_sprite() {
        let (width, height, base) = (30u32, 30u32, 32u32);
        let mut payload = Vec::new();
        payload.extend_from_slice(&2u16.to_le_bytes());
        payload.extend_from_slice(&24u16.to_le_bytes()); // > 16 colors -> 8bpp

        for i in 0..24u16 {
            let c = if i == 0 {
                encode_rgba5551(31, 31, 31, false)
            } else if i == 20 {
                encode_rgba5551(0, 31, 31, true)
            } else {
                encode_rgba5551(16, 16, 16, true)
            };
            payload.extend_from_slice(&c.to_le_bytes());
        }

        let mut indices = vec![0u8; (base * base) as usize];
        indices[morton_index_in_square(base, 5, 5)] = 20;
        indices[morton_index_in_square(base, 29, 29)] = 1;
        payload.extend_from_slice(&indices);

        let data_len = payload.len() as u32;
        append_clim_footer(&mut payload, width as u16, height as u16, 7, data_len);

        let (w, h, argb) = decode_bclim_argb(&payload).expect("valid XY7 8bpp BCLIM");
        assert_eq!((w, h), (30, 30));
        assert_eq!(argb[5 * 30 + 5], 0xFF00_FFFF);
        assert_eq!(argb[29 * 30 + 29], 0xFF84_8484);
        assert_eq!(argb[0], 0x0000_0000);
    }

    #[test]
    fn slices_embedded_bclim_from_footer_minus_data_len() {
        let mut outer = vec![0xAAu8; 32]; // non-zero container prefix before embedded BCLIM
        let mut pixels = vec![0u8; 8 * 8 * 4];
        for px in pixels.chunks_exact_mut(4) {
            px.copy_from_slice(&[0xFF, 0x22, 0x44, 0xCC]); // ARGB = 0xFFCC4422
        }
        let data_len = pixels.len() as u32;
        outer.append(&mut pixels);
        append_clim_footer(&mut outer, 8, 8, 9, data_len);

        let (w, h, argb) = decode_bclim_argb(&outer).expect("embedded BCLIM decodes");
        assert_eq!((w, h), (8, 8));
        assert_eq!(argb[0], 0xFFCC_4422);
        assert_eq!(argb[63], 0xFFCC_4422);
    }

    #[test]
    fn finds_pokemon_cum_reverse_and_count_tables_in_binary_blob() {
        // Synthetic XY per-species icon counts matching real a/0/9/3 anchors:
        // #1..#97 sums to 109 (+12 extra: 6 Megas + 6 right-facing asymmetric icons), #98 = 110,
        // #99 Kingler = 2 (111..=112), #100..#107 all 1 (113..=120),
        // #1..#523 sums to 652 (+129 extra), #524..#549 all 1 (653..=678).
        let counts = build_synthetic_counts();

        // 1a) Count table with bias=0 (total icon counts per species)
        let mut blob_cnt0 = vec![0x55u8; 32];
        blob_cnt0.extend_from_slice(&counts[1..]);
        blob_cnt0.extend_from_slice(&[0x99u8; 24]);
        let cnt0_map = scan_pokemon_count_table(&blob_cnt0, 945).expect("count table bias=0");
        assert_eq!(cnt0_map[1], 1);
        assert_eq!(cnt0_map[2], 2);
        assert_eq!(cnt0_map[3], 4);
        assert_eq!(cnt0_map[4], 5);
        assert_eq!(cnt0_map[5], 6);
        assert_eq!(cnt0_map[6], 9);
        assert_eq!(cnt0_map[7], 10);
        assert_eq!(cnt0_map[98], 110);
        assert!((111..=112).contains(&cnt0_map[99]));
        assert_eq!(cnt0_map[100], 113);
        assert_eq!(cnt0_map[524], 653);

        // 1b) Count table with bias=1 (extra icon counts per species = counts[s] - 1) at stride=2
        let mut blob_cnt1 = vec![0x77u8; 20];
        for s in 1..=MAX_XY_SPECIES {
            blob_cnt1.extend_from_slice(&((counts[s] - 1) as u16).to_le_bytes());
        }
        let cnt1_map = scan_pokemon_count_table(&blob_cnt1, 945).expect("count table bias=1");
        assert_eq!(cnt1_map[1], 1);
        assert_eq!(cnt1_map[3], 4);
        assert_eq!(cnt1_map[4], 5);
        assert_eq!(cnt1_map[6], 9);
        assert_eq!(cnt1_map[7], 10);
        assert_eq!(cnt1_map[98], 110);
        assert!((111..=112).contains(&cnt1_map[99]));
        assert_eq!(cnt1_map[100], 113);
        assert_eq!(cnt1_map[524], 653);

        // Compute first-entry cumulative table from counts (base=1, Megas before base)
        let mut first_cum = vec![0u16; MAX_XY_SPECIES + 1];
        let mut acc = 1u16;
        for s in 1..=MAX_XY_SPECIES {
            first_cum[s] = acc;
            acc = acc.wrapping_add(counts[s] as u16);
        }

        // 2a) First-entry cumulative table (v3=3, v6=7, shifted +3 in raw storage, stride=4) -> adjusted via xy_leading_mega_offset
        let mut blob_first = vec![0xAAu8; 40];
        for s in 1..=MAX_XY_SPECIES {
            blob_first.extend_from_slice(&(first_cum[s] + 3).to_le_bytes());
            blob_first.extend_from_slice(&0xBEEFu16.to_le_bytes());
        }
        let first_map = scan_pokemon_cum_table(&blob_first, 945).expect("first-entry cum table");
        assert_eq!(first_map[1], 1);
        assert_eq!(first_map[3], 4);
        assert_eq!(first_map[4], 5);
        assert_eq!(first_map[6], 9);
        assert_eq!(first_map[7], 10);
        assert_eq!(first_map[98], 110);
        assert!((111..=112).contains(&first_map[99]));
        assert_eq!(first_map[100], 113);
        assert_eq!(first_map[524], 653);

        // 2b) Direct base-icon cumulative table (v3=4, v6=9, scale=2) -> kept verbatim after scale+delta normalize
        let mut blob_base = vec![0xBBu8; 48];
        for s in 1..=MAX_XY_SPECIES {
            let entry = first_cum[s] + xy_leading_mega_offset(s);
            let raw = 10 + (entry - 1) * 2;
            blob_base.extend_from_slice(&raw.to_le_bytes());
        }
        let base_map = scan_pokemon_cum_table(&blob_base, 945).expect("direct base-icon cum table");
        assert_eq!(base_map[1], 1);
        assert_eq!(base_map[3], 4);
        assert_eq!(base_map[4], 5);
        assert_eq!(base_map[6], 9);
        assert_eq!(base_map[7], 10);
        assert_eq!(base_map[98], 110);
        assert!((111..=112).contains(&base_map[99]));
        assert_eq!(base_map[100], 113);
        assert_eq!(base_map[524], 653);

        // 3) Extra-offset table: first-entry (u8) & direct base-icon (u16)
        let mut blob_extra_first = vec![0xDDu8; 16];
        let mut blob_extra_base = vec![0xEEu8; 18];
        for s in 1..=MAX_XY_SPECIES {
            let extra_first = (first_cum[s] as usize) - s;
            let extra_base = ((first_cum[s] + xy_leading_mega_offset(s)) as usize) - s;
            blob_extra_first.push(extra_first as u8);
            blob_extra_base.extend_from_slice(&(extra_base as u16).to_le_bytes());
        }
        let ex_first = scan_pokemon_extra_offset_table(&blob_extra_first, 945).expect("extra first u8");
        let ex_base = scan_pokemon_extra_offset_table(&blob_extra_base, 945).expect("extra base u16");
        for map in [&ex_first, &ex_base] {
            assert_eq!(map[1], 1);
            assert_eq!(map[3], 4);
            assert_eq!(map[4], 5);
            assert_eq!(map[6], 9);
            assert_eq!(map[7], 10);
            assert_eq!(map[98], 110);
            assert!((111..=112).contains(&map[99]));
            assert_eq!(map[100], 113);
            assert_eq!(map[524], 653);
        }

        // 4) Reverse table (entry -> species_id) of length 945 at stride=4 -> maps Mega species to base entry
        let mut rev = vec![0u16; 945];
        for s in 1..=MAX_XY_SPECIES {
            let start = first_cum[s] as usize;
            let cnt = counts[s] as usize;
            for k in 0..cnt {
                if start + k < 945 {
                    rev[start + k] = s as u16;
                }
            }
        }
        let mut blob_rev = vec![0xCCu8; 24];
        for &sp in &rev {
            blob_rev.extend_from_slice(&sp.to_le_bytes());
            blob_rev.extend_from_slice(&0x1234u16.to_le_bytes());
        }
        let rev_map = scan_pokemon_reverse_table(&blob_rev, 945).expect("reverse table");
        assert_eq!(rev_map[1], 1);
        assert_eq!(rev_map[3], 4);
        assert_eq!(rev_map[4], 5);
        assert_eq!(rev_map[6], 9);
        assert_eq!(rev_map[7], 10);
        assert_eq!(rev_map[98], 110);
        assert!((111..=112).contains(&rev_map[99]));
        assert_eq!(rev_map[100], 113);
        assert_eq!(rev_map[524], 653);

        // 5) Bitfield-masked cumulative table (high bits 0x4000..0xC000 on form species) -> masked out cleanly
        let mut blob_masked = vec![0x99u8; 32];
        for s in 1..=MAX_XY_SPECIES {
            let entry = first_cum[s] + xy_leading_mega_offset(s);
            let flags = if xy_leading_mega_offset(s) > 0 || s == 201 {
                0x4000u16
            } else {
                0x0000u16
            };
            blob_masked.extend_from_slice(&(entry | flags).to_le_bytes());
        }
        let masked_map = scan_pokemon_cum_table(&blob_masked, 945).expect("masked cum table");
        assert_eq!(masked_map[1], 1);
        assert_eq!(masked_map[3], 4);
        assert_eq!(masked_map[4], 5);
        assert_eq!(masked_map[6], 9);
        assert_eq!(masked_map[7], 10);
        assert_eq!(masked_map[98], 110);
        assert!((111..=112).contains(&masked_map[99]));
        assert_eq!(masked_map[100], 113);
        assert_eq!(masked_map[524], 653);

        // Decoy noise must return None
        let noise = vec![0x12u8; 4096];
        assert!(scan_pokemon_cum_table(&noise, 945).is_none());
        assert!(scan_pokemon_extra_offset_table(&noise, 945).is_none());
        assert!(scan_pokemon_reverse_table(&noise, 945).is_none());
        assert!(scan_pokemon_count_table(&noise, 945).is_none());
        assert!(scan_pokemon_sparse_table(&noise, 945).is_none());
    }

    fn build_synthetic_counts() -> Vec<u8> {
        let mut counts = vec![1u8; MAX_XY_SPECIES + 1];
        counts[3] = 2; // +1 (Venusaur Mega)
        counts[6] = 3; // +2 (Charizard Mega X/Y)
        counts[9] = 2; // +1 (Blastoise Mega)
        counts[35] = 2; // +1 (Clefairy right)
        counts[36] = 2; // +1 (Clefable right)
        counts[39] = 2; // +1 (Jigglypuff right)
        counts[40] = 2; // +1 (Wigglytuff right)
        counts[61] = 2; // +1 (Poliwhirl right)
        counts[62] = 2; // +1 (Poliwrath right)
        counts[65] = 2; // +1 (Alakazam Mega)
        counts[94] = 2; // +1 (Gengar Mega) -> extra before #98 = 12 (#98 -> 110)
        counts[99] = 2; // +1 (Kingler right) -> #99 = 111..=112, extra before #100 = 13 (#100 -> 113)
        for &m in &[
            115, 127, 130, 142, 181, 212, 214, 229, 248, 257, 282, 303, 306, 308, 310, 354, 359,
            380, 381, 445, 448, 460,
        ] {
            counts[m] = 2; // +22
        }
        counts[150] = 3; // +2
        counts[201] = 28; // +27
        counts[500] = 33; // +32
        counts[501] = 34; // +33 -> extra before #524 = 13+22+2+27+32+33 = 129 (#524 -> 653)
        counts[666] = 20;
        counts[676] = 10;
        counts
    }

    #[test]
    fn scans_u8_strided_extra_offset_and_count_tables() {
        let counts = build_synthetic_counts();
        let mut first_cum = vec![0u16; MAX_XY_SPECIES + 1];
        let mut acc = 1usize;
        for s in 1..=MAX_XY_SPECIES {
            first_cum[s] = acc as u16;
            acc += counts[s] as usize;
        }

        // 8-byte struct array where u8 extra offset sits at byte offset 3 surrounded by non-zero noise
        let mut blob_extra = vec![0xA5u8; 24];
        for s in 1..=MAX_XY_SPECIES {
            let mut row = [0xFFu8, 0xA5, 0x7E, 0x00, 0x5A, 0x3C, 0xFF, 0xC3];
            let extra_base = ((first_cum[s] + xy_leading_mega_offset(s)) as usize) - s;
            row[3] = extra_base as u8;
            blob_extra.extend_from_slice(&row);
        }
        let ex_map = scan_pokemon_extra_offset_table(&blob_extra, 945)
            .expect("u8 extra-offset at stride=8, offset 3");
        assert_eq!(ex_map[1], 1);
        assert_eq!(ex_map[3], 4);
        assert_eq!(ex_map[4], 5);
        assert_eq!(ex_map[6], 9);
        assert_eq!(ex_map[7], 10);
        assert_eq!(ex_map[98], 110);
        assert!((111..=112).contains(&ex_map[99]));
        assert_eq!(ex_map[100], 113);
        assert_eq!(ex_map[524], 653);

        // 8-byte struct array where u8 icon count sits at byte offset 3 surrounded by non-zero noise
        let mut blob_cnt = vec![0xA5u8; 24];
        for s in 1..=MAX_XY_SPECIES {
            let mut row = [0xFFu8, 0xA5, 0x7E, 0x00, 0x5A, 0x3C, 0xFF, 0xC3];
            row[3] = counts[s];
            blob_cnt.extend_from_slice(&row);
        }
        let cnt_map = scan_pokemon_count_table(&blob_cnt, 945)
            .expect("u8 count at stride=8, offset 3");
        assert_eq!(cnt_map[1], 1);
        assert_eq!(cnt_map[3], 4);
        assert_eq!(cnt_map[4], 5);
        assert_eq!(cnt_map[6], 9);
        assert_eq!(cnt_map[7], 10);
        assert_eq!(cnt_map[98], 110);
        assert!((111..=112).contains(&cnt_map[99]));
        assert_eq!(cnt_map[100], 113);
        assert_eq!(cnt_map[524], 653);
    }

    #[test]
    fn scans_bitfield_masked_reverse_pokemon_icon_table() {
        let counts = build_synthetic_counts();
        let mut blob = vec![0x5Au8; 16];
        // Entry 0 (Egg)
        blob.extend_from_slice(&0u16.to_le_bytes());
        blob.extend_from_slice(&0xBEEFu16.to_le_bytes());
        let mut entries = 1usize;
        for s in 1..=MAX_XY_SPECIES {
            let cnt = counts[s] as usize;
            let mega_lead = xy_leading_mega_offset(s) as usize;
            for k in 0..cnt {
                if entries >= 945 {
                    break;
                }
                let form = if mega_lead > 0 {
                    if k < mega_lead {
                        k + 1 // Mega forms at k=0..mega_lead get form=1,2
                    } else if k == mega_lead {
                        0 // Base form sits after leading Megas
                    } else {
                        k + 1
                    }
                } else {
                    k
                };
                let word = (s as u16) | ((form as u16) << 10);
                blob.extend_from_slice(&word.to_le_bytes());
                blob.extend_from_slice(&0x1337u16.to_le_bytes());
                entries += 1;
            }
        }
        while entries < 945 {
            blob.extend_from_slice(&0u16.to_le_bytes());
            blob.extend_from_slice(&0u16.to_le_bytes());
            entries += 1;
        }
        let map = scan_pokemon_reverse_table(&blob, 945)
            .expect("bitfield-masked reverse table resolves base forms");
        assert_eq!(map[1], 1);
        assert_eq!(map[3], 4);
        assert_eq!(map[4], 5);
        assert_eq!(map[6], 9);
        assert_eq!(map[7], 10);
        assert_eq!(map[98], 110);
        assert!((111..=112).contains(&map[99]));
        assert_eq!(map[100], 113);
        assert_eq!(map[524], 653);
    }

    #[test]
    fn scans_sparse_pokemon_icon_exception_table() {
        let counts = build_synthetic_counts();
        let mut blob = vec![0xAAu8; 32];
        for s in 1..=MAX_XY_SPECIES {
            if counts[s] > 1 {
                blob.extend_from_slice(&(s as u16).to_le_bytes());
                blob.push(counts[s] - 1); // extra
                blob.push(0x42); // flags
            }
        }
        blob.extend_from_slice(&0u32.to_le_bytes());
        let map = scan_pokemon_sparse_table(&blob, 945)
            .expect("sparse multi-form species exception table");
        assert_eq!(map[1], 1);
        assert_eq!(map[3], 4);
        assert_eq!(map[4], 5);
        assert_eq!(map[6], 9);
        assert_eq!(map[7], 10);
        assert_eq!(map[98], 110);
        assert!((111..=112).contains(&map[99]));
        assert_eq!(map[100], 113);
        assert_eq!(map[524], 653);
    }

    #[test]
    fn derives_pokemon_icon_map_from_a007_tail_filter() {
        // Synthetic 4850-byte a/0/0/7 entry 0 (722 * 4 species records + 981 * 2 per-model tail words):
        // - #001 Bulbasaur (m=0), #002 Ivysaur (m=1)
        // - #003 Venusaur (m=2 Mega, m=3 Female [tail=1 skipped], m=4 Normal -> icon #4)
        // - #004 Charmander (m=5 -> icon #5), #005 Charmeleon (m=6 -> icon #6)
        // - #006 Charizard (m=7..9 -> Normal=icon #9), #007 Squirtle (m=10 -> icon #10)
        // - #098 Krabby starts at m=118 (8 skipped before #98, 12 kept extras -> icon #110)
        // - #099 Kingler = 2 kept icons (#99 -> 111..=112), #100 Voltorb -> icon #113
        // - #524 Roggenrola starts at m=712 (59 skipped before #524, 129 kept extras -> icon #653)
        let mut e0 = vec![0u8; 2888 + 981 * 2];
        let mut first_m = vec![0u16; 723];
        let mut cur_m = 0usize;
        let mut m_counts = vec![1usize; 723];
        let mut skip_female = vec![0usize; 723];
        m_counts[3] = 3;
        skip_female[3] = 1; // m=3 is Female Venusaur (tail=1)
        m_counts[6] = 3; // 2 Megas + Normal
        m_counts[9] = 2; // 1 Mega + Normal
        for &r in &[35usize, 36, 39, 40, 61, 62, 65, 94] {
            m_counts[r] = 2; // 8 × +1 kept (+4 earlier = +12 kept before #98)
        }
        m_counts[95] = 8; // 1 kept + 7 skipped (total 8 skipped before #98)
        skip_female[95] = 7;
        m_counts[99] = 2; // Kingler +1 kept (+13 kept before #100)
        m_counts[201] = 28; // +27 kept
        m_counts[500] = 141; // 90 kept (+89 extra -> 13+27+89=129 before #524) + 51 skipped (59 skipped before #524)
        skip_female[500] = 51;
        for s in 1..=722 {
            first_m[s] = cur_m as u16;
            let mc = m_counts[s];
            e0[(s - 1) * 4..(s - 1) * 4 + 2].copy_from_slice(&first_m[s].to_le_bytes());
            e0[(s - 1) * 4 + 2] = mc as u8;
            let sk = skip_female[s];
            for k in 0..mc {
                let m = cur_m + k;
                if (s == 3 && k == 1) || (s != 3 && k >= mc - sk) {
                    if m < 981 {
                        e0[2888 + m * 2..2888 + m * 2 + 2].copy_from_slice(&1u16.to_le_bytes());
                    }
                }
            }
            cur_m += mc;
        }

        let (res, diag) = try_a007_tail_filtered_map(&e0, 945);
        let (map, tag) = res.unwrap_or_else(|| panic!("expected tail match, diag={diag}"));
        assert_eq!(tag, "a007_t0");
        assert_eq!(map[1], 1);
        assert_eq!(map[2], 2);
        assert_eq!(map[3], 4);
        assert_eq!(map[4], 5);
        assert_eq!(map[5], 6);
        assert_eq!(map[6], 9);
        assert_eq!(map[7], 10);
        assert_eq!(map[98], 110);
        assert!((111..=112).contains(&map[99]));
        assert_eq!(map[100], 113);
        assert_eq!(map[524], 653);
        assert_eq!(map[525], 654);
    }

    #[test]
    fn finds_item_icon_table_in_binary_blob() {
        // Test stride=8 with base=1 (so raw = expected + 1), unused 0xFFFF gaps,
        // Town Map #442 -> 333, Wing #569 -> 442, and Holo Caster #637 -> 470.
        let mut raw_entries = vec![0u16; MAX_XY_ITEM_ID + 1];
        for id in 1..=112 {
            raw_entries[id] = id as u16; // base=1, so delta=-1 -> 0..111 (#4->3, #17->16)
        }
        for id in 113..=MAX_XY_ITEM_ID {
            raw_entries[id] = 500 + 1;
        }
        raw_entries[114] = UNMAPPED_ENTRY;
        raw_entries[442] = 333 + 1;
        for (k, w) in (565..=571).enumerate() {
            raw_entries[w] = (438 + k) as u16 + 1; // Wing 569 hits 442 + 1
        }
        raw_entries[637] = 470 + 1;

        let mut blob = vec![0x33u8; 48];
        for id in 1..=MAX_XY_ITEM_ID {
            blob.extend_from_slice(&raw_entries[id].to_le_bytes());
            blob.extend_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
        }
        let (map, item_off, item_stride) =
            scan_item_icon_table(&blob, 579).expect("item table found at stride=8");
        assert_eq!((item_off, item_stride), (48, 8));
        assert_eq!(map[1], 0);
        assert_eq!(map[4], 3);
        assert_eq!(map[17], 16);
        assert_eq!(map[114], UNMAPPED_ENTRY);
        assert_eq!(map[442], 333);
        assert_eq!(map[569], 442);
        assert_eq!(map[637], 470);

        // Also test dense stride=2 table with base=0
        let mut blob2 = Vec::with_capacity(MAX_XY_ITEM_ID * 2);
        for id in 1..=MAX_XY_ITEM_ID {
            let v = raw_entries[id];
            let v0 = if v == UNMAPPED_ENTRY { UNMAPPED_ENTRY } else { v - 1 };
            blob2.extend_from_slice(&v0.to_le_bytes());
        }
        let (map2, off2, stride2) =
            scan_item_icon_table(&blob2, 579).expect("item table found at stride=2");
        assert_eq!((off2, stride2), (0, 2));
        assert_eq!(map2[4], 3);
        assert_eq!(map2[17], 16);
        assert_eq!(map2[442], 333);
        assert_eq!(map2[637], 470);
    }

    #[test]
    fn scans_cum_table_with_non_monotonic_gen6_dev_id_order() {
        let counts = build_synthetic_counts();
        let mut base_entries = vec![0u16; MAX_XY_SPECIES + 1];
        let mut acc = 1u16;
        for s in 1..=MAX_XY_SPECIES {
            base_entries[s] = acc + xy_leading_mega_offset(s);
            acc += counts[s] as u16;
        }
        // Scramble Gen 6 species #650..=#721 into non-monotonic dev-ID order (> 30 reversals),
        // including #719..=#721 below #718.
        let mut gen6_vals: Vec<u16> = (650..=MAX_XY_SPECIES).map(|s| base_entries[s]).collect();
        gen6_vals.reverse();
        for (i, s) in (650..=MAX_XY_SPECIES).enumerate() {
            base_entries[s] = if i % 2 == 0 {
                gen6_vals[i]
            } else {
                gen6_vals[gen6_vals.len() - 1 - i]
            };
        }

        let mut blob = vec![0x77u8; 64];
        for s in 1..=MAX_XY_SPECIES {
            blob.extend_from_slice(&base_entries[s].to_le_bytes());
            blob.extend_from_slice(&[0x11u8; 14]); // stride = 16
        }

        let map = scan_pokemon_cum_table(&blob, 945)
            .expect("cum scanner accepts >30 Gen 6 dev-ID reversals");
        for &s in &[1usize, 3, 6, 98, 99, 100, 524, 650, 653, 718, 719, 720, 721] {
            assert_eq!(map[s], base_entries[s], "mismatch for species #{s}");
        }
    }

    #[test]
    fn renders_custom_30x30_skateboard_bag_icon_when_enabled() {
        let style_green = crate::pokexy_bch::SkateboardStyle {
            board_color: 2,
            wheel_color: 0,
        };
        let style_blue = crate::pokexy_bch::SkateboardStyle {
            board_color: 1,
            wheel_color: 3,
        };
        crate::pokexy_custom_boy::set_active_skateboard_style_for_test(Some(style_green));
        let (w, h, px450) = decode_item_icon_argb(450).expect("skateboard icon for item 450");
        let (w2, h2, px713) = decode_item_icon_argb(713).expect("skateboard icon for item 713");
        assert_eq!((w, h, px450.len()), (30, 30, 900));
        assert_eq!((w2, h2), (30, 30));
        assert_eq!(px450, px713);
        assert_eq!(px450[0], 0, "corners must remain transparent");

        let pack = |rgb: [u8; 3]| -> u32 {
            0xFF00_0000 | ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[2] as u32)
        };
        assert!(px450.contains(&pack(style_green.board_rgb().0)));
        assert!(px450.contains(&pack(style_green.wheel_rgb().0)));
        assert!(px450.contains(&0xFF1D_222A));

        crate::pokexy_custom_boy::set_active_skateboard_style_for_test(Some(style_blue));
        let (_, _, px_blue) = decode_item_icon_argb(450).expect("custom blue skateboard icon");
        assert_ne!(px_blue, px450);
        assert!(px_blue.contains(&pack(style_blue.board_rgb().0)));
        assert!(px_blue.contains(&pack(style_blue.wheel_rgb().0)));

        crate::pokexy_custom_boy::set_active_skateboard_style_for_test(None);
    }
}
