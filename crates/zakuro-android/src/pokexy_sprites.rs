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

/// Scans a binary blob for a strided `u16_le` cumulative Pokémon index table (`species = 1..=721`)
/// anchored by `#524..#549` (26 consecutive form-less Gen 5 species mapping to `#524 -> ~653`).
fn scan_pokemon_cum_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len == 0 {
        return None;
    }
    for stride in [2usize, 4, 6, 8, 12, 16, 20, 24] {
        let span = (MAX_XY_SPECIES - 1) * stride + 2;
        if blob.len() < span {
            continue;
        }
        let max_off = blob.len() - span;
        for off in (0..=max_off).step_by(2) {
            let v1 = read_u16_at(blob, off);
            if v1 > 16 {
                continue;
            }
            let v2 = read_u16_at(blob, off + stride);
            if v2 != v1 + 1 {
                continue;
            }
            let v3 = read_u16_at(blob, off + 2 * stride);
            if v3 != v2 + 1 {
                continue;
            }
            let v524 = read_u16_at(blob, off + 523 * stride);
            let delta = 653i32 - v524 as i32;
            if !(-8..=8).contains(&delta) {
                continue;
            }
            let v549 = read_u16_at(blob, off + 548 * stride);
            if v549 != v524 + 25 {
                continue;
            }
            let mut valid = true;
            for s in 524..549 {
                let a = read_u16_at(blob, off + (s - 1) * stride);
                let b = read_u16_at(blob, off + s * stride);
                if b != a + 1 {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            for s in 1..MAX_XY_SPECIES {
                let a = read_u16_at(blob, off + (s - 1) * stride);
                let b = read_u16_at(blob, off + s * stride);
                if b <= a {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            let mut map = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
            for s in 1..=MAX_XY_SPECIES {
                let mapped = read_u16_at(blob, off + (s - 1) * stride) as i32 + delta;
                if mapped < 0 || (mapped as usize) >= archive_len {
                    valid = false;
                    break;
                }
                map[s] = mapped as u16;
            }
            if valid {
                return Some(map);
            }
        }
    }
    None
}

/// Scans a binary blob for a strided per-species icon count table (`u8` or `u16_le`, `1..=721`)
/// anchored by Unown (28), Arceus (18..=19), Vivillon (20), Furfrou (10), and `#524..#549` (all 1s).
fn scan_pokemon_count_table(blob: &[u8], archive_len: usize) -> Option<Vec<u16>> {
    if archive_len == 0 {
        return None;
    }
    for stride in [1usize, 2, 4] {
        let elem_bytes = if stride == 1 { 1 } else { 2 };
        let span = (MAX_XY_SPECIES - 1) * stride + elem_bytes;
        if blob.len() < span {
            continue;
        }
        let step = if stride == 1 { 1 } else { 2 };
        let max_off = blob.len() - span;
        for off in (0..=max_off).step_by(step) {
            let read_c = |s: usize| -> usize {
                let p = off + (s - 1) * stride;
                if stride == 1 {
                    blob[p] as usize
                } else {
                    read_u16_at(blob, p) as usize
                }
            };
            if read_c(1) != 1 || read_c(2) != 1 {
                continue;
            }
            let c3 = read_c(3);
            if !(2..=3).contains(&c3) {
                continue;
            }
            if read_c(201) != 28
                || !(18..=19).contains(&read_c(493))
                || read_c(666) != 20
                || read_c(676) != 10
            {
                continue;
            }
            let mut valid = true;
            for s in 524..=549 {
                if read_c(s) != 1 {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            let mut prefix_524 = 0usize;
            for s in 1..524 {
                let c = read_c(s);
                if !(1..=64).contains(&c) {
                    valid = false;
                    break;
                }
                prefix_524 += c;
            }
            if !valid || !(645..=655).contains(&prefix_524) {
                continue;
            }
            let base = 653i32 - prefix_524 as i32;
            if !(0..=8).contains(&base) {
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
                map[s] = sum as u16;
                sum += c;
            }
            if valid && sum <= archive_len {
                return Some(map);
            }
        }
    }
    None
}

/// Checks `a/0/0/7` entry `0` (`first_model` `u16_le` every 4 bytes) zero-copy via mmap.
fn try_a007_pokemon_map(
    title: &zakuro_fs::Title,
    archive_len: usize,
) -> (Option<Vec<u16>>, String) {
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
    if e0.len() < MAX_XY_SPECIES * 4 {
        return (None, format!("short({})", e0.len()));
    }
    let first_at = |s: usize| -> u16 { read_u16_at(&e0, (s - 1) * 4) };
    let v524 = first_at(524);
    let v653 = first_at(653);
    let diag = format!("{v524}/f{v653}");
    let delta = 653i32 - v524 as i32;
    if !(-4..=4).contains(&delta) || archive_len == 0 {
        return (None, diag);
    }
    for s in 524..549 {
        if first_at(s + 1) != first_at(s) + 1 {
            return (None, diag);
        }
    }
    for s in 1..MAX_XY_SPECIES {
        if first_at(s + 1) <= first_at(s) {
            return (None, diag);
        }
    }
    let mut map = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
    for s in 1..=MAX_XY_SPECIES {
        let mapped = first_at(s) as i32 + delta;
        if mapped < 0 || (mapped as usize) >= archive_len {
            return (None, diag);
        }
        map[s] = mapped as u16;
    }
    (Some(map), diag)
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

fn resolve_pokemon_icon_map(
    title: &zakuro_fs::Title,
    pokemon_icons: &SpriteArchive,
    code_bin: Option<&[u8]>,
) -> (Vec<u16>, String, String) {
    let archive_len = pokemon_icons
        .index
        .as_ref()
        .map_or(0, |i| i.entries().len());
    let (a007_map, a007_diag) = try_a007_pokemon_map(title, archive_len);
    if let Some(map) = a007_map {
        return (map, "a007".to_owned(), a007_diag);
    }

    if let Some(raw0) = pokemon_icons
        .index
        .as_ref()
        .and_then(|idx| idx.entry_slice(&pokemon_icons.raw, 0))
    {
        let e0 = decompress_entry_if_lz11(raw0);
        if find_bclim_footer(&e0).is_none() {
            if let Some(map) = scan_pokemon_cum_table(&e0, archive_len) {
                return (map, "a093_e0".to_owned(), a007_diag);
            }
            if let Some(map) = scan_pokemon_count_table(&e0, archive_len) {
                return (map, "a093_cnt".to_owned(), a007_diag);
            }
        }
    }

    if let Some(code) = code_bin {
        if let Some(map) = scan_pokemon_cum_table(code, archive_len) {
            return (map, "code_cum".to_owned(), a007_diag);
        }
        if let Some(map) = scan_pokemon_count_table(code, archive_len) {
            return (map, "code_cnt".to_owned(), a007_diag);
        }
    }

    for cro_name in ["DllBox.cro", "DllZukan.cro", "DllField.cro", "DllBattle.cro"] {
        let mut scratch = None;
        if let Some(cro) = read_romfs_owned_or_slice(title, cro_name, &mut scratch) {
            if let Some(map) = scan_pokemon_cum_table(cro, archive_len) {
                return (map, cro_name.trim_end_matches(".cro").to_owned(), a007_diag);
            }
            if let Some(map) = scan_pokemon_count_table(cro, archive_len) {
                return (
                    map,
                    format!("{}_cnt", cro_name.trim_end_matches(".cro")),
                    a007_diag,
                );
            }
        }
    }

    let mut fallback = vec![UNMAPPED_ENTRY; MAX_XY_SPECIES + 1];
    for s in 1..=MAX_XY_SPECIES {
        if s < archive_len {
            fallback[s] = s as u16;
        }
    }
    (fallback, "fallback".to_owned(), a007_diag)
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
    let (pokemon_map, mon_src, a007_524) =
        resolve_pokemon_icon_map(title, &pokemon_icons, code_bin.as_deref());
    let (item_map, item_src) =
        resolve_item_icon_map(title, &item_icons, code_bin.as_deref());
    drop(code_bin);

    let m1 = pokemon_map.get(1).copied().unwrap_or(UNMAPPED_ENTRY);
    let m653 = pokemon_map.get(653).copied().unwrap_or(UNMAPPED_ENTRY);
    let i4 = item_map.get(4).copied().unwrap_or(UNMAPPED_ENTRY);
    let i17 = item_map.get(17).copied().unwrap_or(UNMAPPED_ENTRY);
    let i442 = item_map.get(442).copied().unwrap_or(UNMAPPED_ENTRY);
    let i637 = item_map.get(637).copied().unwrap_or(UNMAPPED_ENTRY);

    let status = format!(
        "mon={mon_src} (#1->{m1},#653->{m653},a007_524={a007_524}) · item={item_src} (#4->{i4},#17->{i17},#442->{i442},#637->{i637})"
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
    fn finds_pokemon_cum_table_and_count_table_in_binary_blob() {
        // Synthetic XY per-species form counts matching Unown=28, Arceus=18, Vivillon=20, Furfrou=10,
        // and extra forms totalling +129 before #524 so s524 = 653 - base.
        let mut counts = vec![1u8; MAX_XY_SPECIES + 1];
        counts[3] = 2; // +1 (Venusaur / Mega)
        counts[6] = 3; // +2
        counts[201] = 28; // +27
        counts[493] = 18; // +17
        counts[500] = 42; // +41
        counts[501] = 42; // +41 -> prefix extra forms total = 1+2+27+17+41+41 = 129, s524 = 523+129 = 652 -> base = 1!
        counts[666] = 20;
        counts[676] = 10;

        let mut blob_cnt = vec![0x55u8; 32];
        blob_cnt.extend_from_slice(&counts[1..]);
        blob_cnt.extend_from_slice(&[0x99u8; 24]);

        let cnt_map = scan_pokemon_count_table(&blob_cnt, 945).expect("count table found");
        assert_eq!(cnt_map[1], 1);
        assert_eq!(cnt_map[524], 653);
        assert_eq!(cnt_map[653], 653 + (653 - 524));

        // Synthetic cumulative table with stride=4, non-zero base=2 (so delta = -2 relative to 653),
        // verifying that map[#524] = 653 and map[#653] aligns properly.
        let mut cum = vec![0u16; MAX_XY_SPECIES + 1];
        let mut acc = 2u16;
        for s in 1..=MAX_XY_SPECIES {
            cum[s] = acc;
            acc = acc.wrapping_add(counts[s] as u16);
        }
        // Shift raw entries by +1 so v524 = 654 (delta = -1), testing negative delta adjustments.
        let mut blob_cum = vec![0xAAu8; 64];
        for s in 1..=MAX_XY_SPECIES {
            blob_cum.extend_from_slice(&(cum[s] + 1).to_le_bytes());
            blob_cum.extend_from_slice(&0xBEEFu16.to_le_bytes());
        }
        let cum_map = scan_pokemon_cum_table(&blob_cum, 945).expect("cum table found");
        assert_eq!(cum_map[1], 1);
        assert_eq!(cum_map[524], 653);
        assert_eq!(cum_map[653], cum[653] - 1);

        // Decoy noise without consecutive #524..#549 must return None
        let noise = vec![0x12u8; 4096];
        assert!(scan_pokemon_cum_table(&noise, 945).is_none());
        assert!(scan_pokemon_count_table(&noise, 945).is_none());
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
