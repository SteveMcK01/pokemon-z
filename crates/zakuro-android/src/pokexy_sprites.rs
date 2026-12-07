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
    let fmt = bclim_format_to_texture(footer[0x20])?;
    let flags = footer[0x21];

    if width == 0 || height == 0 || width > 512 || height > 512 {
        return None;
    }
    let data_len = u32::from_le_bytes([footer[0x24], footer[0x25], footer[0x26], footer[0x27]]) as usize;
    let pixel_slice = if data_len > 0 && data_len <= footer_off {
        &data[..data_len]
    } else {
        &data[..footer_off]
    };

    let mut pw = (width as usize).max(8).next_power_of_two() as u32;
    let mut ph = (height as usize).max(8).next_power_of_two() as u32;
    let transposed = flags == 4;
    if transposed {
        std::mem::swap(&mut pw, &mut ph);
    }

    let rgba = match fmt {
        TextureFormat::Etc1 | TextureFormat::Etc1A4 => {
            decode_etc1_texture(pixel_slice, fmt, pw, ph)?
        }
        _ => decode_texture(pixel_slice, fmt, pw, ph)?,
    };

    let mut argb = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = if transposed {
                rgba[(x * pw + y) as usize]
            } else {
                rgba[(y * pw + x) as usize]
            };
            let px = ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
            argb.push(px);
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
}
