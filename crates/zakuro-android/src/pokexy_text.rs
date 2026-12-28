//! Nintendo 3DS Pokémon X/Y GameText (`a/0/7/2`) decryptor.
//! Algorithm verified against `kwsch/pk3DS` `TextFile.cs` and `GameText_XY`.

use crate::garc::{self, GarcIndex};
use std::collections::BTreeMap;

const KEY_BASE: u16 = 0x7C89;
const KEY_ADVANCE: u16 = 0x2983;
const KEY_VARIABLE: u16 = 0x0010;
const KEY_TERMINATOR: u16 = 0x0000;
const KEY_TEXTRETURN: u16 = 0xBE00;
const KEY_TEXTCLEAR: u16 = 0xBE01;
const KEY_TEXTWAIT: u16 = 0xBE02;
const KEY_TEXTNULL: u16 = 0xBDFF;

// English GameText_XY subfile indices inside `a/0/7/2`..`a/0/7/8` (verified on Pokémon X ROM)
pub const TEXT_DEX_CATEGORIES: usize = 2;
pub const TEXT_DEX_FLAVOR_X: usize = 6;
pub const TEXT_DEX_FLAVOR_Y: usize = 7;
pub const TEXT_MOVES: usize = 13;
pub const TEXT_MOVE_DESCS: usize = 15;
pub const TEXT_TYPES: usize = 17;
pub const TEXT_ABILITIES: usize = 34;
pub const TEXT_NATURES: usize = 47;
pub const TEXT_LOCATIONS: usize = 72;
pub const TEXT_SPECIES: usize = 80;
pub const TEXT_ITEMS: usize = 96;
pub const TEXT_ITEM_DESCS: usize = 99;

fn read_u16(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_i16(data: &[u8], off: usize) -> Option<i16> {
    let b = data.get(off..off + 2)?;
    Some(i16::from_le_bytes([b[0], b[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_i32(data: &[u8], off: usize) -> Option<i32> {
    let b = data.get(off..off + 4)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn unmap_char(val: u16) -> u16 {
    match val {
        0xE07F => 0x0020, // narrow nbsp -> normal space for compact UI lists
        0xE08D => 0x2026, // …
        0xE08E => 0x2642, // ♂
        0xE08F => 0x2640, // ♀
        _ => val,
    }
}

fn decode_line(enc_bytes: &[u8], line_idx: usize) -> String {
    let mut key = KEY_BASE.wrapping_add((line_idx as u16).wrapping_mul(KEY_ADVANCE));
    let u16_count = enc_bytes.len() / 2;
    let mut plain = Vec::with_capacity(u16_count);
    for i in 0..u16_count {
        let enc = u16::from_le_bytes([enc_bytes[i * 2], enc_bytes[i * 2 + 1]]);
        plain.push(enc ^ key);
        key = key.rotate_left(3);
    }

    let mut out = String::new();
    let mut idx = 0usize;
    while idx < plain.len() {
        let val = plain[idx];
        if val == KEY_TERMINATOR {
            break;
        }
        idx += 1;
        if val == KEY_VARIABLE {
            let Some(&count) = plain.get(idx) else {
                break;
            };
            idx += 1;
            let Some(&var_type) = plain.get(idx) else {
                break;
            };
            idx += 1;
            match var_type {
                KEY_TEXTRETURN | KEY_TEXTCLEAR => out.push(' '),
                KEY_TEXTWAIT | KEY_TEXTNULL => {
                    idx = idx.saturating_add(1);
                }
                _ => {
                    let extra = (count as usize).saturating_sub(1);
                    idx = idx.saturating_add(extra);
                }
            }
            continue;
        }
        let mapped = unmap_char(val);
        if mapped == b'\n' as u16 {
            out.push(' ');
        } else if let Some(ch) = char::from_u32(mapped as u32) {
            out.push(ch);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decodes a single encrypted Gen 6 text container (`TextFile` binary) into lines.
pub fn parse_text_file(data: &[u8]) -> Result<Vec<String>, String> {
    if data.len() < 0x14 {
        return Err("text container too short".to_owned());
    }
    let text_sections = read_u16(data, 0x00).ok_or("missing section count")?;
    let line_count = read_u16(data, 0x02).ok_or("missing line count")? as usize;
    let total_len = read_u32(data, 0x04).ok_or("missing total length")? as usize;
    let initial_key = read_u32(data, 0x08).ok_or("missing initial key")?;
    let sdo = read_u32(data, 0x0C).ok_or("missing section offset")? as usize;

    if text_sections != 1 || initial_key != 0 {
        return Err("invalid Gen 6 text header".to_owned());
    }
    if sdo.saturating_add(total_len) > data.len() {
        return Err("Gen 6 text section exceeds buffer".to_owned());
    }

    let mut out = Vec::with_capacity(line_count);
    for i in 0..line_count {
        let entry_off = sdo + 4 + i * 8;
        let rel_off = read_i32(data, entry_off).ok_or("truncated line offset")?;
        let char_len = read_i16(data, entry_off + 4).ok_or("truncated line length")?;
        if rel_off < 0 || char_len < 0 {
            out.push(String::new());
            continue;
        }
        let start = sdo.saturating_add(rel_off as usize);
        let byte_len = (char_len as usize) * 2;
        if let Some(slice) = data.get(start..start.saturating_add(byte_len)) {
            out.push(decode_line(slice, i));
        } else {
            out.push(String::new());
        }
    }
    Ok(out)
}

pub fn load_xy_text_table(garc_data: &[u8], entry_index: usize) -> Result<Vec<String>, String> {
    let index = GarcIndex::parse(garc_data)?;
    let bytes = index
        .entry_slice(garc_data, entry_index)
        .ok_or_else(|| format!("missing GameText entry {entry_index}"))?;
    parse_text_file(bytes)
}

fn var_arg_total(plain: &[u16], var_idx_after_tag: usize) -> Option<usize> {
    let &count = plain.get(var_idx_after_tag)?;
    let &var_type = plain.get(var_idx_after_tag + 1)?;
    let extra = match var_type {
        KEY_TEXTRETURN | KEY_TEXTCLEAR => 0,
        KEY_TEXTWAIT | KEY_TEXTNULL => 1,
        _ => (count as usize).saturating_sub(1),
    };
    Some(2usize.saturating_add(extra).min(plain.len() - var_idx_after_tag))
}

fn match_case(pattern: &str, matched: &str) -> String {
    if matched.chars().all(|c| !c.is_alphabetic() || c.is_uppercase()) {
        pattern.to_uppercase()
    } else if matched.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut chars = pattern.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().to_string() + chars.as_str(),
            None => String::new(),
        }
    } else {
        pattern.to_lowercase()
    }
}

fn is_word_byte(b: Option<u8>) -> bool {
    matches!(b, Some(b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z'))
}

fn replace_skateboard_words(text: &str) -> (String, bool) {
    const RULES: &[(&str, &str)] = &[
        ("cycle shop", "Skate Shop"),
        ("bicycles", "Skateboards"),
        ("bicycle", "Skateboard"),
        ("bikers", "Skaters"),
        ("biker", "Skater"),
        ("cycling", "Skating"),
        ("bikes", "Boards"),
        ("bike", "Board"),
    ];
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let orig_bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len() + 16);
    let mut pos = 0usize;
    let mut changed = false;

    while pos < bytes.len() {
        let mut matched_rule: Option<(&str, &str)> = None;
        for &(needle, rep) in RULES {
            if bytes[pos..].starts_with(needle.as_bytes()) {
                let prev = if pos > 0 { Some(bytes[pos - 1]) } else { None };
                let next = bytes.get(pos + needle.len()).copied();
                if !is_word_byte(prev) && !is_word_byte(next) {
                    matched_rule = Some((needle, rep));
                    break;
                }
            }
        }
        if let Some((needle, rep)) = matched_rule {
            // Preserve ASCII-only match slicing safely.
            let orig_sub = &text[pos..pos + needle.len()];
            let cased = match_case(rep, orig_sub);
            out.push_str(&cased);
            pos += needle.len();
            changed = true;
            continue;
        }
        // Advance one UTF-8 char.
        if orig_bytes[pos] < 0x80 {
            out.push(orig_bytes[pos] as char);
            pos += 1;
        } else {
            let ch = text[pos..].chars().next().unwrap();
            out.push(ch);
            pos += ch.len_utf8();
        }
    }
    (out, changed)
}

fn patch_plain_u16_line(plain: &[u16]) -> Option<Vec<u16>> {
    let mut out: Vec<u16> = Vec::with_capacity(plain.len() + 8);
    let mut idx = 0usize;
    let mut any_changed = false;

    while idx < plain.len() {
        let v = plain[idx];
        if v == KEY_TERMINATOR {
            out.push(0);
            break;
        }
        if v == KEY_VARIABLE {
            out.push(v);
            idx += 1;
            if let Some(arg_len) = var_arg_total(plain, idx) {
                out.extend_from_slice(&plain[idx..idx + arg_len]);
                idx += arg_len;
            }
            continue;
        }
        // Collect plain text run up to KEY_TERMINATOR or KEY_VARIABLE (preserving exact chars).
        let run_start = idx;
        while idx < plain.len() && plain[idx] != KEY_TERMINATOR && plain[idx] != KEY_VARIABLE {
            idx += 1;
        }
        let run = &plain[run_start..idx];
        // Decode UTF-16 losslessly only when all units are valid non-surrogate or valid UTF-16; otherwise pass through verbatim.
        if let Ok(seg) = String::from_utf16(run) {
            let (replaced, changed) = replace_skateboard_words(&seg);
            if changed {
                any_changed = true;
                out.extend(replaced.encode_utf16());
            } else {
                out.extend_from_slice(run);
            }
        } else {
            out.extend_from_slice(run);
        }
    }

    if !any_changed {
        return None;
    }
    if out.last().copied() != Some(KEY_TERMINATOR) {
        out.push(KEY_TERMINATOR);
    }
    Some(out)
}

/// Replaces Bicycle / Bike / Cycling references with Skateboard / Board / Skating inside a
/// Gen 6 `TextFile` binary while preserving `KEY_VARIABLE (0x0010)` tags verbatim.
/// Returns `None` if no lines matched.
pub fn patch_text_file_skateboard(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 0x14 {
        return None;
    }
    let text_sections = read_u16(data, 0x00)?;
    let line_count = read_u16(data, 0x02)? as usize;
    let total_len = read_u32(data, 0x04)? as usize;
    let initial_key = read_u32(data, 0x08)?;
    let sdo = read_u32(data, 0x0C)? as usize;
    if text_sections != 1 || initial_key != 0 || sdo.saturating_add(total_len) > data.len() {
        return None;
    }
    let table_bytes = 4usize.checked_add(line_count * 8)?;
    if sdo + table_bytes > data.len() {
        return None;
    }

    let mut plain_lines: Vec<(Vec<u16>, i16)> = Vec::with_capacity(line_count);
    let mut any_changed = false;

    for i in 0..line_count {
        let entry_off = sdo + 4 + i * 8;
        let rel_off = read_i32(data, entry_off)?;
        let char_len = read_i16(data, entry_off + 4)?;
        let flags = read_i16(data, entry_off + 6)?;
        if rel_off < 0 || char_len < 0 {
            plain_lines.push((vec![0], flags));
            continue;
        }
        let start = sdo.saturating_add(rel_off as usize);
        let byte_len = (char_len as usize) * 2;
        let slice = data.get(start..start.saturating_add(byte_len))?;

        let mut key = KEY_BASE.wrapping_add((i as u16).wrapping_mul(KEY_ADVANCE));
        let mut plain = Vec::with_capacity(slice.len() / 2);
        for pair in slice.chunks_exact(2) {
            let enc = u16::from_le_bytes([pair[0], pair[1]]);
            plain.push(enc ^ key);
            key = key.rotate_left(3);
        }
        if let Some(patched) = patch_plain_u16_line(&plain) {
            any_changed = true;
            plain_lines.push((patched, flags));
        } else {
            plain_lines.push((plain, flags));
        }
    }

    if !any_changed {
        return None;
    }

    let mut encoded_lines: Vec<(Vec<u8>, i16)> = Vec::with_capacity(line_count);
    let mut total_line_bytes = 0usize;
    for (i, (units, flags)) in plain_lines.into_iter().enumerate() {
        let mut key = KEY_BASE.wrapping_add((i as u16).wrapping_mul(KEY_ADVANCE));
        let mut bytes = Vec::with_capacity(units.len() * 2 + 2);
        for u in units {
            bytes.extend_from_slice(&(u ^ key).to_le_bytes());
            key = key.rotate_left(3);
        }
        if bytes.len() % 4 == 2 {
            bytes.extend_from_slice(&(0u16 ^ key).to_le_bytes());
        }
        total_line_bytes += bytes.len();
        encoded_lines.push((bytes, flags));
    }

    let new_sdo = 0x10usize;
    let section_len = u32::try_from(table_bytes + total_line_bytes).ok()?;
    let mut out = vec![0u8; new_sdo + section_len as usize];
    out[0x00..0x02].copy_from_slice(&1u16.to_le_bytes());
    out[0x02..0x04].copy_from_slice(&(line_count as u16).to_le_bytes());
    out[0x04..0x08].copy_from_slice(&section_len.to_le_bytes());
    out[0x08..0x0C].copy_from_slice(&0u32.to_le_bytes());
    out[0x0C..0x10].copy_from_slice(&(new_sdo as u32).to_le_bytes());
    out[new_sdo..new_sdo + 4].copy_from_slice(&section_len.to_le_bytes());

    let mut cur_rel = table_bytes;
    for (i, (bytes, flags)) in encoded_lines.into_iter().enumerate() {
        let e_off = new_sdo + 4 + i * 8;
        out[e_off..e_off + 4].copy_from_slice(&(cur_rel as i32).to_le_bytes());
        out[e_off + 4..e_off + 6].copy_from_slice(&((bytes.len() / 2) as i16).to_le_bytes());
        out[e_off + 6..e_off + 8].copy_from_slice(&flags.to_le_bytes());
        out[new_sdo + cur_rel..new_sdo + cur_rel + bytes.len()].copy_from_slice(&bytes);
        cur_rel += bytes.len();
    }
    Some(out)
}

/// Patches every `TextFile` entry inside a GameText or StoryText GARC for Skateboard terminology.
/// Returns `Ok(Some((rebuilt_garc, patched_entry_count)))` when at least one entry changed.
pub fn patch_garc_skateboard_text(garc_data: &[u8]) -> Result<Option<(Vec<u8>, usize)>, String> {
    let index = GarcIndex::parse(garc_data)?;
    let mut replacements = BTreeMap::new();
    for i in 0..index.entries().len() {
        if let Some(slice) = index.entry_slice(garc_data, i) {
            if let Some(patched) = patch_text_file_skateboard(slice) {
                replacements.insert(i, patched);
            }
        }
    }
    if replacements.is_empty() {
        return Ok(None);
    }
    let count = replacements.len();
    let rebuilt = garc::rebuild_garc_with_replacements(garc_data, &replacements)?;
    Ok(Some((rebuilt, count)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn build_test_text_file(lines: &[&str]) -> Vec<u8> {
        let sdo = 0x10usize;
        let line_count = lines.len();
        let table_bytes = 4 + line_count * 8;
        let mut encoded_lines: Vec<Vec<u8>> = Vec::with_capacity(line_count);
        let mut total_line_bytes = 0usize;
        for (idx, line) in lines.iter().enumerate() {
            let mut units: Vec<u16> = line.encode_utf16().collect();
            units.push(0);
            let mut key = KEY_BASE.wrapping_add((idx as u16).wrapping_mul(KEY_ADVANCE));
            let mut bytes = Vec::with_capacity(units.len() * 2);
            for u in units {
                bytes.extend_from_slice(&(u ^ key).to_le_bytes());
                key = key.rotate_left(3);
            }
            if bytes.len() % 4 == 2 {
                bytes.extend_from_slice(&0u16.to_le_bytes());
            }
            total_line_bytes += bytes.len();
            encoded_lines.push(bytes);
        }
        let section_len = (table_bytes + total_line_bytes) as u32;
        let mut out = vec![0u8; sdo + section_len as usize];
        out[0x00..0x02].copy_from_slice(&1u16.to_le_bytes());
        out[0x02..0x04].copy_from_slice(&(line_count as u16).to_le_bytes());
        out[0x04..0x08].copy_from_slice(&section_len.to_le_bytes());
        out[0x08..0x0C].copy_from_slice(&0u32.to_le_bytes());
        out[0x0C..0x10].copy_from_slice(&(sdo as u32).to_le_bytes());
        out[sdo..sdo + 4].copy_from_slice(&section_len.to_le_bytes());

        let mut cur_rel = table_bytes;
        for (i, bytes) in encoded_lines.into_iter().enumerate() {
            let e_off = sdo + 4 + i * 8;
            out[e_off..e_off + 4].copy_from_slice(&(cur_rel as i32).to_le_bytes());
            out[e_off + 4..e_off + 6].copy_from_slice(&((bytes.len() / 2) as i16).to_le_bytes());
            out[sdo + cur_rel..sdo + cur_rel + bytes.len()].copy_from_slice(&bytes);
            cur_rel += bytes.len();
        }
        out
    }

    #[test]
    fn decrypts_encrypted_text_lines_with_symbols() {
        let raw = build_test_text_file(&["---", "Bulbasaur", "Nidoran\u{E08E}", "Wait…\u{E08D}"]);
        let lines = parse_text_file(&raw).expect("parse test TextFile");
        assert_eq!(lines[0], "---");
        assert_eq!(lines[1], "Bulbasaur");
        assert_eq!(lines[2], "Nidoran♂");
        assert_eq!(lines[3], "Wait……");
    }

    #[test]
    fn patches_bicycle_text_preserving_variables_and_word_boundaries() {
        // Line 0: contains a [VAR TRNAME] control sequence before "Bicycle", plus unrelated "liked"
        let mut units0: Vec<u16> = vec![KEY_VARIABLE, 1, 0x0100];
        units0.extend(" got on the Bicycle and liked it!".encode_utf16());
        units0.push(0);
        // Line 1: uppercase + Cycle Shop + Cycling
        let mut units1: Vec<u16> = "Visit the Cycle Shop for a BICYCLE or go Cycling!"
            .encode_utf16()
            .collect();
        units1.push(0);

        let sdo = 0x10usize;
        let encoded: Vec<Vec<u8>> = [units0, units1]
            .into_iter()
            .enumerate()
            .map(|(i, u)| {
                let mut key = KEY_BASE.wrapping_add((i as u16).wrapping_mul(KEY_ADVANCE));
                let mut b = Vec::new();
                for ch in u {
                    b.extend_from_slice(&(ch ^ key).to_le_bytes());
                    key = key.rotate_left(3);
                }
                if b.len() % 4 == 2 {
                    b.extend_from_slice(&(0u16 ^ key).to_le_bytes());
                }
                b
            })
            .collect();
        let table_bytes = 4 + encoded.len() * 8;
        let total_line_bytes: usize = encoded.iter().map(|b| b.len()).sum();
        let section_len = (table_bytes + total_line_bytes) as u32;
        let mut raw = vec![0u8; sdo + section_len as usize];
        raw[0x00..0x02].copy_from_slice(&1u16.to_le_bytes());
        raw[0x02..0x04].copy_from_slice(&(encoded.len() as u16).to_le_bytes());
        raw[0x04..0x08].copy_from_slice(&section_len.to_le_bytes());
        raw[0x0C..0x10].copy_from_slice(&(sdo as u32).to_le_bytes());
        raw[sdo..sdo + 4].copy_from_slice(&section_len.to_le_bytes());
        let mut cur_rel = table_bytes;
        for (i, b) in encoded.iter().enumerate() {
            let e_off = sdo + 4 + i * 8;
            raw[e_off..e_off + 4].copy_from_slice(&(cur_rel as i32).to_le_bytes());
            raw[e_off + 4..e_off + 6].copy_from_slice(&((b.len() / 2) as i16).to_le_bytes());
            raw[sdo + cur_rel..sdo + cur_rel + b.len()].copy_from_slice(b);
            cur_rel += b.len();
        }

        let patched = patch_text_file_skateboard(&raw).expect("should patch skateboard words");
        let parsed = parse_text_file(&patched).unwrap();
        assert_eq!(parsed[0], "got on the Skateboard and liked it!");
        assert_eq!(
            parsed[1],
            "Visit the Skate Shop for a SKATEBOARD or go Skating!"
        );

        // Verify the raw 0x0010 variable header stayed intact at start of line 0
        let rel0 = read_i32(&patched, sdo + 4).unwrap() as usize;
        let len0 = read_i16(&patched, sdo + 8).unwrap() as usize * 2;
        let slice0 = &patched[sdo + rel0..sdo + rel0 + len0];
        let mut key = KEY_BASE;
        let u0 = u16::from_le_bytes([slice0[0], slice0[1]]) ^ key;
        key = key.rotate_left(3);
        let u1 = u16::from_le_bytes([slice0[2], slice0[3]]) ^ key;
        key = key.rotate_left(3);
        let u2 = u16::from_le_bytes([slice0[4], slice0[5]]) ^ key;
        assert_eq!([u0, u1, u2], [KEY_VARIABLE, 1, 0x0100]);
    }
}
