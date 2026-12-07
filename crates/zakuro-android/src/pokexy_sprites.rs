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

#[derive(Default)]
struct SpriteArchive {
    raw: Vec<u8>,
    index: Option<GarcIndex>,
}

#[derive(Default)]
struct SpriteArchives {
    pokemon_icons: SpriteArchive, // a/0/9/3 (40x30 mini-sprites)
    item_icons: SpriteArchive,    // a/0/9/4 (30x30 / 24x24 item icons)
}

static SPRITE_ARCHIVES: RwLock<Option<SpriteArchives>> = RwLock::new(None);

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

fn diagnostic_summary(archive: &SpriteArchive, entry_idx: usize) -> String {
    match decode_archive_entry(archive, entry_idx) {
        Some((w, h, argb)) => {
            let opaque = argb.iter().filter(|&&px| (px >> 24) != 0).count();
            format!("{w}x{h} ({opaque}/{} opaque px)", argb.len())
        }
        None => "none".to_owned(),
    }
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

    log::info!(
        "PokéZ Sprites: sample decode #653={}, #17={}",
        diagnostic_summary(&pokemon_icons, 653),
        diagnostic_summary(&item_icons, 17)
    );

    *SPRITE_ARCHIVES.write().unwrap_or_else(|e| e.into_inner()) = Some(SpriteArchives {
        pokemon_icons,
        item_icons,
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
    decode_archive_entry(&archives.pokemon_icons, species_id as usize)
}

/// Decodes an Item sprite (`30×30`) from `a/0/9/4` by Gen 6 `item_id`.
pub fn decode_item_icon_argb(item_id: u16) -> Option<(u32, u32, Vec<u32>)> {
    if item_id == 0 {
        return None;
    }
    let guard = SPRITE_ARCHIVES.read().unwrap_or_else(|e| e.into_inner());
    let archives = guard.as_ref()?;
    decode_archive_entry(&archives.item_icons, item_id as usize)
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
}
