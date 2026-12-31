//! Nintendo 3DS `BCH\0` (H3D) in-place texture recolorer & procedural 3D Skateboard mesh
//! patcher for Pokémon X/Y, plus Nintendo 3DS LZ11 (`0x11`) compression/decompression and
//! GameFreak mini-container (`PC`/`MM`/`CM`/`GR`) unpacking/repacking.
//!
//! All BCH structural offsets & PICA200 register semantics are verified directly against
//! `gdkchan/SPICA` (`H3DHeader`, `H3DRelocator`, `H3DTexture`, `H3DModel`, `H3DMesh`,
//! `H3DSubMesh`, `PICACommandReader`) and `zakuro-gpu/src/texture.rs`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use zakuro_gpu::scene3d::Scene3DTexture;
use zakuro_gpu::texture::{decode_etc1_texture, decode_texture, sample_texel, TextureFormat};

const MAGIC_BCH: &[u8; 4] = b"BCH\0";

// ---------------------------------------------------------------------------
// Nintendo 3DS LZ11 (0x11) Decompression & Compression
// ---------------------------------------------------------------------------

/// Decompresses a Nintendo 3DS LZ11 (`0x11`) stream up to `max_out` bytes.
pub fn decompress_lz11(src: &[u8], max_out: usize) -> Option<Vec<u8>> {
    if src.len() < 4 || src[0] != 0x11 {
        return None;
    }
    let out_len = (src[1] as usize) | ((src[2] as usize) << 8) | ((src[3] as usize) << 16);
    if out_len == 0 || out_len > max_out {
        return None;
    }
    let mut out = Vec::with_capacity(out_len);
    let mut pos = 4usize;

    while out.len() < out_len {
        let flags = *src.get(pos)?;
        pos += 1;
        for bit in (0..8).rev() {
            if out.len() >= out_len {
                break;
            }
            if (flags & (1 << bit)) == 0 {
                let b = *src.get(pos)?;
                pos += 1;
                out.push(b);
            } else {
                let b0 = *src.get(pos)? as usize;
                let b1 = *src.get(pos + 1)? as usize;
                pos += 2;
                let top = b0 >> 4;
                let (len, disp) = if top == 0 {
                    let b2 = *src.get(pos)? as usize;
                    pos += 1;
                    let l = ((b0 & 0x0F) << 4) + (b1 >> 4) + 0x11;
                    let d = (((b1 & 0x0F) << 8) | b2) + 1;
                    (l, d)
                } else if top == 1 {
                    let b2 = *src.get(pos)? as usize;
                    let b3 = *src.get(pos + 1)? as usize;
                    pos += 2;
                    let l = (((b0 & 0x0F) << 12) | (b1 << 4) | (b2 >> 4)) + 0x111;
                    let d = (((b2 & 0x0F) << 8) | b3) + 1;
                    (l, d)
                } else {
                    let l = top + 1;
                    let d = (((b0 & 0x0F) << 8) | b1) + 1;
                    (l, d)
                };
                if disp == 0 || disp > out.len() {
                    return None;
                }
                for _ in 0..len {
                    if out.len() >= out_len {
                        break;
                    }
                    let byte = out[out.len() - disp];
                    out.push(byte);
                }
            }
        }
    }
    Some(out)
}

/// Compresses `src` into valid Nintendo 3DS LZ11 (`0x11`) using a fast hash-table greedy matcher.
pub fn compress_lz11(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + src.len() + src.len() / 8);
    let len = src.len();
    out.push(0x11);
    out.push((len & 0xFF) as u8);
    out.push(((len >> 8) & 0xFF) as u8);
    out.push(((len >> 16) & 0xFF) as u8);

    const HASH_BITS: usize = 15;
    const HASH_SIZE: usize = 1 << HASH_BITS;
    let mut head = vec![usize::MAX; HASH_SIZE];
    let mut prev = vec![usize::MAX; len];

    let hash3 = |p: usize| -> usize {
        let a = src[p] as usize;
        let b = src[p + 1] as usize;
        let c = src[p + 2] as usize;
        ((a << 10) ^ (b << 5) ^ c) & (HASH_SIZE - 1)
    };

    let mut pos = 0usize;
    while pos < len {
        let flag_pos = out.len();
        out.push(0);
        let mut flags = 0u8;

        for bit in (0..8).rev() {
            if pos >= len {
                break;
            }
            let mut best_len = 0usize;
            let mut best_disp = 0usize;

            if pos + 3 <= len {
                let h = hash3(pos);
                let mut cur = head[h];
                let min_pos = pos.saturating_sub(0x1000);
                let max_match = (len - pos).min(0x10110);
                let mut steps = 0usize;

                while cur != usize::MAX && cur >= min_pos && steps < 24 {
                    steps += 1;
                    let disp = pos - cur;
                    if disp >= 1 && disp <= 0x1000 {
                        let mut m = 0usize;
                        while m < max_match && src[cur + m] == src[pos + m] {
                            m += 1;
                        }
                        if m >= 3 && m > best_len {
                            best_len = m;
                            best_disp = disp;
                            if m == max_match {
                                break;
                            }
                        }
                    }
                    cur = prev[cur];
                }
            }

            if best_len >= 3 {
                flags |= 1 << bit;
                let d = best_disp - 1;
                if best_len <= 0x10 {
                    let top = best_len - 1;
                    out.push(((top << 4) | ((d >> 8) & 0x0F)) as u8);
                    out.push((d & 0xFF) as u8);
                } else if best_len <= 0x110 {
                    let l = best_len - 0x11;
                    out.push(((l >> 4) & 0x0F) as u8);
                    out.push((((l & 0x0F) << 4) | ((d >> 8) & 0x0F)) as u8);
                    out.push((d & 0xFF) as u8);
                } else {
                    let l = best_len - 0x111;
                    out.push((0x10 | ((l >> 12) & 0x0F)) as u8);
                    out.push(((l >> 4) & 0xFF) as u8);
                    out.push((((l & 0x0F) << 4) | ((d >> 8) & 0x0F)) as u8);
                    out.push((d & 0xFF) as u8);
                }
                let advance = best_len;
                for off in 0..advance {
                    if pos + off + 3 <= len {
                        let h = hash3(pos + off);
                        prev[pos + off] = head[h];
                        head[h] = pos + off;
                    }
                }
                pos += advance;
            } else {
                if pos + 3 <= len {
                    let h = hash3(pos);
                    prev[pos] = head[h];
                    head[h] = pos;
                }
                out.push(src[pos]);
                pos += 1;
            }
        }
        out[flag_pos] = flags;
    }
    out
}

// ---------------------------------------------------------------------------
// GameFreak Mini-Container & BCH Range Scanner
// ---------------------------------------------------------------------------

/// Parses a GameFreak 2-ASCII-letter mini-container preserving slot indices (`None` for empty slices).
pub fn parse_gf_container_slots(buf: &[u8]) -> Option<Vec<Option<(usize, usize)>>> {
    if buf.len() < 12 {
        return None;
    }
    let m0 = buf[0];
    let m1 = buf[1];
    if !m0.is_ascii_uppercase() || !m1.is_ascii_uppercase() {
        return None;
    }
    let count = u16::from_le_bytes([buf[2], buf[3]]) as usize;
    if count == 0 || count > 256 {
        return None;
    }
    let table_end = 4usize.checked_add((count + 1) * 4)?;
    if table_end > buf.len() {
        return None;
    }
    let mut offsets = Vec::with_capacity(count + 1);
    for i in 0..=count {
        let off = read_u32_le(buf, 4 + i * 4)? as usize;
        if off > buf.len() {
            return None;
        }
        if i == 0 && off < table_end {
            return None;
        }
        if let Some(&prev) = offsets.last() {
            if off < prev {
                return None;
            }
        }
        offsets.push(off);
    }
    let mut out = Vec::with_capacity(count);
    for w in offsets.windows(2) {
        if w[1] > w[0] {
            out.push(Some((w[0], w[1])));
        } else {
            out.push(None);
        }
    }
    if out.iter().all(Option::is_none) {
        return None;
    }
    Some(out)
}

/// Parses a GameFreak 2-ASCII-letter mini-container (`[u8; 2]`, `count: u16`, `(count+1)*u32` offsets).
fn parse_gf_container_ranges(buf: &[u8]) -> Option<Vec<(usize, usize)>> {
    let slots = parse_gf_container_slots(buf)?;
    let out: Vec<(usize, usize)> = slots.into_iter().flatten().collect();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn looks_like_gf1_motion_pack(buf: &[u8]) -> bool {
    if buf.len() < 12 {
        return false;
    }
    let Some(anims_count) = read_u32_le(buf, 0).map(|v| v as usize) else {
        return false;
    };
    if anims_count == 0 || anims_count > 256 {
        return false;
    }
    let table_end = match 4usize.checked_add(anims_count * 4) {
        Some(t) if t <= buf.len() => t,
        _ => return false,
    };
    let Some(skel_off) = read_u32_le(buf, 4).map(|v| v as usize) else {
        return false;
    };
    skel_off >= table_end && skel_off < buf.len()
}

/// Unpacks section 0 from a GameFreak mini-container (`PB`, `PK`, etc.), handling optional
/// outer and/or inner Nintendo 3DS LZ11 (`0x11`) compression safely.
pub fn extract_gf_container_section0(entry: &[u8]) -> Option<Vec<u8>> {
    fn unpack(slice: &[u8], depth: usize) -> Option<Vec<u8>> {
        if depth >= 4 || slice.is_empty() {
            return None;
        }
        if let Some(children) = parse_gf_container_ranges(slice) {
            let (s, e) = children[0];
            let sec = &slice[s..e];
            if !looks_like_gf1_motion_pack(sec) && sec.first() == Some(&0x11) {
                if let Some(decomp) = decompress_lz11(sec, 6 * 1024 * 1024) {
                    return Some(decomp);
                }
            }
            return Some(sec.to_vec());
        }
        if !looks_like_gf1_motion_pack(slice) && slice.first() == Some(&0x11) {
            let decomp = decompress_lz11(slice, 6 * 1024 * 1024)?;
            return unpack(&decomp, depth + 1);
        }
        if looks_like_gf1_motion_pack(slice) {
            return Some(slice.to_vec());
        }
        None
    }
    unpack(entry, 0)
}

/// Finds all byte ranges `(start, end)` containing `BCH\0` assets inside a raw entry or
/// GameFreak mini-container (`PC`/`MM`/`CM`/`GR`, up to depth 3).
pub fn find_bch_ranges(buf: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    collect_bch_ranges(buf, 0, 0, &mut out);
    out
}

fn collect_bch_ranges(slice: &[u8], base: usize, depth: usize, out: &mut Vec<(usize, usize)>) {
    if slice.starts_with(MAGIC_BCH) {
        out.push((base, base + slice.len()));
        return;
    }
    if depth >= 3 {
        return;
    }
    if let Some(children) = parse_gf_container_ranges(slice) {
        for (s, e) in children {
            collect_bch_ranges(&slice[s..e], base + s, depth + 1, out);
        }
    }
}

// ---------------------------------------------------------------------------
// BCH Header & Non-Destructive Relocator (SPICA `H3DHeader` + `H3DRelocator`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct BchHeader {
    bc: u8,
    contents_addr: u32,
    strings_addr: u32,
    commands_addr: u32,
    raw_data_addr: u32,
    raw_ext_addr: u32,
    reloc_addr: u32,
    contents_len: u32,
    strings_len: u32,
    commands_len: u32,
    raw_data_len: u32,
    raw_ext_len: u32,
    reloc_len: u32,
}

impl BchHeader {
    fn parse(bch: &[u8]) -> Option<Self> {
        if bch.get(0..4) != Some(MAGIC_BCH) || bch.len() < 0x30 {
            return None;
        }
        let bc = bch[0x04];
        let contents_addr = read_u32_le(bch, 0x08)?;
        let strings_addr = read_u32_le(bch, 0x0C)?;
        let commands_addr = read_u32_le(bch, 0x10)?;
        let raw_data_addr = read_u32_le(bch, 0x14)?;
        let (
            raw_ext_addr,
            reloc_addr,
            contents_len,
            strings_len,
            commands_len,
            raw_data_len,
            raw_ext_len,
            reloc_len,
        ) = if bc >= 0x21 {
            if bch.len() < 0x38 {
                return None;
            }
            (
                read_u32_le(bch, 0x18)?,
                read_u32_le(bch, 0x1C)?,
                read_u32_le(bch, 0x20)?,
                read_u32_le(bch, 0x24)?,
                read_u32_le(bch, 0x28)?,
                read_u32_le(bch, 0x2C)?,
                read_u32_le(bch, 0x30)?,
                read_u32_le(bch, 0x34)?,
            )
        } else {
            (
                0,
                read_u32_le(bch, 0x18)?,
                read_u32_le(bch, 0x1C)?,
                read_u32_le(bch, 0x20)?,
                read_u32_le(bch, 0x24)?,
                read_u32_le(bch, 0x28)?,
                0,
                read_u32_le(bch, 0x2C)?,
            )
        };

        let len = bch.len() as u64;
        for &(a, l) in &[
            (contents_addr, contents_len),
            (strings_addr, strings_len),
            (commands_addr, commands_len),
            (raw_data_addr, raw_data_len),
            (raw_ext_addr, raw_ext_len),
            (reloc_addr, reloc_len),
        ] {
            if l > 0 && a as u64 + l as u64 > len {
                return None;
            }
        }

        Some(Self {
            bc,
            contents_addr,
            strings_addr,
            commands_addr,
            raw_data_addr,
            raw_ext_addr,
            reloc_addr,
            contents_len,
            strings_len,
            commands_len,
            raw_data_len,
            raw_ext_len,
            reloc_len,
        })
    }

    fn section_addr(&self, sec: u32) -> u32 {
        match sec {
            0 => self.contents_addr,                               // Contents
            1 => self.strings_addr,                                // Strings
            2 | 3 => self.commands_addr,                           // Commands / CommandsSrc
            4 | 5 | 6 | 8 => self.raw_data_addr,                   // RawData / Texture / Vertex / Index8
            7 => self.raw_data_addr | (1 << 31),                   // RawDataIndex16
            9 | 10 | 11 | 13 => self.raw_ext_addr,                 // RawExt / Texture / Vertex / Index8
            12 => self.raw_ext_addr | (1 << 31),                   // RawExtIndex16
            _ => 0,
        }
    }

    fn section_addr_for_reloc(&self, source_sec: u32, target_sec: u32) -> u32 {
        // Index16 high bit applies only when relocating into GPU command buffers (source 2 / 3),
        // not when Contents pointers (source 0) reference RawData/RawExt (Ohana3DS BCH.cs).
        if !matches!(source_sec, 2 | 3) {
            return match target_sec {
                7 => self.raw_data_addr,
                12 => {
                    if self.bc < 0x21 {
                        self.raw_data_addr
                    } else {
                        self.raw_ext_addr
                    }
                }
                _ => self.section_addr(target_sec),
            };
        }
        self.section_addr(target_sec)
    }

    fn legacy_reloc_diff(&self, target: u32) -> i32 {
        // SPICA `H3DRelocator.GetLegacyRelocDiff`:
        // RawDataVertex == 6, CommandsSrc == 3
        if self.bc > 7 && self.bc < 0x21 && target >= 6 {
            -1
        } else if self.bc < 7 && target >= 3 {
            1
        } else {
            0
        }
    }

    fn build_reloc_map(&self, bch: &[u8]) -> Option<HashMap<u32, u32>> {
        let mut map = HashMap::new();
        let start = self.reloc_addr as usize;
        let end = start + self.reloc_len as usize;
        let slice = bch.get(start..end)?;
        for entry in slice.chunks_exact(4) {
            let val = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]);
            let mut ptr_addr = val & 0x01FF_FFFF;
            let target_raw = (val >> 25) & 0x0F;
            let source_raw = val >> 29;
            if target_raw == 14 {
                // BaseAddress sentinel (= 0): never overwrite or shift existing value.
                continue;
            }
            let target = (target_raw as i32 + self.legacy_reloc_diff(target_raw)).max(0) as u32;
            if target != 1 {
                ptr_addr <<= 2;
            }
            let slot = self.section_addr(source_raw).wrapping_add(ptr_addr);
            if let Some(raw_val) = read_u32_le(bch, slot as usize) {
                let relocated = if matches!(source_raw, 2 | 3) {
                    // Match Ohana3DS BCH.cs: mask bit 31 before OR'ing Index16 flag so an
                    // already-set bit 31 never wraps to 0 via wrapping_add(1 << 31).
                    match target {
                        7 => (raw_val.wrapping_add(self.raw_data_addr) & 0x7FFF_FFFF) | 0x8000_0000,
                        8 => raw_val.wrapping_add(self.raw_data_addr) & 0x7FFF_FFFF,
                        12 => (raw_val.wrapping_add(self.raw_ext_addr) & 0x7FFF_FFFF) | 0x8000_0000,
                        13 => raw_val.wrapping_add(self.raw_ext_addr) & 0x7FFF_FFFF,
                        _ => raw_val.wrapping_add(self.section_addr_for_reloc(source_raw, target)),
                    }
                } else {
                    raw_val.wrapping_add(self.section_addr_for_reloc(source_raw, target))
                };
                map.insert(slot, relocated);
            }
        }
        Some(map)
    }

    fn ptr(&self, bch: &[u8], reloc: &HashMap<u32, u32>, slot: usize) -> Option<u32> {
        if let Some(&abs) = reloc.get(&(slot as u32)) {
            return Some(abs);
        }
        let v = read_u32_le(bch, slot)?;
        if v == 0 {
            None
        } else {
            Some(v)
        }
    }

    fn read_cstr<'a>(&self, bch: &'a [u8], reloc: &HashMap<u32, u32>, slot: usize) -> String {
        let Some(addr) = self.ptr(bch, reloc, slot) else {
            return String::new();
        };
        let off = addr as usize;
        if off < self.strings_addr as usize || off >= bch.len() {
            return String::new();
        }
        let tail = &bch[off..];
        let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len().min(96));
        String::from_utf8_lossy(&tail[..end]).into_owned()
    }
}

// ---------------------------------------------------------------------------
// PICA200 Command Stream Parser (`SPICA.PICA.PICACommandReader`)
// ---------------------------------------------------------------------------

struct PicaCmd {
    reg: u16,
    slot_byte_offset: usize,
    param: u32,
    mask: u32,
}

fn pica_write_mask(command: u32) -> u32 {
    let bits = (command >> 16) & 0xF;
    let mut mask = 0u32;
    for byte in 0..4 {
        if ((bits >> byte) & 1) != 0 {
            mask |= 0xFFu32 << (byte * 8);
        }
    }
    mask
}

fn parse_pica_commands(bch: &[u8], addr: usize, words_len: usize) -> Vec<PicaCmd> {
    let mut out = Vec::new();
    let Some(end) = addr.checked_add(words_len.saturating_mul(4)) else {
        return out;
    };
    if end > bch.len() || words_len < 2 {
        return out;
    }
    let mut i = 0usize;
    while i + 1 < words_len {
        let param_slot = addr + i * 4;
        let mut parameter = u32::from_le_bytes(bch[param_slot..param_slot + 4].try_into().unwrap());
        let cmd_slot = addr + (i + 1) * 4;
        let command = u32::from_le_bytes(bch[cmd_slot..cmd_slot + 4].try_into().unwrap());
        i += 2;

        let mut id = (command & 0xFFFF) as u16;
        let extra = ((command >> 20) & 0x7FF) as usize;
        let consecutive = (command >> 31) != 0;
        let mask = pica_write_mask(command);

        if id == 0x023D {
            // GPUREG_CMDBUF_JUMP1 / PICACommand.blockEnd (Ohana3DS PICACommandReader.cs)
            break;
        }

        if consecutive {
            let mut slot = param_slot;
            for step in 0..=extra {
                if mask != 0 {
                    out.push(PicaCmd {
                        reg: id,
                        slot_byte_offset: slot,
                        param: parameter,
                        mask,
                    });
                }
                id = id.wrapping_add(1);
                if step < extra {
                    if i >= words_len {
                        break;
                    }
                    slot = addr + i * 4;
                    parameter = u32::from_le_bytes(bch[slot..slot + 4].try_into().unwrap());
                    i += 1;
                }
            }
        } else {
            if mask != 0 {
                out.push(PicaCmd {
                    reg: id,
                    slot_byte_offset: param_slot,
                    param: parameter,
                    mask,
                });
            }
            for _ in 0..extra {
                if i >= words_len {
                    break;
                }
                let slot = addr + i * 4;
                let p = u32::from_le_bytes(bch[slot..slot + 4].try_into().unwrap());
                if mask != 0 {
                    out.push(PicaCmd {
                        reg: id,
                        slot_byte_offset: slot,
                        param: p,
                        mask,
                    });
                }
                i += 1;
            }
        }
        if (i & 1) != 0 {
            i += 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// BCH Texture Parsing & In-Place Recoloring
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct BchTextureInfo {
    pub name: String,
    pub format: u8,
    pub mipmaps: u8,
    pub width: u32,
    pub height: u32,
    pub raw_offset: usize,
}

fn parse_textures(bch: &[u8], hdr: &BchHeader, reloc: &HashMap<u32, u32>) -> Vec<BchTextureInfo> {
    let mut out = Vec::new();
    // H3D root struct at ContentsAddress: Models(+0x00), Materials(+0x0C), Shaders(+0x18), Textures(+0x24)
    let dict_base = hdr.contents_addr as usize + 0x24;
    let Some(values_ptr) = hdr.ptr(bch, reloc, dict_base) else {
        return out;
    };
    let Some(count) = read_u32_le(bch, dict_base + 4) else {
        return out;
    };
    let count = (count as usize).min(256);
    for idx in 0..count {
        let Some(tex_ptr) = hdr.ptr(bch, reloc, values_ptr as usize + idx * 4) else {
            continue;
        };
        let t = tex_ptr as usize;
        if t + 0x20 > bch.len() {
            continue;
        }
        let Some(cmd_ptr) = hdr.ptr(bch, reloc, t) else {
            continue;
        };
        let Some(cmd_len) = read_u32_le(bch, t + 4) else {
            continue;
        };
        let hdr_format = bch[t + 0x18];
        let mipmaps = bch[t + 0x19];
        let name = hdr.read_cstr(bch, reloc, t + 0x1C);

        let mut width = 0u32;
        let mut height = 0u32;
        let mut raw_offset = 0usize;
        let mut reg_format: Option<u8> = None;
        for cmd in parse_pica_commands(bch, cmd_ptr as usize, cmd_len as usize) {
            match cmd.reg {
                0x0082 => {
                    height = cmd.param & 0xFFFF;
                    width = (cmd.param >> 16) & 0xFFFF;
                }
                0x0085 => {
                    raw_offset = hdr
                        .ptr(bch, reloc, cmd.slot_byte_offset)
                        .unwrap_or(cmd.param) as usize;
                }
                0x008E => {
                    reg_format = Some((cmd.param & 0xFF) as u8);
                }
                _ => {}
            }
        }
        let format = reg_format.unwrap_or(hdr_format);
        if (1..=4096).contains(&width)
            && (1..=4096).contains(&height)
            && raw_offset > 0
            && raw_offset < bch.len()
        {
            out.push(BchTextureInfo {
                name,
                format,
                mipmaps,
                width,
                height,
                raw_offset,
            });
        }
    }
    out
}

fn format_byte_len(width: u32, height: u32, format: u8) -> Option<usize> {
    let pixels = (width as usize).checked_mul(height as usize)?;
    match format {
        0 => pixels.checked_mul(4),       // RGBA8
        1 => pixels.checked_mul(3),       // RGB8
        2 | 3 | 4 | 5 | 6 => pixels.checked_mul(2), // RGBA5551, RGB565, RGBA4, LA8, HILO8
        7 | 8 | 9 => Some(pixels),        // L8, A8, LA4
        10 | 11 | 12 => Some(pixels / 2), // L4, A4, ETC1
        13 => Some(pixels),               // ETC1A4
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteKind {
    /// Forest green slouchy knit beanie (Pokémon Grayscale reference: `#206A41` mid, `#083920` dark).
    Beanie,
    /// Dark charcoal/navy-black hoodie (`#20242E`), keeping bright white drawstrings (`>= 185`).
    Hoodie,
}

pub(crate) fn is_mask_or_helper_texture(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    let stem = l.trim_end_matches(|c: char| c.is_ascii_digit());
    l.ends_with("_m")
        || l.ends_with("_h")
        || l.ends_with("_n")
        || l.ends_with("_s")
        || stem.ends_with("nor")
        || stem.ends_with("nrm")
        || stem.ends_with("inc")
        || stem.ends_with("occ")
        || stem.ends_with("amb")
        || stem.ends_with("msk")
        || stem.ends_with("spc")
        || stem.ends_with("lut")
        || stem.ends_with("rim")
        || stem.ends_with("env")
        || l.contains("bodynor")
        || l.contains("eyenor")
        || l.contains("mouthnor")
        || l.contains("bodyinc")
        || l.contains("eyeinc")
        || l.contains("mouthinc")
        || l.contains("_nor")
        || l.contains("_inc")
        || l.contains("_occ")
        || l.contains("_mask")
        || l.contains("hlight")
        || l.contains("hight")
        || l.contains("_norm")
        || l.contains("shadow")
        || l.contains("_rim")
        || l.contains("_env")
        || l.contains("dummy")
        || l.contains("proj")
}

fn remap_rgb(rgb: [u8; 3], palette: PaletteKind) -> [u8; 3] {
    let [r, g, b] = rgb;
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let chroma = max_c - min_c;
    let lum = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0;

    match palette {
        PaletteKind::Beanie => {
            // Preserve crisp neutral black outlines only at extreme dark edge, lift black/white knit
            // ribs into rich Forest Green shading matching Grayscale's beanie (#206A41 / #083920).
            let t = lum.powf(0.75).clamp(0.0, 1.0);
            let out_r = (8.0 + t * 44.0).round().clamp(0.0, 255.0) as u8;
            let out_g = (52.0 + t * 92.0).round().clamp(0.0, 255.0) as u8;
            let out_b = (28.0 + t * 62.0).round().clamp(0.0, 255.0) as u8;
            [out_r, out_g, out_b]
        }
        PaletteKind::Hoodie => {
            // Keep bright white drawstrings & collar cuffs untouched.
            if min_c >= 180 && chroma <= 48 {
                return rgb;
            }
            // Shift olive/aqua/yellow/brown fabric into deep charcoal/navy-black (#20242E).
            let t = lum.clamp(0.0, 1.0);
            let out_r = (18.0 + t * 44.0).round().clamp(0.0, 255.0) as u8;
            let out_g = (22.0 + t * 48.0).round().clamp(0.0, 255.0) as u8;
            let out_b = (32.0 + t * 64.0).round().clamp(0.0, 255.0) as u8;
            [out_r, out_g, out_b]
        }
    }
}

#[inline]
fn expand4(v: u8) -> u8 {
    (v << 4) | v
}

#[inline]
fn expand5(v: u8) -> u8 {
    (v << 3) | (v >> 2)
}

#[inline]
fn expand6(v: u8) -> u8 {
    (v << 2) | (v >> 4)
}

#[inline]
fn sign_extend_3(v: u32) -> i32 {
    if (v & 4) != 0 {
        (v as i32) - 8
    } else {
        v as i32
    }
}

fn recolor_etc1_color_word(color: &mut [u8], palette: PaletteKind) {
    let word = u64::from_le_bytes(color[..8].try_into().unwrap());
    let low = (word & 0xFFFF_FFFF) as u32;
    let high = (word >> 32) as u32;

    let flip = high & 1;
    let table0 = (high >> 5) & 0x7;
    let table1 = (high >> 2) & 0x7;

    let (b0, b1) = if (high & 2) != 0 {
        let r0 = ((high >> 27) & 0x1F) as i32;
        let g0 = ((high >> 19) & 0x1F) as i32;
        let b0c = ((high >> 11) & 0x1F) as i32;
        let dr = sign_extend_3((high >> 24) & 0x7);
        let dg = sign_extend_3((high >> 16) & 0x7);
        let db = sign_extend_3((high >> 8) & 0x7);
        (
            [expand5(r0 as u8), expand5(g0 as u8), expand5(b0c as u8)],
            [
                expand5((r0 + dr).clamp(0, 31) as u8),
                expand5((g0 + dg).clamp(0, 31) as u8),
                expand5((b0c + db).clamp(0, 31) as u8),
            ],
        )
    } else {
        (
            [
                expand4(((high >> 28) & 0xF) as u8),
                expand4(((high >> 20) & 0xF) as u8),
                expand4(((high >> 12) & 0xF) as u8),
            ],
            [
                expand4(((high >> 24) & 0xF) as u8),
                expand4(((high >> 16) & 0xF) as u8),
                expand4(((high >> 8) & 0xF) as u8),
            ],
        )
    };

    let n0 = remap_rgb(b0, palette);
    let n1 = remap_rgb(b1, palette);

    // Re-encode in 4-bit individual mode (diff = 0) so each 2x4 or 4x2 subblock is independent
    // while keeping original flip, modifier tables, and per-pixel luminance bits verbatim.
    let new_high: u32 = ((n0[0] as u32 >> 4) << 28)
        | ((n1[0] as u32 >> 4) << 24)
        | ((n0[1] as u32 >> 4) << 20)
        | ((n1[1] as u32 >> 4) << 16)
        | ((n0[2] as u32 >> 4) << 12)
        | ((n1[2] as u32 >> 4) << 8)
        | (table0 << 5)
        | (table1 << 2)
        | flip;

    let new_word = ((new_high as u64) << 32) | (low as u64);
    color[..8].copy_from_slice(&new_word.to_le_bytes());
}

fn recolor_level_in_place(slice: &mut [u8], format: u8, palette: PaletteKind) -> bool {
    match format {
        0 => {
            // RGBA8: [A, B, G, R]
            for px in slice.chunks_exact_mut(4) {
                if px[0] > 8 {
                    let [r, g, b] = remap_rgb([px[3], px[2], px[1]], palette);
                    px[3] = r;
                    px[2] = g;
                    px[1] = b;
                }
            }
            true
        }
        1 => {
            // RGB8: [B, G, R]
            for px in slice.chunks_exact_mut(3) {
                let [r, g, b] = remap_rgb([px[2], px[1], px[0]], palette);
                px[2] = r;
                px[1] = g;
                px[0] = b;
            }
            true
        }
        2 => {
            // RGBA5551
            for px in slice.chunks_exact_mut(2) {
                let v = u16::from_le_bytes([px[0], px[1]]);
                if (v & 1) == 0 {
                    continue;
                }
                let rgb = [
                    expand5(((v >> 11) & 0x1F) as u8),
                    expand5(((v >> 6) & 0x1F) as u8),
                    expand5(((v >> 1) & 0x1F) as u8),
                ];
                let [r, g, b] = remap_rgb(rgb, palette);
                let out = ((r as u16 >> 3) << 11) | ((g as u16 >> 3) << 6) | ((b as u16 >> 3) << 1) | 1;
                px.copy_from_slice(&out.to_le_bytes());
            }
            true
        }
        3 => {
            // RGB565
            for px in slice.chunks_exact_mut(2) {
                let v = u16::from_le_bytes([px[0], px[1]]);
                let rgb = [
                    expand5(((v >> 11) & 0x1F) as u8),
                    expand6(((v >> 5) & 0x3F) as u8),
                    expand5((v & 0x1F) as u8),
                ];
                let [r, g, b] = remap_rgb(rgb, palette);
                let out = ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3);
                px.copy_from_slice(&out.to_le_bytes());
            }
            true
        }
        4 => {
            // RGBA4
            for px in slice.chunks_exact_mut(2) {
                let v = u16::from_le_bytes([px[0], px[1]]);
                let a4 = v & 0xF;
                if a4 == 0 {
                    continue;
                }
                let rgb = [
                    expand4(((v >> 12) & 0xF) as u8),
                    expand4(((v >> 8) & 0xF) as u8),
                    expand4(((v >> 4) & 0xF) as u8),
                ];
                let [r, g, b] = remap_rgb(rgb, palette);
                let out = ((r as u16 >> 4) << 12) | ((g as u16 >> 4) << 8) | ((b as u16 >> 4) << 4) | a4;
                px.copy_from_slice(&out.to_le_bytes());
            }
            true
        }
        12 => {
            for blk in slice.chunks_exact_mut(8) {
                recolor_etc1_color_word(blk, palette);
            }
            true
        }
        13 => {
            for blk in slice.chunks_exact_mut(16) {
                recolor_etc1_color_word(&mut blk[8..16], palette);
            }
            true
        }
        _ => false,
    }
}

pub fn recolor_texture_in_place(bch: &mut [u8], tex: &BchTextureInfo, palette: PaletteKind) -> bool {
    let mut w = tex.width;
    let mut h = tex.height;
    let mut off = tex.raw_offset;
    let levels = tex.mipmaps.max(1);
    let mut changed = false;

    for _ in 0..levels {
        if w < 8 && matches!(tex.format, 12 | 13) {
            break;
        }
        let Some(len) = format_byte_len(w, h, tex.format) else {
            break;
        };
        if off + len > bch.len() {
            break;
        }
        if recolor_level_in_place(&mut bch[off..off + len], tex.format, palette) {
            changed = true;
        }
        off += len;
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    changed
}

/// Scans a `BCH\0` buffer for Grayscale Custom Boy clothing diffuse textures (`hatknit` beanie and
/// `topssweat`/`hoodie` pullover) and recolors them in place. Returns names of patched textures.
pub fn patch_bch_custom_boy_textures(bch: &mut [u8]) -> Vec<String> {
    let Some(hdr) = BchHeader::parse(bch) else {
        return Vec::new();
    };
    let Some(reloc) = hdr.build_reloc_map(bch) else {
        return Vec::new();
    };
    let textures = parse_textures(bch, &hdr, &reloc);
    let mut patched = Vec::new();

    for tex in textures {
        if is_mask_or_helper_texture(&tex.name) {
            continue;
        }
        let lower = tex.name.to_ascii_lowercase();
        let palette = if lower.contains("hatknit") || lower.contains("hat_knit") || lower.contains("knitcap") {
            Some(PaletteKind::Beanie)
        } else if lower.contains("topssweat")
            || lower.contains("tops_sweat")
            || lower.contains("parka")
            || lower.contains("hoodie")
        {
            Some(PaletteKind::Hoodie)
        } else {
            None
        };
        if let Some(pal) = palette {
            if recolor_texture_in_place(bch, &tex, pal) {
                patched.push(tex.name);
            }
        }
    }
    patched
}

/// Independent board-deck and urethane-wheel colorway indices (`0..=9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SkateboardStyle {
    pub board_color: u8,
    pub wheel_color: u8,
}

impl SkateboardStyle {
    /// Returns `(primary, shadow, highlight)` RGB for the chosen board colorway (`0..=9`).
    pub fn board_rgb(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self.board_color.min(9) {
            0 => ([0xD6, 0x33, 0x3B], [0x8E, 0x1B, 0x24], [0xFF, 0x6B, 0x73]), // Crimson Red
            1 => ([0x25, 0x63, 0xEB], [0x16, 0x3A, 0x96], [0x60, 0xA5, 0xFA]), // Cobalt Blue
            2 => ([0x1E, 0x82, 0x4C], [0x0F, 0x4C, 0x2A], [0x4A, 0xDE, 0x80]), // Forest Green
            3 => ([0xEA, 0xB3, 0x08], [0x9A, 0x6E, 0x04], [0xFD, 0xE0, 0x47]), // Golden Yellow
            4 => ([0x7C, 0x3A, 0xED], [0x4C, 0x1D, 0x95], [0xC0, 0x84, 0xFC]), // Royal Purple
            5 => ([0xEA, 0x58, 0x0C], [0x9A, 0x34, 0x12], [0xFB, 0x92, 0x3C]), // Blaze Orange
            6 => ([0xEC, 0x48, 0x99], [0x9D, 0x17, 0x4D], [0xF9, 0xA8, 0xD4]), // Sakura Pink
            7 => ([0x06, 0xB6, 0xD4], [0x0E, 0x74, 0x90], [0x67, 0xE8, 0xF9]), // Ice Cyan
            8 => ([0xC8, 0x92, 0x4A], [0x7D, 0x53, 0x22], [0xE8, 0xBF, 0x7C]), // Natural Maple
            _ => ([0x26, 0x29, 0x32], [0x12, 0x14, 0x1A], [0x4E, 0x54, 0x66]), // Stealth Black
        }
    }

    /// Returns `(primary, tread_shade, highlight)` RGB for the chosen wheel colorway (`0..=9`).
    pub fn wheel_rgb(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self.wheel_color.min(9) {
            0 => ([0xF2, 0xEF, 0xE4], [0xC4, 0xBE, 0xAC], [0xFF, 0xFF, 0xF8]), // Classic Cream
            1 => ([0xE0, 0x3B, 0x44], [0x9B, 0x1C, 0x24], [0xFF, 0x7A, 0x82]), // Crimson Red
            2 => ([0x2D, 0x72, 0xF6], [0x18, 0x42, 0xA3], [0x75, 0xAF, 0xFF]), // Electric Blue
            3 => ([0x22, 0xC5, 0x5E], [0x15, 0x80, 0x3D], [0x86, 0xEF, 0xAC]), // Neon Green
            4 => ([0xFA, 0xCC, 0x15], [0xB4, 0x84, 0x06], [0xFE, 0xF0, 0x8A]), // Solar Yellow
            5 => ([0x93, 0x33, 0xEA], [0x58, 0x1C, 0x87], [0xD8, 0xB4, 0xFE]), // Violet Purple
            6 => ([0xF9, 0x73, 0x16], [0xB4, 0x43, 0x09], [0xFD, 0xBA, 0x74]), // Tangerine Orange
            7 => ([0xF4, 0x3F, 0x8E], [0xA6, 0x1B, 0x5B], [0xFD, 0xA4, 0xCA]), // Hot Pink
            8 => ([0x22, 0xD3, 0xEE], [0x0E, 0x84, 0x9C], [0xA5, 0xF3, 0xFC]), // Aqua Cyan
            _ => ([0x2C, 0x30, 0x3A], [0x16, 0x18, 0x1F], [0x59, 0x60, 0x70]), // Midnight Black
        }
    }
}

const ETC1_MODIFIERS: [[i32; 4]; 8] = [
    [2, 8, -2, -8],
    [5, 17, -5, -17],
    [9, 29, -9, -29],
    [13, 42, -13, -42],
    [18, 60, -18, -60],
    [24, 80, -24, -80],
    [33, 106, -33, -106],
    [47, 183, -47, -183],
];

/// Encodes a 4×4 RGB block (`pixels[y * 4 + x]`) into a PICA200 little-endian 64-bit ETC1 word.
fn encode_etc1_block_4x4(pixels: &[[u8; 3]; 16]) -> u64 {
    let first = pixels[0];
    if pixels.iter().all(|&p| p == first) {
        let high: u32 = ((first[0] as u32 >> 3) << 27)
            | ((first[1] as u32 >> 3) << 19)
            | ((first[2] as u32 >> 3) << 11)
            | 0x02;
        return ((high as u64) << 32) | 0xFFFF_0000u64;
    }

    let expand4 = |v: u8| -> i32 { ((v << 4) | v) as i32 };
    let expand5 = |v: u8| -> i32 { ((v << 3) | (v >> 2)) as i32 };
    let avg_rgb = |idxs: &[usize]| -> [f32; 3] {
        let mut s = [0.0f32; 3];
        for &idx in idxs {
            s[0] += pixels[idx][0] as f32;
            s[1] += pixels[idx][1] as f32;
            s[2] += pixels[idx][2] as f32;
        }
        let inv = 1.0 / idxs.len() as f32;
        [s[0] * inv, s[1] * inv, s[2] * inv]
    };
    let fit_half = |idxs: &[usize], base: [i32; 3]| -> (usize, [usize; 8], u64) {
        let mut best_err = u64::MAX;
        let mut best_tbl = 0usize;
        let mut best_mods = [0usize; 8];
        for tbl in 0..8usize {
            let mut tbl_err = 0u64;
            let mut mods = [0usize; 8];
            for (slot, &pidx) in idxs.iter().enumerate() {
                let target = pixels[pidx];
                let mut pe_best = u64::MAX;
                let mut pm_best = 0usize;
                for m in 0..4usize {
                    let d = ETC1_MODIFIERS[tbl][m];
                    let r = (base[0] + d).clamp(0, 255) - target[0] as i32;
                    let g = (base[1] + d).clamp(0, 255) - target[1] as i32;
                    let b = (base[2] + d).clamp(0, 255) - target[2] as i32;
                    let e = (r * r + g * g + b * b) as u64;
                    if e < pe_best {
                        pe_best = e;
                        pm_best = m;
                    }
                }
                tbl_err += pe_best;
                mods[slot] = pm_best;
                if tbl_err >= best_err {
                    break;
                }
            }
            if tbl_err < best_err {
                best_err = tbl_err;
                best_tbl = tbl;
                best_mods = mods;
            }
        }
        (best_tbl, best_mods, best_err)
    };
    let pack_low = |h0: &[usize; 8], m0: &[usize; 8], h1: &[usize; 8], m1: &[usize; 8]| -> u32 {
        let mut low = 0u32;
        for (slot, &pidx) in h0.iter().enumerate() {
            let (px, py) = (pidx % 4, pidx / 4);
            let bit = px * 4 + py;
            low |= ((m0[slot] as u32) & 1) << bit;
            low |= (((m0[slot] as u32) >> 1) & 1) << (bit + 16);
        }
        for (slot, &pidx) in h1.iter().enumerate() {
            let (px, py) = (pidx % 4, pidx / 4);
            let bit = px * 4 + py;
            low |= ((m1[slot] as u32) & 1) << bit;
            low |= (((m1[slot] as u32) >> 1) & 1) << (bit + 16);
        }
        low
    };

    let mut best_total_err = u64::MAX;
    let mut best_word = 0u64;

    for flip in [false, true] {
        let mut h0 = [0usize; 8];
        let mut h1 = [0usize; 8];
        let (mut n0, mut n1) = (0usize, 0usize);
        for y in 0..4usize {
            for x in 0..4usize {
                let first_half = if flip { y < 2 } else { x < 2 };
                let pidx = y * 4 + x;
                if first_half {
                    h0[n0] = pidx;
                    n0 += 1;
                } else {
                    h1[n1] = pidx;
                    n1 += 1;
                }
            }
        }
        let a0 = avg_rgb(&h0);
        let a1 = avg_rgb(&h1);

        // Mode 0: individual 4-bit colors
        {
            let q0 = [
                (a0[0] / 17.0).round().clamp(0.0, 15.0) as u8,
                (a0[1] / 17.0).round().clamp(0.0, 15.0) as u8,
                (a0[2] / 17.0).round().clamp(0.0, 15.0) as u8,
            ];
            let q1 = [
                (a1[0] / 17.0).round().clamp(0.0, 15.0) as u8,
                (a1[1] / 17.0).round().clamp(0.0, 15.0) as u8,
                (a1[2] / 17.0).round().clamp(0.0, 15.0) as u8,
            ];
            let (t0, m0, e0) = fit_half(&h0, [expand4(q0[0]), expand4(q0[1]), expand4(q0[2])]);
            let (t1, m1, e1) = fit_half(&h1, [expand4(q1[0]), expand4(q1[1]), expand4(q1[2])]);
            let err = e0 + e1;
            if err < best_total_err {
                best_total_err = err;
                let high: u32 = ((q0[0] as u32) << 28)
                    | ((q1[0] as u32) << 24)
                    | ((q0[1] as u32) << 20)
                    | ((q1[1] as u32) << 16)
                    | ((q0[2] as u32) << 12)
                    | ((q1[2] as u32) << 8)
                    | ((t0 as u32) << 5)
                    | ((t1 as u32) << 2)
                    | (flip as u32);
                best_word = ((high as u64) << 32) | (pack_low(&h0, &m0, &h1, &m1) as u64);
            }
        }

        // Mode 1: differential 5-bit + 3-bit signed delta
        {
            let q0 = [
                (a0[0] * 31.0 / 255.0).round().clamp(0.0, 31.0) as i32,
                (a0[1] * 31.0 / 255.0).round().clamp(0.0, 31.0) as i32,
                (a0[2] * 31.0 / 255.0).round().clamp(0.0, 31.0) as i32,
            ];
            let q1_raw = [
                (a1[0] * 31.0 / 255.0).round().clamp(0.0, 31.0) as i32,
                (a1[1] * 31.0 / 255.0).round().clamp(0.0, 31.0) as i32,
                (a1[2] * 31.0 / 255.0).round().clamp(0.0, 31.0) as i32,
            ];
            let d = [q1_raw[0] - q0[0], q1_raw[1] - q0[1], q1_raw[2] - q0[2]];
            if d.iter().all(|&v| (-4..=3).contains(&v)) {
                let (t0, m0, e0) =
                    fit_half(&h0, [expand5(q0[0] as u8), expand5(q0[1] as u8), expand5(q0[2] as u8)]);
                let (t1, m1, e1) = fit_half(
                    &h1,
                    [expand5(q1_raw[0] as u8), expand5(q1_raw[1] as u8), expand5(q1_raw[2] as u8)],
                );
                let err = e0 + e1;
                if err < best_total_err {
                    best_total_err = err;
                    let high: u32 = ((q0[0] as u32) << 27)
                        | (((d[0] as u32) & 0x7) << 24)
                        | ((q0[1] as u32) << 19)
                        | (((d[1] as u32) & 0x7) << 16)
                        | ((q0[2] as u32) << 11)
                        | (((d[2] as u32) & 0x7) << 8)
                        | ((t0 as u32) << 5)
                        | ((t1 as u32) << 2)
                        | 0x02
                        | (flip as u32);
                    best_word = ((high as u64) << 32) | (pack_low(&h0, &m0, &h1, &m1) as u64);
                }
            }
        }
    }

    best_word
}

/// Paints a high-detail 4-quadrant custom-colored Skateboard material atlas directly into a BCH
/// texture using exact PICA200 Morton tiling + true 4×4 ETC1 compression:
/// - Top-Left (`u ∈ [0, 0.5], v ∈ [0.5, 1.0]`): Grip Tape w/ Board-Color rim, nose stripe & 8 silver bolts
/// - Top-Right (`u ∈ [0.5, 1.0], v ∈ [0.5, 1.0]`): 7-ply laminated wood rail (`v > 0.75`) + Board-Color underside (`v <= 0.75`)
/// - Bottom-Left (`u ∈ [0, 0.5], v ∈ [0, 0.5]`): Chrome truck hanger (`v > 0.26`), Board-Color bushing (`0.16..0.26`), dark baseplate
/// - Bottom-Right (`u ∈ [0.5, 1.0], v ∈ [0, 0.5]`): Custom Wheel-Color urethane tire, bearing ring, & chrome axle nut
pub fn paint_skateboard_atlas_in_place(
    bch: &mut [u8],
    tex: &BchTextureInfo,
    style: SkateboardStyle,
) -> bool {
    let (board_pri, board_shd, board_hi) = style.board_rgb();
    let (wheel_pri, wheel_shd, wheel_hi) = style.wheel_rgb();

    const GRIP: [u8; 3] = [0x22, 0x24, 0x2A];
    const GRIP_HI: [u8; 3] = [0x33, 0x36, 0x40];
    const BOLT: [u8; 3] = [0xDC, 0xE2, 0xEA];
    const MAPLE_LIGHT: [u8; 3] = [0xD4, 0xA8, 0x6A];
    const MAPLE_DARK: [u8; 3] = [0x6E, 0x4B, 0x24];
    const SILVER: [u8; 3] = [0xC2, 0xCA, 0xD6];
    const SILVER_HI: [u8; 3] = [0xE6, 0xEC, 0xF4];
    const SILVER_SHD: [u8; 3] = [0x78, 0x82, 0x90];
    const BASEPLATE: [u8; 3] = [0x34, 0x3A, 0x46];
    const BEARING: [u8; 3] = [0x26, 0x2A, 0x32];

    let quadrant_rgb = |x: u32, y: u32, w: u32, h: u32| -> [u8; 3] {
        let hw = (w / 2).max(1);
        let hh = (h / 2).max(1);
        match (x >= hw, y >= hh) {
            (false, false) => {
                // Top-Left (`y = 0` is nose `v = 1.0`, `y = hh-1` is tail `v = 0.5`)
                let lx = (x as f32 + 0.5) / hw as f32;
                let ly = (y as f32 + 0.5) / hh as f32;
                if lx < 0.08 || lx > 0.92 || ly < 0.07 || ly > 0.93 {
                    board_shd
                } else if lx < 0.14 || lx > 0.86 || ly < 0.12 || ly > 0.88 {
                    board_pri
                } else if lx < 0.165 || lx > 0.835 || ly < 0.145 || ly > 0.855 {
                    board_hi
                } else if (0.18..=0.25).contains(&ly) {
                    board_pri
                } else if (0.24..=0.27).contains(&ly) || (0.81..=0.84).contains(&ly) {
                    board_hi
                } else {
                    let near_x = (lx - 0.36).abs() < 0.038 || (lx - 0.64).abs() < 0.038;
                    let near_y = (ly - 0.30).abs() < 0.028
                        || (ly - 0.36).abs() < 0.028
                        || (ly - 0.66).abs() < 0.028
                        || (ly - 0.72).abs() < 0.028;
                    if near_x && near_y {
                        BOLT
                    } else if ((x.wrapping_mul(7) ^ y.wrapping_mul(13)) & 3) == 0 {
                        GRIP_HI
                    } else {
                        GRIP
                    }
                }
            }
            (true, false) => {
                let lx = ((x - hw) as f32 + 0.5) / (w - hw).max(1) as f32;
                let ly = (y as f32 + 0.5) / hh as f32;
                if ly < 0.50 {
                    // Upper half (`v ∈ [0.75, 1.0]`): 7-ply laminated wood + colored plies
                    let band = ((ly / 0.50) * 7.0).floor() as i32;
                    match band {
                        0 | 6 => board_pri,
                        1 | 5 => MAPLE_LIGHT,
                        2 | 4 => MAPLE_DARK,
                        _ => board_hi,
                    }
                } else {
                    // Lower half (`v ∈ [0.50, 0.75]`): Board-color underside + diagonal stripe
                    let uy = (ly - 0.50) / 0.50;
                    if lx < 0.06 || lx > 0.94 || uy < 0.06 || uy > 0.94 {
                        board_shd
                    } else if (lx + uy - 1.0).abs() < 0.14 {
                        board_hi
                    } else if (lx - 0.5).abs() < 0.14 && (uy - 0.5).abs() < 0.14 {
                        BOLT
                    } else {
                        board_pri
                    }
                }
            }
            (false, true) => {
                let lx = (x as f32 + 0.5) / hw as f32;
                let ly = ((y - hh) as f32 + 0.5) / (h - hh).max(1) as f32;
                if ly < 0.48 {
                    if (lx - 0.5).abs() < 0.12 {
                        SILVER_HI
                    } else if lx < 0.12 || lx > 0.88 {
                        SILVER_SHD
                    } else {
                        SILVER
                    }
                } else if ly < 0.68 {
                    if lx < 0.25 || lx > 0.75 {
                        board_shd
                    } else {
                        board_pri
                    }
                } else {
                    BASEPLATE
                }
            }
            (true, true) => {
                let lx = ((x - hw) as f32 + 0.5) / (w - hw).max(1) as f32 - 0.5;
                let ly = ((y - hh) as f32 + 0.5) / (h - hh).max(1) as f32 - 0.5;
                let r = (lx * lx + ly * ly).sqrt();
                if r < 0.105 {
                    SILVER_HI
                } else if r < 0.195 {
                    BEARING
                } else if r < 0.24 {
                    wheel_hi
                } else if r < 0.365 {
                    wheel_pri
                } else {
                    wheel_shd
                }
            }
        }
    };

    let mut w = tex.width;
    let mut h = tex.height;
    let mut off = tex.raw_offset;
    let levels = tex.mipmaps.max(1);
    let mut painted = false;

    for _ in 0..levels {
        if w == 0 || h == 0 {
            break;
        }
        let Some(len) = format_byte_len(w, h, tex.format) else {
            break;
        };
        if off + len > bch.len() {
            break;
        }
        let slice = &mut bch[off..off + len];
        match tex.format {
            0 | 1 | 2 | 3 | 4 if w % 8 == 0 && h % 8 == 0 => {
                let bpp = match tex.format {
                    0 => 4u32,
                    1 => 3u32,
                    _ => 2u32,
                };
                for y in 0..h {
                    for x in 0..w {
                        let m = ((x & 1)
                            | ((y & 1) << 1)
                            | ((x & 2) << 1)
                            | ((y & 2) << 2)
                            | ((x & 4) << 2)
                            | ((y & 4) << 3)) as u32;
                        let tile = (y / 8) * (w / 8) + (x / 8);
                        let byte_off = ((tile * 64 + m) * bpp) as usize;
                        let [r, g, b] = quadrant_rgb(x, y, w, h);
                        if byte_off + bpp as usize <= slice.len() {
                            match tex.format {
                                0 => {
                                    slice[byte_off] = 0xFF;
                                    slice[byte_off + 1] = b;
                                    slice[byte_off + 2] = g;
                                    slice[byte_off + 3] = r;
                                }
                                1 => {
                                    slice[byte_off] = b;
                                    slice[byte_off + 1] = g;
                                    slice[byte_off + 2] = r;
                                }
                                2 => {
                                    let v = ((r as u16 >> 3) << 11)
                                        | ((g as u16 >> 3) << 6)
                                        | ((b as u16 >> 3) << 1)
                                        | 1;
                                    slice[byte_off..byte_off + 2].copy_from_slice(&v.to_le_bytes());
                                }
                                3 => {
                                    let v = ((r as u16 >> 3) << 11)
                                        | ((g as u16 >> 2) << 5)
                                        | (b as u16 >> 3);
                                    slice[byte_off..byte_off + 2].copy_from_slice(&v.to_le_bytes());
                                }
                                4 => {
                                    let v = ((r as u16 >> 4) << 12)
                                        | ((g as u16 >> 4) << 8)
                                        | ((b as u16 >> 4) << 4)
                                        | 0xF;
                                    slice[byte_off..byte_off + 2].copy_from_slice(&v.to_le_bytes());
                                }
                                _ => {}
                            }
                        }
                    }
                }
                painted = true;
            }
            12 | 13 if w >= 8 && h >= 8 && w % 8 == 0 && h % 8 == 0 => {
                let block_size = if tex.format == 13 { 16usize } else { 8usize };
                let tiles_x = w / 8;
                let tiles_y = h / 8;
                for ty in 0..tiles_y {
                    for tx in 0..tiles_x {
                        let tile = ty * tiles_x + tx;
                        for sub in 0..4u32 {
                            let bx = tx * 8 + (sub % 2) * 4;
                            let by = ty * 8 + (sub / 2) * 4;
                            let mut pixels = [[0u8; 3]; 16];
                            for py in 0..4u32 {
                                for px in 0..4u32 {
                                    pixels[(py * 4 + px) as usize] =
                                        quadrant_rgb(bx + px, by + py, w, h);
                                }
                            }
                            let block_off = (tile * 4 + sub) as usize * block_size;
                            if block_off + block_size <= slice.len() {
                                if tex.format == 13 {
                                    slice[block_off..block_off + 8].fill(0xFF);
                                }
                                let color_off = if tex.format == 13 {
                                    block_off + 8
                                } else {
                                    block_off
                                };
                                let word = encode_etc1_block_4x4(&pixels);
                                slice[color_off..color_off + 8]
                                    .copy_from_slice(&word.to_le_bytes());
                            }
                        }
                    }
                }
                painted = true;
            }
            _ => break,
        }
        off += len;
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    painted
}

// ---------------------------------------------------------------------------
// BCH Model Inspection & 3D Bicycle -> 3D Skateboard Mesh Replacement
// ---------------------------------------------------------------------------

/// Checks whether a `BCH\0` buffer belongs to a standalone Bicycle asset (excluding
/// human/Cyclist trainer rigs like `a/0/2/1[117]` `tr0150_bike` that ride a bike).
pub fn is_bicycle_bch(bch: &[u8]) -> bool {
    let Some(hdr) = BchHeader::parse(bch) else {
        return false;
    };
    let Some(reloc) = hdr.build_reloc_map(bch) else {
        return false;
    };
    let is_human_marker = |name: &str| -> bool {
        let l = name.to_ascii_lowercase();
        l.contains("_head")
            || l.contains("_face")
            || l.contains("waist")
            || l.contains("spine")
            || l.contains("neck")
            || l.contains("hair")
            || l.starts_with("tr0")
            || l.starts_with("tr1")
            || l.starts_with("npc")
            || l.starts_with("pc0")
    };
    let is_cycle_name = |name: &str| -> bool {
        let l = name.to_ascii_lowercase();
        !l.contains("recycle")
            && !l.contains("tricycle")
            && (l.contains("bicycle") || l.contains("jitensha") || l.contains("cycle") || l.contains("bike"))
    };

    let mut found_cycle = false;
    for tex in parse_textures(bch, &hdr, &reloc) {
        if is_human_marker(&tex.name) {
            return false;
        }
        if is_cycle_name(&tex.name) {
            found_cycle = true;
        }
    }
    let s_start = hdr.strings_addr as usize;
    let s_end = s_start + hdr.strings_len as usize;
    if let Some(str_sec) = bch.get(s_start..s_end) {
        for raw_str in str_sec.split(|&b| b == 0) {
            if let Ok(s) = std::str::from_utf8(raw_str) {
                if is_human_marker(s) {
                    return false;
                }
                if is_cycle_name(s) {
                    found_cycle = true;
                }
            }
        }
    }
    found_cycle
}

#[derive(Debug, Clone)]
struct MeshAttr {
    name: u8,     // PICAAttributeName
    format: u8,   // 0=i8, 1=u8, 2=i16, 3=f32
    elements: u8, // 1..=4
    byte_offset: usize,
    scale: f32,
}

#[derive(Debug, Clone)]
struct SubMeshRef {
    index_offset: usize,
    index_count: usize,
    is_16bit: bool,
    primitive_mode: u8,
    max_index: usize,
    skinning: u8,
    bone_palette: Vec<u16>,
}

#[derive(Debug, Clone)]
struct MeshRef {
    model_index: u16,
    material_index: u16,
    node_index: u16,
    visible: bool,
    vertex_offset: usize,
    vertex_stride: usize,
    vertex_count: usize,
    attrs: Vec<MeshAttr>,
    pos_offset: [f32; 3],
    fixed_color: Option<[f32; 4]>,
    fixed_bone_indices: [u8; 4],
    fixed_bone_weights: [f32; 4],
    submeshes: Vec<SubMeshRef>,
}

fn attr_size(format: u8, elements: u8) -> usize {
    let elem_bytes = match format {
        2 => 2,
        3 => 4,
        _ => 1,
    };
    elem_bytes * elements as usize
}

fn decode_f24_vec4(w0: u32, w1: u32, w2: u32) -> [f32; 4] {
    let f24 = |v: u32| -> f32 {
        let bits = if (v & 0x7FFFFF) != 0 {
            let mantissa = v & 0xFFFF;
            let exponent = (((v >> 16) & 0x7F) + 64) & 0xFF;
            let sign = (v >> 23) & 1;
            mantissa.wrapping_shl(7) | (exponent << 23) | (sign << 31)
        } else {
            (v & 0x800000) << 8
        };
        f32::from_bits(bits)
    };
    [
        f24(w2 & 0xFFFFFF),
        f24((w2 >> 24) | ((w1 & 0xFFFF) << 8)),
        f24((w1 >> 16) | ((w0 & 0xFF) << 16)),
        f24(w0 >> 8),
    ]
}

fn parse_meshes(bch: &[u8], hdr: &BchHeader, reloc: &HashMap<u32, u32>) -> Vec<MeshRef> {
    let mut out = Vec::new();
    let dict_base = hdr.contents_addr as usize;
    let Some(models_ptr) = hdr.ptr(bch, reloc, dict_base) else {
        return out;
    };
    let Some(model_count) = read_u32_le(bch, dict_base + 4) else {
        return out;
    };

    for mi in 0..(model_count as usize).min(32) {
        let Some(model_ptr) = hdr.ptr(bch, reloc, models_ptr as usize + mi * 4) else {
            continue;
        };
        let m = model_ptr as usize;
        // H3DModel: Flags(1)+Scaling(1)+SilCnt(2)+WorldTransform(0x30)+Materials(0x0C) => Meshes at +0x40
        let Some(meshes_ptr) = hdr.ptr(bch, reloc, m + 0x40) else {
            continue;
        };
        let Some(mesh_count) = read_u32_le(bch, m + 0x44) else {
            continue;
        };
        // Optional H3DModel.MeshNodeVisibility bitfield in XY bc=0x07 at +0x7C (count at +0x80)
        let vis_table: Option<(usize, usize)> = if hdr.bc <= 0x20 && m + 0x84 <= bch.len() {
            match (
                hdr.ptr(bch, reloc, m + 0x7C),
                read_u32_le(bch, m + 0x80),
            ) {
                (Some(vp), Some(vc)) if vc > 0 && vc <= 1024 => {
                    let vp = vp as usize;
                    let byte_len = (vc as usize).div_ceil(8);
                    let sec_end = hdr.contents_addr as usize + hdr.contents_len as usize;
                    if vp >= hdr.contents_addr as usize && vp + byte_len <= sec_end.min(bch.len()) {
                        Some((vp, vc as usize))
                    } else {
                        None
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        for idx in 0..(mesh_count as usize).min(512) {
            let mh = meshes_ptr as usize + idx * 0x38; // Inline H3DMesh stride = 0x38
            if mh + 0x38 > bch.len() {
                break;
            }
            let material_index = u16::from_le_bytes([bch[mh], bch[mh + 1]]);
            let flags = u16::from_le_bytes([bch[mh + 2], bch[mh + 3]]);
            let node_index = u16::from_le_bytes([bch[mh + 4], bch[mh + 5]]) as usize;
            let visible = match vis_table {
                Some((vp, vc)) if node_index < vc => {
                    ((bch[vp + node_index / 8] >> (node_index % 8)) & 1) != 0
                }
                _ => true,
            };
            if hdr.bc != 8 && (flags & 1) != 0 {
                // Skip silhouette outline pass in Pokémon X/Y bc=0x07 (Ohana3DS BCH.cs:1587,1606)
                continue;
            }
            let Some(enable_ptr) = hdr.ptr(bch, reloc, mh + 0x08) else {
                continue;
            };
            let Some(enable_len) = read_u32_le(bch, mh + 0x0C) else {
                continue;
            };
            let sub_ptr = hdr.ptr(bch, reloc, mh + 0x10);
            let sub_count = read_u32_le(bch, mh + 0x14).unwrap_or(0);

            // Parse EnableCommands (SPICA `H3DMesh.Deserialize` + `Ohana3DS` Buffer0 attributes)
            let mut buf_base_addr = 0usize;
            let mut vertex_offset = 0usize;
            let mut buf_formats: u64 = 0;
            let mut buf_attrs: u64 = 0;
            let mut buf_perm: u64 = 0;
            let mut vertex_stride = 0usize;
            let mut attr_count_buf0 = 0usize;
            let mut attr_total = 0usize;
            let mut uniforms = [[0.0f32; 4]; 96];
            let mut uni_idx = 0u32;
            let mut uni_32 = false;
            let mut f24_words = [0u32; 3];
            let mut fixed_slot = 0usize;
            let mut fixed_f24 = [[0u32; 3]; 12];
            let mut fixed_vecs = [[0.0f32; 4]; 12];
            let mut fixed_known = 0u16;

            for cmd in parse_pica_commands(bch, enable_ptr as usize, enable_len as usize) {
                match cmd.reg {
                    0x0200 => {
                        buf_base_addr = hdr
                            .ptr(bch, reloc, cmd.slot_byte_offset)
                            .unwrap_or(cmd.param) as usize;
                    }
                    0x0201 => buf_formats = (buf_formats & !0xFFFF_FFFF) | cmd.param as u64,
                    0x0202 => {
                        buf_formats = (buf_formats & 0xFFFF_FFFF) | ((cmd.param as u64) << 32)
                    }
                    0x0203 => {
                        vertex_offset = hdr
                            .ptr(bch, reloc, cmd.slot_byte_offset)
                            .unwrap_or(cmd.param) as usize;
                    }
                    0x0204 => buf_attrs = (buf_attrs & !0xFFFF_FFFF) | cmd.param as u64,
                    0x0205 => {
                        buf_attrs = (buf_attrs & 0xFFFF_FFFF) | (((cmd.param & 0xFFFF) as u64) << 32);
                        vertex_stride = ((cmd.param >> 16) & 0xFF) as usize;
                        attr_count_buf0 = ((cmd.param >> 28) & 0xF) as usize;
                    }
                    0x0232 => fixed_slot = cmd.param as usize,
                    0x0233..=0x0235 => {
                        if fixed_slot < 12 {
                            let s = (cmd.reg - 0x0233) as usize;
                            fixed_f24[fixed_slot][s] = cmd.param;
                            if s == 2 {
                                fixed_vecs[fixed_slot] = decode_f24_vec4(
                                    fixed_f24[fixed_slot][0],
                                    fixed_f24[fixed_slot][1],
                                    fixed_f24[fixed_slot][2],
                                );
                                fixed_known |= 1u16 << fixed_slot;
                            }
                        }
                    }
                    0x0242 => attr_total = (cmd.param as usize + 1).min(12),
                    0x02BB => buf_perm = (buf_perm & !0xFFFF_FFFF) | cmd.param as u64,
                    0x02BC => buf_perm = (buf_perm & 0xFFFF_FFFF) | ((cmd.param as u64) << 32),
                    0x02C0 => {
                        uni_idx = (cmd.param & 0xFF) << 2;
                        uni_32 = (cmd.param >> 31) != 0;
                    }
                    0x02C1..=0x02C8 => {
                        let uidx = ((uni_idx >> 2) & 0x5F) as usize;
                        if uni_32 {
                            let val = f32::from_bits(cmd.param);
                            match uni_idx & 3 {
                                0 => uniforms[uidx][3] = val,
                                1 => uniforms[uidx][2] = val,
                                2 => uniforms[uidx][1] = val,
                                _ => uniforms[uidx][0] = val,
                            }
                        } else {
                            let slot = (uni_idx & 3) as usize;
                            if slot < 3 {
                                f24_words[slot] = cmd.param;
                            }
                            if (uni_idx & 3) == 2 {
                                uni_idx += 1;
                                uniforms[uidx] = decode_f24_vec4(f24_words[0], f24_words[1], f24_words[2]);
                            }
                        }
                        uni_idx = uni_idx.wrapping_add(1);
                    }
                    _ => {}
                }
            }

            if vertex_offset == 0 {
                vertex_offset = buf_base_addr;
            } else if buf_base_addr > 0 && vertex_offset < hdr.raw_data_addr as usize {
                vertex_offset = vertex_offset.saturating_add(buf_base_addr);
            }
            if vertex_offset == 0 || vertex_stride == 0 || vertex_offset >= bch.len() {
                continue;
            }

            let mut attrs = Vec::new();
            let mut cur_off = 0usize;
            let n_attrs = if attr_count_buf0 > 0 { attr_count_buf0 } else { attr_total };
            for i in 0..n_attrs.min(12) {
                if attr_count_buf0 == 0 && ((buf_formats >> (48 + i)) & 1) != 0 {
                    continue; // Fixed attribute
                }
                let perm_idx = ((buf_attrs >> (i * 4)) & 0xF) as usize;
                let name = ((buf_perm >> (perm_idx * 4)) & 0xF) as u8;
                let fmt = ((buf_formats >> (perm_idx * 4)) & 0xF) as u8;
                let format = fmt & 3;
                let format = if name == 8 && format == 0 { 1 } else { format };
                let elements = (fmt >> 2) + 1;
                if perm_idx >= 12 {
                    // PICA200 explicit buffer alignment padding nibble (0xC..=0xF = 4..=16 bytes)
                    cur_off = cur_off.next_multiple_of(4) + (perm_idx - 11) * 4;
                    continue;
                }
                let elem_align = match format {
                    2 => 2,
                    3 => 4,
                    _ => 1,
                };
                cur_off = cur_off.next_multiple_of(elem_align);
                let scale = match name {
                    0 => uniforms[7][0],
                    1 => uniforms[7][1],
                    2 => uniforms[7][2],
                    3 => uniforms[7][3],
                    4 => uniforms[8][0],
                    5 => uniforms[8][1],
                    6 => uniforms[8][2],
                    8 => uniforms[8][3],
                    _ => 1.0,
                };
                attrs.push(MeshAttr {
                    name,
                    format,
                    elements,
                    byte_offset: cur_off,
                    scale: if scale == 0.0 || !scale.is_finite() { 1.0 } else { scale },
                });
                cur_off += attr_size(format, elements);
            }

            let mut fixed_color: Option<[f32; 4]> = None;
            let mut fixed_bone_indices = [0u8, 1, 2, 3];
            let mut fixed_bone_weights = [1.0f32, 0.0, 0.0, 0.0];
            for slot in 0..12 {
                if (fixed_known & (1u16 << slot)) != 0 {
                    let name = ((buf_perm >> (slot * 4)) & 0xF) as u8;
                    if name == 3 {
                        let mut fc = fixed_vecs[slot];
                        if fc[0] > 1.5 || fc[1] > 1.5 || fc[2] > 1.5 || fc[3] > 1.5 {
                            for c in &mut fc {
                                *c /= 255.0;
                            }
                        }
                        fixed_color = Some([
                            fc[0].clamp(0.0, 1.0),
                            fc[1].clamp(0.0, 1.0),
                            fc[2].clamp(0.0, 1.0),
                            fc[3].clamp(0.0, 1.0),
                        ]);
                    } else if name == 7 {
                        for k in 0..4 {
                            fixed_bone_indices[k] =
                                fixed_vecs[slot][k].round().clamp(0.0, 255.0) as u8;
                        }
                    } else if name == 8 {
                        for k in 0..3 {
                            fixed_bone_weights[k] = fixed_vecs[slot][k];
                        }
                        fixed_bone_weights[3] = 0.0;
                    }
                }
            }

            // Parse SubMeshes (stride = 0x34), or legacy bc=0x07 faces table when sub_count == 0
            let mut submeshes = Vec::new();
            let mut max_vertex_idx = 0usize;
            if let Some(sub_ptr) = sub_ptr.filter(|_| sub_count > 0) {
                for si in 0..(sub_count as usize).min(64) {
                    let sm = sub_ptr as usize + si * 0x34;
                    if sm + 0x34 > bch.len() {
                        break;
                    }
                    let skinning = bch[sm];
                    let bone_cnt = (u16::from_le_bytes([bch[sm + 2], bch[sm + 3]]) as usize).min(20);
                    let mut bone_palette = Vec::with_capacity(bone_cnt);
                    for bi in 0..bone_cnt {
                        bone_palette.push(u16::from_le_bytes([
                            bch[sm + 4 + bi * 2],
                            bch[sm + 5 + bi * 2],
                        ]));
                    }
                    let Some(sm_cmd_ptr) = hdr.ptr(bch, reloc, sm + 0x2C) else {
                        continue;
                    };
                    let Some(sm_cmd_len) = read_u32_le(bch, sm + 0x30) else {
                        continue;
                    };
                    let mut idx_raw = 0u32;
                    let mut idx_count = 0usize;
                    let mut prim_mode = 0u8;
                    for cmd in parse_pica_commands(bch, sm_cmd_ptr as usize, sm_cmd_len as usize) {
                        match cmd.reg {
                            0x0227 => {
                                idx_raw = hdr
                                    .ptr(bch, reloc, cmd.slot_byte_offset)
                                    .unwrap_or(cmd.param);
                            }
                            0x0228 => idx_count = cmd.param as usize,
                            0x025E => prim_mode = (cmd.param >> 8) as u8,
                            _ => {}
                        }
                    }
                    let is_16bit = (idx_raw >> 31) != 0;
                    let index_offset = (idx_raw & 0x7FFF_FFFF) as usize;
                    let elem_bytes = if is_16bit { 2 } else { 1 };
                    if index_offset == 0
                        || idx_count == 0
                        || index_offset + idx_count * elem_bytes > bch.len()
                    {
                        continue;
                    }
                    let mut local_max = 0usize;
                    for k in 0..idx_count {
                        let v = if is_16bit {
                            u16::from_le_bytes([
                                bch[index_offset + k * 2],
                                bch[index_offset + k * 2 + 1],
                            ]) as usize
                        } else {
                            bch[index_offset + k] as usize
                        };
                        local_max = local_max.max(v);
                    }
                    max_vertex_idx = max_vertex_idx.max(local_max);
                    submeshes.push(SubMeshRef {
                        index_offset,
                        index_count: idx_count,
                        is_16bit,
                        primitive_mode: prim_mode,
                        max_index: local_max,
                        skinning,
                        bone_palette,
                    });
                }
            } else {
                // Pokémon X/Y (bc = 0x07) legacy faces table following the 0x38 mesh headers
                let legacy_row = meshes_ptr as usize + (mesh_count as usize) * 0x38 + idx * 0x1C;
                if legacy_row + 0x18 <= bch.len() {
                    if let (Some(faces_ptr), Some(faces_count)) = (
                        hdr.ptr(bch, reloc, legacy_row + 0x10),
                        read_u32_le(bch, legacy_row + 0x14),
                    ) {
                        for fi in 0..(faces_count as usize).min(64) {
                            let fe = faces_ptr as usize + fi * 8;
                            let Some(idx_raw) = hdr.ptr(bch, reloc, fe) else {
                                continue;
                            };
                            let Some(idx_count) = read_u32_le(bch, fe + 4).map(|v| v as usize) else {
                                continue;
                            };
                            let index_offset = (idx_raw & 0x7FFF_FFFF) as usize;
                            if index_offset == 0 || idx_count == 0 || index_offset + idx_count * 2 > bch.len() {
                                continue;
                            }
                            let mut local_max = 0usize;
                            for k in 0..idx_count {
                                let v = u16::from_le_bytes([
                                    bch[index_offset + k * 2],
                                    bch[index_offset + k * 2 + 1],
                                ]) as usize;
                                local_max = local_max.max(v);
                            }
                            max_vertex_idx = max_vertex_idx.max(local_max);
                            submeshes.push(SubMeshRef {
                                index_offset,
                                index_count: idx_count,
                                is_16bit: true,
                                primitive_mode: 0,
                                max_index: local_max,
                                skinning: 0,
                                bone_palette: Vec::new(),
                            });
                        }
                    }
                }
            }
            if submeshes.is_empty() {
                continue;
            }
            let vertex_count = max_vertex_idx + 1;
            if vertex_offset + vertex_count * vertex_stride > bch.len() {
                continue;
            }
            out.push(MeshRef {
                model_index: mi as u16,
                material_index,
                node_index: node_index as u16,
                visible,
                vertex_offset,
                vertex_stride,
                vertex_count,
                attrs,
                pos_offset: [uniforms[6][0], uniforms[6][1], uniforms[6][2]],
                fixed_color,
                fixed_bone_indices,
                fixed_bone_weights,
                submeshes,
            });
        }
    }
    out
}

fn read_attr_floats(buf: &[u8], attr: &MeshAttr) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for e in 0..(attr.elements as usize).min(4) {
        let off = attr.byte_offset + e * match attr.format {
            2 => 2,
            3 => 4,
            _ => 1,
        };
        let raw = match attr.format {
            0 => buf.get(off).map(|&b| (b as i8) as f32).unwrap_or(0.0),
            1 => buf.get(off).map(|&b| b as f32).unwrap_or(0.0),
            2 => buf
                .get(off..off + 2)
                .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32)
                .unwrap_or(0.0),
            3 => buf
                .get(off..off + 4)
                .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
                .unwrap_or(0.0),
            _ => 0.0,
        };
        out[e] = raw * attr.scale;
    }
    out
}

fn write_attr_floats(buf: &mut [u8], attr: &MeshAttr, vals: [f32; 4]) {
    let inv_scale = if attr.scale.abs() > 1e-12 {
        1.0 / attr.scale
    } else {
        1.0
    };
    for e in 0..(attr.elements as usize).min(4) {
        let off = attr.byte_offset + e * match attr.format {
            2 => 2,
            3 => 4,
            _ => 1,
        };
        let scaled = vals[e] * inv_scale;
        match attr.format {
            0 => {
                if let Some(slot) = buf.get_mut(off) {
                    *slot = (scaled.round().clamp(-127.0, 127.0) as i8) as u8;
                }
            }
            1 => {
                if let Some(slot) = buf.get_mut(off) {
                    *slot = scaled.round().clamp(0.0, 255.0) as u8;
                }
            }
            2 => {
                if let Some(slice) = buf.get_mut(off..off + 2) {
                    let v = scaled.round().clamp(-32767.0, 32767.0) as i16;
                    slice.copy_from_slice(&v.to_le_bytes());
                }
            }
            3 => {
                if let Some(slice) = buf.get_mut(off..off + 4) {
                    slice.copy_from_slice(&scaled.to_le_bytes());
                }
            }
            _ => {}
        }
    }
}

struct Sk8Vert {
    pos: [f32; 3],
    nrm: [f32; 3],
    uv: [f32; 2],
}

#[inline]
fn push_sk8_tri(indices: &mut Vec<u16>, a: u16, b: u16, c: u16, flip: bool) {
    if flip {
        indices.extend_from_slice(&[a, c, b]);
    } else {
        indices.extend_from_slice(&[a, b, c]);
    }
}

/// Appends an axis-aligned box with 24 vertices (sharp outward face normals) and 36 indices.
#[allow(clippy::too_many_arguments)]
fn add_sk8_box(
    verts: &mut Vec<Sk8Vert>,
    indices: &mut Vec<u16>,
    s0: f32,
    s1: f32,
    y0: f32,
    y1: f32,
    f0: f32,
    f1: f32,
    u0: f32,
    u1: f32,
    v0: f32,
    v1: f32,
    map_pt: &impl Fn(f32, f32, f32) -> [f32; 3],
    map_nrm: &impl Fn(f32, f32, f32) -> [f32; 3],
    flip: bool,
) {
    let mut quad = |p: [[f32; 3]; 4], n: [f32; 3]| {
        let base = verts.len() as u16;
        let uvs = [[u0, v0], [u0, v1], [u1, v1], [u1, v0]];
        for i in 0..4 {
            verts.push(Sk8Vert {
                pos: map_pt(p[i][0], p[i][1], p[i][2]),
                nrm: map_nrm(n[0], n[1], n[2]),
                uv: uvs[i],
            });
        }
        push_sk8_tri(indices, base, base + 1, base + 2, flip);
        push_sk8_tri(indices, base, base + 2, base + 3, flip);
    };
    quad([[s0, y1, f0], [s0, y1, f1], [s1, y1, f1], [s1, y1, f0]], [0.0, 1.0, 0.0]);
    quad([[s0, y0, f0], [s1, y0, f0], [s1, y0, f1], [s0, y0, f1]], [0.0, -1.0, 0.0]);
    quad([[s0, y1, f0], [s0, y0, f0], [s0, y0, f1], [s0, y1, f1]], [-1.0, 0.0, 0.0]);
    quad([[s1, y1, f1], [s1, y0, f1], [s1, y0, f0], [s1, y1, f0]], [1.0, 0.0, 0.0]);
    quad([[s0, y1, f1], [s0, y0, f1], [s1, y0, f1], [s1, y1, f1]], [0.0, 0.0, 1.0]);
    quad([[s1, y1, f0], [s1, y0, f0], [s0, y0, f0], [s0, y1, f0]], [0.0, 0.0, -1.0]);
}

/// Builds a high-detail sculpted 3D Skateboard (`558` vertices, `1,788` indices / `596` tris)
/// fitting comfortably inside real Pokémon X/Y Bicycle BCHs (`1,034` verts / `2,058` indices) with:
/// - 11×5 curved popsicle deck with concave side rails, rounded nose/tail & 7-ply laminated rim
/// - Front & rear sculpted truck baseplates, colored bushings & brushed silver T-hangers
/// - Four 10-sided beveled urethane wheels with radial bearing hubs & 100% outward CCW winding
fn build_skateboard_geometry_detailed(
    min: [f32; 3],
    max: [f32; 3],
    along_z: bool,
) -> (Vec<Sk8Vert>, Vec<u16>) {
    let cx = (min[0] + max[0]) * 0.5;
    let cz = (min[2] + max[2]) * 0.5;
    let span_x = (max[0] - min[0]).max(0.05);
    let span_y = (max[1] - min[1]).max(0.05);
    let span_z = (max[2] - min[2]).max(0.05);

    let board_len = if along_z { span_z } else { span_x } * 0.90;
    let board_wid = (board_len * 0.245).min(if along_z { span_x } else { span_z } * 0.85);
    let half_w = board_wid * 0.5;

    let ground_y = min[1];
    let wheel_r = (span_y * 0.056).clamp(0.022 * board_len, 0.052 * board_len);
    let wheel_w = wheel_r * 0.86;
    let truck_h = wheel_r * 1.00;
    let deck_bot = ground_y + wheel_r * 2.0 + truck_h * 0.35;
    let deck_thk = (wheel_r * 0.38).max(0.008 * board_len);
    let deck_top = deck_bot + deck_thk;
    let kick_lift = wheel_r * 1.25;

    let map_pt = |side: f32, y: f32, fwd: f32| -> [f32; 3] {
        if along_z {
            [cx + side, y, cz + fwd]
        } else {
            [cx + fwd, y, cz + side]
        }
    };
    let map_nrm = |ns: f32, ny: f32, nf: f32| -> [f32; 3] {
        if along_z {
            [ns, ny, nf]
        } else {
            [nf, ny, ns]
        }
    };
    let flip = !along_z;

    let mut verts = Vec::with_capacity(560);
    let mut indices = Vec::with_capacity(1820);

    // 1. Sculpted 11×5 Popsicle Deck
    const STATIONS: [(f32, f32, f32); 11] = [
        (-0.50, 0.26, 1.12),
        (-0.47, 0.68, 0.86),
        (-0.42, 0.92, 0.48),
        (-0.34, 1.00, 0.06),
        (-0.20, 1.00, 0.00),
        (0.00, 1.00, 0.00),
        (0.20, 1.00, 0.00),
        (0.34, 1.00, 0.06),
        (0.42, 0.92, 0.48),
        (0.47, 0.68, 0.86),
        (0.50, 0.26, 1.12),
    ];
    const T_COLS: [f32; 5] = [-1.0, -0.58, 0.0, 0.58, 1.0];

    let mut top_grid = [[0u16; 5]; 11];
    let mut bot_grid = [[0u16; 5]; 11];

    let mut station_slopes = [(0.0f32, 1.0f32); 11];
    for si in 0..11usize {
        let p0 = si.saturating_sub(1);
        let p1 = (si + 1).min(10);
        let df = (STATIONS[p1].0 - STATIONS[p0].0) * board_len;
        let dy = (STATIONS[p1].2 - STATIONS[p0].2) * kick_lift;
        let len = (df * df + dy * dy).sqrt().max(1e-6);
        station_slopes[si] = (-dy / len, df / len);
    }

    for (si, &(ff, ws, ks)) in STATIONS.iter().enumerate() {
        let fwd = ff * board_len;
        let hw = half_w * ws;
        let y_lift = kick_lift * ks;
        let (nf_base, ny_base) = station_slopes[si];
        let v_frac = ff + 0.50;
        for (ci, &t) in T_COLS.iter().enumerate() {
            let side = hw * t;
            let concave = if ks < 0.1 { deck_thk * 0.14 * t * t } else { 0.0 };
            let yt = deck_top + y_lift + concave;
            let yb = deck_bot + y_lift + concave * 0.7;

            let ns_top = (-0.20 * t).clamp(-0.35, 0.35);
            let nlen = (ns_top * ns_top + ny_base * ny_base + nf_base * nf_base).sqrt();

            top_grid[si][ci] = verts.len() as u16;
            verts.push(Sk8Vert {
                pos: map_pt(side, yt, fwd),
                nrm: map_nrm(ns_top / nlen, ny_base / nlen, nf_base / nlen),
                uv: [0.03 + (t * 0.5 + 0.5) * 0.44, 0.53 + v_frac * 0.44],
            });

            bot_grid[si][ci] = verts.len() as u16;
            verts.push(Sk8Vert {
                pos: map_pt(side, yb, fwd),
                nrm: map_nrm(ns_top / nlen, -ny_base / nlen, -nf_base / nlen),
                uv: [0.53 + (t * 0.5 + 0.5) * 0.44, 0.52 + v_frac * 0.21],
            });
        }
    }

    for si in 0..10usize {
        for ci in 0..4usize {
            let t00 = top_grid[si][ci];
            let t10 = top_grid[si + 1][ci];
            let t11 = top_grid[si + 1][ci + 1];
            let t01 = top_grid[si][ci + 1];
            push_sk8_tri(&mut indices, t00, t10, t11, flip);
            push_sk8_tri(&mut indices, t00, t11, t01, flip);

            let b00 = bot_grid[si][ci];
            let b10 = bot_grid[si + 1][ci];
            let b11 = bot_grid[si + 1][ci + 1];
            let b01 = bot_grid[si][ci + 1];
            push_sk8_tri(&mut indices, b00, b11, b10, flip);
            push_sk8_tri(&mut indices, b00, b01, b11, flip);
        }
    }

    let mut perim: Vec<(usize, usize)> = Vec::with_capacity(29);
    for si in 0..=10usize {
        perim.push((si, 0));
    }
    for ci in 1..=4usize {
        perim.push((10, ci));
    }
    for si in (0..=9usize).rev() {
        perim.push((si, 4));
    }
    for ci in (0..=3usize).rev() {
        perim.push((0, ci));
    }

    let n_perim = perim.len() - 1;
    let rail_base = verts.len() as u16;
    for pi in 0..n_perim {
        let (si, ci) = perim[pi];
        let (si_next, ci_next) = perim[pi + 1];
        let ff = STATIONS[si].0;
        let hw = half_w * STATIONS[si].1;
        let y_lift = kick_lift * STATIONS[si].2;
        let t = T_COLS[ci];
        let concave = if STATIONS[si].2 < 0.1 {
            deck_thk * 0.14 * t * t
        } else {
            0.0
        };
        let side = hw * t;
        let fwd = ff * board_len;
        let yt = deck_top + y_lift + concave;
        let yb = deck_bot + y_lift + concave * 0.7;

        let side_next = half_w * STATIONS[si_next].1 * T_COLS[ci_next];
        let fwd_next = STATIONS[si_next].0 * board_len;
        let ds = side_next - side;
        let df = fwd_next - fwd;
        let n_len = (df * df + ds * ds).sqrt().max(1e-6);
        let ns = -df / n_len;
        let nf = ds / n_len;
        let u_rail = 0.54 + (pi as f32 / n_perim as f32) * 0.42;

        verts.push(Sk8Vert {
            pos: map_pt(side, yt, fwd),
            nrm: map_nrm(ns, 0.12, nf),
            uv: [u_rail, 0.96],
        });
        verts.push(Sk8Vert {
            pos: map_pt(side, yb, fwd),
            nrm: map_nrm(ns, -0.12, nf),
            uv: [u_rail, 0.77],
        });
    }
    for pi in 0..n_perim {
        let npi = (pi + 1) % n_perim;
        let a_top = rail_base + (pi * 2) as u16;
        let a_bot = a_top + 1;
        let b_top = rail_base + (npi * 2) as u16;
        let b_bot = b_top + 1;
        push_sk8_tri(&mut indices, a_top, a_bot, b_bot, flip);
        push_sk8_tri(&mut indices, a_top, b_bot, b_top, flip);
    }

    // 2. Sculpted Front & Rear Trucks
    let truck_fwd = board_len * 0.275;
    let wy_center = ground_y + wheel_r;
    let base_y0 = deck_bot - truck_h * 0.26;
    let bush_y0 = wy_center + wheel_r * 0.18;
    let axle_y0 = wy_center - wheel_r * 0.34;
    let axle_y1 = wy_center + wheel_r * 0.34;
    let axle_w = half_w * 0.96;

    for &fz in &[truck_fwd, -truck_fwd] {
        add_sk8_box(
            &mut verts,
            &mut indices,
            -half_w * 0.42,
            half_w * 0.42,
            base_y0,
            deck_bot + 0.002 * board_len,
            fz - wheel_r * 0.72,
            fz + wheel_r * 0.72,
            0.08,
            0.42,
            0.04,
            0.12,
            &map_pt,
            &map_nrm,
            flip,
        );
        add_sk8_box(
            &mut verts,
            &mut indices,
            -half_w * 0.20,
            half_w * 0.20,
            bush_y0,
            base_y0 + 0.001 * board_len,
            fz - wheel_r * 0.38,
            fz + wheel_r * 0.38,
            0.14,
            0.36,
            0.18,
            0.24,
            &map_pt,
            &map_nrm,
            flip,
        );
        add_sk8_box(
            &mut verts,
            &mut indices,
            -axle_w,
            axle_w,
            axle_y0,
            axle_y1,
            fz - wheel_r * 0.34,
            fz + wheel_r * 0.34,
            0.06,
            0.44,
            0.30,
            0.46,
            &map_pt,
            &map_nrm,
            flip,
        );
    }

    // 3. Four 10-Sided Beveled Urethane Wheels
    const N_SEG: usize = 10;
    let wx_out = half_w * 0.99;
    let wx_in = wx_out - wheel_w;
    let bevel = wheel_w * 0.14;
    let r_lip = wheel_r * 0.84;

    for &fz in &[truck_fwd, -truck_fwd] {
        for &(s_min, s_max) in &[(-wx_out, -wx_in), (wx_in, wx_out)] {
            let s_rings = [s_min, s_min + bevel, s_max - bevel, s_max];
            let r_rings = [r_lip, wheel_r, wheel_r, r_lip];
            let v_tread = [0.46f32, 0.43, 0.43, 0.46];
            let s_nrm = [-0.55f32, -0.18, 0.18, 0.55];

            let mut tread_rings = [[0u16; N_SEG]; 4];
            for ri in 0..4usize {
                for k in 0..N_SEG {
                    let ang = (k as f32) * (std::f32::consts::TAU / N_SEG as f32);
                    let (sy, cf) = ang.sin_cos();
                    let n_rad = (1.0 - s_nrm[ri] * s_nrm[ri]).sqrt();
                    tread_rings[ri][k] = verts.len() as u16;
                    verts.push(Sk8Vert {
                        pos: map_pt(
                            s_rings[ri],
                            wy_center + sy * r_rings[ri],
                            fz + cf * r_rings[ri],
                        ),
                        nrm: map_nrm(s_nrm[ri], sy * n_rad, cf * n_rad),
                        uv: [0.92, v_tread[ri]],
                    });
                }
            }
            for ri in 0..3usize {
                for k in 0..N_SEG {
                    let nk = (k + 1) % N_SEG;
                    let v0 = tread_rings[ri][k];
                    let v1 = tread_rings[ri + 1][k];
                    let v2 = tread_rings[ri + 1][nk];
                    let v3 = tread_rings[ri][nk];
                    push_sk8_tri(&mut indices, v0, v1, v2, flip);
                    push_sk8_tri(&mut indices, v0, v2, v3, flip);
                }
            }

            for &(s_cap, nrm_s, face_pos_s) in &[(s_min, -1.0f32, false), (s_max, 1.0f32, true)] {
                let center_idx = verts.len() as u16;
                verts.push(Sk8Vert {
                    pos: map_pt(s_cap, wy_center, fz),
                    nrm: map_nrm(nrm_s, 0.0, 0.0),
                    uv: [0.75, 0.25],
                });
                let rim_base = verts.len() as u16;
                for k in 0..N_SEG {
                    let ang = (k as f32) * (std::f32::consts::TAU / N_SEG as f32);
                    let (sy, cf) = ang.sin_cos();
                    verts.push(Sk8Vert {
                        pos: map_pt(s_cap, wy_center + sy * r_lip, fz + cf * r_lip),
                        nrm: map_nrm(nrm_s, 0.0, 0.0),
                        uv: [0.75 + 0.17 * cf, 0.25 + 0.17 * sy],
                    });
                }
                for k in 0..N_SEG {
                    let nk = (k + 1) % N_SEG;
                    if face_pos_s {
                        push_sk8_tri(
                            &mut indices,
                            center_idx,
                            rim_base + nk as u16,
                            rim_base + k as u16,
                            flip,
                        );
                    } else {
                        push_sk8_tri(
                            &mut indices,
                            center_idx,
                            rim_base + k as u16,
                            rim_base + nk as u16,
                            flip,
                        );
                    }
                }
            }
        }
    }

    (verts, indices)
}

/// Builds a compact tapered-deck 3D Skateboard (`100` vertices, `408` indices / `136` triangles)
/// with **corrected outward CCW winding** for tight synthetic/custom BCH test budgets.
fn build_skateboard_geometry(
    min: [f32; 3],
    max: [f32; 3],
    along_z: bool,
) -> (Vec<Sk8Vert>, Vec<u16>) {
    let cx = (min[0] + max[0]) * 0.5;
    let cz = (min[2] + max[2]) * 0.5;
    let span_x = (max[0] - min[0]).max(0.05);
    let span_y = (max[1] - min[1]).max(0.05);
    let span_z = (max[2] - min[2]).max(0.05);

    let board_len = if along_z { span_z } else { span_x } * 0.90;
    let board_wid = (board_len * 0.24).min(if along_z { span_x } else { span_z } * 0.85);
    let half_w = board_wid * 0.5;

    let ground_y = min[1];
    let wheel_r = (span_y * 0.056).clamp(0.022 * board_len, 0.052 * board_len);
    let wheel_w = wheel_r * 0.78;
    let truck_h = wheel_r * 1.00;
    let deck_bot = ground_y + wheel_r * 2.0 + truck_h * 0.35;
    let deck_thk = (wheel_r * 0.38).max(0.008 * board_len);
    let deck_top = deck_bot + deck_thk;
    let kick_lift = wheel_r * 1.25;

    let map_pt = |side: f32, y: f32, fwd: f32| -> [f32; 3] {
        if along_z {
            [cx + side, y, cz + fwd]
        } else {
            [cx + fwd, y, cz + side]
        }
    };
    let map_nrm = |ns: f32, ny: f32, nf: f32| -> [f32; 3] {
        if along_z {
            [ns, ny, nf]
        } else {
            [nf, ny, ns]
        }
    };
    let flip = !along_z;

    let mut verts = Vec::with_capacity(108);
    let mut indices = Vec::with_capacity(420);

    let mut add_taper_slab = |hw_f0: f32,
                              hw_f1: f32,
                              y_f0_bot: f32,
                              y_f0_top: f32,
                              y_f1_bot: f32,
                              y_f1_top: f32,
                              f0: f32,
                              f1: f32,
                              top_uv: [f32; 2],
                              bot_uv: [f32; 2],
                              rail_uv: [f32; 2],
                              emit_top: bool| {
        if emit_top {
            let base = verts.len() as u16;
            let t_corners = [
                [-hw_f0, y_f0_top, f0],
                [-hw_f1, y_f1_top, f1],
                [hw_f1, y_f1_top, f1],
                [hw_f0, y_f0_top, f0],
            ];
            for c in t_corners {
                verts.push(Sk8Vert {
                    pos: map_pt(c[0], c[1], c[2]),
                    nrm: map_nrm(0.0, 1.0, 0.0),
                    uv: top_uv,
                });
            }
            push_sk8_tri(&mut indices, base, base + 1, base + 2, flip);
            push_sk8_tri(&mut indices, base, base + 2, base + 3, flip);
        }

        let s_base = verts.len() as u16;
        let corners = [
            (-hw_f0, y_f0_bot, f0, -0.55f32, -0.65f32, -0.35f32, bot_uv),
            (hw_f0, y_f0_bot, f0, 0.55, -0.65, -0.35, bot_uv),
            (hw_f1, y_f1_bot, f1, 0.55, -0.65, 0.35, bot_uv),
            (-hw_f1, y_f1_bot, f1, -0.55, -0.65, 0.35, bot_uv),
            (-hw_f0, y_f0_top, f0, -0.55, 0.45, -0.35, rail_uv),
            (hw_f0, y_f0_top, f0, 0.55, 0.45, -0.35, rail_uv),
            (hw_f1, y_f1_top, f1, 0.55, 0.45, 0.35, rail_uv),
            (-hw_f1, y_f1_top, f1, -0.55, 0.45, 0.35, rail_uv),
        ];
        for (sx, sy, sf, ns, ny, nf, uv) in corners {
            verts.push(Sk8Vert {
                pos: map_pt(sx, sy, sf),
                nrm: map_nrm(ns, ny, nf),
                uv,
            });
        }
        for &(a, b, c) in &[
            (0, 1, 2), (0, 2, 3),
            (4, 0, 3), (4, 3, 7),
            (6, 2, 1), (6, 1, 5),
            (7, 3, 2), (7, 2, 6),
            (5, 1, 0), (5, 0, 4),
        ] {
            push_sk8_tri(&mut indices, s_base + a, s_base + b, s_base + c, flip);
        }
    };

    const UV_GRIP: [f32; 2] = [0.25, 0.72];
    const UV_UNDERSIDE: [f32; 2] = [0.75, 0.62];
    const UV_RAIL: [f32; 2] = [0.75, 0.88];
    const UV_SILVER: [f32; 2] = [0.25, 0.38];
    const UV_WHEEL: [f32; 2] = [0.92, 0.44];
    const UV_HUB: [f32; 2] = [0.75, 0.25];

    let flat_half_l = board_len * 0.33;
    let kick_half_l = board_len * 0.50;
    add_taper_slab(
        half_w, half_w,
        deck_bot, deck_top,
        deck_bot, deck_top,
        -flat_half_l, flat_half_l,
        UV_GRIP, UV_UNDERSIDE, UV_RAIL, true,
    );
    add_taper_slab(
        half_w, half_w * 0.60,
        deck_bot, deck_top,
        deck_bot + kick_lift, deck_top + kick_lift,
        flat_half_l * 0.95, kick_half_l,
        UV_GRIP, UV_UNDERSIDE, UV_RAIL, true,
    );
    add_taper_slab(
        half_w * 0.60, half_w,
        deck_bot + kick_lift, deck_top + kick_lift,
        deck_bot, deck_top,
        -kick_half_l, -flat_half_l * 0.95,
        UV_GRIP, UV_UNDERSIDE, UV_RAIL, true,
    );

    let truck_fwd = board_len * 0.27;
    let axle_y0 = ground_y + wheel_r * 0.62;
    let axle_y1 = deck_bot + 0.001 * board_len;
    let axle_thk_f = wheel_r * 0.44;
    let axle_w = half_w * 0.96;
    for &fz in &[truck_fwd, -truck_fwd] {
        add_taper_slab(
            axle_w, axle_w,
            axle_y0, axle_y1,
            axle_y0, axle_y1,
            fz - axle_thk_f, fz + axle_thk_f,
            UV_SILVER, UV_SILVER, UV_SILVER, false,
        );
    }

    let wy_center = ground_y + wheel_r;
    let wx_out = half_w * 0.99;
    let wx_in = wx_out - wheel_w;
    for &fz in &[truck_fwd, -truck_fwd] {
        for &(s_min, s_max) in &[(-wx_out, -wx_in), (wx_in, wx_out)] {
            let min_base = verts.len() as u16;
            for k in 0..6u16 {
                let ang = (k as f32) * (std::f32::consts::TAU / 6.0);
                let (dy, df) = (ang.sin() * wheel_r, ang.cos() * wheel_r);
                verts.push(Sk8Vert {
                    pos: map_pt(s_min, wy_center + dy, fz + df),
                    nrm: map_nrm(-0.5, ang.sin() * 0.7, ang.cos() * 0.7),
                    uv: if s_min < 0.0 { UV_HUB } else { UV_WHEEL },
                });
            }
            let max_base = verts.len() as u16;
            for k in 0..6u16 {
                let ang = (k as f32) * (std::f32::consts::TAU / 6.0);
                let (dy, df) = (ang.sin() * wheel_r, ang.cos() * wheel_r);
                verts.push(Sk8Vert {
                    pos: map_pt(s_max, wy_center + dy, fz + df),
                    nrm: map_nrm(0.5, ang.sin() * 0.7, ang.cos() * 0.7),
                    uv: if s_max > 0.0 { UV_HUB } else { UV_WHEEL },
                });
            }
            for k in 0..6u16 {
                let nk = (k + 1) % 6;
                push_sk8_tri(&mut indices, min_base + k, max_base + k, max_base + nk, flip);
                push_sk8_tri(&mut indices, min_base + k, max_base + nk, min_base + nk, flip);
            }
            for k in 1..5u16 {
                push_sk8_tri(&mut indices, min_base, min_base + k, min_base + k + 1, flip);
                push_sk8_tri(&mut indices, max_base, max_base + k + 1, max_base + k, flip);
            }
        }
    }

    (verts, indices)
}

/// Replaces a Bicycle `BCH\0` in-place with a procedural 3D Skateboard fitted into the Bicycle's
/// exact bounding box + a 4-quadrant Grayscale Skateboard diffuse texture.
pub fn patch_bch_bicycle_to_skateboard(
    bch: &mut [u8],
    style: SkateboardStyle,
) -> Result<(), String> {
    let hdr = BchHeader::parse(bch).ok_or_else(|| "invalid BCH header".to_owned())?;
    let reloc = hdr
        .build_reloc_map(bch)
        .ok_or_else(|| "invalid BCH relocation table".to_owned())?;
    let meshes = parse_meshes(bch, &hdr, &reloc);
    if meshes.is_empty() {
        return Err("no valid meshes found in Bicycle BCH".to_owned());
    }

    // Measure full bicycle bounding box across every mesh & find largest suitable target mesh
    let mut min_pt = [f32::INFINITY; 3];
    let mut max_pt = [f32::NEG_INFINITY; 3];
    let mut primary: Option<(usize, usize, usize)> = None; // (mesh_idx, sub_idx, score)

    for (mi, mesh) in meshes.iter().enumerate() {
        let Some(pos_attr) = mesh.attrs.iter().find(|a| a.name == 0) else {
            continue;
        };
        for vi in 0..mesh.vertex_count {
            let v_off = mesh.vertex_offset + vi * mesh.vertex_stride;
            let v = read_attr_floats(&bch[v_off..v_off + mesh.vertex_stride], pos_attr);
            for k in 0..3 {
                let p = v[k] + mesh.pos_offset[k];
                if p.is_finite() {
                    min_pt[k] = min_pt[k].min(p);
                    max_pt[k] = max_pt[k].max(p);
                }
            }
        }
        if mesh.vertex_count >= 108 {
            for (si, sm) in mesh.submeshes.iter().enumerate() {
                if sm.primitive_mode == 0 && sm.index_count >= 324 {
                    let score = sm.index_count;
                    if primary.is_none_or(|(_, _, best)| score > best) {
                        primary = Some((mi, si, score));
                    }
                }
            }
        }
    }

    let (prim_mi, prim_si, _) = primary.ok_or_else(|| {
        "no mesh in Bicycle BCH has >= 108 vertices / >= 396 triangle indices".to_owned()
    })?;
    if !min_pt[0].is_finite() || !max_pt[0].is_finite() {
        return Err("bicycle bounding box unavailable".to_owned());
    }

    let span_x = (max_pt[0] - min_pt[0]).abs();
    let span_z = (max_pt[2] - min_pt[2]).abs();
    let along_z = span_z >= span_x;

    let prim_mesh = &meshes[prim_mi];
    let prim_submesh = &prim_mesh.submeshes[prim_si];
    let (sk8_verts, sk8_indices) =
        if prim_mesh.vertex_count >= 560 && prim_submesh.index_count >= 1800 {
            build_skateboard_geometry_detailed(min_pt, max_pt, along_z)
        } else {
            build_skateboard_geometry(min_pt, max_pt, along_z)
        };

    // Clone bone indices & weights from vertex 0 of the primary mesh so skinning follows root bone.
    let mut template_buf = vec![0u8; prim_mesh.vertex_stride];
    template_buf.copy_from_slice(
        &bch[prim_mesh.vertex_offset..prim_mesh.vertex_offset + prim_mesh.vertex_stride],
    );

    let max_idx_written = sk8_verts.len().min(prim_mesh.vertex_count);
    for (vi, sv) in sk8_verts.iter().take(max_idx_written).enumerate() {
        let v_off = prim_mesh.vertex_offset + vi * prim_mesh.vertex_stride;
        let v_slice = &mut bch[v_off..v_off + prim_mesh.vertex_stride];
        v_slice.copy_from_slice(&template_buf);

        for attr in &prim_mesh.attrs {
            match attr.name {
                0 => write_attr_floats(
                    v_slice,
                    attr,
                    [
                        sv.pos[0] - prim_mesh.pos_offset[0],
                        sv.pos[1] - prim_mesh.pos_offset[1],
                        sv.pos[2] - prim_mesh.pos_offset[2],
                        1.0,
                    ],
                ),
                1 => write_attr_floats(v_slice, attr, [sv.nrm[0], sv.nrm[1], sv.nrm[2], 1.0]),
                3 => write_attr_floats(v_slice, attr, [1.0, 1.0, 1.0, 1.0]),
                4 => write_attr_floats(v_slice, attr, [sv.uv[0], sv.uv[1], 0.0, 0.0]),
                _ => {} // preserve cloned BoneIndex & BoneWeight from root vertex
            }
        }
    }

    // Write Skateboard indices into primary submesh (degens 0,0,0 for remaining indices) & collapse
    // all secondary submeshes/meshes so zero leftover bicycle geometry remains visible.
    for (mi, mesh) in meshes.iter().enumerate() {
        for (si, sm) in mesh.submeshes.iter().enumerate() {
            let is_primary = mi == prim_mi && si == prim_si;
            for k in 0..sm.index_count {
                let idx_val: u16 = if is_primary {
                    sk8_indices.get(k).copied().unwrap_or(0)
                } else {
                    0
                };
                if sm.is_16bit {
                    let p = sm.index_offset + k * 2;
                    bch[p..p + 2].copy_from_slice(&idx_val.to_le_bytes());
                } else {
                    let p = sm.index_offset + k;
                    bch[p] = (idx_val & 0xFF) as u8;
                }
            }
        }
    }

    // Repaint Bicycle diffuse texture(s) into the 4-quadrant Skateboard atlas
    let textures = parse_textures(bch, &hdr, &reloc);
    for tex in textures {
        if !is_mask_or_helper_texture(&tex.name) {
            paint_skateboard_atlas_in_place(bch, &tex, style);
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Player & Vehicle GF1MotionPack Skateboard Animation Patching
// ---------------------------------------------------------------------------

fn read_gf1_bone_names(sub1: &[u8]) -> Option<Vec<String>> {
    let anims_count = read_u32_le(sub1, 0)? as usize;
    if anims_count < 24 || anims_count > 256 || 4 + anims_count * 4 > sub1.len() {
        return None;
    }
    let skel_off = read_u32_le(sub1, 4)? as usize;
    let bones_count = *sub1.get(skel_off)? as usize;
    if bones_count < 2 || bones_count > 256 {
        return None;
    }
    let mut pos = skel_off + 2 + (bones_count - 1) * 3;
    if pos >= sub1.len() {
        return None;
    }
    let mut names = Vec::with_capacity(bones_count);
    names.push("Origin".to_owned());
    for _ in 1..bones_count {
        let start = pos;
        while pos < sub1.len() && sub1[pos] != 0 {
            pos += 1;
        }
        if pos >= sub1.len() {
            return None;
        }
        names.push(std::str::from_utf8(&sub1[start..pos]).ok()?.to_owned());
        pos += 1;
    }
    Some(names)
}

/// Extracts initial/constant channel values `(bone_idx, chan) -> f32` from an existing `GF1Motion`
/// slice (typically Standing Idle `slot[1]`) while leaving untouched `oct == 1` triples omitted.
fn extract_gf1_const_pose(
    data: &[u8],
    start: usize,
    end: usize,
) -> std::collections::BTreeMap<(usize, usize), f32> {
    let mut pose = std::collections::BTreeMap::new();
    if start >= end || end > data.len() || end - start < 8 {
        return pose;
    }
    let slice = &data[start..end];
    let octals_count = u16::from_le_bytes([slice[0], slice[1]]) as usize;
    let frames_count = u16::from_le_bytes([slice[2], slice[3]]);
    if octals_count < 3 || octals_count > 16384 {
        return pose;
    }
    let mut cur = 4usize;
    let mut octals = Vec::with_capacity(octals_count);
    let mut kf_lists_count = 0usize;
    let mut cur_oct = 0u32;
    for i in 0..octals_count {
        if (i & 7) == 0 {
            let Some(b) = slice.get(cur..cur + 3) else {
                return pose;
            };
            cur_oct = (b[0] as u32) | ((b[1] as u32) << 8) | ((b[2] as u32) << 16);
            cur += 3;
        }
        let oct = (cur_oct & 7) as u8;
        cur_oct >>= 3;
        if oct > 5 {
            kf_lists_count += 1;
        }
        octals.push(oct);
    }

    let frame16 = frames_count > 0xFF;
    if frame16 && (cur & 1) != 0 {
        cur += 1;
    }
    let mut kf_lens = Vec::with_capacity(kf_lists_count);
    for _ in 0..kf_lists_count {
        let count = if frame16 {
            let Some(b) = slice.get(cur..cur + 2) else {
                return pose;
            };
            cur += 2;
            u16::from_le_bytes([b[0], b[1]]) as usize
        } else {
            let Some(&v) = slice.get(cur) else {
                return pose;
            };
            cur += 1;
            v as usize
        };
        if count > 4096 {
            return pose;
        }
        let Some(next_cur) = cur.checked_add(count * if frame16 { 2 } else { 1 }) else {
            return pose;
        };
        if next_cur > slice.len() {
            return pose;
        }
        cur = next_cur;
        kf_lens.push(count + 2);
    }
    cur = (cur + 3) & !3;

    let mut kfl_idx = 0usize;
    let mut oct_idx = 2usize;
    let mut elem_idx = 0usize;
    while oct_idx < octals_count {
        let oct = octals[oct_idx];
        oct_idx += 1;
        if oct == 1 {
            elem_idx += 3;
            continue;
        }
        let bone_idx = elem_idx / 9;
        let chan = elem_idx % 9;
        elem_idx += 1;
        match oct {
            0 => {
                pose.insert((bone_idx, chan), 0.0);
            }
            2 => {
                pose.insert((bone_idx, chan), std::f32::consts::FRAC_PI_2);
            }
            3 => {
                pose.insert((bone_idx, chan), std::f32::consts::PI);
            }
            4 => {
                pose.insert((bone_idx, chan), -std::f32::consts::FRAC_PI_2);
            }
            5 => {
                let Some(b) = slice.get(cur..cur + 4) else {
                    break;
                };
                let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                if v.is_finite() {
                    pose.insert((bone_idx, chan), v);
                }
                cur += 4;
            }
            6 => {
                let Some(&n) = kf_lens.get(kfl_idx) else {
                    break;
                };
                kfl_idx += 1;
                let Some(b) = slice.get(cur..cur + n * 4) else {
                    break;
                };
                let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                if v.is_finite() {
                    pose.insert((bone_idx, chan), v);
                }
                cur += n * 4;
            }
            7 => {
                let Some(&n) = kf_lens.get(kfl_idx) else {
                    break;
                };
                kfl_idx += 1;
                let Some(b) = slice.get(cur..cur + n * 8) else {
                    break;
                };
                let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                if v.is_finite() {
                    pose.insert((bone_idx, chan), v);
                }
                cur += n * 8;
            }
            _ => break,
        }
    }
    pose
}

#[derive(Clone)]
enum MotTrackSpec {
    Const(f32),
    Linear(Vec<(u8, f32)>),
}

fn encode_gf1_motion(
    bones_count: usize,
    frames_count: u8,
    tracks: &std::collections::BTreeMap<(usize, usize), MotTrackSpec>,
) -> Vec<u8> {
    let mut octals: Vec<u8> = vec![0, 0];
    let mut kf_interior_lists: Vec<Vec<u8>> = Vec::new();
    let mut float_payload: Vec<f32> = Vec::new();

    for bi in 0..bones_count {
        for base_ch in [0usize, 3, 6] {
            let any_set = (0..3).any(|k| tracks.contains_key(&(bi, base_ch + k)));
            if !any_set {
                octals.push(1);
                continue;
            }
            for ch in base_ch..base_ch + 3 {
                match tracks.get(&(bi, ch)) {
                    None => {
                        octals.push(0);
                    }
                    Some(MotTrackSpec::Const(v)) => {
                        octals.push(5);
                        float_payload.push(*v);
                    }
                    Some(MotTrackSpec::Linear(keys)) => {
                        if keys.len() >= 2 {
                            octals.push(6);
                            let mut interior = Vec::with_capacity(keys.len() - 2);
                            for k in &keys[1..keys.len() - 1] {
                                interior.push(k.0);
                            }
                            kf_interior_lists.push(interior);
                            for k in keys {
                                float_payload.push(k.1);
                            }
                        } else if let Some(first) = keys.first() {
                            octals.push(5);
                            float_payload.push(first.1);
                        } else {
                            octals.push(0);
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    out.extend_from_slice(&(octals.len() as u16).to_le_bytes());
    out.extend_from_slice(&(frames_count as u16).to_le_bytes());
    for chunk in octals.chunks(8) {
        let mut packed = 0u32;
        for (k, &o) in chunk.iter().enumerate() {
            packed |= (o as u32) << (k * 3);
        }
        out.extend_from_slice(&packed.to_le_bytes()[0..3]);
    }
    for interior in &kf_interior_lists {
        out.push(interior.len() as u8);
        out.extend_from_slice(interior);
    }
    while (out.len() & 3) != 0 {
        out.push(0);
    }
    for v in float_payload {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Computes GF1Motion `(rx, ry, rz)` for world-space `LFoot`/`RFoot` IK effectors
/// matching `M_leg * Rz(rz) * Ry(ry) * Rx(rx) = Ry(yaw_rad) * M_leg * Ry(pitch_rad)`
/// where `M_leg = Rz(-pi/2)`. `yaw_rad < 0` turns toes toward `-X` (Regular stance);
/// `pitch_rad = -0.97` is flat on the deck/ground and `-0.50` points toes downward.
fn skate_foot_euler(yaw_rad: f32, pitch_rad: f32) -> (f32, f32, f32) {
    let (sy, cy) = yaw_rad.sin_cos();
    let (sp, cp) = pitch_rad.sin_cos();
    let m00 = cp;
    let m10 = -sy * sp;
    let m20 = -cy * sp;
    let m21 = -sy;
    let m22 = cy * cp;
    let ry = (-m20).clamp(-1.0, 1.0).asin();
    let rx = m21.atan2(m22);
    let rz = m10.atan2(m00);
    (rx, ry, rz)
}

/// Generates 4 custom procedural Skateboarding animations (`slot[7]` Pose-8 Idle,
/// `slot[8]` Kick-Push + Cruise & Carve composite loop, `slot[9]` Ledge Hop / Ollie,
/// `slot[10]` Foot Brake -> Pose-8 Stop) inside a player `GF1MotionPack` (`a/0/2/1[1]`/`[2]`).
pub fn patch_player_skateboard_motions(sub1: &[u8]) -> Option<Vec<u8>> {
    let anims_count = read_u32_le(sub1, 0)? as usize;
    if anims_count != 173 || 4 + anims_count * 4 > sub1.len() {
        return None;
    }
    let bone_names = read_gf1_bone_names(sub1)?;
    let bones_count = bone_names.len();
    let find_bone = |target: &str| -> Option<usize> {
        bone_names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(target))
    };
    let waist = find_bone("Waist")?;
    let lthigh = find_bone("LThigh");
    let rthigh = find_bone("RThigh");
    let lfoot = find_bone("LFoot")?;
    let rfoot = find_bone("RFoot")?;
    let spine1 = find_bone("Spine1");
    let spine2 = find_bone("Spine2");
    let neck = find_bone("Neck");
    let head = find_bone("Head");
    let l_arm = find_bone("LArmA");
    let l_forearm = find_bone("LForeArm");
    let r_arm = find_bone("RArmA");
    let r_forearm = find_bone("RForeArm");

    let mut offs = Vec::with_capacity(anims_count);
    for i in 0..anims_count {
        offs.push(read_u32_le(sub1, 4 + i * 4)? as usize);
    }
    if offs[1] == 0 || offs[1] >= sub1.len() {
        return None;
    }
    let slot1_end = offs
        .iter()
        .copied()
        .filter(|&o| o > offs[1] && o <= sub1.len())
        .min()
        .unwrap_or(sub1.len());

    let base_const = extract_gf1_const_pose(sub1, offs[1], slot1_end);
    let make_tracks = || -> std::collections::BTreeMap<(usize, usize), MotTrackSpec> {
        base_const
            .iter()
            .map(|(&k, &v)| (k, MotTrackSpec::Const(v)))
            .collect()
    };
    let set_const = |m: &mut std::collections::BTreeMap<(usize, usize), MotTrackSpec>,
                     bi_opt: Option<usize>,
                     ch: usize,
                     val: f32| {
        if let Some(bi) = bi_opt {
            m.insert((bi, ch), MotTrackSpec::Const(val));
        }
    };
    let set_lin = |m: &mut std::collections::BTreeMap<(usize, usize), MotTrackSpec>,
                   bi_opt: Option<usize>,
                   ch: usize,
                   keys: Vec<(u8, f32)>| {
        if let Some(bi) = bi_opt {
            m.insert((bi, ch), MotTrackSpec::Linear(keys));
        }
    };
    let set_foot_const = |m: &mut std::collections::BTreeMap<(usize, usize), MotTrackSpec>,
                          bi: usize,
                          yaw_rad: f32,
                          pitch_rad: f32| {
        let (rx, ry, rz) = skate_foot_euler(yaw_rad, pitch_rad);
        m.insert((bi, 3), MotTrackSpec::Const(rx));
        m.insert((bi, 4), MotTrackSpec::Const(ry));
        m.insert((bi, 5), MotTrackSpec::Const(rz));
    };
    let set_foot_lin = |m: &mut std::collections::BTreeMap<(usize, usize), MotTrackSpec>,
                        bi: usize,
                        keys: &[(u8, f32, f32)]| {
        let mut krx = Vec::with_capacity(keys.len());
        let mut kry = Vec::with_capacity(keys.len());
        let mut krz = Vec::with_capacity(keys.len());
        for &(f, yaw, pitch) in keys {
            let (rx, ry, rz) = skate_foot_euler(yaw, pitch);
            krx.push((f, rx));
            kry.push((f, ry));
            krz.push((f, rz));
        }
        m.insert((bi, 3), MotTrackSpec::Linear(krx));
        m.insert((bi, 4), MotTrackSpec::Linear(kry));
        m.insert((bi, 5), MotTrackSpec::Linear(krz));
    };

    // Slot 7: Clean Upright Pose 8 Idle / Stopped (24 frames)
    // Explicitly zero Spine/Neck/Head Ry/Rz so Slot 1's Spine2.Ry=+0.31 backward lean does not persist.
    // RFoot rests nearly side-by-side outside the right board edge (-4.90, 1.60, +0.20) with
    // natural hanging arms (Ry=-0.05) instead of tucked behind the back.
    let mut t7 = make_tracks();
    set_const(&mut t7, Some(waist), 0, -1.45);
    set_lin(&mut t7, Some(waist), 1, vec![(0, 12.65), (12, 12.50), (24, 12.65)]);
    set_const(&mut t7, Some(waist), 2, 0.40);
    set_const(&mut t7, Some(waist), 3, 0.0);
    set_const(&mut t7, Some(waist), 4, -0.04);
    set_const(&mut t7, Some(waist), 5, std::f32::consts::FRAC_PI_2);
    for b in [spine1, spine2, neck, head] {
        set_const(&mut t7, b, 3, 0.0);
        set_const(&mut t7, b, 4, 0.0);
        set_const(&mut t7, b, 5, 0.0);
    }
    set_const(&mut t7, lthigh, 3, 0.0);
    set_const(&mut t7, lthigh, 4, -0.34);
    set_const(&mut t7, lthigh, 5, -0.04);
    set_const(&mut t7, rthigh, 3, 0.0);
    set_const(&mut t7, rthigh, 4, -0.02);
    set_const(&mut t7, rthigh, 5, -0.22);
    set_const(&mut t7, Some(lfoot), 0, 0.10);
    set_const(&mut t7, Some(lfoot), 1, 4.55);
    set_const(&mut t7, Some(lfoot), 2, 1.00);
    set_foot_const(&mut t7, lfoot, 0.0, -0.97);
    set_const(&mut t7, Some(rfoot), 0, -4.90);
    set_const(&mut t7, Some(rfoot), 1, 1.60);
    set_const(&mut t7, Some(rfoot), 2, 0.20);
    set_foot_const(&mut t7, rfoot, -0.15, -0.97);
    set_const(&mut t7, l_arm, 3, -0.05);
    set_const(&mut t7, l_arm, 4, -0.05);
    set_lin(&mut t7, l_arm, 5, vec![(0, -0.78), (12, -0.82), (24, -0.78)]);
    set_const(&mut t7, l_forearm, 4, -0.30);
    set_const(&mut t7, r_arm, 3, 0.05);
    set_const(&mut t7, r_arm, 4, -0.05);
    set_lin(&mut t7, r_arm, 5, vec![(0, 0.70), (12, 0.74), (24, 0.70)]);
    set_const(&mut t7, r_forearm, 4, -0.30);
    let m7 = encode_gf1_motion(bones_count, 24, &t7);

    // Slot 8: Composite Kick-Push (0..24) -> Sideways Cruise & Gentle Carve (28..94) -> Recovery (94..108)
    let mut t8 = make_tracks();
    set_lin(
        &mut t8,
        Some(waist),
        0,
        vec![
            (0, -0.55),
            (6, -0.65),
            (14, -0.55),
            (28, 0.0),
            (46, 0.40),
            (62, 0.0),
            (78, -0.40),
            (94, 0.0),
            (108, -0.55),
        ],
    );
    set_lin(
        &mut t8,
        Some(waist),
        1,
        vec![
            (0, 13.20),
            (6, 12.75),
            (14, 13.05),
            (22, 14.45),
            (28, 14.65),
            (46, 14.32),
            (62, 14.68),
            (78, 14.32),
            (94, 14.65),
            (108, 13.20),
        ],
    );
    set_lin(
        &mut t8,
        Some(waist),
        2,
        vec![(0, 0.15), (10, 0.30), (28, 0.0), (94, 0.0), (108, 0.15)],
    );
    set_lin(
        &mut t8,
        Some(waist),
        3,
        vec![(0, -0.30), (18, -0.30), (28, -1.26), (94, -1.26), (108, -0.30)],
    );
    set_lin(
        &mut t8,
        Some(waist),
        4,
        vec![
            (0, -0.14),
            (8, -0.22),
            (16, -0.18),
            (28, -0.06),
            (94, -0.06),
            (108, -0.14),
        ],
    );
    set_lin(
        &mut t8,
        Some(waist),
        5,
        vec![
            (0, std::f32::consts::FRAC_PI_2),
            (28, std::f32::consts::FRAC_PI_2),
            (46, std::f32::consts::FRAC_PI_2 - 0.08),
            (62, std::f32::consts::FRAC_PI_2),
            (78, std::f32::consts::FRAC_PI_2 + 0.08),
            (94, std::f32::consts::FRAC_PI_2),
            (108, std::f32::consts::FRAC_PI_2),
        ],
    );
    set_lin(
        &mut t8,
        spine1,
        3,
        vec![(0, 0.05), (18, 0.05), (28, 0.04), (94, 0.04), (108, 0.05)],
    );
    set_lin(
        &mut t8,
        spine2,
        3,
        vec![(0, 0.06), (18, 0.06), (28, 0.06), (94, 0.06), (108, 0.06)],
    );
    set_lin(
        &mut t8,
        neck,
        3,
        vec![(0, 0.09), (18, 0.09), (28, 0.44), (94, 0.44), (108, 0.09)],
    );
    set_lin(
        &mut t8,
        head,
        3,
        vec![(0, 0.10), (18, 0.10), (28, 0.72), (94, 0.72), (108, 0.10)],
    );
    set_lin(
        &mut t8,
        lthigh,
        4,
        vec![
            (0, -0.45),
            (6, -0.55),
            (18, -0.46),
            (28, -0.36),
            (94, -0.36),
            (108, -0.45),
        ],
    );
    set_lin(
        &mut t8,
        rthigh,
        4,
        vec![
            (0, -0.18),
            (6, -0.10),
            (14, 0.26),
            (22, 0.06),
            (28, -0.34),
            (94, -0.34),
            (108, -0.18),
        ],
    );
    set_lin(
        &mut t8,
        Some(lfoot),
        0,
        vec![(0, 0.20), (18, 0.20), (28, 0.10), (94, 0.10), (108, 0.20)],
    );
    set_const(&mut t8, Some(lfoot), 1, 4.45);
    set_lin(
        &mut t8,
        Some(lfoot),
        2,
        vec![(0, 2.40), (18, 2.40), (28, 3.35), (94, 3.35), (108, 2.40)],
    );
    set_foot_lin(
        &mut t8,
        lfoot,
        &[
            (0, 0.20, -0.97),
            (18, 0.20, -0.97),
            (28, 0.24, -0.97),
            (94, 0.24, -0.97),
            (108, 0.20, -0.97),
        ],
    );
    set_lin(
        &mut t8,
        Some(rfoot),
        0,
        vec![
            (0, -3.85),
            (6, -4.00),
            (14, -3.95),
            (22, -2.30),
            (28, -0.10),
            (94, -0.10),
            (100, -2.40),
            (108, -3.85),
        ],
    );
    set_lin(
        &mut t8,
        Some(rfoot),
        1,
        vec![
            (0, 3.30),
            (6, 1.60),
            (10, 1.68),
            (14, 3.60),
            (22, 5.20),
            (28, 4.45),
            (94, 4.45),
            (100, 5.05),
            (108, 3.30),
        ],
    );
    set_lin(
        &mut t8,
        Some(rfoot),
        2,
        vec![
            (0, 0.90),
            (6, 0.20),
            (10, -2.50),
            (14, -4.40),
            (22, -3.70),
            (28, -3.35),
            (94, -3.35),
            (100, -2.10),
            (108, 0.90),
        ],
    );
    set_foot_lin(
        &mut t8,
        rfoot,
        &[
            (0, 0.15, -0.82),
            (6, 0.15, -0.97),
            (10, 0.15, -0.85),
            (14, 0.12, -0.52),
            (22, 0.05, -0.75),
            (28, 0.0, -0.97),
            (94, 0.0, -0.97),
            (100, 0.08, -0.80),
            (108, 0.15, -0.82),
        ],
    );
    set_lin(
        &mut t8,
        l_arm,
        3,
        vec![(0, 0.22), (14, -0.48), (28, -0.05), (94, -0.05), (108, 0.22)],
    );
    set_lin(
        &mut t8,
        l_arm,
        5,
        vec![
            (0, -0.60),
            (14, -0.48),
            (28, -0.52),
            (46, -0.44),
            (62, -0.52),
            (78, -0.60),
            (94, -0.52),
            (108, -0.60),
        ],
    );
    set_lin(
        &mut t8,
        l_forearm,
        4,
        vec![(0, -0.45), (14, -0.85), (28, -0.35), (94, -0.35), (108, -0.45)],
    );
    set_lin(
        &mut t8,
        r_arm,
        3,
        vec![(0, 0.28), (14, -0.52), (28, 0.05), (94, 0.05), (108, 0.28)],
    );
    set_lin(
        &mut t8,
        r_arm,
        5,
        vec![
            (0, 0.36),
            (14, 0.30),
            (28, 0.34),
            (46, 0.42),
            (62, 0.34),
            (78, 0.26),
            (94, 0.34),
            (108, 0.36),
        ],
    );
    set_lin(
        &mut t8,
        r_forearm,
        4,
        vec![(0, -0.50), (14, -0.65), (28, -0.40), (94, -0.40), (108, -0.50)],
    );
    let m8 = encode_gf1_motion(bones_count, 108, &t8);

    // Slot 9: Skateboard Ledge Hop / Ollie (16 frames)
    let mut t9 = make_tracks();
    set_const(&mut t9, Some(waist), 0, 0.0);
    set_lin(&mut t9, Some(waist), 1, vec![(0, 14.10), (8, 16.60), (16, 14.65)]);
    set_const(&mut t9, Some(waist), 2, 0.0);
    set_const(&mut t9, Some(waist), 3, -1.26);
    set_const(&mut t9, Some(waist), 4, -0.10);
    set_const(&mut t9, Some(waist), 5, std::f32::consts::FRAC_PI_2);
    set_const(&mut t9, spine1, 3, 0.04);
    set_const(&mut t9, spine2, 3, 0.06);
    set_const(&mut t9, neck, 3, 0.44);
    set_const(&mut t9, head, 3, 0.72);
    set_lin(&mut t9, lthigh, 4, vec![(0, -0.44), (8, -0.64), (16, -0.36)]);
    set_lin(&mut t9, rthigh, 4, vec![(0, -0.42), (8, -0.62), (16, -0.34)]);
    set_const(&mut t9, Some(lfoot), 0, 0.10);
    set_lin(&mut t9, Some(lfoot), 1, vec![(0, 4.45), (8, 5.95), (16, 4.45)]);
    set_const(&mut t9, Some(lfoot), 2, 3.35);
    set_foot_const(&mut t9, lfoot, 0.24, -0.97);
    set_const(&mut t9, Some(rfoot), 0, -0.10);
    set_lin(&mut t9, Some(rfoot), 1, vec![(0, 4.45), (8, 5.65), (16, 4.45)]);
    set_const(&mut t9, Some(rfoot), 2, -3.35);
    set_foot_const(&mut t9, rfoot, 0.0, -0.97);
    set_const(&mut t9, l_arm, 5, -0.34);
    set_const(&mut t9, l_forearm, 4, -0.38);
    set_const(&mut t9, r_arm, 5, 0.20);
    set_const(&mut t9, r_forearm, 4, -0.42);
    let m9 = encode_gf1_motion(bones_count, 16, &t9);

    // Slot 10: Skateboard Foot Brake -> Upright Pose 8 Stop Transition (24 frames)
    let mut t10 = make_tracks();
    set_lin(&mut t10, Some(waist), 0, vec![(0, 0.0), (8, -1.05), (24, -1.45)]);
    set_lin(&mut t10, Some(waist), 1, vec![(0, 14.65), (8, 12.80), (24, 12.65)]);
    set_lin(&mut t10, Some(waist), 2, vec![(0, 0.0), (8, -0.10), (24, 0.40)]);
    set_lin(&mut t10, Some(waist), 3, vec![(0, -1.26), (8, -0.35), (24, 0.0)]);
    set_lin(&mut t10, Some(waist), 4, vec![(0, -0.06), (8, 0.04), (24, -0.04)]);
    set_const(&mut t10, Some(waist), 5, std::f32::consts::FRAC_PI_2);
    set_lin(&mut t10, spine1, 3, vec![(0, 0.04), (8, 0.02), (24, 0.0)]);
    set_lin(&mut t10, spine2, 3, vec![(0, 0.06), (8, 0.03), (24, 0.0)]);
    set_lin(&mut t10, neck, 3, vec![(0, 0.44), (8, 0.14), (24, 0.0)]);
    set_lin(&mut t10, head, 3, vec![(0, 0.72), (8, 0.16), (24, 0.0)]);
    for b in [spine1, spine2, neck, head] {
        set_const(&mut t10, b, 4, 0.0);
        set_const(&mut t10, b, 5, 0.0);
    }
    set_lin(&mut t10, lthigh, 4, vec![(0, -0.36), (8, -0.38), (24, -0.34)]);
    set_lin(&mut t10, rthigh, 4, vec![(0, -0.34), (8, 0.08), (24, -0.02)]);
    set_lin(&mut t10, rthigh, 5, vec![(0, 0.0), (8, -0.18), (24, -0.22)]);
    set_lin(&mut t10, Some(lfoot), 0, vec![(0, 0.10), (8, 0.10), (24, 0.10)]);
    set_lin(&mut t10, Some(lfoot), 1, vec![(0, 4.45), (24, 4.55)]);
    set_lin(&mut t10, Some(lfoot), 2, vec![(0, 3.35), (8, 1.80), (24, 1.00)]);
    set_foot_lin(
        &mut t10,
        lfoot,
        &[(0, 0.24, -0.97), (8, 0.10, -0.97), (24, 0.0, -0.97)],
    );
    set_lin(
        &mut t10,
        Some(rfoot),
        0,
        vec![(0, -0.10), (4, -3.40), (8, -4.90), (16, -4.90), (24, -4.90)],
    );
    set_lin(
        &mut t10,
        Some(rfoot),
        1,
        vec![(0, 4.45), (4, 4.10), (8, 1.60), (16, 1.60), (24, 1.60)],
    );
    set_lin(
        &mut t10,
        Some(rfoot),
        2,
        vec![(0, -3.35), (4, -2.90), (8, -1.90), (16, -0.60), (24, 0.20)],
    );
    set_foot_lin(
        &mut t10,
        rfoot,
        &[
            (0, 0.0, -0.97),
            (4, 0.0, -0.90),
            (8, -0.10, -0.88),
            (16, -0.13, -0.94),
            (24, -0.15, -0.97),
        ],
    );
    set_lin(&mut t10, l_arm, 3, vec![(0, -0.05), (24, -0.05)]);
    set_lin(&mut t10, l_arm, 4, vec![(0, 0.05), (24, -0.05)]);
    set_lin(&mut t10, l_arm, 5, vec![(0, -0.52), (8, -0.68), (24, -0.78)]);
    set_lin(&mut t10, l_forearm, 4, vec![(0, -0.35), (24, -0.30)]);
    set_lin(&mut t10, r_arm, 3, vec![(0, 0.05), (24, 0.05)]);
    set_lin(&mut t10, r_arm, 4, vec![(0, 0.05), (24, -0.05)]);
    set_lin(&mut t10, r_arm, 5, vec![(0, 0.34), (8, 0.56), (24, 0.70)]);
    set_lin(&mut t10, r_forearm, 4, vec![(0, -0.40), (24, -0.30)]);
    let m10 = encode_gf1_motion(bones_count, 24, &t10);

    let mut out = sub1.to_vec();
    for (slot, blob) in [(7usize, m7), (8, m8), (9, m9), (10, m10)] {
        while (out.len() & 3) != 0 {
            out.push(0);
        }
        let new_off = out.len() as u32;
        out.extend_from_slice(&blob);
        let p = 4 + slot * 4;
        out[p..p + 4].copy_from_slice(&new_off.to_le_bytes());
    }
    Some(out)
}

fn stabilize_vehicle_skateboard_motions(sub1: &[u8]) -> Option<Vec<u8>> {
    let anims_count = read_u32_le(sub1, 0)? as usize;
    if anims_count != 173 || 4 + anims_count * 4 > sub1.len() {
        return None;
    }
    let bone_names = read_gf1_bone_names(sub1)?;
    let bones_count = bone_names.len();
    let mut offs = Vec::with_capacity(anims_count);
    for i in 0..anims_count {
        offs.push(read_u32_le(sub1, 4 + i * 4)? as usize);
    }
    // Vehicle slot[8] frame 0 is the exact upright, centered, level riding pose (slot[7] is
    // the tilted kickstand-parked bicycle pose that yaws the board ~16 deg crooked).
    let src_off = if offs[8] != 0 && offs[8] < sub1.len() {
        offs[8]
    } else if offs[7] != 0 && offs[7] < sub1.len() {
        offs[7]
    } else {
        return None;
    };
    let src_end = offs
        .iter()
        .copied()
        .filter(|&o| o > src_off && o <= sub1.len())
        .min()
        .unwrap_or(sub1.len());
    let upright_const = extract_gf1_const_pose(sub1, src_off, src_end);
    let tracks: std::collections::BTreeMap<(usize, usize), MotTrackSpec> = upright_const
        .iter()
        .map(|(&k, &v)| (k, MotTrackSpec::Const(v)))
        .collect();
    let level_blob = encode_gf1_motion(bones_count, 1, &tracks);
    let mut out = sub1.to_vec();
    while (out.len() & 3) != 0 {
        out.push(0);
    }
    let new_off = out.len() as u32;
    out.extend_from_slice(&level_blob);
    for slot in [7usize, 8, 9, 10] {
        let p = 4 + slot * 4;
        out[p..p + 4].copy_from_slice(&new_off.to_le_bytes());
    }
    Some(out)
}

fn repack_mm_container(raw: &[u8], replace_sub1: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < 12 || &raw[0..2] != b"MM" {
        return None;
    }
    let count = u16::from_le_bytes([raw[2], raw[3]]) as usize;
    if count < 2 || count > 16 || 4 + (count + 1) * 4 > raw.len() {
        return None;
    }
    let mut subs: Vec<&[u8]> = Vec::with_capacity(count);
    for i in 0..count {
        let s = read_u32_le(raw, 4 + i * 4)? as usize;
        let e = read_u32_le(raw, 4 + (i + 1) * 4)? as usize;
        if s > e || e > raw.len() {
            return None;
        }
        subs.push(&raw[s..e]);
    }
    let hdr_len = (4 + (count + 1) * 4 + 0x7F) & !0x7F;
    let mut out = vec![0u8; hdr_len];
    out[0..2].copy_from_slice(b"MM");
    out[2..4].copy_from_slice(&(count as u16).to_le_bytes());
    for i in 0..count {
        let start = out.len() as u32;
        let p = 4 + i * 4;
        out[p..p + 4].copy_from_slice(&start.to_le_bytes());
        if i == 1 {
            out.extend_from_slice(replace_sub1);
        } else {
            out.extend_from_slice(subs[i]);
        }
        while (out.len() & 0x7F) != 0 {
            out.push(0);
        }
    }
    let total = out.len() as u32;
    let ep = 4 + count * 4;
    out[ep..ep + 4].copy_from_slice(&total.to_le_bytes());
    Some(out)
}

fn apply_skateboard_mm_motions(buf: Vec<u8>, skateboard_patched: &mut bool) -> Vec<u8> {
    if buf.len() < 16 || &buf[0..2] != b"MM" {
        return buf;
    }
    let count = u16::from_le_bytes([buf[2], buf[3]]) as usize;
    if !(2..=8).contains(&count) || 4 + (count + 1) * 4 > buf.len() {
        return buf;
    }
    let (Some(s0), Some(e0), Some(s1), Some(e1)) = (
        read_u32_le(&buf, 4).map(|v| v as usize),
        read_u32_le(&buf, 8).map(|v| v as usize),
        read_u32_le(&buf, 8).map(|v| v as usize),
        read_u32_le(&buf, 12).map(|v| v as usize),
    ) else {
        return buf;
    };
    if s0 > e0 || s1 > e1 || e1 > buf.len() {
        return buf;
    }
    let sub0 = &buf[s0..e0];
    let sub1 = &buf[s1..e1];
    let replacement = if sub1.len() > 200_000 {
        patch_player_skateboard_motions(sub1)
    } else if is_bicycle_bch(sub0) {
        stabilize_vehicle_skateboard_motions(sub1)
    } else {
        None
    };
    if let Some(new_sub1) = replacement {
        if let Some(repacked) = repack_mm_container(&buf, &new_sub1) {
            *skateboard_patched = true;
            return repacked;
        }
    }
    buf
}

// ---------------------------------------------------------------------------
// GARC Entry Dispatch (Handles Raw BCH, GF Containers, & LZ11 Compression)
// ---------------------------------------------------------------------------

fn transform_decompressed_entry(
    buf: &mut [u8],
    custom_boy: bool,
    skateboard: bool,
    skateboard_style: SkateboardStyle,
    patched_textures: &mut Vec<String>,
    skateboard_patched: &mut bool,
) -> bool {
    let mut changed = false;
    for (s, e) in find_bch_ranges(buf) {
        let bch = &mut buf[s..e];
        if custom_boy {
            let hits = patch_bch_custom_boy_textures(bch);
            if !hits.is_empty() {
                patched_textures.extend(hits);
                changed = true;
            }
        }
        if skateboard && is_bicycle_bch(bch) {
            match patch_bch_bicycle_to_skateboard(bch, skateboard_style) {
                Ok(()) => {
                    *skateboard_patched = true;
                    changed = true;
                }
                Err(err) => {
                    log::warn!("Skateboard BCH mesh skipped ({s}..{e}): {err}");
                }
            }
        }
    }
    changed
}

/// Processes one raw GARC sub-entry (handling LZ11 compression, GameFreak mini-containers, and raw BCH).
/// Returns `Some((new_entry_bytes, patched_tex_names, skateboard_matched))` if mutated.
pub fn process_garc_entry(
    entry: &[u8],
    custom_boy: bool,
    skateboard: bool,
    skateboard_style: SkateboardStyle,
) -> Option<(Vec<u8>, Vec<String>, bool)> {
    let mut patched_textures = Vec::new();
    let mut skateboard_patched = false;

    if entry.first() == Some(&0x11) {
        // Quick heuristic before expensive decompression: 24-bit output len <= 6 MiB
        if entry.len() >= 8 {
            let out_len = (entry[1] as usize) | ((entry[2] as usize) << 8) | ((entry[3] as usize) << 16);
            if out_len >= 64 && out_len <= 6 * 1024 * 1024 {
                if let Some(decomp) = decompress_lz11(entry, 6 * 1024 * 1024) {
                    let mut mm_changed = false;
                    let mut decomp = if skateboard {
                        let was_len = decomp.len();
                        let res = apply_skateboard_mm_motions(decomp, &mut mm_changed);
                        if mm_changed || res.len() != was_len {
                            skateboard_patched = true;
                        }
                        res
                    } else {
                        decomp
                    };
                    let bch_changed = transform_decompressed_entry(
                        &mut decomp,
                        custom_boy,
                        skateboard,
                        skateboard_style,
                        &mut patched_textures,
                        &mut skateboard_patched,
                    );
                    if mm_changed || bch_changed {
                        let recomp = compress_lz11(&decomp);
                        return Some((recomp, patched_textures, skateboard_patched));
                    }
                }
            }
        }
        return None;
    }

    if !find_bch_ranges(entry).is_empty() || (skateboard && entry.starts_with(b"MM")) {
        let owned_raw = entry.to_vec();
        let mut mm_changed = false;
        let mut owned = if skateboard {
            apply_skateboard_mm_motions(owned_raw, &mut mm_changed)
        } else {
            owned_raw
        };
        if mm_changed {
            skateboard_patched = true;
        }
        let bch_changed = transform_decompressed_entry(
            &mut owned,
            custom_boy,
            skateboard,
            skateboard_style,
            &mut patched_textures,
            &mut skateboard_patched,
        );
        if mm_changed || bch_changed {
            return Some((owned, patched_textures, skateboard_patched));
        }
    }
    None
}

fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

// ---------------------------------------------------------------------------
// Read-Only BCH Model, Texture & `pmXXXX_YY` Metadata Extractor (Phase 4B)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ExtractedBchMesh {
    pub material_tex_name: String,
    pub is_fx_overlay: bool,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub wrap_s: u8,
    pub wrap_t: u8,
    pub alpha_blend: bool,
    pub alpha_mask_tex_name: String,
    pub alpha_mask_uvs: Vec<[f32; 2]>,
    pub alpha_mask_wrap_s: u8,
    pub alpha_mask_wrap_t: u8,
}

#[derive(Debug, Clone)]
pub struct BchBone {
    pub name: String,
    pub flags: u32,
    pub parent: i16,
    pub scale: [f32; 3],
    pub rotation: [f32; 3],
    pub translation: [f32; 3],
    pub inv_bind: [f32; 12],
}

#[derive(Debug, Clone)]
pub struct ExtractedSkinnedSubMesh {
    pub skinning: u8,
    pub bone_palette: Vec<u16>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct ExtractedSkinnedMesh {
    pub material_tex_name: String,
    pub is_fx_overlay: bool,
    pub bind_positions: Vec<[f32; 3]>,
    pub bind_normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub bone_indices: Vec<[u8; 4]>,
    pub bone_weights: Vec<[f32; 4]>,
    pub weight_elements: u8,
    pub submeshes: Vec<ExtractedSkinnedSubMesh>,
    pub wrap_s: u8,
    pub wrap_t: u8,
    pub alpha_blend: bool,
    pub alpha_mask_tex_name: String,
    pub alpha_mask_uvs: Vec<[f32; 2]>,
    pub alpha_mask_wrap_s: u8,
    pub alpha_mask_wrap_t: u8,
}

#[derive(Debug, Clone)]
pub struct ExtractedBchSkinnedModel {
    pub bones: Vec<BchBone>,
    pub meshes: Vec<ExtractedSkinnedMesh>,
}

/// Skinned mesh paired with BCH mesh-node metadata (`node_index`, `visible`) for modular
/// multi-part character assembly (face, hair hat-on/hat-off, clothes).
#[derive(Debug, Clone)]
pub struct ExtractedSkinnedPartMesh {
    pub mesh: ExtractedSkinnedMesh,
    pub node_index: u16,
    pub visible: bool,
}

#[derive(Debug, Clone)]
pub struct ExtractedBchSkinnedParts {
    pub bones: Vec<BchBone>,
    pub parts: Vec<ExtractedSkinnedPartMesh>,
}

#[derive(Debug, Clone)]
pub struct ExtractedMapBchMesh {
    pub material_name: String,
    pub material_tex_name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub wrap_s: u8,
    pub wrap_t: u8,
    pub is_additive: bool,
    pub is_subtractive: bool,
    pub depth_write: bool,
}

#[derive(Debug, Clone)]
struct ExtractedMaterialInfo {
    mat_name: String,
    tex_name: String,
    src_coord: u8,
    uv_mat: [f32; 6],
    wrap_s: u8,
    wrap_t: u8,
    alpha_blend: bool,
    alpha_mask_tex_name: String,
    alpha_mask_src_coord: u8,
    alpha_mask_uv_mat: [f32; 6],
    alpha_mask_wrap_s: u8,
    alpha_mask_wrap_t: u8,
    is_additive: bool,
    is_subtractive: bool,
    depth_write: bool,
}

fn read_f32_le(data: &[u8], off: usize) -> Option<f32> {
    let b = data.get(off..off + 4)?;
    Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn sanitize_wrap(w: u8) -> u8 {
    let w = w & 7;
    if w == 1 {
        0 // Border color unsupported -> ClampToEdge
    } else if w > 3 {
        2 // Repeat
    } else {
        w
    }
}

fn compute_coord_uv_matrix(packed: u32, sx: f32, sy: f32, rot: f32, tx: f32, ty: f32) -> [f32; 6] {
    if !sx.is_finite() || !sy.is_finite() || !rot.is_finite() || !tx.is_finite() || !ty.is_finite() {
        return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    }
    if (sx - 1.0).abs() < 1e-6
        && (sy - 1.0).abs() < 1e-6
        && rot.abs() < 1e-6
        && tx.abs() < 1e-6
        && ty.abs() < 1e-6
    {
        return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    }
    let transform_type = (packed >> 8) & 0xFF;
    let (sa, ca) = rot.sin_cos();
    let (m00, m01) = (sx * ca, sx * -sa);
    let (m10, m11) = (sy * sa, sy * ca);
    let (m02, m12) = match transform_type {
        0 => (
            sx * ((0.5 * sa - 0.5 * ca) + 0.5 - tx),
            sy * ((0.5 * -sa - 0.5 * ca) + 0.5 - ty),
        ),
        1 => (sx * (-ca * tx - sa * ty), sy * (sa * tx - ca * ty)),
        _ => (
            sx * ca * (-tx - 0.5) - sx * sa * (ty - 0.5) + 0.5,
            sy * sa * (-tx - 0.5) + sy * ca * (ty - 0.5) + 0.5,
        ),
    };
    [m00, m01, m02, m10, m11, m12]
}

fn parse_model_materials(
    bch: &[u8],
    hdr: &BchHeader,
    reloc: &HashMap<u32, u32>,
    model_struct: usize,
) -> Vec<ExtractedMaterialInfo> {
    let mut mats = Vec::new();
    let Some(mats_ptr) = hdr.ptr(bch, reloc, model_struct + 0x34) else {
        return mats;
    };
    let Some(count) = read_u32_le(bch, model_struct + 0x38) else {
        return mats;
    };
    let (stride, tex0_off, name_off) = if hdr.bc >= 0x21 {
        (0x2Cusize, 0x1Cusize, 0x28usize)
    } else {
        (0x58usize, 0x48usize, 0x54usize)
    };
    for i in 0..(count as usize).min(256) {
        let entry = mats_ptr as usize + i * stride;
        if entry + stride > bch.len() {
            break;
        }
        let mat_name = hdr.read_cstr(bch, reloc, entry + name_off);
        let tex_names = [
            hdr.read_cstr(bch, reloc, entry + tex0_off),
            hdr.read_cstr(bch, reloc, entry + tex0_off + 4),
            hdr.read_cstr(bch, reloc, entry + tex0_off + 8),
        ];

        let mut unit_wraps: [(u8, u8); 3] = [(2, 2); 3];
        let mut mappings: [u8; 3] = [0; 3];
        let mut coords: [[f32; 5]; 3] = [[1.0, 1.0, 0.0, 0.0, 0.0]; 3];
        let mut coord_packed: [u32; 3] = [0; 3];
        let mut tev0_unit: Option<usize> = None;
        let mut blend_enabled = false;
        let mut blend_func: u32 = 0;
        let mut depth_write = true;
        let mut tev_src = [0u32; 6];
        let mut tev_op = [0u32; 6];
        let mut tev_comb = [0u32; 6];

        let mappers_base: Option<usize> = if hdr.bc < 0x21 {
            Some(entry + 0x18)
        } else {
            hdr.ptr(bch, reloc, entry + 0x18).map(|p| p as usize)
        };
        let mut mapper_has_wrap = [false; 3];
        if let Some(base) = mappers_base {
            for u in 0..3usize {
                let m_off = base + u * 16;
                if m_off + 16 <= bch.len() && bch[m_off..m_off + 16].iter().any(|&b| b != 0) {
                    unit_wraps[u] = (sanitize_wrap(bch[m_off + 1]), sanitize_wrap(bch[m_off + 2]));
                    mapper_has_wrap[u] = true;
                }
            }
        }
        // TexCommands (+0x10 ptr, +0x14 words) fallback ONLY when H3DTextureMapper is absent/zeroed;
        // SPICA/GF BCHs store a dummy `0x2220` (Repeat/Repeat) placeholder here while real wraps live in H3DTextureMapper.
        if let (Some(tc_ptr), Some(tc_len)) = (
            hdr.ptr(bch, reloc, entry + 0x10),
            read_u32_le(bch, entry + 0x14),
        ) {
            let mut reg_vals = [0u32; 3];
            let mut reg_masks = [0u32; 3];
            for cmd in parse_pica_commands(bch, tc_ptr as usize, tc_len as usize) {
                let unit = match cmd.reg {
                    0x0083 => Some(0usize),
                    0x0093 => Some(1usize),
                    0x009B => Some(2usize),
                    _ => None,
                };
                if let Some(u) = unit {
                    reg_vals[u] = (reg_vals[u] & !cmd.mask) | (cmd.param & cmd.mask);
                    reg_masks[u] |= cmd.mask;
                }
            }
            for u in 0..3 {
                if !mapper_has_wrap[u] && (reg_masks[u] & 0x0000_FF00) != 0 {
                    let wt = sanitize_wrap(((reg_vals[u] >> 8) & 7) as u8);
                    let ws = sanitize_wrap(((reg_vals[u] >> 12) & 7) as u8);
                    unit_wraps[u] = (ws, wt);
                }
            }
        }
        // MaterialParams: TextureCoordinators at +12 + u*24 and FragmentCommands at +0xC8
        if let Some(params_ptr) = hdr.ptr(bch, reloc, entry) {
            let p = params_ptr as usize;
            if p + 0xD0 <= bch.len() {
                for u in 0..3usize {
                    let c_off = p + 12 + u * 24;
                    if let (Some(pk), Some(sx), Some(sy), Some(rot), Some(tx), Some(ty)) = (
                        read_u32_le(bch, c_off),
                        read_f32_le(bch, c_off + 4),
                        read_f32_le(bch, c_off + 8),
                        read_f32_le(bch, c_off + 12),
                        read_f32_le(bch, c_off + 16),
                        read_f32_le(bch, c_off + 20),
                    ) {
                        coord_packed[u] = pk;
                        mappings[u] = ((pk >> 16) & 0xFF) as u8;
                        coords[u] = [sx, sy, rot, tx, ty];
                    }
                }
                if let (Some(fc_ptr), Some(fc_len)) = (
                    hdr.ptr(bch, reloc, p + 0xC8),
                    read_u32_le(bch, p + 0xCC),
                ) {
                    for cmd in parse_pica_commands(bch, fc_ptr as usize, fc_len as usize) {
                        match cmd.reg {
                            0x00C0 => {
                                let rgb0 = cmd.param & 0xF;
                                let rgb1 = (cmd.param >> 4) & 0xF;
                                if (3..=5).contains(&rgb0) {
                                    tev0_unit = Some((rgb0 - 3) as usize);
                                } else if (3..=5).contains(&rgb1) {
                                    tev0_unit = Some((rgb1 - 3) as usize);
                                }
                            }
                            0x0100 => {
                                if (cmd.mask & 0x0000_FF00) != 0 {
                                    blend_enabled = ((cmd.param >> 8) & 1) != 0;
                                }
                            }
                            0x0101 => {
                                blend_func = (blend_func & !cmd.mask) | (cmd.param & cmd.mask);
                            }
                            0x0107 => {
                                if (cmd.mask & 0x0000_F000) != 0 {
                                    depth_write = (cmd.param & (1 << 12)) != 0;
                                }
                            }
                            _ => {
                                const STAGE_BASES: [u16; 6] =
                                    [0x00C0, 0x00C8, 0x00D0, 0x00D8, 0x00F0, 0x00F8];
                                for (si, &sb) in STAGE_BASES.iter().enumerate() {
                                    if cmd.reg == sb {
                                        tev_src[si] =
                                            (tev_src[si] & !cmd.mask) | (cmd.param & cmd.mask);
                                    } else if cmd.reg == sb + 1 {
                                        tev_op[si] =
                                            (tev_op[si] & !cmd.mask) | (cmd.param & cmd.mask);
                                    } else if cmd.reg == sb + 2 {
                                        tev_comb[si] =
                                            (tev_comb[si] & !cmd.mask) | (cmd.param & cmd.mask);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let is_good_unit = |u: usize| {
            mappings[u] == 0 && !tex_names[u].is_empty() && !is_mask_or_helper_texture(&tex_names[u])
        };
        let picked_unit = (0..3)
            .find(|&u| is_good_unit(u))
            .or_else(|| tev0_unit.filter(|&u| u < 3 && is_good_unit(u)))
            .or_else(|| (0..3).find(|&u| !tex_names[u].is_empty() && !is_mask_or_helper_texture(&tex_names[u])))
            .unwrap_or(0);

        let uv_mat = compute_coord_uv_matrix(
            coord_packed[picked_unit],
            coords[picked_unit][0],
            coords[picked_unit][1],
            coords[picked_unit][2],
            coords[picked_unit][3],
            coords[picked_unit][4],
        );
        let (wrap_s, wrap_t) = unit_wraps[picked_unit];
        let src_coord = (coord_packed[picked_unit] & 0xFF).min(2) as u8;
        let rgb_eq = blend_func & 7;
        let rgb_src = (blend_func >> 16) & 0xF;
        let rgb_dst = (blend_func >> 20) & 0xF;
        let is_additive = blend_enabled && rgb_eq == 0 && rgb_dst == 1;
        let is_subtractive = blend_enabled && (rgb_eq == 1 || rgb_eq == 2);
        let alpha_blend = blend_enabled && rgb_eq == 0 && rgb_src == 6 && rgb_dst == 7;

        let mut alpha_mask_unit: Option<usize> = None;
        if alpha_blend {
            let valid_mask_unit = |src: u32| -> Option<usize> {
                if !(3..=5).contains(&src) {
                    return None;
                }
                let u = (src - 3) as usize;
                if u == picked_unit
                    || tex_names[u].is_empty()
                    || tex_names[u].eq_ignore_ascii_case("DummyTex")
                    || tex_names[u].eq_ignore_ascii_case("DummyTex_Black")
                {
                    return None;
                }
                Some(u)
            };
            for si in 0..6 {
                let ac = (tev_comb[si] >> 16) & 0xF;
                let as0 = (tev_src[si] >> 16) & 0xF;
                let as1 = (tev_src[si] >> 20) & 0xF;
                let ao0 = (tev_op[si] >> 12) & 0x7;
                let ao1 = (tev_op[si] >> 16) & 0x7;
                if ac == 1 && ao0 == 0 && ao1 == 0 {
                    // Modulate: prefer an explicit helper/mask texture unit, otherwise operand 1 then 0
                    let u0 = valid_mask_unit(as0);
                    let u1 = valid_mask_unit(as1);
                    let picked = u1
                        .filter(|&u| is_mask_or_helper_texture(&tex_names[u]))
                        .or_else(|| u0.filter(|&u| is_mask_or_helper_texture(&tex_names[u])))
                        .or(u1)
                        .or(u0);
                    if picked.is_some() {
                        alpha_mask_unit = picked;
                    }
                } else if ac == 0 && ao0 == 0 {
                    if let Some(u) = valid_mask_unit(as0) {
                        alpha_mask_unit = Some(u);
                    }
                }
            }
        }
        let (
            alpha_mask_tex_name,
            alpha_mask_src_coord,
            alpha_mask_uv_mat,
            alpha_mask_wrap_s,
            alpha_mask_wrap_t,
        ) = if let Some(mu) = alpha_mask_unit {
            let m_uv = compute_coord_uv_matrix(
                coord_packed[mu],
                coords[mu][0],
                coords[mu][1],
                coords[mu][2],
                coords[mu][3],
                coords[mu][4],
            );
            let (m_ws, m_wt) = unit_wraps[mu];
            let m_src = (coord_packed[mu] & 0xFF).min(2) as u8;
            (tex_names[mu].clone(), m_src, m_uv, m_ws, m_wt)
        } else {
            (String::new(), 0, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0], 2, 2)
        };

        mats.push(ExtractedMaterialInfo {
            mat_name,
            tex_name: tex_names[picked_unit].clone(),
            src_coord,
            uv_mat,
            wrap_s,
            wrap_t,
            alpha_blend,
            alpha_mask_tex_name,
            alpha_mask_src_coord,
            alpha_mask_uv_mat,
            alpha_mask_wrap_s,
            alpha_mask_wrap_t,
            is_additive,
            is_subtractive,
            depth_write,
        });
    }
    mats
}

pub(crate) fn mul_3x4(a: &[f32; 12], b: &[f32; 12]) -> [f32; 12] {
    let mut out = [0.0f32; 12];
    for r in 0..3 {
        for c in 0..4 {
            let mut v = if c == 3 { a[r * 4 + 3] } else { 0.0 };
            for j in 0..3 {
                v += a[r * 4 + j] * b[j * 4 + c];
            }
            out[r * 4 + c] = v;
        }
    }
    out
}

pub(crate) fn trs_to_3x4(scale: [f32; 3], rotation: [f32; 3], translation: [f32; 3]) -> [f32; 12] {
    let (sx_r, cx_r) = rotation[0].sin_cos();
    let (sy_r, cy_r) = rotation[1].sin_cos();
    let (sz_r, cz_r) = rotation[2].sin_cos();
    let rx_m = [1.0, 0.0, 0.0, 0.0, 0.0, cx_r, -sx_r, 0.0, 0.0, sx_r, cx_r, 0.0];
    let ry_m = [cy_r, 0.0, sy_r, 0.0, 0.0, 1.0, 0.0, 0.0, -sy_r, 0.0, cy_r, 0.0];
    let rz_m = [cz_r, -sz_r, 0.0, 0.0, sz_r, cz_r, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let sc_m = [scale[0], 0.0, 0.0, 0.0, 0.0, scale[1], 0.0, 0.0, 0.0, 0.0, scale[2], 0.0];
    let mut local = mul_3x4(&mul_3x4(&mul_3x4(&rz_m, &ry_m), &rx_m), &sc_m);
    local[3] = translation[0];
    local[7] = translation[1];
    local[11] = translation[2];
    local
}

fn parse_model_bones(
    bch: &[u8],
    hdr: &BchHeader,
    reloc: &HashMap<u32, u32>,
    model_struct: usize,
) -> Vec<BchBone> {
    if hdr.bc < 7 || hdr.bc > 0x20 {
        return Vec::new();
    }
    let Some(bones_ptr) = hdr.ptr(bch, reloc, model_struct + 0x70) else {
        return Vec::new();
    };
    let Some(bone_count) = read_u32_le(bch, model_struct + 0x74) else {
        return Vec::new();
    };
    let n = (bone_count as usize).min(256);
    let mut bones = Vec::with_capacity(n);
    for i in 0..n {
        let off = bones_ptr as usize + i * 100;
        if off + 0x60 > bch.len() {
            break;
        }
        let flags = read_u32_le(bch, off).unwrap_or(0);
        let parent = i16::from_le_bytes([bch[off + 4], bch[off + 5]]);
        let scale = [
            read_f32_le(bch, off + 8).unwrap_or(1.0),
            read_f32_le(bch, off + 12).unwrap_or(1.0),
            read_f32_le(bch, off + 16).unwrap_or(1.0),
        ];
        let rotation = [
            read_f32_le(bch, off + 20).unwrap_or(0.0),
            read_f32_le(bch, off + 24).unwrap_or(0.0),
            read_f32_le(bch, off + 28).unwrap_or(0.0),
        ];
        let translation = [
            read_f32_le(bch, off + 32).unwrap_or(0.0),
            read_f32_le(bch, off + 36).unwrap_or(0.0),
            read_f32_le(bch, off + 40).unwrap_or(0.0),
        ];
        let mut inv_bind = [
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0,
        ];
        for (j, slot) in inv_bind.iter_mut().enumerate() {
            *slot = read_f32_le(bch, off + 0x2C + j * 4).unwrap_or(*slot);
        }
        let name = hdr.read_cstr(bch, reloc, off + 0x5C);
        bones.push(BchBone {
            name,
            flags,
            parent,
            scale,
            rotation,
            translation,
            inv_bind,
        });
    }
    bones
}

fn parse_model_rest_bones(
    bch: &[u8],
    hdr: &BchHeader,
    reloc: &HashMap<u32, u32>,
    model_struct: usize,
) -> Vec<[f32; 12]> {
    let bones = parse_model_bones(bch, hdr, reloc, model_struct);
    let mut world = Vec::with_capacity(bones.len());
    for bone in &bones {
        let local = trs_to_3x4(bone.scale, bone.rotation, bone.translation);
        let wm = if bone.parent >= 0 && (bone.parent as usize) < world.len() {
            mul_3x4(&world[bone.parent as usize], &local)
        } else {
            local
        };
        world.push(wm);
    }
    world
}

pub fn decode_bch_texture_rgba(bch: &[u8], tex: &BchTextureInfo) -> Option<Scene3DTexture> {
    let fmt = TextureFormat::from_raw(tex.format as u32);
    let len = format_byte_len(tex.width, tex.height, tex.format)?;
    let slice = bch.get(tex.raw_offset..tex.raw_offset + len)?;
    let rgba = match fmt {
        TextureFormat::Etc1 | TextureFormat::Etc1A4 => {
            decode_etc1_texture(slice, fmt, tex.width, tex.height).or_else(|| {
                let mut v = Vec::with_capacity((tex.width * tex.height) as usize);
                for y in 0..tex.height {
                    for x in 0..tex.width {
                        v.push(sample_texel(slice, fmt, tex.width, x, y));
                    }
                }
                Some(v)
            })?
        }
        _ => decode_texture(slice, fmt, tex.width, tex.height).unwrap_or_else(|| {
            let mut v = Vec::with_capacity((tex.width * tex.height) as usize);
            for y in 0..tex.height {
                for x in 0..tex.width {
                    v.push(sample_texel(slice, fmt, tex.width, x, y));
                }
            }
            v
        }),
    };
    Some(Scene3DTexture {
        width: tex.width,
        height: tex.height,
        texels: Arc::from(rgba),
    })
}

/// Decodes all non-mask textures inside a `BCH\0` keyed by lowercase texture name.
pub fn extract_bch_textures(bch: &[u8]) -> HashMap<String, Scene3DTexture> {
    extract_bch_textures_filtered(bch, true, None)
}

/// Decodes every texture inside a `BCH\0` keyed by lowercase texture name, including mask/L8/A8 textures.
pub fn extract_bch_all_textures(bch: &[u8]) -> HashMap<String, Scene3DTexture> {
    extract_bch_textures_filtered(bch, false, None)
}

/// Decodes only textures whose lowercase name matches `wanted_lower` (including mask/helper textures).
pub fn extract_bch_textures_by_names(
    bch: &[u8],
    wanted_lower: &HashSet<String>,
) -> HashMap<String, Scene3DTexture> {
    if wanted_lower.is_empty() {
        return HashMap::new();
    }
    extract_bch_textures_filtered(bch, false, Some(wanted_lower))
}

fn extract_bch_textures_filtered(
    bch: &[u8],
    skip_masks: bool,
    wanted_lower: Option<&HashSet<String>>,
) -> HashMap<String, Scene3DTexture> {
    let mut map = HashMap::new();
    let Some(hdr) = BchHeader::parse(bch) else {
        return map;
    };
    let Some(reloc) = hdr.build_reloc_map(bch) else {
        return map;
    };
    for tex in parse_textures(bch, &hdr, &reloc) {
        if skip_masks && (is_mask_or_helper_texture(&tex.name) || matches!(tex.format, 6 | 8 | 11)) {
            continue;
        }
        let key = tex.name.to_ascii_lowercase();
        if let Some(wanted) = wanted_lower {
            if !wanted.contains(&key) {
                continue;
            }
        }
        if let Some(decoded) = decode_bch_texture_rgba(bch, &tex) {
            map.insert(key, decoded);
        }
    }
    map
}

fn decode_submesh_triangles(bch: &[u8], sm: &SubMeshRef) -> Vec<u32> {
    let read_idx = |k: usize| -> u32 {
        if sm.is_16bit {
            u16::from_le_bytes([
                bch[sm.index_offset + k * 2],
                bch[sm.index_offset + k * 2 + 1],
            ]) as u32
        } else {
            bch[sm.index_offset + k] as u32
        }
    };
    let mut sm_tris = Vec::with_capacity(sm.index_count);
    match sm.primitive_mode {
        1 => {
            for k in 2..sm.index_count {
                let (a, b, c) = if k % 2 == 0 {
                    (read_idx(k - 2), read_idx(k - 1), read_idx(k))
                } else {
                    (read_idx(k - 1), read_idx(k - 2), read_idx(k))
                };
                if a != b && b != c && a != c {
                    sm_tris.extend_from_slice(&[a, b, c]);
                }
            }
        }
        2 => {
            for k in 2..sm.index_count {
                sm_tris.extend_from_slice(&[read_idx(0), read_idx(k - 1), read_idx(k)]);
            }
        }
        _ => {
            for k in (0..sm.index_count.saturating_sub(2)).step_by(3) {
                sm_tris.extend_from_slice(&[read_idx(k), read_idx(k + 1), read_idx(k + 2)]);
            }
        }
    }
    sm_tris
}

/// Extracts all meshes + material diffuse texture names from a `BCH\0` in rest pose.
pub fn extract_bch_meshes(bch: &[u8]) -> Vec<ExtractedBchMesh> {
    let Some(hdr) = BchHeader::parse(bch) else {
        return Vec::new();
    };
    let Some(reloc) = hdr.build_reloc_map(bch) else {
        return Vec::new();
    };
    // Collect materials (wrap + UV coordinator) & rest-pose bones for model 0.
    let model0_ptr = {
        let dict_base = hdr.contents_addr as usize;
        hdr.ptr(bch, &reloc, dict_base)
            .and_then(|models_ptr| hdr.ptr(bch, &reloc, models_ptr as usize))
    };
    let mats = model0_ptr
        .map(|m_struct| parse_model_materials(bch, &hdr, &reloc, m_struct as usize))
        .unwrap_or_default();
    let rest_bones = model0_ptr
        .map(|m_struct| parse_model_rest_bones(bch, &hdr, &reloc, m_struct as usize))
        .unwrap_or_default();

    let meshes = parse_meshes(bch, &hdr, &reloc);
    let any_visible = meshes.iter().any(|m| m.visible);
    let mut out = Vec::with_capacity(meshes.len());
    for mesh in meshes {
        if any_visible && !mesh.visible {
            continue;
        }
        let Some(pos_attr) = mesh.attrs.iter().find(|a| a.name == 0) else {
            continue;
        };
        let nrm_attr = mesh.attrs.iter().find(|a| a.name == 1);
        let bone_idx_attr = mesh.attrs.iter().find(|a| a.name == 7);
        let mat_info = mats.get(mesh.material_index as usize);
        let want_uv_attr = mat_info.map_or(4u8, |m| 4 + m.src_coord);
        let uv_attr = mesh
            .attrs
            .iter()
            .find(|a| a.name == want_uv_attr)
            .or_else(|| mesh.attrs.iter().find(|a| a.name == 4));
        let uv_mat = mat_info.map_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], |m| m.uv_mat);
        let has_mask = mat_info.is_some_and(|m| !m.alpha_mask_tex_name.is_empty());
        let mask_uv_attr = if has_mask {
            let want_m = mat_info.map_or(4u8, |m| 4 + m.alpha_mask_src_coord);
            mesh.attrs
                .iter()
                .find(|a| a.name == want_m)
                .or_else(|| mesh.attrs.iter().find(|a| a.name == 4))
        } else {
            None
        };
        let mask_uv_mat = mat_info.map_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], |m| m.alpha_mask_uv_mat);

        let mut base_positions = Vec::with_capacity(mesh.vertex_count);
        let mut base_normals = Vec::with_capacity(mesh.vertex_count);
        let mut base_uvs = Vec::with_capacity(mesh.vertex_count);
        let mut base_mask_uvs = Vec::with_capacity(if has_mask { mesh.vertex_count } else { 0 });
        let mut base_bone_slots = Vec::with_capacity(mesh.vertex_count);

        for vi in 0..mesh.vertex_count {
            let v_off = mesh.vertex_offset + vi * mesh.vertex_stride;
            let v_slice = &bch[v_off..v_off + mesh.vertex_stride];
            let p = read_attr_floats(v_slice, pos_attr);
            base_positions.push([
                p[0] + mesh.pos_offset[0],
                p[1] + mesh.pos_offset[1],
                p[2] + mesh.pos_offset[2],
            ]);
            if let Some(na) = nrm_attr {
                let n = read_attr_floats(v_slice, na);
                base_normals.push([n[0], n[1], n[2]]);
            } else {
                base_normals.push([0.0, 1.0, 0.0]);
            }
            if let Some(ua) = uv_attr {
                let uv = read_attr_floats(v_slice, ua);
                let tu = uv_mat[0] * uv[0] + uv_mat[1] * uv[1] + uv_mat[2];
                let tv = uv_mat[3] * uv[0] + uv_mat[4] * uv[1] + uv_mat[5];
                base_uvs.push([tu, tv]);
            } else {
                base_uvs.push([0.5, 0.5]);
            }
            if has_mask {
                if let Some(mua) = mask_uv_attr {
                    let uv = read_attr_floats(v_slice, mua);
                    let tu = mask_uv_mat[0] * uv[0] + mask_uv_mat[1] * uv[1] + mask_uv_mat[2];
                    let tv = mask_uv_mat[3] * uv[0] + mask_uv_mat[4] * uv[1] + mask_uv_mat[5];
                    base_mask_uvs.push([tu, tv]);
                } else {
                    base_mask_uvs.push([0.5, 0.5]);
                }
            }
            let bslot = bone_idx_attr
                .map(|ba| read_attr_floats(v_slice, ba)[0].round().clamp(0.0, 255.0) as u8)
                .unwrap_or(mesh.fixed_bone_indices[0]);
            base_bone_slots.push(bslot);
        }

        let needs_rigid = !rest_bones.is_empty()
            && mesh
                .submeshes
                .iter()
                .any(|sm| sm.skinning == 2 && !sm.bone_palette.is_empty());

        let (positions, normals, uvs, alpha_mask_uvs, indices) = if needs_rigid {
            let mut pos = Vec::new();
            let mut nrm = Vec::new();
            let mut uv = Vec::new();
            let mut muv = Vec::with_capacity(if has_mask { base_positions.len() } else { 0 });
            let mut idxs = Vec::new();
            for sm in &mesh.submeshes {
                let sm_tris = decode_submesh_triangles(bch, sm);
                let base_v = pos.len() as u32;
                let bone_m = if sm.skinning == 2 && !sm.bone_palette.is_empty() {
                    Some(&sm.bone_palette)
                } else {
                    None
                };
                for (vi, &p0) in base_positions.iter().enumerate() {
                    let n0 = base_normals[vi];
                    if let Some(pal) = bone_m {
                        let slot = (base_bone_slots[vi] as usize).min(pal.len() - 1);
                        if let Some(m) = rest_bones.get(pal[slot] as usize) {
                            pos.push([
                                m[0] * p0[0] + m[1] * p0[1] + m[2] * p0[2] + m[3],
                                m[4] * p0[0] + m[5] * p0[1] + m[6] * p0[2] + m[7],
                                m[8] * p0[0] + m[9] * p0[1] + m[10] * p0[2] + m[11],
                            ]);
                            let nx = m[0] * n0[0] + m[1] * n0[1] + m[2] * n0[2];
                            let ny = m[4] * n0[0] + m[5] * n0[1] + m[6] * n0[2];
                            let nz = m[8] * n0[0] + m[9] * n0[1] + m[10] * n0[2];
                            let l = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-5);
                            nrm.push([nx / l, ny / l, nz / l]);
                        } else {
                            pos.push(p0);
                            nrm.push(n0);
                        }
                    } else {
                        pos.push(p0);
                        nrm.push(n0);
                    }
                    uv.push(base_uvs[vi]);
                    if has_mask {
                        muv.push(base_mask_uvs[vi]);
                    }
                }
                for i in sm_tris {
                    idxs.push(base_v + i);
                }
            }
            (pos, nrm, uv, muv, idxs)
        } else {
            let mut indices = Vec::new();
            for sm in &mesh.submeshes {
                indices.extend_from_slice(&decode_submesh_triangles(bch, sm));
            }
            (base_positions, base_normals, base_uvs, base_mask_uvs, indices)
        };
        if indices.len() < 3 {
            continue;
        }
        let material_tex_name = mat_info.map(|m| m.tex_name.clone()).unwrap_or_default();
        let is_fx_overlay = mat_info.is_some_and(|m| {
            m.is_additive
                || m.is_subtractive
                || (!m.depth_write
                    && (m.tex_name.is_empty() || is_mask_or_helper_texture(&m.tex_name)))
        });
        let (wrap_s, wrap_t) = mat_info.map_or((2, 2), |m| (m.wrap_s, m.wrap_t));
        let alpha_blend = mat_info.is_some_and(|m| m.alpha_blend);
        let alpha_mask_tex_name = mat_info
            .map(|m| m.alpha_mask_tex_name.clone())
            .unwrap_or_default();
        let (alpha_mask_wrap_s, alpha_mask_wrap_t) =
            mat_info.map_or((2, 2), |m| (m.alpha_mask_wrap_s, m.alpha_mask_wrap_t));
        out.push(ExtractedBchMesh {
            material_tex_name,
            is_fx_overlay,
            positions,
            normals,
            uvs,
            indices,
            wrap_s,
            wrap_t,
            alpha_blend,
            alpha_mask_tex_name,
            alpha_mask_uvs,
            alpha_mask_wrap_s,
            alpha_mask_wrap_t,
        });
    }
    out
}

/// Extracts all visible meshes from a map/building `BCH\0` with per-vertex RGBA colors and PICA
/// hardware blend/depth flags for top-down orthographic cartography rendering.
pub fn extract_bch_map_meshes(bch: &[u8]) -> Vec<ExtractedMapBchMesh> {
    let Some(hdr) = BchHeader::parse(bch) else {
        return Vec::new();
    };
    let Some(reloc) = hdr.build_reloc_map(bch) else {
        return Vec::new();
    };
    let dict_base = hdr.contents_addr as usize;
    let models_ptr = hdr.ptr(bch, &reloc, dict_base);
    let model_count = read_u32_le(bch, dict_base + 4).unwrap_or(0) as usize;
    let mut mats_per_model = Vec::new();
    let mut bones_per_model = Vec::new();
    if let Some(mp) = models_ptr {
        for mi in 0..model_count.min(32) {
            if let Some(m_struct) = hdr.ptr(bch, &reloc, mp as usize + mi * 4) {
                mats_per_model.push(parse_model_materials(bch, &hdr, &reloc, m_struct as usize));
                bones_per_model.push(parse_model_rest_bones(bch, &hdr, &reloc, m_struct as usize));
            } else {
                mats_per_model.push(Vec::new());
                bones_per_model.push(Vec::new());
            }
        }
    }

    let meshes = parse_meshes(bch, &hdr, &reloc);
    let any_visible = meshes.iter().any(|m| m.visible);
    let mut out = Vec::with_capacity(meshes.len());
    for mesh in meshes {
        if any_visible && !mesh.visible {
            continue;
        }
        let Some(pos_attr) = mesh.attrs.iter().find(|a| a.name == 0) else {
            continue;
        };
        let nrm_attr = mesh.attrs.iter().find(|a| a.name == 1);
        let col_attr = mesh.attrs.iter().find(|a| a.name == 3);
        let bone_idx_attr = mesh.attrs.iter().find(|a| a.name == 7);
        let model_idx = mesh.model_index as usize;
        let mat_info = mats_per_model
            .get(model_idx)
            .and_then(|ms| ms.get(mesh.material_index as usize));
        let rest_bones = bones_per_model
            .get(model_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let want_uv_attr = mat_info.map_or(4u8, |m| 4 + m.src_coord);
        let uv_attr = mesh
            .attrs
            .iter()
            .find(|a| a.name == want_uv_attr)
            .or_else(|| mesh.attrs.iter().find(|a| a.name == 4));
        let uv_mat = mat_info.map_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], |m| m.uv_mat);
        let default_col = mesh.fixed_color.unwrap_or([1.0, 1.0, 1.0, 1.0]);

        let mut base_positions = Vec::with_capacity(mesh.vertex_count);
        let mut base_normals = Vec::with_capacity(mesh.vertex_count);
        let mut base_uvs = Vec::with_capacity(mesh.vertex_count);
        let mut base_colors = Vec::with_capacity(mesh.vertex_count);
        let mut base_bone_slots = Vec::with_capacity(mesh.vertex_count);

        for vi in 0..mesh.vertex_count {
            let v_off = mesh.vertex_offset + vi * mesh.vertex_stride;
            let v_slice = &bch[v_off..v_off + mesh.vertex_stride];
            let p = read_attr_floats(v_slice, pos_attr);
            base_positions.push([
                p[0] + mesh.pos_offset[0],
                p[1] + mesh.pos_offset[1],
                p[2] + mesh.pos_offset[2],
            ]);
            if let Some(na) = nrm_attr {
                let n = read_attr_floats(v_slice, na);
                base_normals.push([n[0], n[1], n[2]]);
            } else {
                base_normals.push([0.0, 1.0, 0.0]);
            }
            if let Some(ua) = uv_attr {
                let uv = read_attr_floats(v_slice, ua);
                let tu = uv_mat[0] * uv[0] + uv_mat[1] * uv[1] + uv_mat[2];
                let tv = uv_mat[3] * uv[0] + uv_mat[4] * uv[1] + uv_mat[5];
                base_uvs.push([tu, tv]);
            } else {
                base_uvs.push([0.5, 0.5]);
            }
            if let Some(ca) = col_attr {
                let mut c = read_attr_floats(v_slice, ca);
                let denom = if ca.format == 1 && (ca.scale - 1.0).abs() < 1e-4 {
                    255.0
                } else if c[0] > 1.5 || c[1] > 1.5 || c[2] > 1.5 || c[3] > 1.5 {
                    255.0
                } else {
                    1.0
                };
                for e in 0..4 {
                    c[e] = if e < ca.elements as usize {
                        (c[e] / denom).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                }
                base_colors.push(c);
            } else {
                base_colors.push(default_col);
            }
            let bslot = bone_idx_attr
                .map(|ba| read_attr_floats(v_slice, ba)[0].round().clamp(0.0, 255.0) as u8)
                .unwrap_or(mesh.fixed_bone_indices[0]);
            base_bone_slots.push(bslot);
        }

        let needs_rigid = !rest_bones.is_empty()
            && mesh
                .submeshes
                .iter()
                .any(|sm| sm.skinning == 2 && !sm.bone_palette.is_empty());

        let (positions, normals, uvs, colors, indices) = if needs_rigid {
            let mut pos = Vec::new();
            let mut nrm = Vec::new();
            let mut uv = Vec::new();
            let mut col = Vec::new();
            let mut idxs = Vec::new();
            for sm in &mesh.submeshes {
                let sm_tris = decode_submesh_triangles(bch, sm);
                let base_v = pos.len() as u32;
                let bone_m = if sm.skinning == 2 && !sm.bone_palette.is_empty() {
                    Some(&sm.bone_palette)
                } else {
                    None
                };
                for (vi, &p0) in base_positions.iter().enumerate() {
                    let n0 = base_normals[vi];
                    if let Some(pal) = bone_m {
                        let slot = (base_bone_slots[vi] as usize).min(pal.len() - 1);
                        if let Some(m) = rest_bones.get(pal[slot] as usize) {
                            pos.push([
                                m[0] * p0[0] + m[1] * p0[1] + m[2] * p0[2] + m[3],
                                m[4] * p0[0] + m[5] * p0[1] + m[6] * p0[2] + m[7],
                                m[8] * p0[0] + m[9] * p0[1] + m[10] * p0[2] + m[11],
                            ]);
                            let nx = m[0] * n0[0] + m[1] * n0[1] + m[2] * n0[2];
                            let ny = m[4] * n0[0] + m[5] * n0[1] + m[6] * n0[2];
                            let nz = m[8] * n0[0] + m[9] * n0[1] + m[10] * n0[2];
                            let l = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-5);
                            nrm.push([nx / l, ny / l, nz / l]);
                        } else {
                            pos.push(p0);
                            nrm.push(n0);
                        }
                    } else {
                        pos.push(p0);
                        nrm.push(n0);
                    }
                    uv.push(base_uvs[vi]);
                    col.push(base_colors[vi]);
                }
                for i in sm_tris {
                    idxs.push(base_v + i);
                }
            }
            (pos, nrm, uv, col, idxs)
        } else {
            let mut indices = Vec::new();
            for sm in &mesh.submeshes {
                indices.extend_from_slice(&decode_submesh_triangles(bch, sm));
            }
            (base_positions, base_normals, base_uvs, base_colors, indices)
        };
        if indices.len() < 3 {
            continue;
        }
        let material_name = mat_info.map(|m| m.mat_name.clone()).unwrap_or_default();
        let material_tex_name = mat_info.map(|m| m.tex_name.clone()).unwrap_or_default();
        let (wrap_s, wrap_t) = mat_info.map_or((2, 2), |m| (m.wrap_s, m.wrap_t));
        let is_additive = mat_info.is_some_and(|m| m.is_additive);
        let is_subtractive = mat_info.is_some_and(|m| m.is_subtractive);
        let depth_write = mat_info.map_or(true, |m| m.depth_write);
        out.push(ExtractedMapBchMesh {
            material_name,
            material_tex_name,
            positions,
            normals,
            uvs,
            colors,
            indices,
            wrap_s,
            wrap_t,
            is_additive,
            is_subtractive,
            depth_write,
        });
    }
    out
}

/// Extracts all visible meshes in unbaked bind space along with full skeleton bones,
/// `inv_bind` matrices, per-vertex bone indices/weights, and submesh bone palettes.
pub fn extract_bch_skinned_model(bch: &[u8]) -> Option<ExtractedBchSkinnedModel> {
    let mut parts = extract_skinned_parts_inner(bch, false)?;
    let any_visible = parts.parts.iter().any(|p| p.visible);
    let meshes: Vec<ExtractedSkinnedMesh> = parts
        .parts
        .drain(..)
        .filter(|p| !any_visible || p.visible)
        .map(|p| p.mesh)
        .collect();
    if meshes.is_empty() {
        return None;
    }
    Some(ExtractedBchSkinnedModel {
        bones: parts.bones,
        meshes,
    })
}

/// Extracts all meshes (including hidden `nohat`/paint nodes) with node metadata for modular dress-up assembly.
pub fn extract_bch_skinned_parts(bch: &[u8]) -> Option<ExtractedBchSkinnedParts> {
    extract_skinned_parts_inner(bch, true)
}

fn extract_skinned_parts_inner(bch: &[u8], include_hidden: bool) -> Option<ExtractedBchSkinnedParts> {
    let hdr = BchHeader::parse(bch)?;
    let reloc = hdr.build_reloc_map(bch)?;
    let model0_ptr = {
        let dict_base = hdr.contents_addr as usize;
        hdr.ptr(bch, &reloc, dict_base)
            .and_then(|models_ptr| hdr.ptr(bch, &reloc, models_ptr as usize))
    };
    let bones = model0_ptr
        .map(|m_struct| parse_model_bones(bch, &hdr, &reloc, m_struct as usize))
        .unwrap_or_default();
    let mats = model0_ptr
        .map(|m_struct| parse_model_materials(bch, &hdr, &reloc, m_struct as usize))
        .unwrap_or_default();

    let meshes = parse_meshes(bch, &hdr, &reloc);
    let any_visible = meshes.iter().any(|m| m.visible);
    let mut parts = Vec::with_capacity(meshes.len());
    for mesh in meshes {
        if !include_hidden && any_visible && !mesh.visible {
            continue;
        }
        let Some(pos_attr) = mesh.attrs.iter().find(|a| a.name == 0) else {
            continue;
        };
        let nrm_attr = mesh.attrs.iter().find(|a| a.name == 1);
        let bone_idx_attr = mesh.attrs.iter().find(|a| a.name == 7);
        let bone_wt_attr = mesh.attrs.iter().find(|a| a.name == 8);
        let weight_elements = bone_wt_attr.map_or(3u8, |wa| wa.elements.clamp(1, 4));
        let mat_info = mats.get(mesh.material_index as usize);
        let want_uv_attr = mat_info.map_or(4u8, |m| 4 + m.src_coord);
        let uv_attr = mesh
            .attrs
            .iter()
            .find(|a| a.name == want_uv_attr)
            .or_else(|| mesh.attrs.iter().find(|a| a.name == 4));
        let uv_mat = mat_info.map_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], |m| m.uv_mat);
        let has_mask = mat_info.is_some_and(|m| !m.alpha_mask_tex_name.is_empty());
        let mask_uv_attr = if has_mask {
            let want_m = mat_info.map_or(4u8, |m| 4 + m.alpha_mask_src_coord);
            mesh.attrs
                .iter()
                .find(|a| a.name == want_m)
                .or_else(|| mesh.attrs.iter().find(|a| a.name == 4))
        } else {
            None
        };
        let mask_uv_mat = mat_info.map_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], |m| m.alpha_mask_uv_mat);

        let mut bind_positions = Vec::with_capacity(mesh.vertex_count);
        let mut bind_normals = Vec::with_capacity(mesh.vertex_count);
        let mut uvs = Vec::with_capacity(mesh.vertex_count);
        let mut alpha_mask_uvs = Vec::with_capacity(if has_mask { mesh.vertex_count } else { 0 });
        let mut bone_indices = Vec::with_capacity(mesh.vertex_count);
        let mut bone_weights = Vec::with_capacity(mesh.vertex_count);

        for vi in 0..mesh.vertex_count {
            let v_off = mesh.vertex_offset + vi * mesh.vertex_stride;
            let v_slice = &bch[v_off..v_off + mesh.vertex_stride];
            let p = read_attr_floats(v_slice, pos_attr);
            bind_positions.push([
                p[0] + mesh.pos_offset[0],
                p[1] + mesh.pos_offset[1],
                p[2] + mesh.pos_offset[2],
            ]);
            if let Some(na) = nrm_attr {
                let n = read_attr_floats(v_slice, na);
                bind_normals.push([n[0], n[1], n[2]]);
            } else {
                bind_normals.push([0.0, 1.0, 0.0]);
            }
            if let Some(ua) = uv_attr {
                let uv = read_attr_floats(v_slice, ua);
                let tu = uv_mat[0] * uv[0] + uv_mat[1] * uv[1] + uv_mat[2];
                let tv = uv_mat[3] * uv[0] + uv_mat[4] * uv[1] + uv_mat[5];
                uvs.push([tu, tv]);
            } else {
                uvs.push([0.5, 0.5]);
            }
            if has_mask {
                if let Some(mua) = mask_uv_attr {
                    let uv = read_attr_floats(v_slice, mua);
                    let tu = mask_uv_mat[0] * uv[0] + mask_uv_mat[1] * uv[1] + mask_uv_mat[2];
                    let tv = mask_uv_mat[3] * uv[0] + mask_uv_mat[4] * uv[1] + mask_uv_mat[5];
                    alpha_mask_uvs.push([tu, tv]);
                } else {
                    alpha_mask_uvs.push([0.5, 0.5]);
                }
            }
            let b_idx = if let Some(ba) = bone_idx_attr {
                let f = read_attr_floats(v_slice, ba);
                [
                    f[0].round().clamp(0.0, 255.0) as u8,
                    f[1].round().clamp(0.0, 255.0) as u8,
                    f[2].round().clamp(0.0, 255.0) as u8,
                    f[3].round().clamp(0.0, 255.0) as u8,
                ]
            } else {
                mesh.fixed_bone_indices
            };
            bone_indices.push(b_idx);

            let mut b_wt = if let Some(wa) = bone_wt_attr {
                read_attr_floats(v_slice, wa)
            } else {
                mesh.fixed_bone_weights
            };
            for (c, w) in b_wt.iter_mut().enumerate() {
                if c >= weight_elements as usize || !w.is_finite() || *w < 0.0 {
                    *w = 0.0;
                }
            }
            let sum: f32 = b_wt.iter().sum();
            if sum > 1e-6 {
                for w in &mut b_wt {
                    *w /= sum;
                }
            } else {
                b_wt = [1.0, 0.0, 0.0, 0.0];
            }
            bone_weights.push(b_wt);
        }

        let mut submeshes = Vec::with_capacity(mesh.submeshes.len());
        for sm in &mesh.submeshes {
            let indices = decode_submesh_triangles(bch, sm);
            if indices.len() >= 3 {
                submeshes.push(ExtractedSkinnedSubMesh {
                    skinning: sm.skinning,
                    bone_palette: sm.bone_palette.clone(),
                    indices,
                });
            }
        }
        if submeshes.is_empty() {
            continue;
        }
        let material_tex_name = mat_info.map(|m| m.tex_name.clone()).unwrap_or_default();
        let is_fx_overlay = mat_info.is_some_and(|m| {
            m.is_additive
                || m.is_subtractive
                || (!m.depth_write
                    && (m.tex_name.is_empty() || is_mask_or_helper_texture(&m.tex_name)))
        });
        let (wrap_s, wrap_t) = mat_info.map_or((2, 2), |m| (m.wrap_s, m.wrap_t));
        let alpha_blend = mat_info.is_some_and(|m| m.alpha_blend);
        let alpha_mask_tex_name = mat_info
            .map(|m| m.alpha_mask_tex_name.clone())
            .unwrap_or_default();
        let (alpha_mask_wrap_s, alpha_mask_wrap_t) =
            mat_info.map_or((2, 2), |m| (m.alpha_mask_wrap_s, m.alpha_mask_wrap_t));
        parts.push(ExtractedSkinnedPartMesh {
            mesh: ExtractedSkinnedMesh {
                material_tex_name,
                is_fx_overlay,
                bind_positions,
                bind_normals,
                uvs,
                bone_indices,
                bone_weights,
                weight_elements,
                submeshes,
                wrap_s,
                wrap_t,
                alpha_blend,
                alpha_mask_tex_name,
                alpha_mask_uvs,
                alpha_mask_wrap_s,
                alpha_mask_wrap_t,
            },
            node_index: mesh.node_index,
            visible: mesh.visible,
        });
    }
    if parts.is_empty() {
        return None;
    }
    Some(ExtractedBchSkinnedParts { bones, parts })
}

/// Scans raw bytes for an ASCII `pmXXXX_YY` or `pmXXX_YY` tag with `1 <= id <= 999`.
pub fn extract_pm_tag_in_bytes(bytes: &[u8]) -> Option<(u16, u8)> {
    for i in 0..bytes.len().saturating_sub(7) {
        if !bytes[i].eq_ignore_ascii_case(&b'p') || !bytes[i + 1].eq_ignore_ascii_case(&b'm') {
            continue;
        }
        for digits in [4usize, 3usize] {
            let us = i + 2 + digits;
            if us + 2 < bytes.len()
                && bytes[i + 2..us].iter().all(|b| b.is_ascii_digit())
                && bytes[us] == b'_'
                && bytes[us + 1..us + 3].iter().all(|b| b.is_ascii_digit())
            {
                if let (Ok(sp), Ok(form)) = (
                    std::str::from_utf8(&bytes[i + 2..us]).ok()?.parse::<u16>(),
                    std::str::from_utf8(&bytes[us + 1..us + 3]).ok()?.parse::<u8>(),
                ) {
                    if (1..=999).contains(&sp) {
                        return Some((sp, form));
                    }
                }
            }
        }
    }
    None
}

/// Scans a BCH string table for any `pmXXXX_YY` or `pmXXX_YY` tag (`1..=999`, including Gen 6 dev IDs).
pub fn extract_bch_pm_tag(bch: &[u8]) -> Option<(u16, u8)> {
    let hdr = BchHeader::parse(bch)?;
    let s_start = hdr.strings_addr as usize;
    let s_end = s_start + hdr.strings_len as usize;
    let str_sec = bch.get(s_start..s_end)?;
    for raw in str_sec.split(|&b| b == 0) {
        if let Some(tag) = extract_pm_tag_in_bytes(raw) {
            return Some(tag);
        }
    }
    None
}

/// Scans a BCH string table for `pmXXXX_YY` or `pmXXX_YY` species tags (`1..=721`).
pub fn extract_bch_species_tag(bch: &[u8]) -> Option<(u16, u8)> {
    extract_bch_pm_tag(bch).filter(|&(sp, _)| (1..=721).contains(&sp))
}

fn visit_bch_recursive<F: FnMut(&[u8]) -> bool>(slice: &[u8], depth: usize, f: &mut F) -> bool {
    if slice.starts_with(MAGIC_BCH) {
        return f(slice);
    }
    if depth >= 4 {
        return false;
    }
    if slice.first() == Some(&0x11) {
        if let Some(decomp) = decompress_lz11(slice, 6 * 1024 * 1024) {
            return visit_bch_recursive(&decomp, depth + 1, f);
        }
        return false;
    }
    if let Some(children) = parse_gf_container_ranges(slice) {
        for (s, e) in children {
            if visit_bch_recursive(&slice[s..e], depth + 1, f) {
                return true;
            }
        }
        return false;
    }
    for off in (4..slice.len().min(0x104)).step_by(4) {
        if slice[off..].starts_with(MAGIC_BCH) {
            return f(&slice[off..]);
        }
    }
    false
}

/// Unpacks an entry (recursive LZ11 + `PC`/`MM` containers + 0x80 header) and returns the first `BCH\0` species tag.
pub fn probe_entry_species_tag(entry: &[u8]) -> Option<(u16, u8)> {
    let mut found = None;
    visit_bch_recursive(entry, 0, &mut |bch| {
        if let Some(tag) = extract_bch_species_tag(bch) {
            found = Some(tag);
            true
        } else {
            false
        }
    });
    found
}

/// Runs `f` on every decoded `BCH\0` slice inside a possibly LZ11-compressed or `PC`-wrapped entry.
pub fn visit_entry_bchs<F: FnMut(&[u8])>(entry: &[u8], mut f: F) {
    visit_bch_recursive(entry, 0, &mut |bch| {
        f(bch);
        false
    });
}

/// Returns a compact one-shot diagnostic string describing why mesh extraction succeeded/failed on `bch`.
pub fn diagnose_bch_meshes(bch: &[u8]) -> String {
    let Some(hdr) = BchHeader::parse(bch) else {
        return format!("badHdr(len={})", bch.len());
    };
    let Some(reloc) = hdr.build_reloc_map(bch) else {
        return format!("bc={:02X} badReloc", hdr.bc);
    };
    let dict_base = hdr.contents_addr as usize;
    let mods = read_u32_le(bch, dict_base + 4).unwrap_or(0);
    let m0_ptr = hdr
        .ptr(bch, &reloc, dict_base)
        .and_then(|arr| hdr.ptr(bch, &reloc, arr as usize));
    let msh = m0_ptr
        .and_then(|m| read_u32_le(bch, m as usize + 0x44))
        .unwrap_or(0);
    let parsed = parse_meshes(bch, &hdr, &reloc).len();
    format!("bc={:02X} mods={mods} msh={msh} parsed={parsed}", hdr.bc)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds a minimal valid `BCH\0` (`bc = 0x21`) with 1 texture and optionally 1 bicycle mesh.
    pub(crate) fn build_synthetic_bch(tex_name: &str, format: u8, with_mesh: bool) -> Vec<u8> {
        let contents_addr = 0x80usize;
        let contents_len = if with_mesh { 0x260usize } else { 0x100usize };
        let strings_addr = contents_addr + contents_len;
        let mut strings = Vec::new();
        strings.extend_from_slice(tex_name.as_bytes());
        strings.push(0);
        let mesh_str_off = strings.len();
        if with_mesh {
            strings.extend_from_slice(b"o_bicycle\0");
        }
        while strings.len() % 16 != 0 {
            strings.push(0);
        }

        let commands_addr = strings_addr + strings.len();
        // Texture0Commands: 4 commands * 2 words = 8 words = 32 bytes (at commands_addr + 0)
        // If with_mesh:
        //   EnableCommands at +32 (0x20): 12 words = 48 bytes
        //   SubMesh0 Commands at +80 (0x50): 4 words = 16 bytes
        let commands_len = if with_mesh { 128usize } else { 32usize };
        let raw_addr = commands_addr + commands_len;

        let tex_bytes = match format {
            13 => 8 * 8,     // 8x8 ETC1A4 = 64 B
            12 => 8 * 8 / 2, // 8x8 ETC1 = 32 B
            0 => 8 * 8 * 4,  // 8x8 RGBA8 = 256 B
            _ => 8 * 8 * 2,  // 8x8 RGB565 = 128 B
        };
        let vert_count = if with_mesh { 120usize } else { 0 };
        let vert_stride = 20usize; // Pos f32*3 (12) + Nrm i8*3 (3+1pad? 16) + UV f32*2? Let's do: Pos f32*3 (12) + UV0 f32*2 (8) = 20
        let idx_count = if with_mesh { 420usize } else { 0 };
        let vert_bytes = vert_count * vert_stride;
        let idx_bytes = idx_count * 2;
        let raw_len = tex_bytes + vert_bytes + idx_bytes;
        let reloc_addr = raw_addr + raw_len;

        let mut buf = vec![0u8; reloc_addr];
        buf[0..4].copy_from_slice(MAGIC_BCH);
        buf[0x04] = 0x21;
        buf[0x05] = 0x21;
        buf[0x08..0x0C].copy_from_slice(&(contents_addr as u32).to_le_bytes());
        buf[0x0C..0x10].copy_from_slice(&(strings_addr as u32).to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&(commands_addr as u32).to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&(raw_addr as u32).to_le_bytes());
        buf[0x1C..0x20].copy_from_slice(&(reloc_addr as u32).to_le_bytes());
        buf[0x20..0x24].copy_from_slice(&(contents_len as u32).to_le_bytes());
        buf[0x24..0x28].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        buf[0x28..0x2C].copy_from_slice(&(commands_len as u32).to_le_bytes());
        buf[0x2C..0x30].copy_from_slice(&(raw_len as u32).to_le_bytes());

        buf[strings_addr..strings_addr + strings.len()].copy_from_slice(&strings);

        // Contents layout:
        // H3D root starts at contents_addr (0x80).
        // Models dict at +0x00, Textures dict at +0x24.
        // Place Textures values array at contents_addr + 0xB8, H3DTexture struct at contents_addr + 0xC0.
        let tex_ptr_slot = contents_addr + 0xB8;
        let tex_struct = contents_addr + 0xC0;
        buf[contents_addr + 0x24..contents_addr + 0x28].copy_from_slice(&(tex_ptr_slot as u32).to_le_bytes());
        buf[contents_addr + 0x28..contents_addr + 0x2C].copy_from_slice(&1u32.to_le_bytes());
        buf[tex_ptr_slot..tex_ptr_slot + 4].copy_from_slice(&(tex_struct as u32).to_le_bytes());

        buf[tex_struct..tex_struct + 4].copy_from_slice(&(commands_addr as u32).to_le_bytes());
        buf[tex_struct + 4..tex_struct + 8].copy_from_slice(&6u32.to_le_bytes());
        buf[tex_struct + 0x18] = format;
        buf[tex_struct + 0x19] = 1;
        buf[tex_struct + 0x1C..tex_struct + 0x20].copy_from_slice(&(strings_addr as u32).to_le_bytes());

        // Texture0Commands: DIM (0x0082) + ADDR1 (0x0085) + TYPE (0x008E)
        let write_cmd = |b: &mut [u8], slot: usize, reg: u16, param: u32| {
            b[slot..slot + 4].copy_from_slice(&param.to_le_bytes());
            b[slot + 4..slot + 8].copy_from_slice(&(0x000F_0000u32 | reg as u32).to_le_bytes());
        };
        write_cmd(&mut buf, commands_addr, 0x0082, (8 << 16) | 8);
        write_cmd(&mut buf, commands_addr + 8, 0x0085, raw_addr as u32);
        write_cmd(&mut buf, commands_addr + 16, 0x008E, format as u32);

        if with_mesh {
            let model_ptr_slot = contents_addr + 0xEC;
            let model_struct = contents_addr + 0xF0;
            let meshes_arr = contents_addr + 0x160;
            let submeshes_arr = contents_addr + 0x1A0;
            let en_cmds = commands_addr + 32;
            let sm_cmds = commands_addr + 80;
            let verts_off = raw_addr + tex_bytes;
            let idxs_off = verts_off + vert_bytes;

            buf[contents_addr..contents_addr + 4].copy_from_slice(&(model_ptr_slot as u32).to_le_bytes());
            buf[contents_addr + 4..contents_addr + 8].copy_from_slice(&1u32.to_le_bytes());
            buf[model_ptr_slot..model_ptr_slot + 4].copy_from_slice(&(model_struct as u32).to_le_bytes());
            // H3DModel.Meshes at +0x40
            buf[model_struct + 0x40..model_struct + 0x44].copy_from_slice(&(meshes_arr as u32).to_le_bytes());
            buf[model_struct + 0x44..model_struct + 0x48].copy_from_slice(&1u32.to_le_bytes());
            // H3DMesh[0]: EnableCommands (+0x08), SubMeshes (+0x10)
            buf[meshes_arr + 0x08..meshes_arr + 0x0C].copy_from_slice(&(en_cmds as u32).to_le_bytes());
            buf[meshes_arr + 0x0C..meshes_arr + 0x10].copy_from_slice(&12u32.to_le_bytes());
            buf[meshes_arr + 0x10..meshes_arr + 0x14].copy_from_slice(&(submeshes_arr as u32).to_le_bytes());
            buf[meshes_arr + 0x14..meshes_arr + 0x18].copy_from_slice(&1u32.to_le_bytes());
            // SubMesh[0].Commands (+0x2C)
            buf[submeshes_arr + 0x2C..submeshes_arr + 0x30].copy_from_slice(&(sm_cmds as u32).to_le_bytes());
            buf[submeshes_arr + 0x30..submeshes_arr + 0x34].copy_from_slice(&6u32.to_le_bytes());

            // EnableCommands: Attr 0 = Pos (Float*3, fmt=0x0B), Attr 1 = TexCoord0 (Float*2, fmt=0x07)
            let fmt_low: u32 = 0x0B | (0x07 << 4);
            let perm_low: u32 = 0x00 | (0x04 << 4);
            let attr_cfg1: u32 = 0x00 | (0x01 << 4);
            let attr_cfg2: u32 = ((vert_stride as u32) << 16) | (2 << 28);
            write_cmd(&mut buf, en_cmds, 0x0242, 1); // 2 attrs
            write_cmd(&mut buf, en_cmds + 8, 0x0201, fmt_low);
            write_cmd(&mut buf, en_cmds + 16, 0x02BB, perm_low);
            write_cmd(&mut buf, en_cmds + 24, 0x0203, verts_off as u32);
            write_cmd(&mut buf, en_cmds + 32, 0x0204, attr_cfg1);
            write_cmd(&mut buf, en_cmds + 40, 0x0205, attr_cfg2);

            // SubMesh commands: INDEXBUFFER_CONFIG (bit 31 = 16-bit), NUMVERTICES, PRIMITIVE_CONFIG = 0
            write_cmd(&mut buf, sm_cmds, 0x0227, (idxs_off as u32) | (1u32 << 31));
            write_cmd(&mut buf, sm_cmds + 8, 0x0228, idx_count as u32);
            write_cmd(&mut buf, sm_cmds + 16, 0x025E, 0);

            // Populate bounding box (-1..1 X, 0..1.5 Y, -2..2 Z) so Z is longest axis
            for vi in 0..vert_count {
                let p = verts_off + vi * vert_stride;
                let x = if vi % 2 == 0 { -1.0f32 } else { 1.0f32 };
                let y = if vi % 3 == 0 { 0.0f32 } else { 1.5f32 };
                let z = if vi < vert_count / 2 { -2.0f32 } else { 2.0f32 };
                buf[p..p + 4].copy_from_slice(&x.to_le_bytes());
                buf[p + 4..p + 8].copy_from_slice(&y.to_le_bytes());
                buf[p + 8..p + 12].copy_from_slice(&z.to_le_bytes());
            }
            for ki in 0..idx_count {
                let v = (ki % vert_count) as u16;
                let p = idxs_off + ki * 2;
                buf[p..p + 2].copy_from_slice(&v.to_le_bytes());
            }
            let _ = mesh_str_off;
        }
        buf
    }

    #[test]
    fn lz11_compress_decompress_roundtrip() {
        let mut sample = Vec::new();
        for i in 0..4096u32 {
            sample.push((i % 29) as u8);
            if i % 13 == 0 {
                sample.extend_from_slice(b"BCH\0SKATEBOARD");
            }
        }
        let comp = compress_lz11(&sample);
        assert!(comp.len() < sample.len());
        let decomp = decompress_lz11(&comp, sample.len() + 64).expect("valid lz11");
        assert_eq!(decomp, sample);
    }

    #[test]
    fn recolors_custom_boy_beanie_and_hoodie_preserves_white_and_skips_masks() {
        // ETC1A4 Beanie
        let mut beanie = build_synthetic_bch("b2_hatknit01", 13, false);
        let hits = patch_bch_custom_boy_textures(&mut beanie);
        assert_eq!(hits, vec!["b2_hatknit01"]);
        // Mask texture must be skipped
        let mut mask = build_synthetic_bch("b2_hatknit01_m", 13, false);
        assert!(patch_bch_custom_boy_textures(&mut mask).is_empty());

        // RGBA8 Hoodie: texel 0 = dark red hoodie, texel 1 = bright white drawstring
        let mut hoodie = build_synthetic_bch("b2_topssweat01", 0, false);
        let raw_off = BchHeader::parse(&hoodie)
            .map(|h| parse_textures(&hoodie, &h, &h.build_reloc_map(&hoodie).unwrap())[0].raw_offset)
            .unwrap();
        hoodie[raw_off..raw_off + 4].copy_from_slice(&[0xFF, 0x20, 0x80, 0xC0]); // ABGR red/greenish
        hoodie[raw_off + 4..raw_off + 8].copy_from_slice(&[0xFF, 0xF5, 0xF5, 0xF5]); // ABGR bright white

        let h_hits = patch_bch_custom_boy_textures(&mut hoodie);
        assert_eq!(h_hits, vec!["b2_topssweat01"]);
        // Texel 0 shifted into charcoal/navy-black (R < G < B)
        assert!(hoodie[raw_off + 3] < hoodie[raw_off + 1]);
        // Texel 1 white drawstring preserved verbatim
        assert_eq!(&hoodie[raw_off + 4..raw_off + 8], &[0xFF, 0xF5, 0xF5, 0xF5]);
    }

    #[test]
    fn replaces_bicycle_mesh_with_bounded_3d_skateboard_and_paints_atlas() {
        let mut bch = build_synthetic_bch("o_bicycle_diff", 12, true);
        let tex_before = bch[0x280 + 0x80..0x280 + 0x80 + 32].to_vec();
        assert!(is_bicycle_bch(&bch));
        patch_bch_bicycle_to_skateboard(&mut bch, SkateboardStyle::default())
            .expect("skateboard mesh patch");

        let hdr = BchHeader::parse(&bch).unwrap();
        let reloc = hdr.build_reloc_map(&bch).unwrap();
        let tex = &parse_textures(&bch, &hdr, &reloc)[0];
        assert_ne!(&bch[tex.raw_offset..tex.raw_offset + 32], tex_before.as_slice());

        let meshes = parse_meshes(&bch, &hdr, &reloc);
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        let pos_attr = &mesh.attrs[0];
        for vi in 0..108 {
            let off = mesh.vertex_offset + vi * mesh.vertex_stride;
            let p = read_attr_floats(&bch[off..off + mesh.vertex_stride], pos_attr);
            assert!(p[0] >= -1.01 && p[0] <= 1.01, "x out of bounds: {}", p[0]);
            assert!(p[1] >= -0.01 && p[1] <= 1.51, "y out of bounds: {}", p[1]);
            assert!(p[2] >= -2.01 && p[2] <= 2.01, "z out of bounds: {}", p[2]);
        }
    }

    #[test]
    fn builds_high_detail_skateboard_with_outward_winding_and_custom_colors() {
        let min = [-1.0f32, 0.0, -3.5];
        let max = [1.0f32, 3.0, 3.5];
        for along_z in [true, false] {
            let (d_verts, d_idx) = build_skateboard_geometry_detailed(min, max, along_z);
            assert!(
                d_verts.len() <= 600 && d_idx.len() <= 1860,
                "detailed mesh exceeded ROM headroom: {} verts, {} idx",
                d_verts.len(),
                d_idx.len()
            );
            let (c_verts, c_idx) = build_skateboard_geometry(min, max, along_z);

            for (label, verts, idx) in [
                ("detailed", &d_verts, &d_idx),
                ("compact", &c_verts, &c_idx),
            ] {
                assert_eq!(idx.len() % 3, 0);
                for (ti, tri) in idx.chunks_exact(3).enumerate() {
                    let v0 = &verts[tri[0] as usize];
                    let v1 = &verts[tri[1] as usize];
                    let v2 = &verts[tri[2] as usize];
                    let e1 = [
                        v1.pos[0] - v0.pos[0],
                        v1.pos[1] - v0.pos[1],
                        v1.pos[2] - v0.pos[2],
                    ];
                    let e2 = [
                        v2.pos[0] - v0.pos[0],
                        v2.pos[1] - v0.pos[1],
                        v2.pos[2] - v0.pos[2],
                    ];
                    let ng = [
                        e1[1] * e2[2] - e1[2] * e2[1],
                        e1[2] * e2[0] - e1[0] * e2[2],
                        e1[0] * e2[1] - e1[1] * e2[0],
                    ];
                    let na = [
                        v0.nrm[0] + v1.nrm[0] + v2.nrm[0],
                        v0.nrm[1] + v1.nrm[1] + v2.nrm[1],
                        v0.nrm[2] + v1.nrm[2] + v2.nrm[2],
                    ];
                    let dot = ng[0] * na[0] + ng[1] * na[1] + ng[2] * na[2];
                    assert!(
                        dot > 0.0,
                        "{label} (along_z={along_z}) tri #{ti} has inward/degenerate winding: dot={dot}, ng={ng:?}, na={na:?}"
                    );
                }
            }
        }

        // Verify true 4x4 ETC1A4 painting reflects distinct custom Board & Wheel colors
        let mut bch_red = build_synthetic_bch("ob0001_00_fi", 13, true);
        let mut bch_blue_green = bch_red.clone();
        patch_bch_bicycle_to_skateboard(
            &mut bch_red,
            SkateboardStyle {
                board_color: 0,
                wheel_color: 0,
            },
        )
        .expect("patch red/cream");
        patch_bch_bicycle_to_skateboard(
            &mut bch_blue_green,
            SkateboardStyle {
                board_color: 1,
                wheel_color: 3,
            },
        )
        .expect("patch blue/green");

        let tex_map = extract_bch_textures(&bch_blue_green);
        let tex = tex_map.get("ob0001_00_fi").expect("decoded ETC1A4 tex");
        let tex_red_map = extract_bch_textures(&bch_red);
        let tex_red = tex_red_map.get("ob0001_00_fi").expect("decoded red tex");
        assert_ne!(tex.texels.as_ref(), tex_red.texels.as_ref());

        let w = tex.width as usize;
        let sample_rgba = |x: usize, y: usize| -> [u8; 4] { tex.texels[y * w + x] };
        // Top-Left border (`x=2, y=2`) should be Cobalt Blue (`B > R + 60`)
        let border = sample_rgba(2, 2);
        assert!(
            border[2] > border[0].saturating_add(60),
            "expected cobalt blue deck rim, got {border:?}"
        );
        // Wheel sidewall ring (`r ≈ 0.30` of quadrant -> `x = 0.90*w, y = 0.75*h`)
        let wheel_px = sample_rgba((w * 9) / 10, (tex.height as usize * 3) / 4);
        assert!(
            wheel_px[1] > wheel_px[0].saturating_add(60),
            "expected neon green wheel, got {wheel_px:?}"
        );
    }

    #[test]
    fn extracts_meshes_textures_and_species_tag_from_bch() {
        let bch = build_synthetic_bch("pm0025_00_BodyA1", 0, true);
        assert_eq!(extract_bch_species_tag(&bch), Some((25, 0)));
        let texs = extract_bch_textures(&bch);
        assert!(texs.contains_key("pm0025_00_bodya1"));
        let meshes = extract_bch_meshes(&bch);
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].positions.len(), 120);
        assert_eq!(meshes[0].indices.len(), 420);

        // Verify GF `PC` container with 128-byte trailing alignment padding still unpacks cleanly
        let mut pc = Vec::new();
        pc.extend_from_slice(b"PC");
        pc.extend_from_slice(&1u16.to_le_bytes());
        pc.extend_from_slice(&0x10u32.to_le_bytes());
        pc.extend_from_slice(&((0x10 + bch.len()) as u32).to_le_bytes());
        pc.resize(0x10, 0);
        pc.extend_from_slice(&bch);
        pc.resize(pc.len() + 128, 0);
        assert_eq!(probe_entry_species_tag(&pc), Some((25, 0)));

        // Verify GF `PC` container holding an LZ11-compressed Fennekin (#653) BCH child unpacks cleanly
        let fen = build_synthetic_bch("pm0653_00_BodyA1", 0, true);
        let fen_lz = compress_lz11(&fen);
        let mut pc_lz = Vec::new();
        pc_lz.extend_from_slice(b"PC");
        pc_lz.extend_from_slice(&1u16.to_le_bytes());
        pc_lz.extend_from_slice(&0x10u32.to_le_bytes());
        pc_lz.extend_from_slice(&((0x10 + fen_lz.len()) as u32).to_le_bytes());
        pc_lz.resize(0x10, 0);
        pc_lz.extend_from_slice(&fen_lz);
        assert_eq!(probe_entry_species_tag(&pc_lz), Some((653, 0)));
    }

    #[test]
    fn patches_player_skateboard_motions_and_lifts_waist_and_feet() {
        // Build a synthetic 173-slot GF1MotionPack with Origin + 9 named bones (Waist=1, LFoot=5, RFoot=9)
        let bone_names = [
            "Waist", "Hips", "LThigh", "LLeg", "LFoot", "LToe", "RThigh", "RLeg", "RFoot",
        ]; // bones_count = 10 (0 = Origin, 1 = Waist, 5 = LFoot, 9 = RFoot)
        let bones_count = 1 + bone_names.len();
        let mut skel = vec![bones_count as u8, 0u8];
        for _ in 1..bones_count {
            skel.extend_from_slice(&[0u8, 0, 0]);
        }
        for name in bone_names {
            skel.extend_from_slice(name.as_bytes());
            skel.push(0);
        }
        while (skel.len() & 3) != 0 {
            skel.push(0);
        }
        skel.resize(skel.len() + bones_count * 28, 0);

        let build_mot = |waist_y: f32, lfoot_x: f32, lfoot_y: f32, rfoot_x: f32, rfoot_y: f32| {
            // octals_count = 2 + 10 * 9 = 92; oct == 5 for Waist(1)/LFoot(5)/RFoot(9) Tx & Ty
            let octals_count = 2 + bones_count * 9;
            let mut octals = vec![0u8; octals_count];
            for &(bi, ch) in &[(1usize, 1usize), (5, 0), (5, 1), (9, 0), (9, 1)] {
                octals[2 + bi * 9 + ch] = 5;
            }
            let mut m = Vec::new();
            m.extend_from_slice(&(octals_count as u16).to_le_bytes());
            m.extend_from_slice(&12u16.to_le_bytes());
            for chunk in octals.chunks(8) {
                let mut packed = 0u32;
                for (k, &o) in chunk.iter().enumerate() {
                    packed |= (o as u32) << (k * 3);
                }
                m.extend_from_slice(&packed.to_le_bytes()[0..3]);
            }
            while (m.len() & 3) != 0 {
                m.push(0);
            }
            for v in [waist_y, lfoot_x, lfoot_y, rfoot_x, rfoot_y] {
                m.extend_from_slice(&v.to_le_bytes());
            }
            m
        };

        let m_idle = build_mot(12.0, 1.5, 0.0, -1.5, 0.0);
        let m_old = build_mot(9.0, 2.0, 1.0, -2.0, 1.0);
        let m_push = build_mot(8.8, 1.8, 1.6, -2.0, 1.9);
        let m_carve = build_mot(11.9, -2.0, 1.66, -4.0, 1.66);

        let table_bytes = 4 + 173 * 4;
        let mut sub1 = vec![0u8; table_bytes];
        sub1[0..4].copy_from_slice(&173u32.to_le_bytes());
        let mut append = |blob: &[u8], slots: &[usize]| {
            while (sub1.len() & 3) != 0 {
                sub1.push(0);
            }
            let off = sub1.len() as u32;
            sub1.extend_from_slice(blob);
            for &s in slots {
                sub1[4 + s * 4..8 + s * 4].copy_from_slice(&off.to_le_bytes());
            }
        };
        append(&skel, &[0]);
        append(&m_idle, &[1]);
        append(&m_old, &[7, 8, 9, 10]);
        append(&m_push, &[14]);
        append(&m_carve, &[17, 23]);

        let patched = patch_player_skateboard_motions(&sub1).expect("patch player skateboard motions");
        let pack = crate::pokexy_anim::parse_gf1_motion_pack(&patched).expect("valid GF1MotionPack");
        let get_chan = |slot: u16, bone_name: &str, ch: usize| -> &crate::pokexy_anim::MotCurve {
            let mot = pack.find_slot(slot).unwrap();
            let bt = mot.bones.iter().find(|b| b.name == bone_name).unwrap();
            bt.channels[ch].as_ref().unwrap()
        };
        let eval0 = |slot: u16, bone_name: &str, ch: usize| -> f32 {
            match get_chan(slot, bone_name, ch) {
                crate::pokexy_anim::MotCurve::Const(v) => *v,
                crate::pokexy_anim::MotCurve::Linear(keys) => keys[0].1,
                crate::pokexy_anim::MotCurve::Hermite(keys) => keys[0].1,
            }
        };
        // Verify foot Euler helper directly against GF1Motion world-space M_leg * Rz*Ry*Rx convention
        let (rx0, ry0, rz0) = skate_foot_euler(0.0, -0.97);
        assert!(rx0.abs() < 1e-4 && (ry0 - (-0.97)).abs() < 1e-4 && rz0.abs() < 1e-4);
        let (rx30, ry30, rz30) = skate_foot_euler(-30.0f32.to_radians(), -0.97);
        assert!((rx30 - 0.80).abs() < 0.02 && (ry30 - (-0.80)).abs() < 0.02 && (rz30 - (-0.63)).abs() < 0.02);

        // Native standing idle slot 1 preserved cleanly
        assert!((eval0(1, "Waist", 1) - 12.0).abs() < 1e-3);

        // Slot 7: Clean Upright Pose 8 Idle — zero Waist.Rx/Spine2.Ry backward lean, LFoot on deck (4.55), RFoot clear & side-by-side outside board (-4.90, 1.60, +0.20)
        assert!(eval0(7, "Waist", 3).abs() < 1e-3);
        assert!((eval0(7, "Waist", 4) - (-0.04)).abs() < 1e-3);
        assert!((eval0(7, "LFoot", 1) - 4.55).abs() < 1e-3);
        assert!((eval0(7, "RFoot", 1) - 1.60).abs() < 1e-3);
        assert!(eval0(7, "RFoot", 0) <= -4.85);
        assert!((eval0(7, "LFoot", 2) - eval0(7, "RFoot", 2)).abs() <= 1.0);

        // Slot 8: 108-frame Kick-Push + Sideways Cruise/Carve composite loop
        assert_eq!(pack.find_slot(8).unwrap().frames_count, 108);
        assert!((eval0(8, "LFoot", 1) - 4.45).abs() < 1e-3);
        match get_chan(8, "RFoot", 1) {
            crate::pokexy_anim::MotCurve::Linear(keys) => {
                assert_eq!(keys.len(), 9);
                assert!((keys[1].0 - 6.0).abs() < 1e-3 && (keys[1].1 - 1.60).abs() < 1e-3);
                assert!((keys[5].0 - 28.0).abs() < 1e-3 && (keys[5].1 - 4.45).abs() < 1e-3);
                assert!((keys[6].0 - 94.0).abs() < 1e-3 && (keys[6].1 - 4.45).abs() < 1e-3);
                assert!((keys.first().unwrap().1 - keys.last().unwrap().1).abs() < 1e-3);
            }
            _ => panic!("expected Linear curve for composite Kick-Push+Cruise RFoot Ty"),
        }
        match get_chan(8, "RFoot", 0) {
            crate::pokexy_anim::MotCurve::Linear(keys) => {
                assert!(keys[1].1 <= -3.95);
            }
            _ => panic!("expected Linear curve for composite RFoot Tx"),
        }
        // Verify local foot yaw during Cruise (f=28) is not double-rotated/twisted backwards
        match get_chan(8, "LFoot", 3) {
            crate::pokexy_anim::MotCurve::Linear(keys) => {
                assert!((keys[2].0 - 28.0).abs() < 1e-3 && keys[2].1 < 0.0);
            }
            _ => panic!("expected Linear curve for Cruise LFoot Rx"),
        }
        match get_chan(8, "RFoot", 3) {
            crate::pokexy_anim::MotCurve::Linear(keys) => {
                assert!((keys[5].0 - 28.0).abs() < 1e-3 && keys[5].1.abs() < 0.05);
            }
            _ => panic!("expected Linear curve for Cruise RFoot Rx"),
        }
        match get_chan(8, "Waist", 3) {
            crate::pokexy_anim::MotCurve::Linear(keys) => {
                assert!(keys.iter().all(|&(_, v)| v < 0.0));
                assert!((keys[2].0 - 28.0).abs() < 1e-3 && (keys[2].1 - (-1.26)).abs() < 1e-3);
                assert!((keys.first().unwrap().1 - keys.last().unwrap().1).abs() < 1e-3);
            }
            _ => panic!("expected Linear curve for Waist Rx"),
        }

        // Slot 9: Ledge Hop / Ollie — Sideways Regular stance, lifts both feet mid-jump and lands cleanly on deck
        assert!((eval0(9, "Waist", 3) - (-1.26)).abs() < 1e-3);
        match get_chan(9, "LFoot", 1) {
            crate::pokexy_anim::MotCurve::Linear(keys) => {
                assert_eq!(keys.len(), 3);
                assert!((keys[0].1 - 4.45).abs() < 1e-3);
                assert!(keys[1].1 > 5.8);
                assert!((keys[2].1 - 4.45).abs() < 1e-3);
            }
            _ => panic!("expected Linear curve for Ollie LFoot Ty"),
        }

        // Slot 10: Foot Brake -> Square Pose 8 Stop transition
        assert!((eval0(10, "Waist", 3) - (-1.26)).abs() < 1e-3);
        match get_chan(10, "RFoot", 1) {
            crate::pokexy_anim::MotCurve::Linear(keys) => {
                assert!((keys.first().unwrap().1 - 4.45).abs() < 1e-3);
                assert!((keys.last().unwrap().1 - 1.60).abs() < 1e-3);
            }
            _ => panic!("expected Linear curve for Brake RFoot Ty"),
        }
        match get_chan(10, "Waist", 3) {
            crate::pokexy_anim::MotCurve::Linear(keys) => {
                assert!(keys.last().unwrap().1.abs() < 1e-3);
            }
            _ => panic!("expected Linear curve for Brake Waist Rx"),
        }

        // Verify stabilize_vehicle_skateboard_motions handles a real 9-bone Bicycle rig
        // (`Origin` + 8 bones, matching `a/0/2/1` Entries 269 & 272) and extracts upright
        // slot[8] (`Body` Tx=-0.06, Ty=4.88, Tz=-0.02) into all 4 slots [7..=10] instead of
        // the tilted kickstand slot[7] (`Body` Tx=-0.92, Ty=-1.57, Tz=1.01).
        let v_bone_names = [
            "Body", "Handle", "Tire1", "LCrank", "LPedal", "RCrank", "RPedal", "Tire2",
        ]; // v_bones_count = 9 (0 = Origin, 1 = Body)
        let v_bones_count = 1 + v_bone_names.len();
        let mut v_skel = vec![v_bones_count as u8, 0u8];
        for _ in 1..v_bones_count {
            v_skel.extend_from_slice(&[0u8, 0, 0]);
        }
        for name in v_bone_names {
            v_skel.extend_from_slice(name.as_bytes());
            v_skel.push(0);
        }
        while (v_skel.len() & 3) != 0 {
            v_skel.push(0);
        }
        v_skel.resize(v_skel.len() + v_bones_count * 28, 0);

        let mut v_tilted_tracks = std::collections::BTreeMap::new();
        v_tilted_tracks.insert((1usize, 0usize), MotTrackSpec::Const(-0.92));
        v_tilted_tracks.insert((1usize, 1usize), MotTrackSpec::Const(-1.57));
        v_tilted_tracks.insert((1usize, 2usize), MotTrackSpec::Const(1.01));
        let v_tilted = encode_gf1_motion(v_bones_count, 1, &v_tilted_tracks);

        let mut v_upright_tracks = std::collections::BTreeMap::new();
        v_upright_tracks.insert((1usize, 0usize), MotTrackSpec::Const(-0.06));
        v_upright_tracks.insert((1usize, 1usize), MotTrackSpec::Const(4.88));
        v_upright_tracks.insert((1usize, 2usize), MotTrackSpec::Const(-0.02));
        let v_upright = encode_gf1_motion(v_bones_count, 1, &v_upright_tracks);

        let mut v_sub1 = vec![0u8; table_bytes];
        v_sub1[0..4].copy_from_slice(&173u32.to_le_bytes());
        let mut v_append = |blob: &[u8], slots: &[usize]| {
            while (v_sub1.len() & 3) != 0 {
                v_sub1.push(0);
            }
            let off = v_sub1.len() as u32;
            v_sub1.extend_from_slice(blob);
            for &s in slots {
                v_sub1[4 + s * 4..8 + s * 4].copy_from_slice(&off.to_le_bytes());
            }
        };
        v_append(&v_skel, &[0]);
        v_append(&v_tilted, &[7]);
        v_append(&v_upright, &[8, 9, 10]);
        let v_patched = stabilize_vehicle_skateboard_motions(&v_sub1).expect("stabilize 9-bone vehicle");
        let v_pack = crate::pokexy_anim::parse_gf1_motion_pack(&v_patched).expect("valid vehicle GF1MotionPack");
        for sl in [7u16, 8, 9, 10] {
            let mot = v_pack.find_slot(sl).unwrap();
            assert_eq!(mot.frames_count, 1);
            let bt = mot.bones.iter().find(|b| b.name == "Body").unwrap();
            match (
                bt.channels[0].as_ref().unwrap(),
                bt.channels[1].as_ref().unwrap(),
                bt.channels[2].as_ref().unwrap(),
            ) {
                (
                    crate::pokexy_anim::MotCurve::Const(tx),
                    crate::pokexy_anim::MotCurve::Const(ty),
                    crate::pokexy_anim::MotCurve::Const(tz),
                ) => {
                    assert!((*tx - (-0.06)).abs() < 1e-3);
                    assert!((*ty - 4.88).abs() < 1e-3);
                    assert!((*tz - (-0.02)).abs() < 1e-3);
                }
                _ => panic!("expected Const Body Tx/Ty/Tz for stabilized vehicle slot {}", sl),
            }
        }
    }

    #[test]
    fn extracts_legacy_bc07_relocated_mesh_with_bit31_and_padding() {
        let contents_addr = 0x80usize;
        let contents_len = 0x260usize;
        let strings_addr = contents_addr + contents_len;
        let strings = b"pm0653_00_BodyA1\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"; // 32 B
        let commands_addr = strings_addr + strings.len();
        let commands_len = 96usize;
        let raw_addr = commands_addr + commands_len;

        let vert_count = 3usize;
        let vert_stride = 20usize; // Pos f32*3 (12) + 4B padding nibble (0xC) + UV i16*2 (4) = 20
        let idx_count = 3usize;
        let raw_len = vert_count * vert_stride + idx_count * 2;
        let reloc_addr = raw_addr + raw_len;

        let mut relocs: Vec<u32> = Vec::new();
        let mut buf = vec![0u8; reloc_addr];
        buf[0..4].copy_from_slice(MAGIC_BCH);
        buf[0x04] = 0x07; // Pokémon X/Y bc = 0x07 (no RawExt header fields)
        buf[0x05] = 0x07;
        buf[0x08..0x0C].copy_from_slice(&(contents_addr as u32).to_le_bytes());
        buf[0x0C..0x10].copy_from_slice(&(strings_addr as u32).to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&(commands_addr as u32).to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&(raw_addr as u32).to_le_bytes());
        buf[0x18..0x1C].copy_from_slice(&(reloc_addr as u32).to_le_bytes());
        buf[0x1C..0x20].copy_from_slice(&(contents_len as u32).to_le_bytes());
        buf[0x20..0x24].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        buf[0x24..0x28].copy_from_slice(&(commands_len as u32).to_le_bytes());
        buf[0x28..0x2C].copy_from_slice(&(raw_len as u32).to_le_bytes());

        buf[strings_addr..strings_addr + strings.len()].copy_from_slice(strings);

        // Relative Contents offsets relocated via reloc table (source=0 -> target=0/2)
        let model_ptr_rel = 0x40u32;
        let model_rel = 0x50u32;
        let meshes_rel = 0xC0u32;
        let faces_arr_rel = 0x170u32;
        let add_reloc = |r: &mut Vec<u32>, src: u32, tgt: u32, byte_off: u32| {
            let addr = if tgt == 1 { byte_off } else { byte_off >> 2 };
            r.push((src << 29) | (tgt << 25) | (addr & 0x01FF_FFFF));
        };
        let put32 = |b: &mut [u8], off: usize, v: u32| {
            b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };

        // Root Models dict at contents + 0
        put32(&mut buf, contents_addr, model_ptr_rel);
        add_reloc(&mut relocs, 0, 0, 0);
        put32(&mut buf, contents_addr + 4, 1);
        put32(&mut buf, contents_addr + model_ptr_rel as usize, model_rel);
        add_reloc(&mut relocs, 0, 0, model_ptr_rel);

        // Model.Meshes at +0x40 (count = 2: mesh 0 silhouette skipped, mesh 1 visible)
        let m_abs = contents_addr + model_rel as usize;
        put32(&mut buf, m_abs + 0x40, meshes_rel);
        add_reloc(&mut relocs, 0, 0, model_rel + 0x40);
        put32(&mut buf, m_abs + 0x44, 2);

        // Mesh 0: silhouette flag bit 0 set -> must be skipped cleanly
        let msh0 = contents_addr + meshes_rel as usize;
        buf[msh0 + 2] = 1;
        // Mesh 1: visible, EnableCommands at commands+0 (8 words), sub_count=0 (legacy faces table)
        let msh1 = msh0 + 0x38;
        put32(&mut buf, msh1 + 0x08, 0);
        add_reloc(&mut relocs, 0, 2, meshes_rel + 0x38 + 0x08);
        put32(&mut buf, msh1 + 0x0C, 12);

        // Legacy faces row for idx=1 at meshes_rel + 2*0x38 + 1*0x1C
        let row1_rel = meshes_rel + 2 * 0x38 + 0x1C;
        put32(&mut buf, contents_addr + row1_rel as usize + 0x10, faces_arr_rel);
        add_reloc(&mut relocs, 0, 0, row1_rel + 0x10);
        put32(&mut buf, contents_addr + row1_rel as usize + 0x14, 1);

        // Face entry at faces_arr_rel: bit 31 already set + reloffset of index buffer
        let idxs_rel = (vert_count * vert_stride) as u32;
        put32(&mut buf, contents_addr + faces_arr_rel as usize, idxs_rel | 0x8000_0000);
        add_reloc(&mut relocs, 0, 7, faces_arr_rel);
        put32(&mut buf, contents_addr + faces_arr_rel as usize + 4, idx_count as u32);

        // EnableCommands WITHOUT 0x0242, testing 0x0205 attr_count_buf0=3 + 0xC padding nibble + 0x023D blockEnd
        let write_cmd = |b: &mut [u8], slot: usize, reg: u16, param: u32| {
            b[slot..slot + 4].copy_from_slice(&param.to_le_bytes());
            b[slot + 4..slot + 8].copy_from_slice(&(0x000F_0000u32 | reg as u32).to_le_bytes());
        };
        let fmt_low: u32 = 0x0B | (0x06 << 4); // attr0 Pos f32*3, attr1 UV i16*2
        let perm_low: u32 = 0x00 | (0x04 << 4);
        let cfg1: u32 = 0x00 | (0x0C << 4) | (0x01 << 8); // attr0, 4B pad nibble (0xC), attr1
        let cfg2: u32 = ((vert_stride as u32) << 16) | (3 << 28); // 3 slots total
        write_cmd(&mut buf, commands_addr, 0x0201, fmt_low);
        write_cmd(&mut buf, commands_addr + 8, 0x02BB, perm_low);
        write_cmd(&mut buf, commands_addr + 16, 0x0203, 0); // relocated via source=2 target=6 (Vertex)
        add_reloc(&mut relocs, 2, 6, 16);
        write_cmd(&mut buf, commands_addr + 24, 0x0204, cfg1);
        write_cmd(&mut buf, commands_addr + 32, 0x0205, cfg2);
        write_cmd(&mut buf, commands_addr + 40, 0x023D, 1); // blockEnd
        // Trailing command after blockEnd that would clobber stride if blockEnd were ignored:
        write_cmd(&mut buf, commands_addr + 48, 0x0205, 0);

        // Write vertex positions + UVs after the 4B padding gap
        for vi in 0..vert_count {
            let p = raw_addr + vi * vert_stride;
            buf[p..p + 4].copy_from_slice(&(vi as f32 + 1.0).to_le_bytes());
            buf[p + 4..p + 8].copy_from_slice(&(2.0f32).to_le_bytes());
            buf[p + 8..p + 12].copy_from_slice(&(3.0f32).to_le_bytes());
            // Bytes 12..16 = 4B padding nibble; bytes 16..20 = UV i16*2
            buf[p + 16..p + 18].copy_from_slice(&10i16.to_le_bytes());
            buf[p + 18..p + 20].copy_from_slice(&20i16.to_le_bytes());
        }
        for ki in 0..idx_count {
            let p = raw_addr + idxs_rel as usize + ki * 2;
            buf[p..p + 2].copy_from_slice(&(ki as u16).to_le_bytes());
        }

        // Write reloc table + reloc_len
        let reloc_len = relocs.len() * 4;
        buf[0x2C..0x30].copy_from_slice(&(reloc_len as u32).to_le_bytes());
        for r in relocs {
            buf.extend_from_slice(&r.to_le_bytes());
        }

        let meshes = extract_bch_meshes(&buf);
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].positions[1], [2.0, 2.0, 3.0]);
        assert_eq!(meshes[0].uvs[1], [10.0, 20.0]);
        assert_eq!(meshes[0].indices, vec![0, 1, 2]);
    }

    #[test]
    fn extracts_bc07_pt_texture_with_reg_0x008e_and_skips_nor_inc_maps() {
        let contents_addr = 0x80usize;
        let contents_len = 0x140usize;
        let strings_addr = contents_addr + contents_len;
        let strings = b"pm0720_00_Body1\0pm0720_00_BodyNor\0\0\0\0\0\0\0"; // 40 B
        let commands_addr = strings_addr + strings.len();
        let commands_len = 64usize;
        let raw_addr = commands_addr + commands_len;
        let tex_bytes = 8 * 8 * 4;
        let reloc_addr = raw_addr + tex_bytes * 2;

        let mut relocs: Vec<u32> = Vec::new();
        let add_reloc = |r: &mut Vec<u32>, src: u32, tgt: u32, byte_off: u32| {
            let addr = if tgt == 1 { byte_off } else { byte_off >> 2 };
            r.push((src << 29) | (tgt << 25) | (addr & 0x01FF_FFFF));
        };
        let put32 = |b: &mut [u8], off: usize, v: u32| {
            b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };
        let write_cmd = |b: &mut [u8], slot: usize, reg: u16, param: u32| {
            b[slot..slot + 4].copy_from_slice(&param.to_le_bytes());
            b[slot + 4..slot + 8].copy_from_slice(&(0x000F_0000u32 | reg as u32).to_le_bytes());
        };

        let mut buf = vec![0u8; reloc_addr];
        buf[0..4].copy_from_slice(MAGIC_BCH);
        buf[0x04] = 0x07;
        buf[0x05] = 0x07;
        put32(&mut buf, 0x08, contents_addr as u32);
        put32(&mut buf, 0x0C, strings_addr as u32);
        put32(&mut buf, 0x10, commands_addr as u32);
        put32(&mut buf, 0x14, raw_addr as u32);
        put32(&mut buf, 0x18, reloc_addr as u32);
        put32(&mut buf, 0x1C, contents_len as u32);
        put32(&mut buf, 0x20, strings.len() as u32);
        put32(&mut buf, 0x24, commands_len as u32);
        put32(&mut buf, 0x28, (tex_bytes * 2) as u32);

        buf[strings_addr..strings_addr + strings.len()].copy_from_slice(strings);

        // Textures dict at contents + 0x24 -> array at contents+0xC0 with 2 H3DTexture structs (+0xD0, +0xF0)
        put32(&mut buf, contents_addr + 0x24, 0xC0);
        add_reloc(&mut relocs, 0, 0, 0x24);
        put32(&mut buf, contents_addr + 0x28, 2);
        put32(&mut buf, contents_addr + 0xC0, 0xD0);
        add_reloc(&mut relocs, 0, 0, 0xC0);
        put32(&mut buf, contents_addr + 0xC4, 0xF0);
        add_reloc(&mut relocs, 0, 0, 0xC4);

        // H3DTexture 0: Body1 (bch[t+0x18]=0xFF stale, true format=0 in reg 0x008E)
        let t0 = contents_addr + 0xD0;
        put32(&mut buf, t0, 0);
        add_reloc(&mut relocs, 0, 2, 0xD0);
        put32(&mut buf, t0 + 4, 8);
        buf[t0 + 0x18] = 0xFF;
        put32(&mut buf, t0 + 0x1C, 0);
        add_reloc(&mut relocs, 0, 1, 0xD0 + 0x1C);
        write_cmd(&mut buf, commands_addr, 0x0082, (8 << 16) | 8);
        write_cmd(&mut buf, commands_addr + 8, 0x0085, 0);
        add_reloc(&mut relocs, 2, 4, 8);
        write_cmd(&mut buf, commands_addr + 16, 0x008E, 0); // RGBA8
        write_cmd(&mut buf, commands_addr + 24, 0x023D, 1);

        // H3DTexture 1: BodyNor (must be skipped by helper filter)
        let t1 = contents_addr + 0xF0;
        put32(&mut buf, t1, 32);
        add_reloc(&mut relocs, 0, 2, 0xF0);
        put32(&mut buf, t1 + 4, 8);
        buf[t1 + 0x18] = 0;
        put32(&mut buf, t1 + 0x1C, 16);
        add_reloc(&mut relocs, 0, 1, 0xF0 + 0x1C);
        write_cmd(&mut buf, commands_addr + 32, 0x0082, (8 << 16) | 8);
        write_cmd(&mut buf, commands_addr + 40, 0x0085, tex_bytes as u32);
        add_reloc(&mut relocs, 2, 4, 40);
        write_cmd(&mut buf, commands_addr + 48, 0x008E, 0);
        write_cmd(&mut buf, commands_addr + 56, 0x023D, 1);

        // Wrap inside `PT` mini-container + LZ11 compression
        put32(&mut buf, 0x2C, (relocs.len() * 4) as u32);
        for r in relocs {
            buf.extend_from_slice(&r.to_le_bytes());
        }
        let mut pt = Vec::new();
        pt.extend_from_slice(b"PT");
        pt.extend_from_slice(&1u16.to_le_bytes());
        pt.extend_from_slice(&0x10u32.to_le_bytes());
        pt.extend_from_slice(&((0x10 + buf.len()) as u32).to_le_bytes());
        pt.resize(0x10, 0);
        pt.extend_from_slice(&buf);

        let mut texs = HashMap::new();
        visit_entry_bchs(&pt, |bch| {
            texs.extend(extract_bch_textures(bch));
        });
        assert!(texs.contains_key("pm0720_00_body1"), "Body1 should decode via 0x008E");
        assert!(!texs.contains_key("pm0720_00_bodynor"), "Normal map must be skipped");
    }

    #[test]
    fn applies_material_mirrored_wrap_uv_coordinator_and_rigid_rest_bone() {
        let contents_addr = 0x80usize;
        let contents_len = 0x360usize;
        let strings_addr = contents_addr + contents_len;
        let strings = b"pm0720_00_Body1\0";
        let pad_str = 16usize; // 16 B
        let commands_addr = strings_addr + pad_str;
        let commands_len = 80usize;
        let raw_addr = commands_addr + commands_len;

        let vert_count = 3usize;
        let vert_stride = 20usize; // Pos f32*3 + UV f32*2
        let idx_count = 3usize;
        let raw_len = vert_count * vert_stride + idx_count * 2;
        let reloc_addr = raw_addr + raw_len;

        let mut relocs: Vec<u32> = Vec::new();
        let add_reloc = |r: &mut Vec<u32>, src: u32, tgt: u32, byte_off: u32| {
            let addr = if tgt == 1 { byte_off } else { byte_off >> 2 };
            r.push((src << 29) | (tgt << 25) | (addr & 0x01FF_FFFF));
        };
        let put32 = |b: &mut [u8], off: usize, v: u32| {
            b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };
        let putf = |b: &mut [u8], off: usize, f: f32| {
            b[off..off + 4].copy_from_slice(&f.to_le_bytes());
        };
        let write_cmd = |b: &mut [u8], slot: usize, reg: u16, param: u32| {
            b[slot..slot + 4].copy_from_slice(&param.to_le_bytes());
            b[slot + 4..slot + 8].copy_from_slice(&(0x000F_0000u32 | reg as u32).to_le_bytes());
        };

        let mut buf = vec![0u8; reloc_addr];
        buf[0..4].copy_from_slice(MAGIC_BCH);
        buf[0x04] = 0x07;
        buf[0x05] = 0x07;
        put32(&mut buf, 0x08, contents_addr as u32);
        put32(&mut buf, 0x0C, strings_addr as u32);
        put32(&mut buf, 0x10, commands_addr as u32);
        put32(&mut buf, 0x14, raw_addr as u32);
        put32(&mut buf, 0x18, reloc_addr as u32);
        put32(&mut buf, 0x1C, contents_len as u32);
        put32(&mut buf, 0x20, pad_str as u32);
        put32(&mut buf, 0x24, commands_len as u32);
        put32(&mut buf, 0x28, raw_len as u32);
        buf[strings_addr..strings_addr + strings.len()].copy_from_slice(strings);

        // Model at contents+0x50, Materials[0] at contents+0xF0, Params at contents+0x150,
        // Meshes[0] at contents+0x230, SubMesh[0] at contents+0x270, Bones[0] at contents+0x2B0
        let model_rel = 0x50u32;
        let mat_rel = 0xF0u32;
        let params_rel = 0x150u32;
        let mesh_rel = 0x230u32;
        let sub_rel = 0x270u32;
        let bone_rel = 0x2B0u32;

        put32(&mut buf, contents_addr, 0x40);
        add_reloc(&mut relocs, 0, 0, 0);
        put32(&mut buf, contents_addr + 4, 1);
        put32(&mut buf, contents_addr + 0x40, model_rel);
        add_reloc(&mut relocs, 0, 0, 0x40);

        let m_abs = contents_addr + model_rel as usize;
        // Materials (+0x34)
        put32(&mut buf, m_abs + 0x34, mat_rel);
        add_reloc(&mut relocs, 0, 0, model_rel + 0x34);
        put32(&mut buf, m_abs + 0x38, 1);
        // Meshes (+0x40)
        put32(&mut buf, m_abs + 0x40, mesh_rel);
        add_reloc(&mut relocs, 0, 0, model_rel + 0x40);
        put32(&mut buf, m_abs + 0x44, 1);
        // Skeleton (+0x70)
        put32(&mut buf, m_abs + 0x70, bone_rel);
        add_reloc(&mut relocs, 0, 0, model_rel + 0x70);
        put32(&mut buf, m_abs + 0x74, 1);

        // Material 0: params_ptr, tex_cmds at commands+64, tex0_name at +0x48
        let mt = contents_addr + mat_rel as usize;
        put32(&mut buf, mt, params_rel);
        add_reloc(&mut relocs, 0, 0, mat_rel);
        put32(&mut buf, mt + 0x10, 64);
        add_reloc(&mut relocs, 0, 2, mat_rel + 0x10);
        put32(&mut buf, mt + 0x14, 2);
        put32(&mut buf, mt + 0x48, 0);
        add_reloc(&mut relocs, 0, 1, mat_rel + 0x48);
        // TexCmds: 0x0083 wrap_u=3 (MirroredRepeat << 12), wrap_v=0 (Clamp << 8)
        write_cmd(&mut buf, commands_addr + 64, 0x0083, 3u32 << 12);

        // Params: Coordinator 0 at +12 -> type=1 (Translate then Rotate/Scale), sx=2.0, sy=1.0, rot=0, tx=0.25, ty=0
        let pr = contents_addr + params_rel as usize;
        put32(&mut buf, pr + 12, 1u32 << 8);
        putf(&mut buf, pr + 16, 2.0);
        putf(&mut buf, pr + 20, 1.0);
        putf(&mut buf, pr + 28, 0.25);
        putf(&mut buf, pr + 32, 0.0);

        // Mesh 0 + SubMesh 0 (skinning = 2, bone_count = 1, palette[0] = 0)
        let ms = contents_addr + mesh_rel as usize;
        put32(&mut buf, ms + 0x08, 0);
        add_reloc(&mut relocs, 0, 2, mesh_rel + 0x08);
        put32(&mut buf, ms + 0x0C, 12);
        put32(&mut buf, ms + 0x10, sub_rel);
        add_reloc(&mut relocs, 0, 0, mesh_rel + 0x10);
        put32(&mut buf, ms + 0x14, 1);

        let sb = contents_addr + sub_rel as usize;
        buf[sb] = 2; // Rigid skinning
        buf[sb + 2..sb + 4].copy_from_slice(&1u16.to_le_bytes());
        buf[sb + 4..sb + 6].copy_from_slice(&0u16.to_le_bytes()); // Bone 0
        put32(&mut buf, sb + 0x2C, 48);
        add_reloc(&mut relocs, 0, 2, sub_rel + 0x2C);
        put32(&mut buf, sb + 0x30, 4);

        // Bone 0: parent=-1, scale=(1,1,1), rot=(0,0,0), trans=(5, 10, -2)
        let bn = contents_addr + bone_rel as usize;
        buf[bn + 4..bn + 6].copy_from_slice(&(-1i16).to_le_bytes());
        putf(&mut buf, bn + 8, 1.0);
        putf(&mut buf, bn + 12, 1.0);
        putf(&mut buf, bn + 16, 1.0);
        putf(&mut buf, bn + 32, 5.0);
        putf(&mut buf, bn + 36, 10.0);
        putf(&mut buf, bn + 40, -2.0);

        // Mesh enable commands & SubMesh draw commands
        let fmt_low: u32 = 0x0B | (0x07 << 4);
        let perm_low: u32 = 0x00 | (0x04 << 4);
        write_cmd(&mut buf, commands_addr, 0x0242, 1);
        write_cmd(&mut buf, commands_addr + 8, 0x0201, fmt_low);
        write_cmd(&mut buf, commands_addr + 16, 0x02BB, perm_low);
        write_cmd(&mut buf, commands_addr + 24, 0x0203, 0);
        add_reloc(&mut relocs, 2, 6, 24);
        write_cmd(&mut buf, commands_addr + 32, 0x0204, 0x10);
        write_cmd(&mut buf, commands_addr + 40, 0x0205, ((vert_stride as u32) << 16) | (2 << 28));
        let idxs_rel = (vert_count * vert_stride) as u32;
        write_cmd(&mut buf, commands_addr + 48, 0x0227, idxs_rel | 0x8000_0000);
        add_reloc(&mut relocs, 2, 7, 48);
        write_cmd(&mut buf, commands_addr + 56, 0x0228, idx_count as u32);

        for vi in 0..vert_count {
            let p = raw_addr + vi * vert_stride;
            putf(&mut buf, p, vi as f32);
            putf(&mut buf, p + 4, 1.0);
            putf(&mut buf, p + 8, 2.0);
            putf(&mut buf, p + 12, 0.5); // u = 0.5 -> sx*(0.5 - 0.25) = 0.5; test u=1.0 -> 2*(1-0.25)=1.5
            putf(&mut buf, p + 16, 0.25);
        }
        putf(&mut buf, raw_addr + 12, 1.0);
        for ki in 0..idx_count {
            let p = raw_addr + idxs_rel as usize + ki * 2;
            buf[p..p + 2].copy_from_slice(&(ki as u16).to_le_bytes());
        }
        put32(&mut buf, 0x2C, (relocs.len() * 4) as u32);
        for r in relocs {
            buf.extend_from_slice(&r.to_le_bytes());
        }

        let meshes = extract_bch_meshes(&buf);
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].wrap_s, 3); // MirroredRepeat
        assert_eq!(meshes[0].wrap_t, 0); // ClampToEdge
        assert!((meshes[0].uvs[0][0] - 1.5).abs() < 1e-4); // transformed UV
        assert_eq!(meshes[0].positions[0], [5.0, 11.0, 0.0]); // Rigid bone translated!
    }

    #[test]
    fn skips_numbered_normal_inc_occ_helper_maps_and_hilo8_textures() {
        for helper in [
            "pm0720_00_BodyNor1",
            "pm0720_00_BodyInc1",
            "pm0720_00_EyeNor1",
            "pm0720_00_BodyOcc1",
            "pm0720_00_MouthNor2",
        ] {
            assert!(is_mask_or_helper_texture(helper), "expected {helper} rejected");
        }
        for diffuse in ["pm0720_00_Body1", "pm0720_00_Eye1", "pm0720_00_Mouth1"] {
            assert!(!is_mask_or_helper_texture(diffuse), "expected {diffuse} accepted");
        }

        // Verify Hilo8 (format == 6) is skipped even if its name looks generic, and unit 0 diffuse beats tev0 unit 1 helper
        let contents_addr = 0x80usize;
        let contents_len = 0x360usize;
        let strings_addr = contents_addr + contents_len;
        // "pm0720_00_Body1\0" (0) + "pm0720_00_BodyNor1\0" (16)
        let strings = b"pm0720_00_Body1\0pm0720_00_BodyNor1\0\0\0\0\0\0\0\0\0\0\0\0\0"; // 48 B
        let pad_str = strings.len();
        let commands_addr = strings_addr + pad_str;
        let commands_len = 128usize;
        let raw_addr = commands_addr + commands_len;

        let vert_count = 3usize;
        let vert_stride = 20usize;
        let idx_count = 3usize;
        let idxs_rel = (vert_count * vert_stride) as u32;
        let tex_rel = idxs_rel + 16;
        let tex_bytes = 8 * 8 * 4;
        let reloc_addr = raw_addr + tex_rel as usize + tex_bytes;

        let mut relocs: Vec<u32> = Vec::new();
        let add_reloc = |r: &mut Vec<u32>, src: u32, tgt: u32, byte_off: u32| {
            let addr = if tgt == 1 { byte_off } else { byte_off >> 2 };
            r.push((src << 29) | (tgt << 25) | (addr & 0x01FF_FFFF));
        };
        let put32 = |b: &mut [u8], off: usize, v: u32| {
            b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };
        let write_cmd = |b: &mut [u8], slot: usize, reg: u16, mask: u32, param: u32| {
            b[slot..slot + 4].copy_from_slice(&param.to_le_bytes());
            b[slot + 4..slot + 8].copy_from_slice(&(((mask & 0xF) << 16) | reg as u32).to_le_bytes());
        };

        let mut buf = vec![0u8; reloc_addr];
        buf[0..4].copy_from_slice(MAGIC_BCH);
        buf[0x04] = 0x07;
        buf[0x05] = 0x07;
        put32(&mut buf, 0x08, contents_addr as u32);
        put32(&mut buf, 0x0C, strings_addr as u32);
        put32(&mut buf, 0x10, commands_addr as u32);
        put32(&mut buf, 0x14, raw_addr as u32);
        put32(&mut buf, 0x18, reloc_addr as u32);
        put32(&mut buf, 0x1C, contents_len as u32);
        put32(&mut buf, 0x20, pad_str as u32);
        put32(&mut buf, 0x24, commands_len as u32);
        put32(&mut buf, 0x28, (tex_rel as usize + tex_bytes) as u32);
        buf[strings_addr..strings_addr + strings.len()].copy_from_slice(strings);

        let model_rel = 0x50u32;
        let mat_rel = 0xF0u32;
        let params_rel = 0x150u32;
        let mesh_rel = 0x240u32;
        let sub_rel = 0x280u32;
        let tex_dict_rel = 0x2C0u32;
        let t0_rel = 0x2D0u32;

        put32(&mut buf, contents_addr, 0x40);
        add_reloc(&mut relocs, 0, 0, 0);
        put32(&mut buf, contents_addr + 4, 1);
        put32(&mut buf, contents_addr + 0x40, model_rel);
        add_reloc(&mut relocs, 0, 0, 0x40);

        // Texture dict with a Hilo8 texture named Body1 (format=6 -> must still be skipped by format guard)
        put32(&mut buf, contents_addr + 0x24, tex_dict_rel);
        add_reloc(&mut relocs, 0, 0, 0x24);
        put32(&mut buf, contents_addr + 0x28, 1);
        put32(&mut buf, contents_addr + tex_dict_rel as usize, t0_rel);
        add_reloc(&mut relocs, 0, 0, tex_dict_rel);
        let t0 = contents_addr + t0_rel as usize;
        put32(&mut buf, t0, 96);
        add_reloc(&mut relocs, 0, 2, t0_rel);
        put32(&mut buf, t0 + 4, 8);
        buf[t0 + 0x18] = 6; // Hilo8
        put32(&mut buf, t0 + 0x1C, 0);
        add_reloc(&mut relocs, 0, 1, t0_rel + 0x1C);
        write_cmd(&mut buf, commands_addr + 96, 0x0082, 0xF, (8 << 16) | 8);
        write_cmd(&mut buf, commands_addr + 104, 0x0085, 0xF, tex_rel);
        add_reloc(&mut relocs, 2, 4, 104);
        write_cmd(&mut buf, commands_addr + 112, 0x008E, 0xF, 6);
        write_cmd(&mut buf, commands_addr + 120, 0x023D, 0xF, 1);

        let m_abs = contents_addr + model_rel as usize;
        put32(&mut buf, m_abs + 0x34, mat_rel);
        add_reloc(&mut relocs, 0, 0, model_rel + 0x34);
        put32(&mut buf, m_abs + 0x38, 1);
        put32(&mut buf, m_abs + 0x40, mesh_rel);
        add_reloc(&mut relocs, 0, 0, model_rel + 0x40);
        put32(&mut buf, m_abs + 0x44, 1);

        // Material: tex0 = Body1 (at str 0), tex1 = BodyNor1 (at str 16), Fragment TEV0 references tex1 (unit 1)!
        let mt = contents_addr + mat_rel as usize;
        put32(&mut buf, mt, params_rel);
        add_reloc(&mut relocs, 0, 0, mat_rel);
        put32(&mut buf, mt + 0x10, 64);
        add_reloc(&mut relocs, 0, 2, mat_rel + 0x10);
        put32(&mut buf, mt + 0x14, 4);
        put32(&mut buf, mt + 0x48, 0);
        add_reloc(&mut relocs, 0, 1, mat_rel + 0x48);
        put32(&mut buf, mt + 0x4C, 16);
        add_reloc(&mut relocs, 0, 1, mat_rel + 0x4C);
        // Byte-masked writes to 0x0083: first set full word wrap_s=3, wrap_t=2; second byte0-only write must NOT wipe byte1 wraps
        write_cmd(&mut buf, commands_addr + 64, 0x0083, 0xF, (3u32 << 12) | (2u32 << 8));
        write_cmd(&mut buf, commands_addr + 72, 0x0083, 0x1, 0x02);

        let pr = contents_addr + params_rel as usize;
        put32(&mut buf, pr + 12, 0); // coord0 packed = 0
        put32(&mut buf, pr + 0xC8, 80);
        add_reloc(&mut relocs, 0, 2, params_rel + 0xC8);
        put32(&mut buf, pr + 0xCC, 2);
        // TEV0 0x00C0 references Texture1 (3+1 = 4) -> must NOT override unit 0 Body1!
        write_cmd(&mut buf, commands_addr + 80, 0x00C0, 0xF, 4);

        let ms = contents_addr + mesh_rel as usize;
        put32(&mut buf, ms + 0x08, 0);
        add_reloc(&mut relocs, 0, 2, mesh_rel + 0x08);
        put32(&mut buf, ms + 0x0C, 12);
        put32(&mut buf, ms + 0x10, sub_rel);
        add_reloc(&mut relocs, 0, 0, mesh_rel + 0x10);
        put32(&mut buf, ms + 0x14, 1);

        let sb = contents_addr + sub_rel as usize;
        put32(&mut buf, sb + 0x2C, 48);
        add_reloc(&mut relocs, 0, 2, sub_rel + 0x2C);
        put32(&mut buf, sb + 0x30, 4);

        write_cmd(&mut buf, commands_addr, 0x0242, 0xF, 1);
        write_cmd(&mut buf, commands_addr + 8, 0x0201, 0xF, 0x0B | (0x07 << 4));
        write_cmd(&mut buf, commands_addr + 16, 0x02BB, 0xF, 0x00 | (0x04 << 4));
        write_cmd(&mut buf, commands_addr + 24, 0x0203, 0xF, 0);
        add_reloc(&mut relocs, 2, 6, 24);
        write_cmd(&mut buf, commands_addr + 32, 0x0204, 0xF, 0x10);
        write_cmd(&mut buf, commands_addr + 40, 0x0205, 0xF, ((vert_stride as u32) << 16) | (2 << 28));
        write_cmd(&mut buf, commands_addr + 48, 0x0227, 0xF, idxs_rel | 0x8000_0000);
        add_reloc(&mut relocs, 2, 7, 48);
        write_cmd(&mut buf, commands_addr + 56, 0x0228, 0xF, idx_count as u32);
        for ki in 0..idx_count {
            let p = raw_addr + idxs_rel as usize + ki * 2;
            buf[p..p + 2].copy_from_slice(&(ki as u16).to_le_bytes());
        }
        put32(&mut buf, 0x2C, (relocs.len() * 4) as u32);
        for r in relocs {
            buf.extend_from_slice(&r.to_le_bytes());
        }

        assert!(extract_bch_textures(&buf).is_empty(), "Hilo8 texture must be skipped");
        let meshes = extract_bch_meshes(&buf);
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].material_tex_name, "pm0720_00_Body1");
        assert_eq!(meshes[0].wrap_s, 3);
        assert_eq!(meshes[0].wrap_t, 2);
    }

    #[test]
    fn texture_mapper_wraps_beat_dummy_0x2220_tex_commands_for_bc07_and_bc21() {
        for bc in [0x07u8, 0x21u8] {
            let contents_addr = 0x80usize;
            let contents_len = 0x360usize;
            let strings_addr = contents_addr + contents_len;
            let strings = b"pm0720_00_Body1\0";
            let pad_str = 16usize;
            let commands_addr = strings_addr + pad_str;
            let commands_len = 96usize;
            let raw_addr = commands_addr + commands_len;

            let vert_count = 3usize;
            let vert_stride = 20usize;
            let idx_count = 3usize;
            let idxs_rel = (vert_count * vert_stride) as u32;
            let reloc_addr = raw_addr + idxs_rel as usize + idx_count * 2;

            let mut relocs: Vec<u32> = Vec::new();
            let add_reloc = |r: &mut Vec<u32>, src: u32, tgt: u32, byte_off: u32| {
                let addr = if tgt == 1 { byte_off } else { byte_off >> 2 };
                r.push((src << 29) | (tgt << 25) | (addr & 0x01FF_FFFF));
            };
            let put32 = |b: &mut [u8], off: usize, v: u32| {
                b[off..off + 4].copy_from_slice(&v.to_le_bytes());
            };
            let write_cmd = |b: &mut [u8], slot: usize, reg: u16, param: u32| {
                b[slot..slot + 4].copy_from_slice(&param.to_le_bytes());
                b[slot + 4..slot + 8].copy_from_slice(&(0x000F_0000u32 | reg as u32).to_le_bytes());
            };

            let mut buf = vec![0u8; reloc_addr];
            buf[0..4].copy_from_slice(MAGIC_BCH);
            buf[0x04] = bc;
            buf[0x05] = bc;
            put32(&mut buf, 0x08, contents_addr as u32);
            put32(&mut buf, 0x0C, strings_addr as u32);
            put32(&mut buf, 0x10, commands_addr as u32);
            put32(&mut buf, 0x14, raw_addr as u32);
            let raw_len = (idxs_rel as usize + idx_count * 2) as u32;
            if bc >= 0x21 {
                put32(&mut buf, 0x18, 0);
                put32(&mut buf, 0x1C, reloc_addr as u32);
                put32(&mut buf, 0x20, contents_len as u32);
                put32(&mut buf, 0x24, pad_str as u32);
                put32(&mut buf, 0x28, commands_len as u32);
                put32(&mut buf, 0x2C, raw_len);
                put32(&mut buf, 0x30, 0);
            } else {
                put32(&mut buf, 0x18, reloc_addr as u32);
                put32(&mut buf, 0x1C, contents_len as u32);
                put32(&mut buf, 0x20, pad_str as u32);
                put32(&mut buf, 0x24, commands_len as u32);
                put32(&mut buf, 0x28, raw_len);
            }
            buf[strings_addr..strings_addr + strings.len()].copy_from_slice(strings);

            let model_rel = 0x50u32;
            let mat_rel = 0xF0u32;
            let params_rel = 0x160u32;
            let mapper_rel = 0x240u32;
            let mesh_rel = 0x280u32;
            let sub_rel = 0x2C0u32;

            put32(&mut buf, contents_addr, 0x40);
            add_reloc(&mut relocs, 0, 0, 0);
            put32(&mut buf, contents_addr + 4, 1);
            put32(&mut buf, contents_addr + 0x40, model_rel);
            add_reloc(&mut relocs, 0, 0, 0x40);

            let m_abs = contents_addr + model_rel as usize;
            put32(&mut buf, m_abs + 0x34, mat_rel);
            add_reloc(&mut relocs, 0, 0, model_rel + 0x34);
            put32(&mut buf, m_abs + 0x38, 1);
            put32(&mut buf, m_abs + 0x40, mesh_rel);
            add_reloc(&mut relocs, 0, 0, model_rel + 0x40);
            put32(&mut buf, m_abs + 0x44, 1);

            let mt = contents_addr + mat_rel as usize;
            put32(&mut buf, mt, params_rel);
            add_reloc(&mut relocs, 0, 0, mat_rel);
            put32(&mut buf, mt + 0x10, 64);
            add_reloc(&mut relocs, 0, 2, mat_rel + 0x10);
            put32(&mut buf, mt + 0x14, 2);

            let tex0_off = if bc >= 0x21 { 0x1C } else { 0x48 };
            put32(&mut buf, mt + tex0_off, 0);
            add_reloc(&mut relocs, 0, 1, mat_rel + tex0_off as u32);

            // Real MirroredRepeat wrap modes live in H3DTextureMapper[0]
            if bc < 0x21 {
                buf[mt + 0x18 + 1] = 3; // WrapU = MirroredRepeat
                buf[mt + 0x18 + 2] = 3; // WrapV = MirroredRepeat
            } else {
                put32(&mut buf, mt + 0x18, mapper_rel);
                add_reloc(&mut relocs, 0, 0, mat_rel + 0x18);
                let mp = contents_addr + mapper_rel as usize;
                buf[mp + 1] = 3;
                buf[mp + 2] = 3;
            }
            // Dummy 0x2220 (Repeat, Repeat) in TextureCommands must NOT clobber H3DTextureMapper
            write_cmd(&mut buf, commands_addr + 64, 0x0083, 0x2220);

            let ms = contents_addr + mesh_rel as usize;
            put32(&mut buf, ms + 0x08, 0);
            add_reloc(&mut relocs, 0, 2, mesh_rel + 0x08);
            put32(&mut buf, ms + 0x0C, 12);
            put32(&mut buf, ms + 0x10, sub_rel);
            add_reloc(&mut relocs, 0, 0, mesh_rel + 0x10);
            put32(&mut buf, ms + 0x14, 1);

            let sb = contents_addr + sub_rel as usize;
            put32(&mut buf, sb + 0x2C, 48);
            add_reloc(&mut relocs, 0, 2, sub_rel + 0x2C);
            put32(&mut buf, sb + 0x30, 4);

            write_cmd(&mut buf, commands_addr, 0x0242, 1);
            write_cmd(&mut buf, commands_addr + 8, 0x0201, 0x0B | (0x07 << 4));
            write_cmd(&mut buf, commands_addr + 16, 0x02BB, 0x00 | (0x04 << 4));
            write_cmd(&mut buf, commands_addr + 24, 0x0203, 0);
            add_reloc(&mut relocs, 2, 6, 24);
            write_cmd(&mut buf, commands_addr + 32, 0x0204, 0x10);
            write_cmd(&mut buf, commands_addr + 40, 0x0205, ((vert_stride as u32) << 16) | (2 << 28));
            write_cmd(&mut buf, commands_addr + 48, 0x0227, idxs_rel | 0x8000_0000);
            add_reloc(&mut relocs, 2, 7, 48);
            write_cmd(&mut buf, commands_addr + 56, 0x0228, idx_count as u32);
            for ki in 0..idx_count {
                let p = raw_addr + idxs_rel as usize + ki * 2;
                buf[p..p + 2].copy_from_slice(&(ki as u16).to_le_bytes());
            }
            put32(
                &mut buf,
                if bc >= 0x21 { 0x34 } else { 0x2C },
                (relocs.len() * 4) as u32,
            );
            for r in relocs {
                buf.extend_from_slice(&r.to_le_bytes());
            }

            let meshes = extract_bch_meshes(&buf);
            assert_eq!(meshes.len(), 1, "bc={bc:#x}");
            assert_eq!(meshes[0].material_tex_name, "pm0720_00_Body1");
            assert_eq!(meshes[0].wrap_s, 3, "bc={bc:#x} must keep MirroredRepeat wrapU");
            assert_eq!(meshes[0].wrap_t, 3, "bc={bc:#x} must keep MirroredRepeat wrapV");
        }
    }

    pub(crate) fn build_synthetic_skinned_bch() -> Vec<u8> {
        let put32 = |buf: &mut Vec<u8>, off: usize, v: u32| {
            buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };
        let putf32 = |buf: &mut Vec<u8>, off: usize, v: f32| {
            buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };
        let add_reloc = |relocs: &mut Vec<u32>, src: u32, tgt: u32, byte_off: u32| {
            let addr = if tgt == 1 { byte_off } else { byte_off >> 2 };
            relocs.push((src << 29) | (tgt << 25) | (addr & 0x01FF_FFFF));
        };
        let write_cmd = |buf: &mut Vec<u8>, off: usize, reg: u16, param: u32| {
            put32(buf, off, param);
            put32(buf, off + 4, (0xFu32 << 16) | (reg as u32));
        };

        let contents_addr = 0x80usize;
        let strings_addr = 0x400usize;
        let commands_addr = 0x440usize;
        let raw_addr = 0x540usize;

        let model_rel = 0x10u32;
        let mat_rel = 0x100u32;
        let params_rel = 0x190u32;
        let mesh_rel = 0x1A0u32;
        let sub_rel = 0x200u32;
        let bones_rel = 0x240u32;

        // Vertex layout: pos f32x3 (12) + bone_idx u8x2 (2) + bone_wt u8x2 (2) = 16 bytes/vert
        let vert_stride = 16usize;
        let idxs_rel = 0x40u32;
        let reloc_addr = raw_addr + 0x80;
        let mut buf = vec![0u8; reloc_addr];
        let mut relocs = Vec::new();

        buf[0..4].copy_from_slice(b"BCH\0");
        buf[4] = 0x07; // XY bc = 0x07 (legacy_reloc_diff == 0)
        put32(&mut buf, 0x08, contents_addr as u32);
        put32(&mut buf, 0x0C, strings_addr as u32);
        put32(&mut buf, 0x10, commands_addr as u32);
        put32(&mut buf, 0x14, raw_addr as u32);
        put32(&mut buf, 0x18, reloc_addr as u32);
        put32(&mut buf, 0x1C, (strings_addr - contents_addr) as u32);
        put32(&mut buf, 0x20, (commands_addr - strings_addr) as u32);
        put32(&mut buf, 0x24, (raw_addr - commands_addr) as u32);
        put32(&mut buf, 0x28, (reloc_addr - raw_addr) as u32);

        // String table: "Root\0Child\0BodyTex\0"
        let strs = b"Root\0Child\0BodyTex\0";
        buf[strings_addr..strings_addr + strs.len()].copy_from_slice(strs);

        put32(&mut buf, contents_addr, 8);
        add_reloc(&mut relocs, 0, 0, 0);
        put32(&mut buf, contents_addr + 4, 1);
        put32(&mut buf, contents_addr + 8, model_rel);
        add_reloc(&mut relocs, 0, 0, 8);

        let m_abs = contents_addr + model_rel as usize;
        put32(&mut buf, m_abs + 0x34, mat_rel);
        add_reloc(&mut relocs, 0, 0, model_rel + 0x34);
        put32(&mut buf, m_abs + 0x38, 1);
        put32(&mut buf, m_abs + 0x40, mesh_rel);
        add_reloc(&mut relocs, 0, 0, model_rel + 0x40);
        put32(&mut buf, m_abs + 0x44, 1);
        put32(&mut buf, m_abs + 0x70, bones_rel);
        add_reloc(&mut relocs, 0, 0, model_rel + 0x70);
        put32(&mut buf, m_abs + 0x74, 2);

        // 2 Bones (100 bytes each): Root (-1), Child (parent 0, ty=2.0, inv_bind ty=-2.0)
        for bi in 0..2 {
            let bo = contents_addr + bones_rel as usize + bi * 100;
            let parent: i16 = if bi == 0 { -1 } else { 0 };
            buf[bo + 4..bo + 6].copy_from_slice(&parent.to_le_bytes());
            putf32(&mut buf, bo + 8, 1.0);
            putf32(&mut buf, bo + 12, 1.0);
            putf32(&mut buf, bo + 16, 1.0);
            if bi == 1 {
                putf32(&mut buf, bo + 36, 2.0);
            }
            let inv = [
                1.0, 0.0, 0.0, 0.0, //
                0.0, 1.0, 0.0, if bi == 1 { -2.0 } else { 0.0 }, //
                0.0, 0.0, 1.0, 0.0,
            ];
            for (k, &v) in inv.iter().enumerate() {
                putf32(&mut buf, bo + 0x2C + k * 4, v);
            }
            let name_off = if bi == 0 { 0u32 } else { 5u32 };
            put32(&mut buf, bo + 0x5C, name_off);
            add_reloc(&mut relocs, 0, 1, bones_rel + (bi as u32) * 100 + 0x5C);
        }

        let mt = contents_addr + mat_rel as usize;
        put32(&mut buf, mt, params_rel);
        add_reloc(&mut relocs, 0, 0, mat_rel);
        put32(&mut buf, mt + 0x10, 88);
        add_reloc(&mut relocs, 0, 2, mat_rel + 0x10);
        put32(&mut buf, mt + 0x14, 2);
        buf[mt + 0x18 + 1] = 2; // inline H3DTextureMapper[0].WrapU = Repeat (bc < 0x21)
        buf[mt + 0x18 + 2] = 2; // inline H3DTextureMapper[0].WrapV = Repeat (bc < 0x21)
        put32(&mut buf, mt + 0x48, 11); // "BodyTex"
        add_reloc(&mut relocs, 0, 1, mat_rel + 0x48);

        let ms = contents_addr + mesh_rel as usize;
        put32(&mut buf, ms + 0x08, 0);
        add_reloc(&mut relocs, 0, 2, mesh_rel + 0x08);
        put32(&mut buf, ms + 0x0C, 16);
        put32(&mut buf, ms + 0x10, sub_rel);
        add_reloc(&mut relocs, 0, 0, mesh_rel + 0x10);
        put32(&mut buf, ms + 0x14, 1);

        let sb = contents_addr + sub_rel as usize;
        buf[sb] = 1; // Smooth skinning
        buf[sb + 2..sb + 4].copy_from_slice(&2u16.to_le_bytes()); // bone_count = 2
        buf[sb + 4..sb + 6].copy_from_slice(&0u16.to_le_bytes());
        buf[sb + 6..sb + 8].copy_from_slice(&1u16.to_le_bytes());
        put32(&mut buf, sb + 0x2C, 72);
        add_reloc(&mut relocs, 0, 2, sub_rel + 0x2C);
        put32(&mut buf, sb + 0x30, 4);

        // VSH uniform 8 (w = weight_scale = 1/255) via 0x02C0/0x02C1 float32 stream
        write_cmd(&mut buf, commands_addr, 0x02C0, 0x8000_0008);
        // PICA commands put param first (+0) then register/mask word (+4); uni_idx & 3 == 0 writes W
        putf32(&mut buf, commands_addr + 8, 1.0 / 255.0);
        put32(&mut buf, commands_addr + 12, (0xFu32 << 16) | 0x02C1);
        write_cmd(&mut buf, commands_addr + 16, 0x0242, 2);
        // 3 attrs: slot0=pos(0, f32x3 = 0xB), slot1=bone_idx(7, u8x2 = 0x5), slot2=bone_wt(8, u8x2 = 0x5)
        let fmt_word = 0xB | (0x5 << 4) | (0x5 << 8);
        write_cmd(&mut buf, commands_addr + 24, 0x0201, fmt_word);
        let perm_word = 0u32 | (7u32 << 4) | (8u32 << 8);
        write_cmd(&mut buf, commands_addr + 32, 0x02BB, perm_word);
        write_cmd(&mut buf, commands_addr + 40, 0x0203, 0);
        add_reloc(&mut relocs, 2, 6, 40);
        write_cmd(&mut buf, commands_addr + 48, 0x0204, 0x7654_0210);
        write_cmd(
            &mut buf,
            commands_addr + 56,
            0x0205,
            ((vert_stride as u32) << 16) | (3 << 28),
        );
        // Pad to submesh command byte 72
        write_cmd(&mut buf, commands_addr + 72, 0x0227, idxs_rel | 0x8000_0000);
        add_reloc(&mut relocs, 2, 7, 72);
        write_cmd(&mut buf, commands_addr + 80, 0x0228, 3);

        for vi in 0..3usize {
            let vo = raw_addr + vi * vert_stride;
            putf32(&mut buf, vo, vi as f32);
            putf32(&mut buf, vo + 4, 2.0);
            putf32(&mut buf, vo + 8, 0.0);
            buf[vo + 12] = 0; // palette slot 0 (Root)
            buf[vo + 13] = 1; // palette slot 1 (Child)
            buf[vo + 14] = 64; // ~0.25
            buf[vo + 15] = 191; // ~0.75
            let ip = raw_addr + idxs_rel as usize + vi * 2;
            buf[ip..ip + 2].copy_from_slice(&(vi as u16).to_le_bytes());
        }
        put32(&mut buf, 0x2C, (relocs.len() * 4) as u32);
        for r in relocs {
            buf.extend_from_slice(&r.to_le_bytes());
        }
        buf
    }

    #[test]
    fn extracts_skinned_model_bones_inv_bind_and_smooth_weights() {
        let buf = build_synthetic_skinned_bch();
        let skinned = extract_bch_skinned_model(&buf).expect("skinned model");
        assert_eq!(skinned.bones.len(), 2);
        assert_eq!(skinned.bones[0].name, "Root");
        assert_eq!(skinned.bones[1].name, "Child");
        assert!((skinned.bones[1].inv_bind[7] + 2.0).abs() < 1e-5);
        assert_eq!(skinned.meshes.len(), 1);
        assert_eq!(skinned.meshes[0].submeshes[0].skinning, 1);
        assert_eq!(skinned.meshes[0].submeshes[0].bone_palette, vec![0, 1]);
        assert!((skinned.meshes[0].bone_weights[0][0] - (64.0 / 255.0)).abs() < 1e-4);
        assert!((skinned.meshes[0].bone_weights[0][1] - (191.0 / 255.0)).abs() < 1e-4);
    }

    #[test]
    fn fixed_bone_weight_ignores_w_component_and_weight_scale() {
        let mut buf = build_synthetic_skinned_bch();
        let write_cmd = |b: &mut Vec<u8>, off: usize, reg: u16, param: u32| {
            b[off..off + 4].copy_from_slice(&param.to_le_bytes());
            b[off + 4..off + 8].copy_from_slice(&(((0xFu32) << 16) | (reg as u32)).to_le_bytes());
        };
        let put32 = |b: &mut Vec<u8>, off: usize, v: u32| {
            b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };
        let putf32 = |b: &mut Vec<u8>, off: usize, v: f32| {
            b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };

        // Rewrite mesh EnableCommands into unused end of commands section or extend enable_len safely.
        // Instead, rebuild commands cleanly right inside the same layout with fixed BoneIndex + BoneWeight.
        let contents_addr = 0x80usize;
        let commands_addr = 0x440usize;
        let raw_addr = 0x540usize;
        let mesh_rel = 0x1A0u32;
        let sub_rel = 0x200u32;
        let ms = contents_addr + mesh_rel as usize;
        let sb = contents_addr + sub_rel as usize;

        // Place enable commands at commands_addr (34 words = 136 bytes) and submesh commands at +144
        buf[commands_addr..raw_addr].fill(0);
        put32(&mut buf, ms + 0x0C, 34); // enable_len = 34 words
        put32(&mut buf, sb + 0x2C, 144);

        // VSH uniform 8 (w = 0.01 weight_scale) - must NOT scale fixed BoneWeight!
        write_cmd(&mut buf, commands_addr, 0x02C0, 0x8000_0008);
        putf32(&mut buf, commands_addr + 8, 0.01);
        put32(&mut buf, commands_addr + 12, (0xFu32 << 16) | 0x02C1);

        // 3 total attrs: slot 0 = Position (buffer), slot 1 = BoneIndex (fixed), slot 2 = BoneWeight (fixed)
        write_cmd(&mut buf, commands_addr + 16, 0x0242, 2);
        // BufferFormats: slot 0 pos(f32x3 = 0xB), plus fixed flags bits 49 & 50 set -> high word bits 17 & 18
        write_cmd(&mut buf, commands_addr + 24, 0x0201, 0xB);
        write_cmd(&mut buf, commands_addr + 32, 0x0202, (1 << 17) | (1 << 18));
        // Permutation: slot0=0(Pos), slot1=7(BoneIndex), slot2=8(BoneWeight)
        write_cmd(&mut buf, commands_addr + 40, 0x02BB, 0u32 | (7u32 << 4) | (8u32 << 8));
        write_cmd(&mut buf, commands_addr + 48, 0x0204, 0); // buf0 slot0 = perm 0
        // Note: buf_base/vert_offset already relocated by build_synthetic_skinned_bch at +40, so re-point 0x0203 directly to raw_addr and patch relocs.
        write_cmd(&mut buf, commands_addr + 56, 0x0205, (16u32 << 16) | (1 << 28));
        // Fixed attr slot 1 (BoneIndex): PICAVectorFloat24(1.0, 0.0, 0.0, 0.0) -> w0=0, w1=0, w2=0x003F_0000
        write_cmd(&mut buf, commands_addr + 64, 0x0232, 1);
        write_cmd(&mut buf, commands_addr + 72, 0x0233, 0);
        write_cmd(&mut buf, commands_addr + 80, 0x0234, 0);
        write_cmd(&mut buf, commands_addr + 88, 0x0235, 0x003F_0000);
        // Fixed attr slot 2 (BoneWeight): PICAVectorFloat24(1.0, 0.0, 0.0, 1.0) -> w0=0x3F00_0000, w1=0, w2=0x003F_0000
        write_cmd(&mut buf, commands_addr + 96, 0x0232, 2);
        write_cmd(&mut buf, commands_addr + 104, 0x0233, 0x3F00_0000);
        write_cmd(&mut buf, commands_addr + 112, 0x0234, 0);
        write_cmd(&mut buf, commands_addr + 120, 0x0235, 0x003F_0000);
        // Vertex buffer offset (cmd word 32 at byte 128) and submesh commands at byte 144
        write_cmd(&mut buf, commands_addr + 128, 0x0203, 0);
        write_cmd(&mut buf, commands_addr + 144, 0x0227, 0x40u32 | 0x8000_0000);
        write_cmd(&mut buf, commands_addr + 152, 0x0228, 3);

        // Update the two command->raw_data relocations at the end of `buf`
        let reloc_len = u32::from_le_bytes(buf[0x2C..0x30].try_into().unwrap()) as usize;
        let reloc_addr = u32::from_le_bytes(buf[0x18..0x1C].try_into().unwrap()) as usize;
        for ri in 0..(reloc_len / 4) {
            let roff = reloc_addr + ri * 4;
            let val = u32::from_le_bytes(buf[roff..roff + 4].try_into().unwrap());
            let src = val >> 29;
            let tgt = (val >> 25) & 0xF;
            if src == 2 && tgt == 6 {
                // old byte 40 -> new byte 128
                put32(&mut buf, roff, (2 << 29) | (6 << 25) | (128 >> 2));
            } else if src == 2 && tgt == 7 {
                // old byte 72 -> new byte 144
                put32(&mut buf, roff, (2 << 29) | (7 << 25) | (144 >> 2));
            }
        }

        let skinned = extract_bch_skinned_model(&buf).expect("skinned model with fixed attrs");
        assert_eq!(skinned.meshes.len(), 1);
        assert_eq!(skinned.meshes[0].weight_elements, 3);
        assert_eq!(skinned.meshes[0].bone_indices[0], [1, 0, 0, 0]);
        assert!((skinned.meshes[0].bone_weights[0][0] - 1.0).abs() < 1e-4);
        assert!(skinned.meshes[0].bone_weights[0][1].abs() < 1e-6);
        assert!(skinned.meshes[0].bone_weights[0][2].abs() < 1e-6);
        assert!(skinned.meshes[0].bone_weights[0][3].abs() < 1e-6);
    }

    #[test]
    fn cyclist_trainer_bch_is_excluded_from_bicycle_to_skateboard_patching() {
        let mut cyclist = build_synthetic_bch("tr0150_bike", 12, true);
        let s_addr = read_u32_le(&cyclist, 0x0C).unwrap() as usize;
        let s_len = read_u32_le(&cyclist, 0x24).unwrap() as usize;
        let extra = b"tr0150_head\0Waist\0";
        if s_len >= extra.len() + 12 {
            cyclist[s_addr + s_len - extra.len()..s_addr + s_len].copy_from_slice(extra);
        }
        assert!(
            !is_bicycle_bch(&cyclist),
            "human Cyclist NPC with tr0150_head/Waist must not be detected as a standalone bicycle"
        );

        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        let garc = title.romfs_file_slice("a/0/2/1").expect("open a/0/2/1");
        let idx = crate::garc::GarcIndex::parse(garc).expect("parse a/0/2/1");

        let inspect_entry = |ei: usize| -> bool {
            let raw = idx.entry_slice(garc, ei).unwrap();
            let owned;
            let buf = if raw.first() == Some(&0x11) {
                owned = crate::pokexy_dex::try_decompress_lz11(raw).unwrap();
                owned.as_slice()
            } else {
                raw
            };
            find_bch_ranges(buf)
                .into_iter()
                .any(|(s, e)| is_bicycle_bch(&buf[s..e]))
        };

        assert!(
            !inspect_entry(117),
            "a/0/2/1[117] Cyclist trainer model must NOT match is_bicycle_bch"
        );
        assert!(
            inspect_entry(269),
            "a/0/2/1[269] Green Bicycle object model must match is_bicycle_bch"
        );
        assert!(
            inspect_entry(272),
            "a/0/2/1[272] Yellow Bicycle object model must match is_bicycle_bch"
        );
    }
}
