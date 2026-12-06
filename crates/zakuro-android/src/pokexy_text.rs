//! Nintendo 3DS Pokémon X/Y GameText (`a/0/7/2`) decryptor.
//! Algorithm verified against `kwsch/pk3DS` `TextFile.cs` and `GameText_XY`.

use crate::garc::GarcIndex;

const KEY_BASE: u16 = 0x7C89;
const KEY_ADVANCE: u16 = 0x2983;
const KEY_VARIABLE: u16 = 0x0010;
const KEY_TERMINATOR: u16 = 0x0000;
const KEY_TEXTRETURN: u16 = 0xBE00;
const KEY_TEXTCLEAR: u16 = 0xBE01;
const KEY_TEXTWAIT: u16 = 0xBE02;
const KEY_TEXTNULL: u16 = 0xBDFF;

// English GameText_XY subfile indices inside `a/0/7/2` (plus/verified from TextReference.cs)
pub const TEXT_MOVES: usize = 13;
pub const TEXT_TYPES: usize = 17;
pub const TEXT_ABILITIES: usize = 34;
pub const TEXT_NATURES: usize = 47;
pub const TEXT_LOCATIONS: usize = 72;
pub const TEXT_SPECIES: usize = 80;
pub const TEXT_ITEMS: usize = 96;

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
}
