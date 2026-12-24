//! Zero-copy Nintendo 3DS Pokémon X/Y cry extractor and DSP-ADPCM / PCM decoder.
//!
//! Reads directly from active RomFS sound assets (`sound/` BCSAR / BCGRP / BCWAR / BCWAV or
//! fallback sound GARCs in `a/`), unwraps `CGRP` -> `CWAR` -> `CWAV` containers, and decodes
//! mono/stereo DSP-ADPCM, PCM16, or PCM8 waves into standard 16-bit PCM RIFF `WAVE` bytes for
//! instant Android `AudioTrack` playback in Pokédex and Entry Summary screens.

use crate::garc::GarcIndex;
use crate::pokexy_bch::decompress_lz11;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zakuro_fs::{RomImage, Title};

const MAX_SPECIES: u16 = 721;
const MAX_LZ11_CRY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone)]
struct CrySource {
    image: Arc<RomImage>,
    start: usize,
    len: usize,
    sub_index: Option<usize>,
}

impl CrySource {
    fn slice(&self) -> Option<&[u8]> {
        self.image.data().get(self.start..self.start + self.len)
    }
}

struct CryLibrary {
    entries: HashMap<(u16, u8), CrySource>,
}

static CRY_LIBRARY: Mutex<Option<CryLibrary>> = Mutex::new(None);

#[inline]
fn u16_le(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

#[inline]
fn i16_le(data: &[u8], off: usize) -> Option<i16> {
    let b = data.get(off..off + 2)?;
    Some(i16::from_le_bytes([b[0], b[1]]))
}

#[inline]
fn u32_le(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[inline]
fn i32_le(data: &[u8], off: usize) -> Option<i32> {
    let b = data.get(off..off + 4)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Parses a species ID (`1..=721`) and optional form index from RomFS/BCSAR sound symbol names such
/// as `pv001`, `PV_280`, `pm0653_00`, `GRP_PV_006_01`, `voice_025.bcwav`, or `cry_700`.
pub(crate) fn parse_species_form_tag(raw: &str) -> Option<(u16, u8)> {
    let lower = raw.to_ascii_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    let stem = base.split('.').next().unwrap_or(base);

    let prefixes = [
        "grp_pv_", "pv_", "pm_", "cry_", "voice_", "se_pv_", "se_vc_", "pv", "pm",
    ];
    for pfx in prefixes {
        if let Some(pos) = stem.find(pfx) {
            let tail = &stem[pos + pfx.len()..];
            if let Some(parsed) = parse_leading_species_form(tail) {
                return Some(parsed);
            }
        }
    }

    // Fallback: standalone zero-padded 3 or 4 digit stem like "0280" or "280_01".
    if stem.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) {
        if let Some(parsed) = parse_leading_species_form(stem) {
            return Some(parsed);
        }
    }
    None
}

fn parse_leading_species_form(s: &str) -> Option<(u16, u8)> {
    let bytes = s.as_bytes();
    let mut len = 0usize;
    while len < bytes.len() && bytes[len].is_ascii_digit() {
        len += 1;
    }
    if !(3..=4).contains(&len) {
        return None;
    }
    let sp: u16 = s[..len].parse().ok()?;
    if !(1..=MAX_SPECIES).contains(&sp) {
        return None;
    }
    let mut form = 0u8;
    if let Some(after) = s.get(len..) {
        if let Some(rest) = after.strip_prefix('_').or_else(|| after.strip_prefix('-')) {
            let rb = rest.as_bytes();
            let mut flen = 0usize;
            while flen < rb.len() && flen < 2 && rb[flen].is_ascii_digit() {
                flen += 1;
            }
            if flen > 0 {
                if let Ok(f) = rest[..flen].parse::<u16>() {
                    if f <= 31 {
                        form = f as u8;
                    }
                }
            }
        }
    }
    Some((sp, form))
}

/// Mounts Pokémon cry archives from the active X/Y `Title` without modifying any ROM files.
pub fn attach_title(title: &Title) {
    let mut entries = index_xy_pv_garc(title);
    let mut strategy = if entries.is_empty() {
        "none"
    } else {
        "xy_pv_garc"
    };

    // Strategy 1 & 2: Scan sound/ (and root fallback) for BCSAR or direct BCGRP/BCWAR/BCWAV files.
    if entries.len() < 100 {
        let mut paths = title.list_romfs_files_recursive("sound", 5);
        if paths.is_empty() {
            paths = title.list_romfs_files_recursive("", 5);
        }
        paths.sort();

        let mut bcsar_paths = Vec::new();
        for rel in &paths {
            let low = rel.to_ascii_lowercase();
            if low.ends_with(".bcsar") {
                bcsar_paths.push(rel.clone());
                continue;
            }
            if !(low.ends_with(".bcwav") || low.ends_with(".bcgrp") || low.ends_with(".bcwar")) {
                continue;
            }
            if let Some((sp, form)) = parse_species_form_tag(rel) {
                if let Some((image, start, len)) = title.romfs_file_location(rel) {
                    entries.entry((sp, form)).or_insert(CrySource {
                        image,
                        start,
                        len,
                        sub_index: None,
                    });
                }
            }
        }
        if !entries.is_empty() {
            strategy = "romfs_sound_files";
        }

        // Parse BCSAR archives in sound/ to resolve internal FILE payloads and external wave refs.
        for bcsar_rel in &bcsar_paths {
            let Some((image, start, len)) = title.romfs_file_location(bcsar_rel) else {
                continue;
            };
            let parent_dir = bcsar_rel
                .rsplit_once('/')
                .map(|(d, _)| d)
                .unwrap_or("");
            let parsed = parse_bcsar_entries(title, image, start, len, parent_dir);
            if !parsed.is_empty() {
                for (k, v) in parsed {
                    entries.entry(k).or_insert(v);
                }
                strategy = "bcsar";
            }
        }
    }

    // Strategy 3: Fallback scan of a/ GARC archives if sound/ yielded < 100 cries.
    if entries.len() < 100 {
        let a_paths = title.list_romfs_files_recursive("a", 4);
        for rel in a_paths {
            let Some((image, start, len)) = title.romfs_file_location(&rel) else {
                continue;
            };
            let Some(garc_slice) = image.data().get(start..start + len) else {
                continue;
            };
            let Ok(index) = GarcIndex::parse(garc_slice) else {
                continue;
            };
            let count = index.entries().len();
            if !(649..=2500).contains(&count) {
                continue;
            }
            let Some(first_non_empty) = index.entries().iter().find(|e| e.len >= 4) else {
                continue;
            };
            let Some(sample) = garc_slice.get(first_non_empty.start..first_non_empty.start + first_non_empty.len) else {
                continue;
            };
            if !is_audio_container_or_lz11(sample) {
                continue;
            }
            let mut added = 0usize;
            // Species 1..=721 usually live at slots 1..=721 (if slot 0 is dummy/egg) or 0..721.
            let base_one = first_non_empty.start == index.entries().get(1).map_or(usize::MAX, |e| e.start)
                && index.entries().first().is_some_and(|e| e.len < 16);
            let mut garc_entries = HashMap::new();
            for (idx, ge) in index.entries().iter().enumerate() {
                if ge.len < 16 {
                    continue;
                }
                let sp_u = if base_one { idx } else { idx + 1 };
                if (1..=MAX_SPECIES as usize).contains(&sp_u) {
                    if let Some(entry_bytes) = garc_slice.get(ge.start..ge.start + ge.len) {
                        if is_audio_container_or_lz11(entry_bytes) {
                            garc_entries.insert(
                                (sp_u as u16, 0),
                                CrySource {
                                    image: Arc::clone(&image),
                                    start: start + ge.start,
                                    len: ge.len,
                                    sub_index: None,
                                },
                            );
                            added += 1;
                        }
                    }
                }
            }
            if added >= 100 {
                for (k, v) in garc_entries {
                    entries.entry(k).or_insert(v);
                }
                strategy = "garc_scan";
                break;
            }
        }
    }

    log::info!("PokeCry: indexed {} cries via {}", entries.len(), strategy);
    let mut guard = CRY_LIBRARY.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(CryLibrary { entries });
}

/// Releases the mounted Pokémon cry library when stopping or switching games.
pub fn clear() {
    let mut guard = CRY_LIBRARY.lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

/// Decodes the cry of `(species, form)` (falling back to form `0`) into a 16-bit PCM RIFF `WAVE`.
pub fn decode_pokemon_cry_wav(species: u16, form: u8) -> Option<Vec<u8>> {
    if !(1..=MAX_SPECIES).contains(&species) {
        return None;
    }
    let src = {
        let guard = CRY_LIBRARY.lock().unwrap_or_else(|e| e.into_inner());
        let lib = guard.as_ref()?;
        lib.entries
            .get(&(species, form))
            .or_else(|| lib.entries.get(&(species, 0)))
            .cloned()?
    };
    let raw = src.slice()?;
    decode_audio_blob_to_wav(raw, src.sub_index)
}

fn is_audio_container_or_lz11(slice: &[u8]) -> bool {
    if slice.starts_with(b"CWAV") || slice.starts_with(b"CWAR") || slice.starts_with(b"CGRP") {
        return true;
    }
    if slice.first() == Some(&0x11) {
        if let Some(dec) = decompress_lz11(slice, MAX_LZ11_CRY_BYTES) {
            return dec.starts_with(b"CWAV") || dec.starts_with(b"CWAR") || dec.starts_with(b"CGRP");
        }
    }
    false
}

/// Reads the first `LABL` symbol string inside a `CSEQ` entry (e.g. `"PV001"`, `"PVXY723"`).
fn read_cseq_label(cseq: &[u8]) -> Option<String> {
    let lpos = find_submagic_offset(cseq, b"LABL")?;
    let count = u32_le(cseq, lpos + 8)?;
    if count == 0 {
        return None;
    }
    let rel = i32_le(cseq, lpos + 16)?;
    if rel < 0 {
        return None;
    }
    let e = (lpos + 8).checked_add(rel as usize)?;
    let slen = u32_le(cseq, e + 8)? as usize;
    let raw = cseq.get(e + 12..e + 12 + slen)?;
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let s = String::from_utf8_lossy(&raw[..end]).into_owned();
    (!s.is_empty()).then_some(s)
}

/// Locates the 721-entry `20`-byte cry lookup table inside decompressed ExeFS `.code`,
/// returning the byte offset of species `#1` (`Bulbasaur`).
fn find_xy_cry_table_in_code(code: &[u8], cwar_base: u32, garc_len: u32) -> Option<usize> {
    let s1 = cwar_base << 16; // PV001 -> CSEQ 0
    let s2 = ((cwar_base + 1) << 16) | 5; // PV002 -> CSEQ 5
    let s3 = ((cwar_base + 2) << 16) | 10; // PV003 -> CSEQ 10
    let s4 = ((cwar_base + 4) << 16) | 17; // PV004 -> CSEQ 17
    let s5 = ((cwar_base + 5) << 16) | 22; // PV005 -> CSEQ 22
    let s6 = ((cwar_base + 6) << 16) | 27; // PV006 -> CSEQ 27
    let table_bytes = usize::from(MAX_SPECIES) * 20;
    if code.len() < table_bytes {
        return None;
    }
    let limit = code.len() - table_bytes;
    for off in (0..=limit).step_by(4) {
        if u32_le(code, off) == Some(s1)
            && u32_le(code, off + 20) == Some(s2)
            && u32_le(code, off + 40) == Some(s3)
            && u32_le(code, off + 60) == Some(s4)
            && u32_le(code, off + 80) == Some(s5)
            && u32_le(code, off + 100) == Some(s6)
        {
            if let Some(v_last) = u32_le(code, off + usize::from(MAX_SPECIES - 1) * 20) {
                let cwar_last = v_last >> 16;
                if cwar_last >= cwar_base && cwar_last < garc_len {
                    return Some(off);
                }
            }
        }
    }
    None
}

fn parse_form_cseq_label(
    label: &str,
    xy_dev_to_natdex: &HashMap<String, u16>,
) -> Option<(u16, u8)> {
    let (base, suffix) = label.split_once('_')?;
    let form_digits = suffix.strip_prefix('M').or_else(|| suffix.strip_prefix('F'))?;
    let parsed_form: u8 = form_digits.parse().ok()?;
    if parsed_form == 0 || parsed_form > 31 {
        return None;
    }
    if let Some(sp) = xy_dev_to_natdex.get(base).copied() {
        let mapped = match (sp, parsed_form) {
            (670, 1) => 5, // Eternal Flower Floette
            (710, 1) => 3, // Super Size Pumpkaboo
            (711, 1) => 3, // Super Size Gourgeist
            _ => parsed_form,
        };
        return Some((sp, mapped));
    }
    let sp_str = base.strip_prefix("PV")?;
    let sp: u16 = sp_str.parse().ok()?;
    (1..=MAX_SPECIES).contains(&sp).then_some((sp, parsed_form))
}

/// Primary Pokémon X/Y cry indexer reading RomFS `a/1/0/1` (`CSEQ` + `CWAR`) using the exact
/// National Dex + form mapping table in ExeFS `.code` (with `out2.txt` + `LABL` fallback).
fn index_xy_pv_garc(title: &Title) -> HashMap<(u16, u8), CrySource> {
    let mut out = HashMap::new();
    let Some((image, garc_start, garc_len)) = title.romfs_file_location("a/1/0/1") else {
        return out;
    };
    let Some(garc_slice) = image.data().get(garc_start..garc_start + garc_len) else {
        return out;
    };
    let Ok(index) = GarcIndex::parse(garc_slice) else {
        return out;
    };
    let garc_entries = index.entries();
    let Some(cwar_base) = garc_entries.iter().position(|e| {
        e.len >= 16
            && garc_slice
                .get(e.start..e.start + 4)
                .is_some_and(|m| m == b"CWAR")
    }) else {
        return out;
    };
    if garc_entries.len().saturating_sub(cwar_base) < 700 {
        return out;
    }

    let cwar_base_u32 = cwar_base as u32;
    let garc_count_u32 = garc_entries.len() as u32;

    if let Ok(code) = title.code() {
        if let Some(table_off) = find_xy_cry_table_in_code(&code, cwar_base_u32, garc_count_u32) {
            let mut xy_dev_to_natdex: HashMap<String, u16> = HashMap::new();
            for sp in 1..=MAX_SPECIES {
                let Some(v0) = u32_le(&code, table_off + usize::from(sp - 1) * 20) else {
                    continue;
                };
                let cwar_idx = (v0 >> 16) as usize;
                let cseq_idx = (v0 & 0xFFFF) as usize;
                if cwar_idx < cwar_base {
                    continue;
                }
                let Some(ge) = garc_entries.get(cwar_idx) else {
                    continue;
                };
                if ge.len < 16
                    || garc_slice.get(ge.start..ge.start + 4) != Some(b"CWAR".as_slice())
                {
                    continue;
                }
                out.insert(
                    (sp, 0),
                    CrySource {
                        image: Arc::clone(&image),
                        start: garc_start + ge.start,
                        len: ge.len,
                        sub_index: Some(0),
                    },
                );
                if sp >= 650 {
                    if let Some(cseq_bytes) = index.entry_slice(garc_slice, cseq_idx) {
                        if let Some(label) = read_cseq_label(cseq_bytes) {
                            xy_dev_to_natdex.insert(label, sp);
                        }
                    }
                }
            }

            // Alternate forms & Megas sit immediately after species 721 in the same 20-byte array.
            let forms_off = table_off + usize::from(MAX_SPECIES) * 20;
            for i in 0..256usize {
                let Some(v0) = u32_le(&code, forms_off + i * 20) else {
                    break;
                };
                let cwar_idx = (v0 >> 16) as usize;
                let cseq_idx = (v0 & 0xFFFF) as usize;
                if cwar_idx < cwar_base
                    || cwar_idx >= garc_entries.len()
                    || cseq_idx >= cwar_base
                {
                    break;
                }
                let Some(cseq_bytes) = index.entry_slice(garc_slice, cseq_idx) else {
                    continue;
                };
                let Some(label) = read_cseq_label(cseq_bytes) else {
                    continue;
                };
                let Some((sp, form)) = parse_form_cseq_label(&label, &xy_dev_to_natdex) else {
                    continue;
                };
                let Some(ge) = garc_entries.get(cwar_idx) else {
                    continue;
                };
                if ge.len < 16
                    || garc_slice.get(ge.start..ge.start + 4) != Some(b"CWAR".as_slice())
                {
                    continue;
                }
                out.entry((sp, form)).or_insert(CrySource {
                    image: Arc::clone(&image),
                    start: garc_start + ge.start,
                    len: ge.len,
                    sub_index: Some(0),
                });
            }
            if out.len() >= 700 {
                return out;
            }
        }
    }

    // Fallback when .code is stripped/unavailable: pair sounddebug/out2.txt with CSEQ LABLs.
    if let Some(out2_raw) = title.read_romfs_file("sounddebug/out2.txt") {
        if let Ok(text) = std::str::from_utf8(&out2_raw) {
            let mut nums = text
                .split(',')
                .filter_map(|s| s.trim().parse::<u32>().ok());
            while let (Some(packed), Some(_idx), Some(t), Some(n)) =
                (nums.next(), nums.next(), nums.next(), nums.next())
            {
                if t != 3 {
                    continue;
                }
                let cwar_idx = (packed >> 16) as usize;
                let cseq_idx = (packed & 0xFFFF) as usize;
                if cwar_idx < cwar_base || cseq_idx >= cwar_base {
                    continue;
                }
                let Some(ge) = garc_entries.get(cwar_idx) else {
                    continue;
                };
                if ge.len < 16
                    || garc_slice.get(ge.start..ge.start + 4) != Some(b"CWAR".as_slice())
                {
                    continue;
                }
                let Some(cseq_bytes) = index.entry_slice(garc_slice, cseq_idx) else {
                    continue;
                };
                let Some(label) = read_cseq_label(cseq_bytes) else {
                    continue;
                };
                if label.ends_with("_BT") {
                    continue;
                }
                let src = CrySource {
                    image: Arc::clone(&image),
                    start: garc_start + ge.start,
                    len: ge.len,
                    sub_index: Some(0),
                };
                if !label.contains('_') && n >= 1 && n <= u32::from(MAX_SPECIES) {
                    if let Some(sp_str) = label.strip_prefix("PV") {
                        if let Ok(sp) = sp_str.parse::<u16>() {
                            if (1..=MAX_SPECIES).contains(&sp) {
                                out.entry((sp, 0)).or_insert(src);
                            }
                        }
                    }
                } else if let Some((sp, form)) = parse_form_cseq_label(&label, &HashMap::new()) {
                    out.entry((sp, form)).or_insert(src);
                }
            }
        }
    }

    out
}

/// Parses a CTR `CSAR` archive zero-copy, extracting `PV_*` / `PM_*` / `CRY_*` / `VOICE_*` cries.
fn parse_bcsar_entries(
    title: &Title,
    image: Arc<RomImage>,
    csar_start: usize,
    csar_len: usize,
    parent_dir: &str,
) -> HashMap<(u16, u8), CrySource> {
    let mut out = HashMap::new();
    let Some(data) = image.data().get(csar_start..csar_start + csar_len) else {
        return out;
    };
    if data.len() < 0x40 || &data[0..4] != b"CSAR" || u16_le(data, 0x04) != Some(0xFEFF) {
        return out;
    }
    let Some(header_size) = u16_le(data, 0x06).map(usize::from) else {
        return out;
    };
    let Some(sec_count) = u16_le(data, 0x10).map(usize::from) else {
        return out;
    };
    if header_size < 0x14 {
        return out;
    }

    let mut strg_off = None;
    let mut strg_size = 0usize;
    let mut info_off = None;
    let mut info_size = 0usize;
    let mut file_off = None;
    let mut file_size = 0usize;

    for i in 0..sec_count.min(8) {
        let base = 0x14 + i * 12;
        let Some(kind) = u16_le(data, base) else {
            break;
        };
        let Some(rel) = i32_le(data, base + 4) else {
            break;
        };
        let Some(sz) = u32_le(data, base + 8).map(|v| v as usize) else {
            break;
        };
        if rel < 0 {
            continue;
        }
        let off = rel as usize;
        if off.checked_add(sz).is_none_or(|e| e > data.len()) {
            continue;
        }
        match kind {
            0x2000 => {
                strg_off = Some(off);
                strg_size = sz;
            }
            0x2001 => {
                info_off = Some(off);
                info_size = sz;
            }
            0x2002 => {
                file_off = Some(off);
                file_size = sz;
            }
            _ => {}
        }
    }

    let (Some(so), Some(ioff), Some(foff)) = (strg_off, info_off, file_off) else {
        return out;
    };
    if data.get(so..so + 4) != Some(b"STRG")
        || data.get(ioff..ioff + 4) != Some(b"INFO")
        || data.get(foff..foff + 4) != Some(b"FILE")
    {
        return out;
    }

    let strg = &data[so..so + strg_size];
    let info = &data[ioff..ioff + info_size];
    let strings = parse_strg_strings(strg);
    if strings.is_empty() {
        return out;
    }

    let info_body_rel = 8usize;
    let info_body = &info[info_body_rel..];
    let file_data_base = foff + 8;
    let file_data_end = foff + file_size;

    // INFO body starts with Sized/Typed References (8 bytes each: u16 id, u16 pad, i32 offset rel to info_body).
    let mut files_tbl_off = None;
    let mut sounds_tbl_off = None;
    let mut groups_tbl_off = None;
    let mut waves_tbl_off = None;
    for i in 0..8usize {
        let r_off = i * 8;
        let Some(tid) = u16_le(info_body, r_off) else {
            break;
        };
        let Some(rel) = i32_le(info_body, r_off + 4) else {
            break;
        };
        if rel < 0 {
            continue;
        }
        let off = rel as usize;
        if off >= info_body.len() {
            continue;
        }
        match tid {
            0x2100 => sounds_tbl_off = Some(off),
            0x2103 => waves_tbl_off = Some(off),
            0x2104 => groups_tbl_off = Some(off),
            0x2106 => files_tbl_off = Some(off),
            _ => {}
        }
    }

    let file_table = files_tbl_off
        .map(|off| parse_csar_files(info_body, off))
        .unwrap_or_default();

    let resolve_file_id = |file_id: usize, sub_idx: Option<usize>| -> Option<CrySource> {
        let fspec = file_table.get(file_id)?.as_ref()?;
        match fspec {
            CsarFileSpec::Internal { rel_to_file_data, size } => {
                let start = file_data_base.checked_add(*rel_to_file_data)?;
                let end = start.checked_add(*size)?;
                if end > file_data_end || *size < 16 {
                    return None;
                }
                Some(CrySource {
                    image: Arc::clone(&image),
                    start: csar_start + start,
                    len: *size,
                    sub_index: sub_idx,
                })
            }
            CsarFileSpec::External(path) => {
                let norm = if parent_dir.is_empty() {
                    path.clone()
                } else {
                    format!("{parent_dir}/{path}")
                };
                let (ext_img, ext_start, ext_len) = title
                    .romfs_file_location(&norm)
                    .or_else(|| title.romfs_file_location(path))?;
                Some(CrySource {
                    image: ext_img,
                    start: ext_start,
                    len: ext_len,
                    sub_index: sub_idx,
                })
            }
        }
    };

    // 1) Inspect GroupTable (0x2104): GroupInfo starts with file_id (u32), string_id (u32).
    if let Some(gt_off) = groups_tbl_off {
        for (_gidx, entry_off) in read_ref_table(info_body, gt_off) {
            let Some(file_id) = u32_le(info_body, entry_off).map(|v| v as usize) else {
                continue;
            };
            let Some(str_id) = u32_le(info_body, entry_off + 4).map(|v| v as usize) else {
                continue;
            };
            let Some(sym) = strings.get(str_id) else {
                continue;
            };
            if let Some((sp, form)) = parse_species_form_tag(sym) {
                if let Some(src) = resolve_file_id(file_id, None) {
                    out.entry((sp, form)).or_insert(src);
                }
            }
        }
    }

    // 2) Inspect WaveArchiveTable (0x2103): WaveArchiveInfo has file_id (u32), flags, optional string_id.
    if let Some(wt_off) = waves_tbl_off {
        for (widx, entry_off) in read_ref_table(info_body, wt_off) {
            let Some(file_id) = u32_le(info_body, entry_off).map(|v| v as usize) else {
                continue;
            };
            if let Some(str_id) = u32_le(info_body, entry_off + 12).map(|v| v as usize) {
                if let Some(sym) = strings.get(str_id) {
                    if let Some((sp, form)) = parse_species_form_tag(sym) {
                        if let Some(src) = resolve_file_id(file_id, None) {
                            out.entry((sp, form)).or_insert(src);
                        }
                    }
                }
            } else if widx < strings.len() {
                if let Some((sp, form)) = parse_species_form_tag(&strings[widx]) {
                    if let Some(src) = resolve_file_id(file_id, None) {
                        out.entry((sp, form)).or_insert(src);
                    }
                }
            }
        }
    }

    // 3) Inspect SoundTable (0x2100): SoundInfo starts with file_id (u32), player_id (u32),
    //    followed by a sub-info Reference (`0x2201` Stream, `0x2202` Wave, `0x2203` Seq).
    //    For WaveSoundInfo (`0x2202`), offset +0x00 is `wave_index_count`/`wave_archive_index`,
    //    AND `flags/string_id` holds the Sound symbol name (`PV_001` etc.) in `STRG`!
    if out.len() < 100 {
        if let Some(st_off) = sounds_tbl_off {
            for (_sidx, entry_off) in read_ref_table(info_body, st_off) {
                let Some(file_id) = u32_le(info_body, entry_off).map(|v| v as usize) else {
                    continue;
                };
                // SoundInfo string_id is stored as a bitmask/index after player_id & detail ref.
                // Check common offsets +0x18 / +0x1C for string_id whose STRG entry matches a Pokémon cry.
                let mut matched = None;
                for cand_off in [entry_off + 0x18, entry_off + 0x1C, entry_off + 0x14] {
                    if let Some(sid) = u32_le(info_body, cand_off).map(|v| (v & 0x00FF_FFFF) as usize) {
                        if let Some(sym) = strings.get(sid) {
                            if let Some(pair) = parse_species_form_tag(sym) {
                                matched = Some(pair);
                                break;
                            }
                        }
                    }
                }
                let Some((sp, form)) = matched else {
                    continue;
                };
                // If detail ref is WaveSoundInfo (0x2202), its first two fields point to wave sub-index.
                let mut sub_index = None;
                if u16_le(info_body, entry_off + 0x08) == Some(0x2202) {
                    if let Some(rel) = i32_le(info_body, entry_off + 0x0C) {
                        if let Some(sub_off) = entry_off.checked_add_signed(rel as isize) {
                            if let Some(idx) = u32_le(info_body, sub_off) {
                                sub_index = Some(idx as usize);
                            }
                        }
                    }
                }
                if let Some(src) = resolve_file_id(file_id, sub_index) {
                    out.entry((sp, form)).or_insert(src);
                }
            }
        }
    }

    out
}

enum CsarFileSpec {
    Internal { rel_to_file_data: usize, size: usize },
    External(String),
}

fn parse_csar_files(info_body: &[u8], files_tbl_off: usize) -> Vec<Option<CsarFileSpec>> {
    let refs = read_ref_table(info_body, files_tbl_off);
    let max_idx = refs.iter().map(|(i, _)| *i).max().unwrap_or(0);
    let mut res = Vec::with_capacity(max_idx + 1);
    for (_, entry_off) in refs {
        // FileInfo starts with Reference `0x220C` (Internal) or `0x220D` (External), followed by size/path.
        let Some(kind) = u16_le(info_body, entry_off) else {
            res.push(None);
            continue;
        };
        let Some(rel) = i32_le(info_body, entry_off + 4) else {
            res.push(None);
            continue;
        };
        if rel < 0 {
            res.push(None);
            continue;
        }
        let Some(sub_off) = entry_off.checked_add(rel as usize) else {
            res.push(None);
            continue;
        };
        match kind {
            0x220C => {
                // InternalFileInfo: SizedReference (`u16 id`, `u16 pad`, `i32 offset rel to FILE+8`, `u32 size`).
                let Some(frel) = i32_le(info_body, sub_off + 4) else {
                    res.push(None);
                    continue;
                };
                let Some(fsz) = u32_le(info_body, sub_off + 8).map(|v| v as usize) else {
                    res.push(None);
                    continue;
                };
                if frel < 0 || fsz == 0 {
                    res.push(None);
                    continue;
                }
                res.push(Some(CsarFileSpec::Internal {
                    rel_to_file_data: frel as usize,
                    size: fsz,
                }));
            }
            0x220D => {
                let tail = info_body.get(sub_off..).unwrap_or(&[]);
                let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
                if let Ok(path) = std::str::from_utf8(&tail[..end]) {
                    res.push(Some(CsarFileSpec::External(path.trim_start_matches('/').to_owned())));
                } else {
                    res.push(None);
                }
            }
            _ => res.push(None),
        }
    }
    res
}

fn read_ref_table(base: &[u8], tbl_off: usize) -> Vec<(usize, usize)> {
    let Some(count) = u32_le(base, tbl_off).map(|v| (v as usize).min(200_000)) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count.min(4096));
    for i in 0..count {
        let r_off = tbl_off + 4 + i * 8;
        let Some(rel) = i32_le(base, r_off + 4) else {
            break;
        };
        if rel < 0 {
            continue;
        }
        let target = tbl_off + rel as usize;
        if target < base.len() {
            out.push((i, target));
        }
    }
    out
}

fn parse_strg_strings(strg: &[u8]) -> Vec<String> {
    // STRG chunk: 8-byte header ("STRG" + size), followed by Reference to String Table (usually +0x18 -> offset 0x20).
    let Some(str_tbl_rel) = i32_le(strg, 0x0C) else {
        return Vec::new();
    };
    if str_tbl_rel < 0 {
        return Vec::new();
    }
    let tbl_off = 8 + str_tbl_rel as usize;
    let Some(count) = u32_le(strg, tbl_off).map(|v| (v as usize).min(100_000)) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count.min(4096));
    for i in 0..count {
        // StringTableEntry is 12 bytes: Reference (u16, u16, i32 rel to tbl_off) + u32 str_len.
        let e_off = tbl_off + 4 + i * 12;
        let Some(srel) = i32_le(strg, e_off + 4) else {
            break;
        };
        let Some(slen) = u32_le(strg, e_off + 8).map(|v| v as usize) else {
            break;
        };
        if srel < 0 {
            out.push(String::new());
            continue;
        }
        let start = tbl_off + srel as usize;
        let raw = strg.get(start..start + slen).unwrap_or(&[]);
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        out.push(String::from_utf8_lossy(&raw[..end]).into_owned());
    }
    out
}

/// Unwraps optional LZ11 compression, `CGRP`, and `CWAR` wrappers, then decodes the `CWAV` into RIFF WAV.
pub(crate) fn decode_audio_blob_to_wav(raw: &[u8], sub_index: Option<usize>) -> Option<Vec<u8>> {
    let owned;
    let mut cur = raw;
    if cur.first() == Some(&0x11)
        && !cur.starts_with(b"CWAV")
        && !cur.starts_with(b"CWAR")
        && !cur.starts_with(b"CGRP")
    {
        if let Some(dec) = decompress_lz11(cur, MAX_LZ11_CRY_BYTES) {
            owned = dec;
            cur = &owned;
        }
    }
    if cur.starts_with(b"CGRP") {
        let inner = extract_cgrp_payload(cur, sub_index)?;
        cur = inner;
    }
    if cur.starts_with(b"CWAR") {
        let cwav = extract_cwar_cwav(cur, sub_index.unwrap_or(0))?;
        return decode_cwav_to_wav(cwav);
    }
    if cur.starts_with(b"CWAV") {
        return decode_cwav_to_wav(cur);
    }
    find_embedded_cwav(cur).and_then(decode_cwav_to_wav)
}

fn extract_cgrp_payload<'a>(cgrp: &'a [u8], sub_index: Option<usize>) -> Option<&'a [u8]> {
    if cgrp.len() < 0x20 || &cgrp[0..4] != b"CGRP" {
        return None;
    }
    let sec_count = u16_le(cgrp, 0x10).unwrap_or(0) as usize;
    for i in 0..sec_count.min(4) {
        let base = 0x14 + i * 12;
        let kind = u16_le(cgrp, base)?;
        let rel = i32_le(cgrp, base + 4)?;
        let sz = u32_le(cgrp, base + 8)? as usize;
        if kind == 0x7801 && rel >= 0 {
            let foff = rel as usize;
            let file_block = cgrp.get(foff..foff + sz)?;
            let body = file_block.get(8..)?;
            if let Some(idx) = find_submagic_offset(body, b"CWAR") {
                return Some(&body[idx..]);
            }
            if let Some(sub) = sub_index {
                let mut pos = 0usize;
                let mut seen = 0usize;
                while let Some(rel_w) = find_submagic_offset(&body[pos..], b"CWAV") {
                    let abs_w = pos + rel_w;
                    let wlen = u32_le(body, abs_w + 0x0C).unwrap_or(0) as usize;
                    if seen == sub && wlen >= 0x40 && abs_w + wlen <= body.len() {
                        return Some(&body[abs_w..abs_w + wlen]);
                    }
                    seen += 1;
                    pos = abs_w + 4;
                }
            }
            if let Some(idx) = find_submagic_offset(body, b"CWAV") {
                return Some(&body[idx..]);
            }
        }
    }
    find_embedded_cwav(cgrp)
}

fn extract_cwar_cwav(cwar: &[u8], sub_index: usize) -> Option<&[u8]> {
    if cwar.len() < 0x28 || &cwar[0..4] != b"CWAR" {
        return None;
    }
    let sec_count = u16_le(cwar, 0x10).unwrap_or(0) as usize;
    let mut info_off = None;
    let mut file_off = None;
    for i in 0..sec_count.min(4) {
        let base = 0x14 + i * 12;
        let kind = u16_le(cwar, base)?;
        let rel = i32_le(cwar, base + 4)?;
        if rel < 0 {
            continue;
        }
        match kind {
            0x6800 => info_off = Some(rel as usize),
            0x6801 => file_off = Some(rel as usize),
            _ => {}
        }
    }
    let (Some(ioff), Some(foff)) = (info_off, file_off) else {
        return find_embedded_cwav(cwar);
    };
    if cwar.get(ioff..ioff + 4) == Some(b"INFO") && cwar.get(foff..foff + 4) == Some(b"FILE") {
        let tbl_off = ioff + 8;
        let count = u32_le(cwar, tbl_off).unwrap_or(0) as usize;
        if sub_index < count {
            // SizedReference table entries are 12 bytes (`u16 id`, `u16 pad`, `i32 offset rel to FILE+8`, `u32 size`).
            let e_off = tbl_off + 4 + sub_index * 12;
            if let (Some(rel), Some(sz)) = (i32_le(cwar, e_off + 4), u32_le(cwar, e_off + 8)) {
                if rel >= 0 && sz >= 0x40 {
                    let start = foff + 8 + rel as usize;
                    let end = start + sz as usize;
                    if let Some(slice) = cwar.get(start..end) {
                        if slice.starts_with(b"CWAV") {
                            return Some(slice);
                        }
                    }
                }
            }
        }
    }
    find_embedded_cwav(cwar)
}

fn find_submagic_offset(hay: &[u8], magic: &[u8; 4]) -> Option<usize> {
    hay.windows(4).position(|w| w == magic)
}

fn find_embedded_cwav(hay: &[u8]) -> Option<&[u8]> {
    let mut pos = 0usize;
    while let Some(rel) = find_submagic_offset(&hay[pos..], b"CWAV") {
        let off = pos + rel;
        if u16_le(hay, off + 4) == Some(0xFEFF) {
            let sz = u32_le(hay, off + 0x0C).unwrap_or(0) as usize;
            if sz >= 0x40 && off + sz <= hay.len() {
                return Some(&hay[off..off + sz]);
            }
            return Some(&hay[off..]);
        }
        pos = off + 4;
    }
    None
}

/// Decodes a Nintendo 3DS `CWAV` binary into a standard 16-bit PCM RIFF `WAVE` buffer.
pub(crate) fn decode_cwav_to_wav(cwav: &[u8]) -> Option<Vec<u8>> {
    if cwav.len() < 0x40 || &cwav[0..4] != b"CWAV" || u16_le(cwav, 0x04) != Some(0xFEFF) {
        return None;
    }
    let block_count = u16_le(cwav, 0x10).unwrap_or(0) as usize;
    let mut info_off = None;
    let mut data_off = None;
    for i in 0..block_count.min(4) {
        let b = 0x14 + i * 12;
        let kind = u16_le(cwav, b)?;
        let rel = i32_le(cwav, b + 4)?;
        if rel < 0 {
            continue;
        }
        match kind {
            0x7000 => info_off = Some(rel as usize),
            0x7001 => data_off = Some(rel as usize),
            _ => {}
        }
    }
    let (Some(ioff), Some(doff)) = (info_off, data_off) else {
        return None;
    };
    if cwav.get(ioff..ioff + 4) != Some(b"INFO") || cwav.get(doff..doff + 4) != Some(b"DATA") {
        return None;
    }

    let encoding = *cwav.get(ioff + 0x08)?;
    let sample_rate = u32_le(cwav, ioff + 0x0C)?;
    if !(4000..=96_000).contains(&sample_rate) {
        return None;
    }
    let raw_sample_count = u32_le(cwav, ioff + 0x14)?;
    let sample_count = (raw_sample_count as usize).min(sample_rate as usize * 8);
    if sample_count == 0 {
        return None;
    }

    let chan_tbl_off = ioff + 0x1C;
    let chan_count = u32_le(cwav, chan_tbl_off).unwrap_or(0) as usize;
    if !(1..=2).contains(&chan_count) {
        return None;
    }

    let data_base = doff + 8;
    let mut channels_pcm: Vec<Vec<i16>> = Vec::with_capacity(chan_count);
    for ch in 0..chan_count {
        let ref_off = chan_tbl_off + 4 + ch * 8;
        let ch_rel = i32_le(cwav, ref_off + 4)?;
        if ch_rel < 0 {
            return None;
        }
        let ch_info_off = chan_tbl_off + ch_rel as usize;
        let samples_rel = i32_le(cwav, ch_info_off + 4)?;
        if samples_rel < 0 {
            return None;
        }
        let samples_off = data_base + samples_rel as usize;
        let samples_slice = cwav.get(samples_off..)?;

        let decoded = match encoding {
            0 => {
                // PCM8 signed
                samples_slice
                    .iter()
                    .take(sample_count)
                    .map(|&b| i16::from(b as i8) << 8)
                    .collect()
            }
            1 => {
                // PCM16 little-endian
                let pairs = (samples_slice.len() / 2).min(sample_count);
                let mut v = Vec::with_capacity(pairs);
                for s in 0..pairs {
                    v.push(i16_le(samples_slice, s * 2).unwrap_or(0));
                }
                v
            }
            2 => {
                // DSP-ADPCM
                let codec_rel = i32_le(cwav, ch_info_off + 12)?;
                if codec_rel < 0 {
                    return None;
                }
                let dsp_off = ch_info_off + codec_rel as usize;
                let mut coefs = [0i16; 16];
                for k in 0..16 {
                    coefs[k] = i16_le(cwav, dsp_off + k * 2)?;
                }
                let yn1 = i16_le(cwav, dsp_off + 0x22).unwrap_or(0);
                let yn2 = i16_le(cwav, dsp_off + 0x24).unwrap_or(0);
                decode_dsp_adpcm(samples_slice, sample_count, &coefs, yn1, yn2)
            }
            _ => return None,
        };
        channels_pcm.push(decoded);
    }

    let out_samples = channels_pcm.iter().map(Vec::len).min().unwrap_or(0);
    if out_samples == 0 {
        return None;
    }

    let data_bytes = out_samples * chan_count * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&(chan_count as u16).to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * chan_count as u32 * 2;
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&((chan_count * 2) as u16).to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_bytes as u32).to_le_bytes());

    for i in 0..out_samples {
        for ch_pcm in &channels_pcm {
            wav.extend_from_slice(&ch_pcm[i].to_le_bytes());
        }
    }
    Some(wav)
}

fn decode_dsp_adpcm(
    bytes: &[u8],
    sample_count: usize,
    coefs: &[i16; 16],
    mut yn1: i16,
    mut yn2: i16,
) -> Vec<i16> {
    let mut out = Vec::with_capacity(sample_count);
    let mut offset = 0usize;
    let mut scale = 1i32;
    let mut coef_idx = 0usize;

    while out.len() < sample_count && offset < bytes.len() {
        let frame_pos = offset & 7;
        if frame_pos == 0 {
            let hdr = bytes[offset];
            scale = 1i32 << (hdr & 0x0F);
            coef_idx = ((hdr >> 4) & 0x07) as usize;
            offset += 1;
            continue;
        }

        let b = bytes[offset];
        offset += 1;
        let c1 = i32::from(coefs[coef_idx * 2]);
        let c2 = i32::from(coefs[coef_idx * 2 + 1]);

        for shift in [4u8, 0u8] {
            if out.len() >= sample_count {
                break;
            }
            let raw_nib = ((b >> shift) & 0x0F) as i32;
            let nibble = if raw_nib >= 8 { raw_nib - 16 } else { raw_nib };
            let predicted = ((nibble * scale) << 11) + 1024 + c1 * i32::from(yn1) + c2 * i32::from(yn2);
            let clamped = (predicted >> 11).clamp(-32768, 32767) as i16;
            yn2 = yn1;
            yn1 = clamped;
            out.push(clamped);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_u16(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn push_i16(buf: &mut Vec<u8>, v: i16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn push_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }

    fn build_synthetic_cwav(encoding: u8, sample_rate: u32, sample_count: u32, data_payload: &[u8]) -> Vec<u8> {
        let mut cwav = Vec::new();
        // Header (0x40 bytes)
        cwav.extend_from_slice(b"CWAV");
        push_u16(&mut cwav, 0xFEFF);
        push_u16(&mut cwav, 0x0040);
        push_u32(&mut cwav, 0x0201_0000);
        push_u32(&mut cwav, 0); // patched total size
        push_u16(&mut cwav, 2); // block count
        push_u16(&mut cwav, 0);
        // Ref INFO (0x7000) at 0x40
        let info_off = 0x40u32;
        let dsp_extra = if encoding == 2 { 0x2E } else { 0 };
        let info_size = 0x28 + 0x14 + dsp_extra;
        let data_off = info_off + info_size;
        push_u16(&mut cwav, 0x7000);
        push_u16(&mut cwav, 0);
        push_u32(&mut cwav, info_off);
        push_u32(&mut cwav, info_size);
        // Ref DATA (0x7001)
        push_u16(&mut cwav, 0x7001);
        push_u16(&mut cwav, 0);
        push_u32(&mut cwav, data_off);
        push_u32(&mut cwav, 8 + data_payload.len() as u32);
        cwav.resize(info_off as usize, 0);

        // INFO block
        cwav.extend_from_slice(b"INFO");
        push_u32(&mut cwav, info_size);
        cwav.push(encoding);
        cwav.push(0);
        push_u16(&mut cwav, 0);
        push_u32(&mut cwav, sample_rate);
        push_u32(&mut cwav, 0);
        push_u32(&mut cwav, sample_count);
        push_u32(&mut cwav, 0);
        // ChannelInfo ReferenceTable (starts at info_off + 0x1C)
        push_u32(&mut cwav, 1);
        push_u16(&mut cwav, 0x7100);
        push_u16(&mut cwav, 0);
        push_u32(&mut cwav, 12); // relative to chan_tbl_off -> points to 0x28
        // ChannelInfo (0x14 bytes)
        push_u16(&mut cwav, 0x1F00);
        push_u16(&mut cwav, 0);
        push_u32(&mut cwav, 0); // offset 0 in DATA+8
        push_u16(&mut cwav, if encoding == 2 { 0x0300 } else { 0 });
        push_u16(&mut cwav, 0);
        push_u32(&mut cwav, if encoding == 2 { 0x14 } else { 0 });
        push_u32(&mut cwav, 0);
        if encoding == 2 {
            // DspAdpcmInfo (0x2E bytes): all zero coefs + identity history -> pure shifted nibble scaling
            for k in 0..16 {
                push_i16(&mut cwav, if k == 0 { 1024 } else { 0 });
            }
            cwav.resize(data_off as usize, 0);
        }

        // DATA block
        cwav.extend_from_slice(b"DATA");
        push_u32(&mut cwav, 8 + data_payload.len() as u32);
        cwav.extend_from_slice(data_payload);

        let total = cwav.len() as u32;
        cwav[0x0C..0x10].copy_from_slice(&total.to_le_bytes());
        cwav
    }

    #[test]
    fn parses_species_and_form_tags() {
        assert_eq!(parse_species_form_tag("pv001"), Some((1, 0)));
        assert_eq!(parse_species_form_tag("PV_280"), Some((280, 0)));
        assert_eq!(parse_species_form_tag("sound/wave/pm0653_00.bcwav"), Some((653, 0)));
        assert_eq!(parse_species_form_tag("GRP_PV_006_01"), Some((6, 1)));
        assert_eq!(parse_species_form_tag("cry_721_02.bcgrp"), Some((721, 2)));
        assert_eq!(parse_species_form_tag("bgm_lumiose"), None);
    }

    #[test]
    fn unwraps_cgrp_cwar_cwav_pcm16_and_dsp_adpcm() {
        // PCM16 CWAV inside CWAR inside CGRP
        let mut pcm = Vec::new();
        for s in [1000i16, -2000, 3000, -4000] {
            push_i16(&mut pcm, s);
        }
        let cwav = build_synthetic_cwav(1, 32728, 4, &pcm);

        let mut cwar = Vec::new();
        cwar.extend_from_slice(b"CWAR");
        push_u16(&mut cwar, 0xFEFF);
        push_u16(&mut cwar, 0x0040);
        push_u32(&mut cwar, 0x0100_0000);
        push_u32(&mut cwar, 0);
        push_u16(&mut cwar, 2);
        push_u16(&mut cwar, 0);
        let cwar_info = 0x40u32;
        let cwar_file = cwar_info + 0x18;
        push_u16(&mut cwar, 0x6800);
        push_u16(&mut cwar, 0);
        push_u32(&mut cwar, cwar_info);
        push_u32(&mut cwar, 0x18);
        push_u16(&mut cwar, 0x6801);
        push_u16(&mut cwar, 0);
        push_u32(&mut cwar, cwar_file);
        push_u32(&mut cwar, 8 + cwav.len() as u32);
        cwar.resize(cwar_info as usize, 0);
        cwar.extend_from_slice(b"INFO");
        push_u32(&mut cwar, 0x18);
        push_u32(&mut cwar, 1);
        push_u16(&mut cwar, 0x1F00);
        push_u16(&mut cwar, 0);
        push_u32(&mut cwar, 0);
        push_u32(&mut cwar, cwav.len() as u32);
        cwar.extend_from_slice(b"FILE");
        push_u32(&mut cwar, 8 + cwav.len() as u32);
        cwar.extend_from_slice(&cwav);

        let mut cgrp = Vec::new();
        cgrp.extend_from_slice(b"CGRP");
        push_u16(&mut cgrp, 0xFEFF);
        push_u16(&mut cgrp, 0x0040);
        push_u32(&mut cgrp, 0x0100_0000);
        push_u32(&mut cgrp, 0);
        push_u16(&mut cgrp, 1);
        push_u16(&mut cgrp, 0);
        push_u16(&mut cgrp, 0x7801);
        push_u16(&mut cgrp, 0);
        push_u32(&mut cgrp, 0x40);
        push_u32(&mut cgrp, 8 + cwar.len() as u32);
        cgrp.resize(0x40, 0);
        cgrp.extend_from_slice(b"FILE");
        push_u32(&mut cgrp, 8 + cwar.len() as u32);
        cgrp.extend_from_slice(&cwar);

        let wav = decode_audio_blob_to_wav(&cgrp, Some(0)).expect("decoded PCM16 RIFF WAV");
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[44..], &pcm);

        // DSP-ADPCM CWAV test (1 frame = 1 header byte + 7 data bytes = 14 samples)
        let dsp_frame = [0x01u8, 0x1F, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00];
        let dsp_cwav = build_synthetic_cwav(2, 22050, 4, &dsp_frame);
        let dsp_wav = decode_cwav_to_wav(&dsp_cwav).expect("decoded DSP-ADPCM WAV");
        assert_eq!(&dsp_wav[0..4], b"RIFF");
        assert_eq!(dsp_wav.len(), 44 + 4 * 2);
        // Sample 0: nibble +1 * scale 2 -> 2; Sample 1: nibble -1 * scale 2 + (1024*2)>>11 (-1) -> -1
        assert_eq!(i16_le(&dsp_wav, 44), Some(2));
        assert_eq!(i16_le(&dsp_wav, 46), Some(-1));
    }

    #[test]
    fn real_rom_xy_pv_garc_indexes_and_decodes_all_721_species_and_forms() {
        let rom_path = std::path::Path::new(
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds",
        );
        if !rom_path.is_file() {
            return;
        }
        let title = Title::load(rom_path).expect("open Pokemon X ROM");
        let entries = index_xy_pv_garc(&title);
        assert!(
            entries.len() >= 755,
            "expected >= 755 XY cries (721 base + forms/Megas), got {}",
            entries.len()
        );

        let mut charizard_base_wav = Vec::new();
        let mut charizard_mega_x_wav = Vec::new();

        for sp in 1..=MAX_SPECIES {
            let src = entries
                .get(&(sp, 0))
                .unwrap_or_else(|| panic!("missing base cry for species #{sp}"));
            let raw = src.slice().expect("cry source slice in bounds");
            let wav = decode_audio_blob_to_wav(raw, src.sub_index)
                .unwrap_or_else(|| panic!("failed to decode WAV for species #{sp}"));
            assert!(wav.len() > 44, "WAV too small for species #{sp}");
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(u16_le(&wav, 22), Some(1)); // mono
            assert_eq!(u16_le(&wav, 34), Some(16)); // 16-bit PCM
            if sp == 6 {
                charizard_base_wav = wav;
            }
        }

        let spot_checks: &[(u16, u8, &str)] = &[
            (1, 0, "Bulbasaur"),
            (25, 0, "Pikachu"),
            (650, 0, "Chespin"),
            (653, 0, "Fennekin"),
            (656, 0, "Froakie"),
            (721, 0, "Volcanion"),
            (6, 1, "Mega Charizard X"),
            (6, 2, "Mega Charizard Y"),
            (492, 1, "Shaymin Sky"),
            (670, 5, "Floette Eternal"),
            (710, 3, "Pumpkaboo Super"),
        ];
        for &(sp, form, label) in spot_checks {
            let src = entries
                .get(&(sp, form))
                .unwrap_or_else(|| panic!("missing spot-check cry for {label} ({sp}, {form})"));
            let raw = src.slice().expect("spot-check slice");
            let wav = decode_audio_blob_to_wav(raw, src.sub_index)
                .unwrap_or_else(|| panic!("decode failed for {label}"));
            let sr = u32_le(&wav, 24).unwrap();
            assert_eq!(sr, 32728, "{label} sample rate");
            let peak = wav[44..]
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
                .max()
                .unwrap_or(0);
            assert!(peak > 5000, "{label} cry audio looks silent (peak={peak})");
            if (sp, form) == (6, 1) {
                charizard_mega_x_wav = wav;
            }
        }
        assert_ne!(
            charizard_base_wav, charizard_mega_x_wav,
            "Mega Charizard X cry must differ from base Charizard"
        );
    }
}
