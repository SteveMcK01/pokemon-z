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
    extract: impl Fn(u16) -> u16,
    first_entry_fallback: &mut Option<Vec<u16>>,
) -> Option<Vec<u16>> {
    let span = (MAX_XY_SPECIES - 1) * stride + 2;
    if blob.len() < span {
        return None;
    }
    let max_off = blob.len() - span;
    for off in (0..=max_off).step_by(2) {
        let r98 = extract(read_u16_at(blob, off + 97 * stride)) as i32;
        let r99 = extract(read_u16_at(blob, off + 98 * stride)) as i32;
        let scale = r99 - r98;
        if !(1..=8).contains(&scale) {
            continue;
        }
        let at = |s: usize| -> Option<i32> {
            let raw = extract(read_u16_at(blob, off + (s - 1) * stride)) as i32;
            let diff = raw - r98;
            if diff % scale != 0 {
                None
            } else {
                Some(111 + diff / scale)
            }
        };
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
        if !(7..=9).contains(&v6) || at(7) != Some(10) {
            continue;
        }
        if at(524) != Some(653) || at(525) != Some(654) {
            continue;
        }
        let mut valid = true;
        for s in 98..=107 {
            if at(s) != Some((s as i32) + 13) {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }
        let mut prev = 0i32;
        let mut anomalies = 0usize;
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
            if mapped <= prev {
                if s <= 107 {
                    valid = false;
                    break;
                }
                anomalies += 1;
                if anomalies > 4 {
                    valid = false;
                    break;
                }
            } else {
                prev = mapped;
            }
            map[s] = mapped as u16;
        }
        if !valid {
            continue;
        }
        for s in 719..=MAX_XY_SPECIES {
            if let Some(mapped) = at(s) {
                if mapped > prev && (mapped as usize) < archive_len {
                    prev = mapped;
                    map[s] = mapped as u16;
                    continue;
                }
            }
            map[s] = ((map[718] as usize) + (s - 718)).min(archive_len - 1) as u16;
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
    let masked_strides: &[usize] = &[2, 4, 6, 8, 12, 16];
    let passes: &[(u16, &[usize])] = &[
        (0xFFFF, raw_strides),
        (0x0FFF, masked_strides),
        (0x07FF, masked_strides),
        (0x03FF, masked_strides),
    ];

    for &(mask, strides) in passes {
        if mask != 0xFFFF && first_entry_fallback.is_some() {
            break;
        }
        for &stride in strides {
            if let Some(map) = scan_pokemon_cum_table_pass(
                blob,
                archive_len,
                stride,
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

/// Scans a binary blob for a non-decreasing cumulative extra-icon offset table (`entry(s) = s + raw(s)`),
/// accepting both direct base-icon offsets and first-entry offsets (adjusted via `xy_leading_mega_offset`),
/// stored as `u8` (`stride = 1`) or `u16_le` (`stride = 2..=32`).
fn scan_pokemon_extra_offset_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len <= 678 {
        return None;
    }
    let mut first_entry_fallback: Option<Vec<u16>> = None;
    for stride in [1usize, 2, 4, 6, 8, 12, 16, 20, 24, 32] {
        let elem_bytes = if stride == 1 { 1 } else { 2 };
        let span = (MAX_XY_SPECIES - 1) * stride + elem_bytes;
        if blob.len() < span {
            continue;
        }
        let max_off = blob.len() - span;
        for off in (0..=max_off).step_by(elem_bytes) {
            let raw = |s: usize| -> usize {
                let p = off + (s - 1) * stride;
                if stride == 1 {
                    blob[p] as usize
                } else {
                    read_u16_at(blob, p) as usize
                }
            };
            if raw(1) != 0 || raw(2) != 0 {
                continue;
            }
            let direct_base = raw(3) == 1 && raw(4) == 1 && raw(5) == 1 && raw(6) == 3 && raw(7) == 3;
            let first_entry = raw(3) == 0 && raw(4) == 1 && raw(5) == 1 && raw(6) == 1 && raw(7) == 3;
            if !direct_base && !first_entry {
                continue;
            }
            if raw(98) != 13 || raw(100) != 13 || raw(524) != 129 || raw(525) != 129 {
                continue;
            }
            let mut valid = true;
            for s in 98..=107 {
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
                first_entry_fallback = Some(map);
            }
        }
    }
    first_entry_fallback
}

/// Scans a binary blob for an `archive_len`-entry reverse table (`a/0/9/3 entry -> species_id`)
/// verified by `#1..#7` at entries `1..=10`, `#98..#107` at `111..=120`, and `#524..#525` at `653..=654`.
fn scan_pokemon_reverse_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len <= 678 {
        return None;
    }
    for stride in [2usize, 4, 6, 8, 12, 16] {
        let span = (archive_len - 1) * stride + 2;
        if blob.len() < span {
            continue;
        }
        let max_off = blob.len() - span;
        for off in (0..=max_off).step_by(2) {
            let spec = |e: usize| -> u16 { read_u16_at(blob, off + e * stride) };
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
            {
                continue;
            }
            if spec(111) != 98 || spec(113) != 100 || spec(653) != 524 || spec(654) != 525 {
                continue;
            }
            let mut valid = true;
            for e in 111..=120 {
                if spec(e) as usize != e - 13 {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            let mut first = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
            let mut last = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
            for e in 1..archive_len {
                let sp = spec(e) as usize;
                if sp > 800 {
                    valid = false;
                    break;
                }
                if (1..=MAX_XY_SPECIES).contains(&sp) {
                    if first[sp] == UNMAPPED_ENTRY {
                        first[sp] = e as u16;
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
    }
    None
}

/// Scans a binary blob for a strided per-species icon count table (`u8` or `u16_le`, `1..=721`)
/// supporting both `bias = 0` (`raw = total icons`: `1,1,2,1,1,3`) and `bias = 1`
/// (`raw = extra icons`: `0,0,1,0,0,2`), anchored at `#98 -> 111` and `#524..#525 -> 653..654`.
fn scan_pokemon_count_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len <= 678 {
        return None;
    }
    for stride in [1usize, 2, 4, 8, 12, 16, 20, 24, 32, 40, 48, 64] {
        let elem_bytes = if stride == 1 { 1 } else { 2 };
        let span = (MAX_XY_SPECIES - 1) * stride + elem_bytes;
        if blob.len() < span {
            continue;
        }
        let max_off = blob.len() - span;
        for off in (0..=max_off).step_by(elem_bytes) {
            let read_raw = |s: usize| -> usize {
                let p = off + (s - 1) * stride;
                if stride == 1 {
                    blob[p] as usize
                } else {
                    read_u16_at(blob, p) as usize
                }
            };
            let raw1 = read_raw(1);
            let bias = if raw1 == 1 {
                0usize
            } else if raw1 == 0 {
                1usize
            } else {
                continue;
            };
            let read_c = |s: usize| -> usize { read_raw(s).saturating_add(bias) };
            if read_c(2) != 1
                || read_c(3) != 2
                || read_c(4) != 1
                || read_c(5) != 1
                || read_c(6) != 3
                || read_c(524) != 1
                || read_c(525) != 1
            {
                continue;
            }
            let mut valid = true;
            for s in 98..=107 {
                if read_c(s) != 1 {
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
            if !(0..=8).contains(&base) || (base as usize + prefix_98 != 111) {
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
            && map[98] == 111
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
fn scan_item_icon_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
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
                return Some(map);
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
    None
}

fn resolve_pokemon_icon_map(
    title: &zakuro_fs::Title,
    pokemon_icons: &SpriteArchive,
    code_bin: Option<&[u8]>,
) -> (Vec<u16>, String, String, usize) {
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
        return (map, src, a007_diag, cro_count);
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
                        return (map, src, a007_diag, cro_count);
                    }
                }
            }
        }
    }

    if let Some(code) = code_bin {
        if let Some((map, src)) = scan_blob_for_pokemon_map(code, archive_len, "code") {
            return (map, src, a007_diag, cro_count);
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
                return (map, src, a007_diag, cro_count);
            }
        }
    }

    let mut romfs_files = 0usize;
    let mut garc_count = 0usize;
    for rel_path in title.list_romfs_files_recursive("", 5) {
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
                return (map, src, a007_diag, cro_count);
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
                                    return (map, src, a007_diag, cro_count);
                                }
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
    (fallback, "fallback".to_owned(), ext_diag, cro_count)
}

fn probe_fallback_diag(
    title: &zakuro_fs::Title,
    pokemon_icons: &SpriteArchive,
    code_bin: Option<&[u8]>,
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

    let mut a007t = String::from("-");
    if let Some((img, garc_off, garc_len)) = title.romfs_file_location("a/0/0/7") {
        if let Some(garc_slice) = img.data().get(garc_off..garc_off + garc_len) {
            if let Ok(idx) = GarcIndex::parse(garc_slice) {
                if let Some(raw0) = idx.entry_slice(garc_slice, 0) {
                    let e0 = decompress_entry_if_lz11(raw0);
                    if e0.len() >= 2900 {
                        a007t = (0..6)
                            .map(|k| format!("{:04X}", read_u16_at(&e0, 2888 + k * 2)))
                            .collect::<Vec<_>>()
                            .join(",");
                    }
                }
            }
        }
    }

    let mut p111_cnt = 0usize;
    let mut p111m_cnt = 0usize;
    let mut p111m_info = String::from("-");
    if let Some(code) = code_bin {
        for stride in [2usize, 4, 6, 8, 12, 16, 20, 24, 32] {
            let span = 9 * stride + 2;
            if code.len() < span {
                continue;
            }
            for off in (0..=(code.len() - span)).step_by(2) {
                let b = read_u16_at(code, off);
                if b != 110 && b != 111 {
                    continue;
                }
                let mut ok = true;
                for k in 1..10 {
                    if read_u16_at(code, off + k * stride) != b + k as u16 {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    p111_cnt += 1;
                    let v1 = off.checked_sub(97 * stride).map(|o| read_u16_at(code, o));
                    let v3 = off.checked_sub(95 * stride).map(|o| read_u16_at(code, o));
                    let v4 = off.checked_sub(94 * stride).map(|o| read_u16_at(code, o));
                    let v524 = code
                        .get(off + (524 - 98) * stride..off + (524 - 98) * stride + 2)
                        .map(|s| u16::from_le_bytes([s[0], s[1]]));
                    let near = v524.is_some_and(|v| (640..=670).contains(&v));
                    if near {
                        p111m_cnt += 1;
                        if p111m_cnt == 1 {
                            let fmt_opt = |opt: Option<u16>| {
                                opt.map(|v| v.to_string()).unwrap_or_else(|| "-".to_owned())
                            };
                            p111m_info = format!(
                                "{off:X}:{stride}:{},{},{},{}",
                                fmt_opt(v1),
                                fmt_opt(v3),
                                fmt_opt(v4),
                                fmt_opt(v524)
                            );
                        }
                    }
                }
            }
        }
    }

    format!("a093={archive_len}(e0={e0_len},bclim={e0_bclim}),a007t={a007t},p111={p111_cnt},p111m={p111m_cnt}@{p111m_info}")
}

fn resolve_item_icon_map(
    title: &zakuro_fs::Title,
    item_icons: &SpriteArchive,
    code_bin: Option<&[u8]>,
) -> (Vec<u16>, String) {
    let archive_len = item_icons.index.as_ref().map_or(0, |i| i.entries().len());
    if let Some(raw0) = item_icons
        .index
        .as_ref()
        .and_then(|idx| idx.entry_slice(&item_icons.raw, 0))
    {
        let e0 = decompress_entry_if_lz11(raw0);
        if find_bclim_footer(&e0).is_none() {
            if let Some(map) = scan_item_icon_table(&e0, archive_len) {
                return (map, "a094_e0".to_owned());
            }
        }
    }

    if let Some(code) = code_bin {
        if let Some(map) = scan_item_icon_table(code, archive_len) {
            return (map, "code".to_owned());
        }
    }

    for cro_name in ["DllBag.cro", "DllBattle.cro", "DllField.cro", "DllShop.cro"] {
        let mut scratch = None;
        if let Some(cro) = read_romfs_owned_or_slice(title, cro_name, &mut scratch) {
            if let Some(map) = scan_item_icon_table(cro, archive_len) {
                return (map, cro_name.trim_end_matches(".cro").to_owned());
            }
        }
    }

    let mut fallback = vec![UNMAPPED_ENTRY; MAX_XY_ITEM_ID + 1];
    for id in 1..=112usize {
        if id - 1 < archive_len {
            fallback[id] = (id - 1) as u16;
        }
    }
    (fallback, "fallback".to_owned())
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
    let (pokemon_map, mon_src, a007_524, cro_count) =
        resolve_pokemon_icon_map(title, &pokemon_icons, code_bin.as_deref());
    let fallback_diag = if mon_src == "fallback" {
        format!(",{}", probe_fallback_diag(title, &pokemon_icons, code_bin.as_deref()))
    } else {
        String::new()
    };
    let (item_map, item_src) =
        resolve_item_icon_map(title, &item_icons, code_bin.as_deref());
    drop(code_bin);

    let m1 = pokemon_map.get(1).copied().unwrap_or(UNMAPPED_ENTRY);
    let m3 = pokemon_map.get(3).copied().unwrap_or(UNMAPPED_ENTRY);
    let m4 = pokemon_map.get(4).copied().unwrap_or(UNMAPPED_ENTRY);
    let m6 = pokemon_map.get(6).copied().unwrap_or(UNMAPPED_ENTRY);
    let m7 = pokemon_map.get(7).copied().unwrap_or(UNMAPPED_ENTRY);
    let m98 = pokemon_map.get(98).copied().unwrap_or(UNMAPPED_ENTRY);
    let m524 = pokemon_map.get(524).copied().unwrap_or(UNMAPPED_ENTRY);
    let m653 = pokemon_map.get(653).copied().unwrap_or(UNMAPPED_ENTRY);
    let i4 = item_map.get(4).copied().unwrap_or(UNMAPPED_ENTRY);
    let i17 = item_map.get(17).copied().unwrap_or(UNMAPPED_ENTRY);
    let i442 = item_map.get(442).copied().unwrap_or(UNMAPPED_ENTRY);
    let i637 = item_map.get(637).copied().unwrap_or(UNMAPPED_ENTRY);

    let status = format!(
        "mon={mon_src} (#1->{m1},#3->{m3},#4->{m4},#6->{m6},#7->{m7},#98->{m98},#524->{m524},#653->{m653},a007={a007_524},cros={cro_count}{fallback_diag}) · item={item_src} (#4->{i4},#17->{i17},#442->{i442},#637->{i637})"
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

/// Decodes an Item sprite (`30×30`) from `a/0/9/4` by Gen 6 `item_id`.
pub fn decode_item_icon_argb(item_id: u16) -> Option<(u32, u32, Vec<u32>)> {
    if item_id == 0 {
        return None;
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
        // Synthetic XY per-species form counts (base-first: form 0 is first entry of each species):
        // #1..#97 sums to 110 (+13 extra), #98..#107 all 1 (111..=120),
        // #1..#523 sums to 652 (+129 extra), #524..#549 all 1 (653..=678).
        let mut counts = vec![1u8; MAX_XY_SPECIES + 1];
        counts[3] = 2; // +1 (Venusaur + Mega)
        counts[6] = 3; // +2 (Charizard + Mega X + Mega Y)
        counts[9] = 2; // +1 (Blastoise + Mega)
        counts[65] = 2; // +1 (Alakazam + Mega)
        counts[94] = 2; // +1 (Gengar + Mega)
        counts[95] = 8; // +7 -> extra before #98 = 13 -> prefix_98 = 110 (+base 1 = 111)
        for &m in &[
            115, 127, 130, 142, 181, 212, 214, 229, 248, 257, 282, 303, 306, 308, 310, 354, 359,
            380, 381, 445, 448, 460,
        ] {
            counts[m] = 2; // 22 species × +1 = +22
        }
        counts[150] = 3; // +2 (Mewtwo Mega X/Y)
        counts[201] = 28; // +27
        counts[493] = 1; // +0 (Arceus shares 1 box icon in X/Y)
        counts[500] = 33; // +32
        counts[501] = 34; // +33 -> extra before #524 = 13+22+2+27+32+33 = 129 -> prefix_524 = 652 (+base 1 = 653)
        counts[666] = 20;
        counts[676] = 10;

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
        assert_eq!(cnt0_map[98], 111);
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
        assert_eq!(cnt1_map[98], 111);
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
        assert_eq!(first_map[98], 111);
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
        assert_eq!(base_map[98], 111);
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
            assert_eq!(map[98], 111);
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
        assert_eq!(rev_map[98], 111);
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
        assert_eq!(masked_map[98], 111);
        assert_eq!(masked_map[524], 653);

        // Decoy noise must return None
        let noise = vec![0x12u8; 4096];
        assert!(scan_pokemon_cum_table(&noise, 945).is_none());
        assert!(scan_pokemon_extra_offset_table(&noise, 945).is_none());
        assert!(scan_pokemon_reverse_table(&noise, 945).is_none());
        assert!(scan_pokemon_count_table(&noise, 945).is_none());
    }

    #[test]
    fn derives_pokemon_icon_map_from_a007_tail_filter() {
        // Synthetic 4850-byte a/0/0/7 entry 0 (722 * 4 species records + 981 * 2 per-model tail words):
        // - #001 Bulbasaur (m=0), #002 Ivysaur (m=1)
        // - #003 Venusaur (m=2 Mega, m=3 Female [tail=1 skipped], m=4 Normal -> icon #4)
        // - #004 Charmander (m=5 -> icon #5), #005 Charmeleon (m=6 -> icon #6)
        // - #006 Charizard (m=7..9 -> Normal=icon #9), #007 Squirtle (m=10 -> icon #10)
        // - #098 Krabby starts at m=119 with 8 models flagged=1 before #98 -> kept before 98 = 110 -> icon #111
        // - #524 Roggenrola starts at m=712 with 59 models flagged=1 before #524 -> kept before 524 = 652 -> icon #653
        let mut e0 = vec![0u8; 2888 + 981 * 2];
        let mut first_m = vec![0u16; 723];
        let mut counts = vec![1u8; 723];
        counts[3] = 3; // Mega + Female(tail=1) + Normal
        counts[6] = 3; // Mega X + Mega Y + Normal
        counts[50] = 8; // 7 dummy extra female models -> total before 98 = 7+1 = 8 flagged before 98
        counts[300] = 52; // 51 more dummy female models -> total flagged before 524 = 59
        counts[201] = 28; // Unown 27 extra forms (kept)
        counts[500] = 103; // 102 more kept extras so kept_before_524 = 110 + (524-98) + (129-13) = 652
        // Wait: adjust counts[500] cleanly below so cumulative kept matches exactly 110 and 652!
        counts[500] = 1;

        let mut kept_extra_before_98 = vec![false; 981];
        let mut cur_m = 0usize;
        // Let's assign exact model spans per species:
        // m_counts[s] = total 3D models; skip_female[s] = how many female-only models (tail=1) in s
        let mut m_counts = vec![1usize; 723];
        let mut skip_female = vec![0usize; 723];
        m_counts[3] = 3;
        skip_female[3] = 1; // m=3 is Female Venusaur (tail=1)
        m_counts[6] = 3; // 2 Megas + Normal
        m_counts[9] = 2; // 1 Mega + Normal
        m_counts[65] = 2;
        m_counts[94] = 2;
        m_counts[95] = 15; // 8 kept (1+2+1+1+1+7=13 extra before 98) + 7 skipped female (1+7=8 skipped -> m[98]=118? Let's put 8 skipped -> m[98]=118)
        skip_female[95] = 7;
        m_counts[201] = 28;
        m_counts[500] = 141; // 89 kept extras -> 13+89+27+... wait: extra_kept_before_524 needs +116 after 98!
        skip_female[500] = 51; // 7+1+51 = 59 skipped before 524!
        // Compute kept extras from 98..524 with m_counts[201]=28 (+27 kept): need 116 - 27 = 89 kept extras at s=500 -> kept=90 + skipped=51 = 141 models!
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
        let _ = (counts, &mut kept_extra_before_98);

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
        assert_eq!(map[98], 111);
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
        let map = scan_item_icon_table(&blob, 579).expect("item table found at stride=8");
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
        let map2 = scan_item_icon_table(&blob2, 579).expect("item table found at stride=2");
        assert_eq!(map2[4], 3);
        assert_eq!(map2[17], 16);
        assert_eq!(map2[442], 333);
        assert_eq!(map2[637], 470);
    }
}
