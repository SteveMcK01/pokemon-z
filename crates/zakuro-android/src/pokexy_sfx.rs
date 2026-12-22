//! Native UI button sound effect extraction from Pokémon X/Y's `/sound/xy_sound.bcsar`.
//!
//! Extracts the original 3DS `CWAV` UI sound effects (`DECIDE`, `DECIDE2`, `CANCEL`,
//! `SELECT`, `OPEN`, `CLOSE`, `BEEP`) by symbol name from `STRG -> INFO -> CBNK -> CWAR -> CWAV`,
//! decodes Nintendo DSP-ADPCM into PCM16 mono `.wav` files cached under `<files_dir>/pokez_sfx/`,
//! so Android `SoundPool` can play instant ~5 ms native XY UI clicks over continuous BGM.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug)]
pub struct UiSfxSpec {
    pub symbol: &'static str,
    pub filename: &'static str,
}

pub const UI_SFX_SPECS: &[UiSfxSpec] = &[
    UiSfxSpec {
        symbol: "SEQ_SE_DECIDE1",
        filename: "decide.wav",
    },
    UiSfxSpec {
        symbol: "SEQ_SE_DECIDE2",
        filename: "decide2.wav",
    },
    UiSfxSpec {
        symbol: "SEQ_SE_CANCEL1",
        filename: "cancel.wav",
    },
    UiSfxSpec {
        symbol: "SEQ_SE_SELECT1",
        filename: "select.wav",
    },
    UiSfxSpec {
        symbol: "SEQ_SE_OPEN1",
        filename: "open.wav",
    },
    UiSfxSpec {
        symbol: "SEQ_SE_CLOSE1",
        filename: "close.wav",
    },
    UiSfxSpec {
        symbol: "SEQ_SE_BEEP",
        filename: "beep.wav",
    },
];

fn u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn i16_le(buf: &[u8], off: usize) -> Option<i16> {
    let b = buf.get(off..off + 2)?;
    Some(i16::from_le_bytes([b[0], b[1]]))
}

fn u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_ref(buf: &[u8], off: usize) -> Option<(u16, u32)> {
    let ty = u16_le(buf, off)?;
    let rel = u32_le(buf, off + 4)?;
    Some((ty, rel))
}

fn sized_blocks(buf: &[u8]) -> Option<Vec<(u16, usize, usize)>> {
    let cnt = u32_le(buf, 0x10)? as usize;
    let mut out = Vec::with_capacity(cnt.min(16));
    for i in 0..cnt.min(16) {
        let base = 0x14 + i * 12;
        let ty = u16_le(buf, base)?;
        let off = u32_le(buf, base + 4)? as usize;
        let sz = u32_le(buf, base + 8)? as usize;
        out.push((ty, off, sz));
    }
    Some(out)
}

fn find_block_by_magic<'a>(buf: &'a [u8], magic: &[u8; 4]) -> Option<&'a [u8]> {
    for &(_, off, sz) in &sized_blocks(buf)? {
        if off + 8 <= buf.len() && &buf[off..off + 4] == magic {
            let end = off.saturating_add(sz).min(buf.len());
            return Some(&buf[off..end]);
        }
    }
    None
}

fn read_ref_table(buf: &[u8], base: usize, ref_off: usize) -> Option<(usize, Vec<(u16, u32)>)> {
    let (_, rel) = read_ref(buf, ref_off)?;
    if rel == u32::MAX {
        return None;
    }
    let tbase = base.checked_add(rel as usize)?;
    let cnt = u32_le(buf, tbase)? as usize;
    if cnt > 65_536 {
        return None;
    }
    let mut refs = Vec::with_capacity(cnt);
    for i in 0..cnt {
        refs.push(read_ref(buf, tbase + 4 + i * 8)?);
    }
    Some((tbase, refs))
}

/// Decodes Nintendo 3DS DSP-ADPCM frames (8 bytes -> up to 14 mono PCM16 samples).
pub fn decode_dsp_adpcm(
    data: &[u8],
    num_samples: usize,
    coefs: &[i16; 16],
    init_yn1: i16,
    init_yn2: i16,
) -> Vec<i16> {
    let mut out = Vec::with_capacity(num_samples);
    let mut yn1 = init_yn1 as i32;
    let mut yn2 = init_yn2 as i32;
    let mut pos = 0usize;

    while out.len() < num_samples && pos < data.len() {
        let header = data[pos];
        pos += 1;
        let scale = 1i32 << (header & 0x0F);
        let coef_idx = ((header >> 4) & 0x07) as usize;
        let c0 = coefs[coef_idx * 2] as i32;
        let c1 = coefs[coef_idx * 2 + 1] as i32;

        let remaining = (num_samples - out.len()).min(14);
        let mut produced = 0usize;
        for _ in 0..7 {
            if pos >= data.len() || produced >= remaining {
                break;
            }
            let byte = data[pos];
            pos += 1;
            for shift in [4u8, 0u8] {
                if produced >= remaining {
                    break;
                }
                let mut nib = ((byte >> shift) & 0x0F) as i32;
                if nib >= 8 {
                    nib -= 16;
                }
                let pred = ((nib * scale) << 11) + 1024 + c0 * yn1 + c1 * yn2;
                let sample = (pred >> 11).clamp(-32768, 32767);
                yn2 = yn1;
                yn1 = sample;
                out.push(sample as i16);
                produced += 1;
            }
        }
    }
    out
}

/// Encodes mono PCM16 samples as a standard 44-byte RIFF WAVE file.
pub fn encode_wav_pcm16_mono(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate.saturating_mul(2);
    let mut wav = Vec::with_capacity(44 + samples.len() * 2);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

/// Decodes a 3DS `CWAV` binary into a standard RIFF PCM16 mono `.wav` byte buffer.
pub fn decode_cwav_to_wav(cwav: &[u8]) -> Option<Vec<u8>> {
    if cwav.get(0..4) != Some(b"CWAV") {
        return None;
    }
    let info_blk = find_block_by_magic(cwav, b"INFO")?;
    let data_blk = find_block_by_magic(cwav, b"DATA")?;
    let w_info = 8usize;
    let encoding = *info_blk.get(w_info)?;
    let sample_rate = u32_le(info_blk, w_info + 4)?;
    let loop_end = u32_le(info_blk, w_info + 12)? as usize;
    if sample_rate == 0 || loop_end == 0 {
        return None;
    }

    let ch_tbl = w_info + 0x14;
    let ch_cnt = u32_le(info_blk, ch_tbl)? as usize;
    if ch_cnt == 0 {
        return None;
    }
    let (_, ch0_rel) = read_ref(info_blk, ch_tbl + 4)?;
    let ch0 = ch_tbl.checked_add(ch0_rel as usize)?;
    let (_, data_rel) = read_ref(info_blk, ch0)?;
    let data_start = 8usize.checked_add(data_rel as usize)?;
    let raw_data = data_blk.get(data_start..)?;

    let samples: Vec<i16> = match encoding {
        0 => {
            // PCM8
            raw_data
                .iter()
                .take(loop_end)
                .map(|&b| ((b as i8) as i16) << 8)
                .collect()
        }
        1 => {
            // PCM16
            let mut out = Vec::with_capacity(loop_end);
            for chunk in raw_data.chunks_exact(2).take(loop_end) {
                out.push(i16::from_le_bytes([chunk[0], chunk[1]]));
            }
            out
        }
        2 => {
            // DSP-ADPCM
            let (adpcm_ty, adpcm_rel) = read_ref(info_blk, ch0 + 8)?;
            if adpcm_ty != 0x0300 || adpcm_rel == u32::MAX {
                return None;
            }
            let adpcm_off = ch0.checked_add(adpcm_rel as usize)?;
            let mut coefs = [0i16; 16];
            for (i, c) in coefs.iter_mut().enumerate() {
                *c = i16_le(info_blk, adpcm_off + i * 2)?;
            }
            // Context starts at +0x20: pred_scale(u8), pad(u8), yn1(i16), yn2(i16)
            let yn1 = i16_le(info_blk, adpcm_off + 34).unwrap_or(0);
            let yn2 = i16_le(info_blk, adpcm_off + 36).unwrap_or(0);
            decode_dsp_adpcm(raw_data, loop_end, &coefs, yn1, yn2)
        }
        _ => return None,
    };

    if samples.is_empty() {
        return None;
    }
    Some(encode_wav_pcm16_mono(sample_rate, &samples))
}

/// Parses `sound/xy_sound.bcsar` and extracts `(filename, wav_bytes)` pairs for all available UI SFX specs.
pub fn extract_xy_ui_sfx_wavs(bcsar: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    if bcsar.get(0..4) != Some(b"CSAR") {
        return Vec::new();
    }
    let Some(parts) = sized_blocks(bcsar) else {
        return Vec::new();
    };
    let strg_blk = parts
        .iter()
        .find(|&&(t, off, _)| t == 0x2000 && bcsar.get(off..off + 4) == Some(b"STRG"))
        .map(|&(_, off, sz)| &bcsar[off..off + sz]);
    let info_blk = parts
        .iter()
        .find(|&&(t, off, _)| t == 0x2001 && bcsar.get(off..off + 4) == Some(b"INFO"))
        .map(|&(_, off, sz)| &bcsar[off..off + sz]);
    let file_blk = parts
        .iter()
        .find(|&&(t, off, _)| t == 0x2002 && bcsar.get(off..off + 4) == Some(b"FILE"))
        .map(|&(_, off, sz)| &bcsar[off..off + sz]);

    let (Some(strg), Some(info), Some(file_sec)) = (strg_blk, info_blk, file_blk) else {
        return Vec::new();
    };

    // Map STRG symbol names to string_id
    let Some((_, st_rel)) = read_ref(strg, 8) else {
        return Vec::new();
    };
    let st_base = 8 + st_rel as usize;
    let Some(scnt) = u32_le(strg, st_base).map(|v| v as usize) else {
        return Vec::new();
    };
    let wanted_syms: Vec<&'static str> = UI_SFX_SPECS.iter().map(|s| s.symbol).collect();
    let mut sym_to_id: HashMap<&'static str, u32> = HashMap::new();
    for sid in 0..scnt {
        let entry = st_base + 4 + sid * 12;
        let Some(so) = u32_le(strg, entry + 4).map(|v| v as usize) else {
            break;
        };
        let Some(slen) = u32_le(strg, entry + 8).map(|v| v as usize) else {
            break;
        };
        if slen == 0 {
            continue;
        }
        let Some(raw) = strg.get(st_base + so..st_base + so + slen - 1) else {
            continue;
        };
        if let Ok(name) = std::str::from_utf8(raw) {
            if let Some(&spec_sym) = wanted_syms.iter().find(|&&w| w == name) {
                sym_to_id.insert(spec_sym, sid as u32);
            }
        }
    }
    if sym_to_id.is_empty() {
        return Vec::new();
    }

    // INFO subtables by Reference type_id
    let ib = 8usize;
    let mut sound_tbl = None;
    let mut bank_tbl = None;
    let mut war_tbl = None;
    let mut file_tbl = None;
    for i in 0..7 {
        let Some((ty, _)) = read_ref(info, ib + i * 8) else {
            continue;
        };
        match ty {
            0x2100 => sound_tbl = read_ref_table(info, ib, ib + i * 8),
            0x2101 => bank_tbl = read_ref_table(info, ib, ib + i * 8),
            0x2103 => war_tbl = read_ref_table(info, ib, ib + i * 8),
            0x2106 => file_tbl = read_ref_table(info, ib, ib + i * 8),
            _ => {}
        }
    }
    let (
        Some((s_tb, sound_refs)),
        Some((b_tb, bank_refs)),
        Some((w_tb, war_refs)),
        Some((f_tb, file_refs)),
    ) = (sound_tbl, bank_tbl, war_tbl, file_tbl)
    else {
        return Vec::new();
    };

    let get_file = |fid: usize| -> Option<&[u8]> {
        let &(_, rel) = file_refs.get(fid)?;
        let fb = f_tb + rel as usize;
        let (det_ty, det_rel) = read_ref(info, fb)?;
        if det_ty != 0x220C || det_rel == u32::MAX {
            return None;
        }
        let det_base = fb + det_rel as usize;
        let (_, ir) = read_ref(info, det_base)?;
        let isz = u32_le(info, det_base + 8)? as usize;
        let abs_start = 8usize.checked_add(ir as usize)?;
        file_sec.get(abs_start..abs_start.saturating_add(isz))
    };

    let mut sid_to_sound: HashMap<u32, usize> = HashMap::new();
    for &(rt, rel) in &sound_refs {
        if rt != 0x2200 || rel == u32::MAX {
            continue;
        }
        let sb = s_tb + rel as usize;
        if let (Some(flags), Some(str_id)) = (u32_le(info, sb + 0x14), u32_le(info, sb + 0x18)) {
            if (flags & 1) != 0 {
                sid_to_sound.insert(str_id, sb);
            }
        }
    }

    let mut results = Vec::new();
    for spec in UI_SFX_SPECS {
        let Some(&str_id) = sym_to_id.get(spec.symbol) else {
            continue;
        };
        let Some(&sb) = sid_to_sound.get(&str_id) else {
            continue;
        };
        let Some((dt, drel)) = read_ref(info, sb + 0x0C) else {
            continue;
        };
        if dt != 0x2203 || drel == u32::MAX {
            continue;
        }
        let sq = sb + drel as usize;
        let Some((_, bt_rel)) = read_ref(info, sq) else {
            continue;
        };
        let bt_base = sq + bt_rel as usize;
        let Some(bcnt) = u32_le(info, bt_base).map(|v| v as usize) else {
            continue;
        };
        let mut bank_idx = None;
        for bi in 0..bcnt.min(8) {
            if let Some(raw_id) = u32_le(info, bt_base + 4 + bi * 4) {
                if raw_id != u32::MAX {
                    bank_idx = Some((raw_id & 0x00FF_FFFF) as usize);
                    break;
                }
            }
        }
        let Some(bid) = bank_idx else {
            continue;
        };
        let Some(&(_, brel)) = bank_refs.get(bid) else {
            continue;
        };
        let Some(bfid) = u32_le(info, b_tb + brel as usize).map(|v| v as usize) else {
            continue;
        };
        let Some(cbnk) = get_file(bfid) else {
            continue;
        };
        let Some(cbnk_info) = find_block_by_magic(cbnk, b"INFO") else {
            continue;
        };
        let cib = 8usize;
        let Some((_, wr)) = read_ref(cbnk_info, cib) else {
            continue;
        };
        let wt_base = cib + wr as usize;
        let Some(wcnt) = u32_le(cbnk_info, wt_base).map(|v| v as usize) else {
            continue;
        };
        if wcnt == 0 {
            continue;
        }
        let (Some(war_raw), Some(wave_idx)) =
            (u32_le(cbnk_info, wt_base + 4), u32_le(cbnk_info, wt_base + 8))
        else {
            continue;
        };
        let war_idx = (war_raw & 0x00FF_FFFF) as usize;
        let Some(&(_, wrel)) = war_refs.get(war_idx) else {
            continue;
        };
        let Some(wfid) = u32_le(info, w_tb + wrel as usize).map(|v| v as usize) else {
            continue;
        };
        let Some(cwar) = get_file(wfid) else {
            continue;
        };
        let (Some(cwar_info), Some(cwar_file)) = (
            find_block_by_magic(cwar, b"INFO"),
            find_block_by_magic(cwar, b"FILE"),
        ) else {
            continue;
        };
        let Some(ncwav) = u32_le(cwar_info, 8).map(|v| v as usize) else {
            continue;
        };
        if (wave_idx as usize) >= ncwav {
            continue;
        }
        let rent = 12 + (wave_idx as usize) * 12;
        let (Some(c_rel), Some(c_sz)) = (
            u32_le(cwar_info, rent + 4).map(|v| v as usize),
            u32_le(cwar_info, rent + 8).map(|v| v as usize),
        ) else {
            continue;
        };
        let Some(cwav) = cwar_file.get(8 + c_rel..8 + c_rel + c_sz) else {
            continue;
        };
        if let Some(wav) = decode_cwav_to_wav(cwav) {
            results.push((spec.filename, wav));
        }
    }
    results
}

pub fn sfx_dir(base_dir: &Path) -> PathBuf {
    base_dir.join("pokez_sfx")
}

/// Ensures all 7 XY UI sound effect `.wav` files are cached under `<base_dir>/pokez_sfx/`.
/// Skips parsing `xy_sound.bcsar` when all files already exist on disk.
pub fn ensure_extracted_from_title(title: &zakuro_fs::Title, base_dir: Option<&Path>) {
    let Some(base) = base_dir else {
        return;
    };
    let dir = sfx_dir(base);
    let all_cached = UI_SFX_SPECS.iter().all(|s| {
        std::fs::metadata(dir.join(s.filename))
            .map(|m| m.len() > 44)
            .unwrap_or(false)
    });
    if all_cached {
        return;
    }
    let Some(bcsar) = title.read_romfs_file("sound/xy_sound.bcsar") else {
        log::warn!("PokeZ SFX: sound/xy_sound.bcsar not found in RomFS");
        return;
    };
    let wavs = extract_xy_ui_sfx_wavs(&bcsar);
    if wavs.is_empty() {
        log::warn!("PokeZ SFX: no UI SFX decoded from xy_sound.bcsar");
        return;
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("PokeZ SFX: create_dir_all failed: {e}");
        return;
    }
    let mut written = 0usize;
    for (name, bytes) in wavs {
        let final_path = dir.join(name);
        let tmp_path = dir.join(format!("{name}.tmp"));
        if std::fs::write(&tmp_path, &bytes).is_ok() && std::fs::rename(&tmp_path, &final_path).is_ok() {
            written += 1;
        } else {
            let _ = std::fs::remove_file(&tmp_path);
        }
    }
    log::info!("PokeZ SFX: cached {written}/{} UI SFX WAVs at {}", UI_SFX_SPECS.len(), dir.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsp_adpcm_and_wav_roundtrip_header_is_valid() {
        let coefs = [0i16; 16];
        let frame = [0x00u8, 0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE];
        let samples = decode_dsp_adpcm(&frame, 14, &coefs, 0, 0);
        assert_eq!(samples.len(), 14);
        assert_ne!(samples, vec![0i16; 14]);

        let wav = encode_wav_pcm16_mono(32728, &samples);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(u32_le(&wav, 24), Some(32728));
        assert_eq!(u16_le(&wav, 22), Some(1));
        assert_eq!(u16_le(&wav, 34), Some(16));
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32_le(&wav, 40), Some((samples.len() * 2) as u32));
        assert_eq!(wav.len(), 44 + samples.len() * 2);
    }

    #[test]
    fn real_rom_xy_sound_bcsar_extracts_all_seven_ui_sfx() {
        let rom_path = Path::new(
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds",
        );
        if !rom_path.is_file() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("open Pokemon X ROM");
        let bcsar = title
            .read_romfs_file("sound/xy_sound.bcsar")
            .expect("read sound/xy_sound.bcsar");
        let extracted = extract_xy_ui_sfx_wavs(&bcsar);
        assert_eq!(
            extracted.len(),
            UI_SFX_SPECS.len(),
            "expected all 7 UI SFX WAVs, got {:?}",
            extracted.iter().map(|(n, b)| (n, b.len())).collect::<Vec<_>>()
        );
        for (name, wav) in &extracted {
            assert_eq!(&wav[0..4], b"RIFF", "{name} RIFF header");
            assert_eq!(&wav[8..16], b"WAVEfmt ", "{name} WAVEfmt header");
            let sr = u32_le(wav, 24).unwrap();
            assert_eq!(sr, 32728, "{name} sample rate");
            let data_len = u32_le(wav, 40).unwrap() as usize;
            let sample_count = data_len / 2;
            let dur_ms = sample_count * 1000 / sr as usize;
            assert!(
                (80..=400).contains(&dur_ms),
                "{name} unexpected duration {dur_ms}ms"
            );
            // Compute RMS amplitude across PCM16 payload to verify non-silent audio.
            let sum_sq: f64 = wav[44..]
                .chunks_exact(2)
                .map(|c| {
                    let s = i16::from_le_bytes([c[0], c[1]]) as f64;
                    s * s
                })
                .sum();
            let rms = (sum_sq / sample_count as f64).sqrt();
            assert!(rms > 200.0, "{name} audio RMS too low: {rms}");
        }
    }
}
