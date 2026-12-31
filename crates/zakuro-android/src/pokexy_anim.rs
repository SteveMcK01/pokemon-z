//! Pokémon X/Y (`GF1MotionPack`) & Sun/Moon Overworld (`GFL2` `GFMotion`) Animator.
//!
//! Decodes GameFreak's `GF1` skeletal motion binary format (`a/0/0/7` `+5` `PB` battle packs and
//! `+6` `PK` Amie packs) as well as optional BYOD Sun/Moon & USUM overworld `GFL2` `GFMotion`
//! Idle/Walk/Run animations (`0x00060000`), evaluates all keyframes with quaternion blending and
//! exact 3DS `IsSegmentScaleCompensate` FK, and skins bind meshes at 30 Hz with zero heap churn.

use crate::pokexy_bch::{mul_3x4, BchBone, ExtractedBchSkinnedModel};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;
use zakuro_gpu::scene3d::{Scene3DModel, Scene3DSubMesh, Scene3DTexture};

/// GameFreak stores GF1 Hermite slopes scaled at 30 ticks/s (matching SPICA `SlopeScale = 1/30f`).
const GF1_SLOPE_SCALE: f32 = 1.0 / 30.0;
const MAX_BONES: usize = 256;
/// `H3DBoneFlags.IsSegmentScaleCompensate` (`1u << 22`, Maya-style uniform segment scale inheritance).
const H3D_BONE_FLAG_SEGMENT_SCALE_COMPENSATE: u32 = 1u32 << 22;

#[derive(Debug, Clone)]
pub enum MotCurve {
    Const(f32),
    Linear(Vec<(f32, f32)>),
    Hermite(Vec<(f32, f32, f32)>),
}

impl MotCurve {
    pub fn eval(&self, frame: f32) -> f32 {
        match self {
            MotCurve::Const(v) => *v,
            MotCurve::Linear(keys) => {
                let Some(&(f_first, v_first)) = keys.first() else {
                    return 0.0;
                };
                if keys.len() == 1 || frame <= f_first {
                    return v_first;
                }
                let &(f_last, v_last) = keys.last().unwrap();
                if frame >= f_last {
                    return v_last;
                }
                let idx = keys.partition_point(|k| k.0 <= frame);
                let i0 = idx.saturating_sub(1);
                let i1 = (i0 + 1).min(keys.len() - 1);
                let (f0, v0) = keys[i0];
                let (f1, v1) = keys[i1];
                let diff = f1 - f0;
                if diff <= 1e-6 {
                    v0
                } else {
                    let w = ((frame - f0) / diff).clamp(0.0, 1.0);
                    v0 + (v1 - v0) * w
                }
            }
            MotCurve::Hermite(keys) => {
                let Some(&(f_first, v_first, _)) = keys.first() else {
                    return 0.0;
                };
                if keys.len() == 1 || frame <= f_first {
                    return v_first;
                }
                let &(f_last, v_last, _) = keys.last().unwrap();
                if frame >= f_last {
                    return v_last;
                }
                let idx = keys.partition_point(|k| k.0 <= frame);
                let i0 = idx.saturating_sub(1);
                let i1 = (i0 + 1).min(keys.len() - 1);
                let (f0, v0, s0) = keys[i0];
                let (f1, v1, s1) = keys[i1];
                let diff = f1 - f0;
                if diff <= 1e-6 {
                    v0
                } else {
                    let w = ((frame - f0) / diff).clamp(0.0, 1.0);
                    v0 + (v0 - v1) * (2.0 * w - 3.0) * w * w
                        + diff * w * (w - 1.0) * (s0 * (w - 1.0) + s1 * w)
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Gf1MotBone {
    pub name: String,
    pub parent: i16,
    pub flags: u8,
    pub _childs: u8,
    pub _translation: [f32; 3],
    pub _quat_rotation: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct Gf1BoneTrack {
    pub name: String,
    pub is_world_space: bool,
    /// `[Tx, Ty, Tz, Rx, Ry, Rz, Sx, Sy, Sz]`
    pub channels: [Option<MotCurve>; 9],
}

#[derive(Debug, Clone)]
pub struct Gf1Motion {
    pub slot: u16,
    pub frames_count: u16,
    pub bones: Vec<Gf1BoneTrack>,
}

#[derive(Debug, Clone)]
pub struct Gf1MotionPack {
    pub _skeleton: Vec<Gf1MotBone>,
    pub motions: Vec<Gf1Motion>,
}

impl Gf1MotionPack {
    pub fn find_slot(&self, slot: u16) -> Option<&Gf1Motion> {
        self.motions.iter().find(|m| m.slot == slot)
    }

    pub fn first_non_empty(&self) -> Option<&Gf1Motion> {
        self.motions.first()
    }
}

#[inline]
fn read_u16(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

#[inline]
fn read_i16(data: &[u8], off: usize) -> Option<i16> {
    let b = data.get(off..off + 2)?;
    Some(i16::from_le_bytes([b[0], b[1]]))
}

#[inline]
fn read_u24(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 3)?;
    Some((b[0] as u32) | ((b[1] as u32) << 8) | ((b[2] as u32) << 16))
}

#[inline]
fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[inline]
fn read_f32(data: &[u8], off: usize) -> Option<f32> {
    let b = data.get(off..off + 4)?;
    let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    Some(if v.is_finite() { v } else { 0.0 })
}

fn read_skeleton(data: &[u8], mut pos: usize) -> Option<Vec<Gf1MotBone>> {
    let bones_count = *data.get(pos)? as usize;
    let _first_skel_idx = *data.get(pos + 1)?;
    pos += 2;
    if bones_count == 0 || bones_count > MAX_BONES {
        return None;
    }
    if pos + (bones_count - 1) * 3 > data.len() {
        return None;
    }
    let mut out = Vec::with_capacity(bones_count);
    out.push(Gf1MotBone {
        name: "Origin".to_owned(),
        parent: -1,
        flags: 0,
        _childs: 0,
        _translation: [0.0; 3],
        _quat_rotation: [0.0, 0.0, 0.0, 1.0],
    });
    for _ in 1..bones_count {
        out.push(Gf1MotBone {
            name: String::new(),
            parent: data[pos] as i16,
            flags: data[pos + 1],
            _childs: data[pos + 2],
            _translation: [0.0; 3],
            _quat_rotation: [0.0, 0.0, 0.0, 1.0],
        });
        pos += 3;
    }
    for b in out.iter_mut().skip(1) {
        let start = pos;
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        if pos >= data.len() {
            return None;
        }
        b.name = String::from_utf8_lossy(&data[start..pos]).into_owned();
        pos += 1;
    }
    pos = (pos + 3) & !3;
    if pos + bones_count * 28 > data.len() {
        return None;
    }
    for b in &mut out {
        b._translation = [
            read_f32(data, pos)?,
            read_f32(data, pos + 4)?,
            read_f32(data, pos + 8)?,
        ];
        b._quat_rotation = [
            read_f32(data, pos + 12)?,
            read_f32(data, pos + 16)?,
            read_f32(data, pos + 20)?,
            read_f32(data, pos + 24)?,
        ];
        pos += 28;
    }
    Some(out)
}

fn parse_gf1_motion(
    data: &[u8],
    start: usize,
    skeleton: &[Gf1MotBone],
    slot: u16,
) -> Option<Gf1Motion> {
    let mut cur = start;
    let octals_count = read_u16(data, cur)? as usize;
    let frames_count = read_u16(data, cur + 2)?;
    cur += 4;
    if octals_count == 0 || octals_count > 16384 {
        return None;
    }

    let mut octals = Vec::with_capacity(octals_count);
    let mut kf_lists_count = 0usize;
    let mut cur_oct = 0u32;
    for i in 0..octals_count {
        if (i & 7) == 0 {
            cur_oct = read_u24(data, cur)?;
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

    let mut key_frames: Vec<Vec<u16>> = Vec::with_capacity(kf_lists_count);
    for _ in 0..kf_lists_count {
        let count = if frame16 {
            let v = read_u16(data, cur)? as usize;
            cur += 2;
            v
        } else {
            let v = *data.get(cur)? as usize;
            cur += 1;
            v
        };
        if count > 4096 {
            return None;
        }
        let mut frames = Vec::with_capacity(count + 2);
        frames.push(0);
        for _ in 0..count {
            let f = if frame16 {
                let v = read_u16(data, cur)?;
                cur += 2;
                v
            } else {
                let v = *data.get(cur)? as u16;
                cur += 1;
                v
            };
            frames.push(f);
        }
        frames.push(frames_count);
        key_frames.push(frames);
    }

    cur = (cur + 3) & !3;

    let mut tracks: Vec<Gf1BoneTrack> = Vec::new();
    let mut track_by_bone: Vec<Option<usize>> = vec![None; skeleton.len()];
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
        if bone_idx >= skeleton.len() {
            break;
        }

        let curve = match oct {
            0 => MotCurve::Const(0.0),
            2 => MotCurve::Const(FRAC_PI_2),
            3 => MotCurve::Const(PI),
            4 => MotCurve::Const(-FRAC_PI_2),
            5 => {
                let v = read_f32(data, cur)?;
                cur += 4;
                MotCurve::Const(v)
            }
            6 => {
                let frames = key_frames.get(kfl_idx)?;
                kfl_idx += 1;
                let mut keys = Vec::with_capacity(frames.len());
                for &f in frames {
                    let v = read_f32(data, cur)?;
                    cur += 4;
                    keys.push((f as f32, v));
                }
                MotCurve::Linear(keys)
            }
            7 => {
                let frames = key_frames.get(kfl_idx)?;
                kfl_idx += 1;
                let mut keys = Vec::with_capacity(frames.len());
                for &f in frames {
                    let v = read_f32(data, cur)?;
                    let s = read_f32(data, cur + 4)? * GF1_SLOPE_SCALE;
                    cur += 8;
                    keys.push((f as f32, v, s));
                }
                MotCurve::Hermite(keys)
            }
            _ => continue,
        };

        let ti = if let Some(idx) = track_by_bone[bone_idx] {
            idx
        } else {
            let idx = tracks.len();
            let sb = &skeleton[bone_idx];
            tracks.push(Gf1BoneTrack {
                name: sb.name.clone(),
                is_world_space: (sb.flags & 8) != 0,
                channels: [None, None, None, None, None, None, None, None, None],
            });
            track_by_bone[bone_idx] = Some(idx);
            idx
        };
        tracks[ti].channels[chan] = Some(curve);
    }

    Some(Gf1Motion {
        slot,
        frames_count,
        bones: tracks,
    })
}

/// Parses a Pokémon X/Y `GF1MotionPack` binary payload (`a/0/0/7` `+5` `PB` or `+6` `PK` section 0).
pub fn parse_gf1_motion_pack(data: &[u8]) -> Option<Gf1MotionPack> {
    if data.len() < 12 {
        return None;
    }
    let anims_count = read_u32(data, 0)? as usize;
    if anims_count == 0 || anims_count > 256 {
        return None;
    }
    let table_end = 4usize.checked_add(anims_count * 4)?;
    if table_end > data.len() {
        return None;
    }
    let skel_off = read_u32(data, 4)? as usize;
    if skel_off < table_end || skel_off >= data.len() {
        return None;
    }
    let skeleton = read_skeleton(data, skel_off)?;

    let mut motions = Vec::new();
    for slot in 1..anims_count {
        let addr = read_u32(data, 4 + slot * 4)? as usize;
        if addr == 0 || addr < table_end || addr + 4 > data.len() {
            continue;
        }
        if let Some(m) = parse_gf1_motion(data, addr, &skeleton, slot as u16) {
            motions.push(m);
        }
    }
    Some(Gf1MotionPack {
        _skeleton: skeleton,
        motions,
    })
}

/// Decodes GameFreak's `GFL2` `GFMotion` (`0x00060000`) format used by Sun/Moon & USUM (`a/0/9/4`).
#[derive(Debug, Clone)]
pub struct Gfl2BoneTrack {
    pub name: String,
    pub is_axis_angle: bool,
    /// `[Tx, Ty, Tz, Rx, Ry, Rz, Sx, Sy, Sz]`
    pub channels: [Option<MotCurve>; 9],
}

#[derive(Debug, Clone)]
pub struct Gfl2Motion {
    pub frames_count: u32,
    pub bones: Vec<Gfl2BoneTrack>,
}

#[derive(Debug, Clone, Default)]
pub struct SmMotionSet {
    pub matched_pm_id: u16,
    pub idle: Option<Gfl2Motion>,
    pub walk: Option<Gfl2Motion>,
    pub run: Option<Gfl2Motion>,
}

fn read_gfl2_curve(
    data: &[u8],
    cur: &mut usize,
    cflags: u32,
    frames_count: u32,
) -> Option<Option<MotCurve>> {
    match cflags & 7 {
        3 => {
            let v = read_f32(data, *cur)?;
            *cur += 4;
            Some(Some(MotCurve::Const(v)))
        }
        cf @ (4 | 5) => {
            let count = read_u32(data, *cur)? as usize;
            *cur += 4;
            if count > 4096 {
                return None;
            }
            let frame16 = frames_count > 0xFF;
            let mut frames = Vec::with_capacity(count);
            for _ in 0..count {
                let f = if frame16 {
                    let v = read_u16(data, *cur)?;
                    *cur += 2;
                    v as f32
                } else {
                    let v = *data.get(*cur)?;
                    *cur += 1;
                    v as f32
                };
                frames.push(f);
            }
            *cur = (*cur + 3) & !3;
            let mut keys = Vec::with_capacity(count);
            if cf == 5 {
                for f in frames {
                    let v = read_f32(data, *cur)?;
                    let s = read_f32(data, *cur + 4)?;
                    *cur += 8;
                    keys.push((f, v, s));
                }
            } else {
                let val_scale = read_f32(data, *cur)?;
                let val_offset = read_f32(data, *cur + 4)?;
                let slope_scale = read_f32(data, *cur + 8)?;
                let slope_offset = read_f32(data, *cur + 12)?;
                *cur += 16;
                for f in frames {
                    let v_raw = read_u16(data, *cur)? as f32;
                    let s_raw = read_u16(data, *cur + 2)? as f32;
                    *cur += 4;
                    let v = (v_raw / 65535.0) * val_scale + val_offset;
                    let s = (s_raw / 65535.0) * slope_scale + slope_offset;
                    keys.push((f, v, s));
                }
            }
            Some(Some(MotCurve::Hermite(keys)))
        }
        _ => Some(None),
    }
}

/// Parses a single `GFL2` `GFMotion` (`0x00060000`) clip (SPICA `GFMotion` + `GFSkeletonMot`).
pub fn parse_gfl2_motion(data: &[u8]) -> Option<Gfl2Motion> {
    if data.len() < 20 || read_u32(data, 0)? != 0x0006_0000 {
        return None;
    }
    let sect_count = read_u32(data, 4)? as usize;
    if sect_count == 0 || sect_count > 16 || 8 + sect_count * 12 > data.len() {
        return None;
    }
    let mut sub_addr: Option<usize> = None;
    let mut skel_addr: Option<usize> = None;
    for i in 0..sect_count {
        let base = 8 + i * 12;
        let name = read_u32(data, base)?;
        let addr = read_u32(data, base + 8)? as usize;
        if name == 0 {
            sub_addr = Some(addr);
        } else if name == 1 {
            skel_addr = Some(addr);
        }
    }
    let sub = sub_addr?;
    let frames_count = read_u32(data, sub)?.max(1);
    let skel = skel_addr?;
    let bone_names_count = read_u32(data, skel)? as usize;
    let bone_names_len = read_u32(data, skel + 4)? as usize;
    if bone_names_count > MAX_BONES {
        return None;
    }
    let names_start = skel + 8;
    let mut cur = names_start;
    let mut names = Vec::with_capacity(bone_names_count);
    for _ in 0..bone_names_count {
        let slen = *data.get(cur)? as usize;
        cur += 1;
        let s = String::from_utf8_lossy(data.get(cur..cur + slen)?)
            .trim_end_matches('\0')
            .to_owned();
        cur += slen;
        names.push(s);
    }
    cur = names_start.checked_add(bone_names_len)?;

    let mut bones = Vec::with_capacity(bone_names_count);
    for name in names {
        let mut flags = read_u32(data, cur)?;
        let _length = read_u32(data, cur + 4)?;
        cur += 8;
        let is_axis_angle = (flags >> 31) == 0;
        let mut channels: [Option<MotCurve>; 9] = [None, None, None, None, None, None, None, None, None];
        // GFL2 element order: 0..3 = Scale, 3..6 = Rotation, 6..9 = Translation
        for elem in 0..9 {
            let curve = read_gfl2_curve(data, &mut cur, flags & 7, frames_count)?;
            let ch = match elem {
                0..=2 => elem + 6,
                3..=5 => elem,
                _ => elem - 6,
            };
            if curve.is_some() {
                channels[ch] = curve;
            }
            flags >>= 3;
        }
        bones.push(Gfl2BoneTrack {
            name,
            is_axis_angle,
            channels,
        });
    }
    Some(Gfl2Motion {
        frames_count,
        bones,
    })
}

fn parse_bch_float_curve(bch: &[u8], main_off: usize, curve_rel: usize) -> Option<MotCurve> {
    let co = main_off.checked_add(curve_rel)?;
    let seg_ptr = read_u32(bch, co + 12)? as usize;
    let seg_cnt = read_u32(bch, co + 16)?;
    if seg_cnt == 0 {
        return None;
    }
    let so = main_off.checked_add(seg_ptr)?;
    let qflag = read_u32(bch, so + 8)?;
    let vscale = read_f32(bch, so + 16)?;
    let voff = read_f32(bch, so + 20)?;
    let dptr = read_u32(bch, so + 28)? as usize;
    let quant = (qflag >> 8) & 0xFF;
    let kcnt = ((qflag >> 16) & 0xFFFF) as usize;
    if kcnt == 0 || kcnt > 4096 {
        return None;
    }
    let doff = main_off.checked_add(dptr)?;
    match quant {
        0 => {
            // Hermite128: (f32 frame, f32 val, f32 in_slope, f32 _out_slope)
            let mut keys = Vec::with_capacity(kcnt);
            for ki in 0..kcnt {
                let ko = doff + ki * 16;
                keys.push((read_f32(bch, ko)?, read_f32(bch, ko + 4)?, read_f32(bch, ko + 8)?));
            }
            Some(MotCurve::Hermite(keys))
        }
        3 => {
            // UnifiedHermite96: (f32 frame, f32 val, f32 slope)
            let mut keys = Vec::with_capacity(kcnt);
            for ki in 0..kcnt {
                let ko = doff + ki * 12;
                keys.push((read_f32(bch, ko)?, read_f32(bch, ko + 4)?, read_f32(bch, ko + 8)?));
            }
            Some(MotCurve::Hermite(keys))
        }
        4 => {
            // UnifiedHermite48: (u16 frame*32, u16 val_q, i16 slope*256)
            let mut keys = Vec::with_capacity(kcnt);
            for ki in 0..kcnt {
                let ko = doff + ki * 6;
                let fq = read_u16(bch, ko)? as f32 / 32.0;
                let vq = read_u16(bch, ko + 2)? as f32 * vscale + voff;
                let sq = read_i16(bch, ko + 4)? as f32 / 256.0;
                keys.push((fq, vq, sq));
            }
            Some(MotCurve::Hermite(keys))
        }
        6 => {
            // StepLinear64: (f32 frame, f32 val)
            let mut keys = Vec::with_capacity(kcnt);
            for ki in 0..kcnt {
                let ko = doff + ki * 8;
                keys.push((read_f32(bch, ko)?, read_f32(bch, ko + 4)?));
            }
            Some(MotCurve::Linear(keys))
        }
        7 => {
            // StepLinear32: packed u32 (frame*32 : 12, val_q : 20)
            let mut keys = Vec::with_capacity(kcnt);
            for ki in 0..kcnt {
                let w = read_u32(bch, doff + ki * 4)?;
                let fq = (w & 0xFFF) as f32 / 32.0;
                let vq = ((w >> 12) as f32) * vscale + voff;
                keys.push((fq, vq));
            }
            Some(MotCurve::Linear(keys))
        }
        _ => None,
    }
}

/// Parses a `BCH\0` v0x07 `skl_anim` (`H3DAnimation`, e.g. `a/2/3/0` `grassXX_swing`) into a `Gf1Motion`.
pub fn parse_bch_skeletal_animation(bch: &[u8]) -> Option<Gf1Motion> {
    if bch.get(0..4) != Some(b"BCH\0") || bch.len() < 0x40 {
        return None;
    }
    let main_off = read_u32(bch, 0x08)? as usize;
    let str_off = read_u32(bch, 0x0C)? as usize;
    let skl_ptr = read_u32(bch, main_off + 8 * 12)? as usize;
    let skl_cnt = read_u32(bch, main_off + 8 * 12 + 4)?;
    if skl_cnt == 0 {
        return None;
    }
    let anim_ptr = read_u32(bch, main_off.checked_add(skl_ptr)?)? as usize;
    let anim_off = main_off.checked_add(anim_ptr)?;
    let frames_count = read_f32(bch, anim_off + 0x08)?.round().clamp(1.0, 600.0) as u16;
    let el_ptr = read_u32(bch, anim_off + 0x0C)? as usize;
    let el_cnt = read_u32(bch, anim_off + 0x10)? as usize;
    if el_cnt == 0 || el_cnt > MAX_BONES {
        return None;
    }
    let mut bones = Vec::with_capacity(el_cnt);
    for ei in 0..el_cnt {
        let e_rel = read_u32(bch, main_off.checked_add(el_ptr + ei * 4)?)? as usize;
        let eoff = main_off.checked_add(e_rel)?;
        let name_off = (read_u32(bch, eoff)? & 0x0FFF_FFFF) as usize;
        let str_start = str_off.checked_add(name_off)?;
        let str_end = bch.get(str_start..)?.iter().position(|&c| c == 0)?;
        let name = String::from_utf8_lossy(&bch[str_start..str_start + str_end]).into_owned();
        if read_u16(bch, eoff + 6)? != 4 {
            continue;
        }
        let tflags = read_u32(bch, eoff + 8)?;
        let mut channels: [Option<MotCurve>; 9] =
            [None, None, None, None, None, None, None, None, None];
        // BCH H3DAnimTransform slot order: [SX, SY, SZ, RX, RY, RZ, TX, TY, TZ]
        for k in 0..9usize {
            let not_exist = (tflags & (1u32 << (16 + k))) != 0;
            if not_exist {
                continue;
            }
            let is_const = (tflags & (1u32 << (6 + k))) != 0;
            let curve = if is_const {
                Some(MotCurve::Const(read_f32(bch, eoff + 12 + k * 4)?))
            } else {
                let ptr = read_u32(bch, eoff + 12 + k * 4)? as usize;
                parse_bch_float_curve(bch, main_off, ptr)
            };
            let ch = match k {
                0..=2 => k + 6,
                3..=5 => k,
                _ => k - 6,
            };
            channels[ch] = curve;
        }
        bones.push(Gf1BoneTrack {
            name,
            is_world_space: false,
            channels,
        });
    }
    (!bones.is_empty()).then_some(Gf1Motion {
        slot: 1,
        frames_count,
        bones,
    })
}

#[derive(Debug, Clone, Copy)]
struct BonePose {
    trans: [f32; 3],
    rot: [f32; 4],
    scale: [f32; 3],
}

#[derive(Debug, Clone)]
struct ResolvedBoneTrack {
    bone_idx: usize,
    is_root: bool,
    is_axis_angle: bool,
    has_rot: bool,
    channels: [Option<MotCurve>; 9],
}

#[derive(Debug, Clone)]
pub struct ResolvedMotion {
    pub frames_count: f32,
    lock_root_xz: bool,
    tracks: Vec<ResolvedBoneTrack>,
    world_space_flags: Vec<bool>,
}

fn build_bone_name_maps(bch_bones: &[BchBone]) -> (HashMap<&str, usize>, HashMap<String, usize>) {
    let mut exact_map = HashMap::with_capacity(bch_bones.len());
    let mut lower_map = HashMap::with_capacity(bch_bones.len());
    for (i, b) in bch_bones.iter().enumerate() {
        if !b.name.is_empty() {
            exact_map.entry(b.name.as_str()).or_insert(i);
            lower_map.entry(b.name.to_ascii_lowercase()).or_insert(i);
        }
    }
    (exact_map, lower_map)
}

fn map_bone_name(
    name: &str,
    exact_map: &HashMap<&str, usize>,
    lower_map: &HashMap<String, usize>,
) -> Option<usize> {
    exact_map
        .get(name)
        .copied()
        .or_else(|| lower_map.get(&name.to_ascii_lowercase()).copied())
}

impl ResolvedMotion {
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn from_gf1(motion: &Gf1Motion, bch_bones: &[BchBone]) -> Self {
        let (exact_map, lower_map) = build_bone_name_maps(bch_bones);
        let mut tracks = Vec::with_capacity(motion.bones.len());
        let mut world_space_flags = vec![false; bch_bones.len()];
        for bt in &motion.bones {
            if let Some(bone_idx) = map_bone_name(&bt.name, &exact_map, &lower_map) {
                let has_all_trans =
                    bt.channels[0].is_some() && bt.channels[1].is_some() && bt.channels[2].is_some();
                let is_world = bt.is_world_space && has_all_trans;
                if is_world {
                    world_space_flags[bone_idx] = true;
                }
                let has_rot = bt.channels[3].is_some() || bt.channels[4].is_some() || bt.channels[5].is_some();
                tracks.push(ResolvedBoneTrack {
                    bone_idx,
                    is_root: false,
                    is_axis_angle: false,
                    has_rot,
                    channels: bt.channels.clone(),
                });
            }
        }
        Self {
            frames_count: motion.frames_count.max(1) as f32,
            lock_root_xz: false,
            tracks,
            world_space_flags,
        }
    }

    pub fn from_gfl2(motion: &Gfl2Motion, bch_bones: &[BchBone], lock_root_xz: bool) -> Self {
        let (exact_map, lower_map) = build_bone_name_maps(bch_bones);
        let mut tracks = Vec::with_capacity(motion.bones.len());
        let world_space_flags = vec![false; bch_bones.len()];
        for bt in &motion.bones {
            if let Some(bone_idx) = map_bone_name(&bt.name, &exact_map, &lower_map) {
                let b = &bch_bones[bone_idx];
                let is_root = b.parent < 0 || b.name.eq_ignore_ascii_case("origin");
                let has_rot = bt.channels[3].is_some() || bt.channels[4].is_some() || bt.channels[5].is_some();
                tracks.push(ResolvedBoneTrack {
                    bone_idx,
                    is_root,
                    is_axis_angle: bt.is_axis_angle,
                    has_rot,
                    channels: bt.channels.clone(),
                });
            }
        }
        Self {
            frames_count: motion.frames_count.max(1) as f32,
            lock_root_xz,
            tracks,
            world_space_flags,
        }
    }

    fn apply_at(
        &self,
        frame: f32,
        bch_rest_rot: &[[f32; 3]],
        rest_poses: &[BonePose],
        out_poses: &mut [BonePose],
    ) {
        self.apply_filtered_at(frame, bch_rest_rot, rest_poses, out_poses, |_| true);
    }

    fn apply_filtered_at<F>(
        &self,
        frame: f32,
        bch_rest_rot: &[[f32; 3]],
        rest_poses: &[BonePose],
        out_poses: &mut [BonePose],
        mut allow_bone: F,
    ) where
        F: FnMut(usize) -> bool,
    {
        for tr in &self.tracks {
            let bi = tr.bone_idx;
            if bi >= out_poses.len() || !allow_bone(bi) {
                continue;
            }
            let mut tx = rest_poses[bi].trans[0];
            let mut ty = rest_poses[bi].trans[1];
            let mut tz = rest_poses[bi].trans[2];
            if !(self.lock_root_xz && tr.is_root) {
                if let Some(c) = &tr.channels[0] {
                    tx = c.eval(frame);
                }
                if let Some(c) = &tr.channels[2] {
                    tz = c.eval(frame);
                }
            }
            if let Some(c) = &tr.channels[1] {
                ty = c.eval(frame);
            }
            out_poses[bi].trans = [tx, ty, tz];

            if tr.has_rot {
                let r0 = bch_rest_rot[bi];
                let rx = tr.channels[3].as_ref().map_or(r0[0], |c| c.eval(frame));
                let ry = tr.channels[4].as_ref().map_or(r0[1], |c| c.eval(frame));
                let rz = tr.channels[5].as_ref().map_or(r0[2], |c| c.eval(frame));
                out_poses[bi].rot = if tr.is_axis_angle {
                    axis_angle_half_to_quat(rx, ry, rz)
                } else {
                    euler_zyx_to_quat(rx, ry, rz)
                };
            }

            let s0 = rest_poses[bi].scale;
            out_poses[bi].scale = [
                tr.channels[6].as_ref().map_or(s0[0], |c| c.eval(frame)),
                tr.channels[7].as_ref().map_or(s0[1], |c| c.eval(frame)),
                tr.channels[8].as_ref().map_or(s0[2], |c| c.eval(frame)),
            ];
        }
    }
}

#[derive(Debug, Clone)]
struct PreparedSkinMesh {
    bind_pos: Vec<[f32; 3]>,
    bind_nrm: Vec<[f32; 3]>,
    /// `0` = static bind, `1` = smooth (`world * inv_bind`), `2` = rigid single-bone (`world`)
    skin_mode: Vec<u8>,
    /// Pre-resolved global bone indices into `BchBone` array
    bone_idx: Vec<[u16; 4]>,
    bone_wt: Vec<[f32; 4]>,
}

#[derive(Debug, Clone)]
struct SkinBoneMeta {
    flags: u32,
    parent: i16,
    rest_euler: [f32; 3],
    inv_bind: [f32; 12],
}

/// Animated 3D Pokémon instance holding bind-pose skinning buffers, pre-resolved in-game
/// `GF1` battle/Amie (`PB`/`PK`) and BYOD Sun/Moon overworld (`GFL2`) Idle/Walk/Run clips,
/// with quaternion blending and zero-churn 30 Hz CPU skinning across all 721 Gen 1–6 Pokémon.
#[derive(Debug, Clone)]
pub struct PokemonAnimator {
    bones: Vec<SkinBoneMeta>,
    prepared_meshes: Vec<PreparedSkinMesh>,
    working_model: Scene3DModel,

    idle_clip: Option<ResolvedMotion>,
    sm_walk_clip: Option<ResolvedMotion>,
    sm_run_clip: Option<ResolvedMotion>,
    cheer_clip: Option<ResolvedMotion>,
    pub clip_count: usize,
    has_sm_walk: bool,
    idle_airborne: bool,
    walk_airborne: bool,
    run_airborne: bool,
    walk_min_y: f32,
    run_min_y: f32,
    sm_pm_id: u16,
    sm_walk_tracks: usize,
    sm_walk_frames: u32,
    sm_run_tracks: usize,

    idle_frame: f32,
    walk_frame: f32,
    run_frame: f32,
    cheer_frame: f32,
    cheer_active: bool,
    force_pose: bool,
    cheer_blend: f32,
    walk_blend: f32,
    run_blend: f32,
    frame_div: u32,

    // Scratch buffers reused every 30 Hz skinning tick
    rest_eulers: Vec<[f32; 3]>,
    rest_poses: Vec<BonePose>,
    blend_poses: Vec<BonePose>,
    tmp_poses: Vec<BonePose>,
    world_mats: Vec<[f32; 12]>,
    skin_mats: Vec<[f32; 12]>,
    last_snapshot: Arc<Scene3DModel>,
}

#[inline]
pub(crate) fn euler_zyx_to_quat(rx: f32, ry: f32, rz: f32) -> [f32; 4] {
    let (sx, cx) = (rx * 0.5).sin_cos();
    let (sy, cy) = (ry * 0.5).sin_cos();
    let (sz, cz) = (rz * 0.5).sin_cos();
    [
        cz * sx * cy - sz * cx * sy,
        cz * cx * sy + sz * sx * cy,
        sz * cx * cy - cz * sx * sy,
        cz * cx * cy + sz * sx * sy,
    ]
}

#[inline]
pub(crate) fn axis_angle_half_to_quat(rx: f32, ry: f32, rz: f32) -> [f32; 4] {
    let len = (rx * rx + ry * ry + rz * rz).sqrt();
    if len <= 1e-6 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let (s, c) = len.sin_cos();
    let inv = s / len;
    [rx * inv, ry * inv, rz * inv, c]
}

#[inline]
pub(crate) fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

#[inline]
fn nlerp_quat(a: [f32; 4], mut b: [f32; 4], t: f32) -> [f32; 4] {
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if dot < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
    }
    let one_m = 1.0 - t;
    let q = [
        a[0] * one_m + b[0] * t,
        a[1] * one_m + b[1] * t,
        a[2] * one_m + b[2] * t,
        a[3] * one_m + b[3] * t,
    ];
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-6 {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        a
    }
}

pub(crate) fn quat_trs_to_3x4(scale: [f32; 3], q: [f32; 4], trans: [f32; 3]) -> [f32; 12] {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    [
        (1.0 - 2.0 * (yy + zz)) * scale[0],
        2.0 * (xy - wz) * scale[1],
        2.0 * (xz + wy) * scale[2],
        trans[0],
        2.0 * (xy + wz) * scale[0],
        (1.0 - 2.0 * (xx + zz)) * scale[1],
        2.0 * (yz - wx) * scale[2],
        trans[1],
        2.0 * (xz - wy) * scale[0],
        2.0 * (yz + wx) * scale[1],
        (1.0 - 2.0 * (xx + yy)) * scale[2],
        trans[2],
    ]
}

fn blend_poses(dst: &mut [BonePose], other: &[BonePose], weight: f32) {
    let one_m = 1.0 - weight;
    for (d, o) in dst.iter_mut().zip(other.iter()) {
        for k in 0..3 {
            d.trans[k] = d.trans[k] * one_m + o.trans[k] * weight;
            d.scale[k] = d.scale[k] * one_m + o.scale[k] * weight;
        }
        d.rot = nlerp_quat(d.rot, o.rot, weight);
    }
}

fn identity_3x4() -> [f32; 12] {
    [
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0,
    ]
}

fn pick_amie_cheer(pack: &Gf1MotionPack) -> Option<&Gf1Motion> {
    for &cand in &[2u16, 3, 4, 5, 6, 7] {
        if let Some(m) = pack.find_slot(cand) {
            if m.frames_count >= 12 {
                return Some(m);
            }
        }
    }
    pack.motions
        .iter()
        .find(|m| m.slot != 1 && m.frames_count >= 12)
        .or_else(|| pack.motions.iter().find(|m| m.frames_count >= 4))
}

fn pick_cheer_clip<'a>(pack: &'a Gf1MotionPack, exclude_slot: Option<u16>) -> Option<&'a Gf1Motion> {
    for &cand in &[4u16, 5, 6, 2, 3, 7] {
        if exclude_slot == Some(cand) {
            continue;
        }
        if let Some(m) = pack.find_slot(cand) {
            if m.frames_count >= 4 {
                return Some(m);
            }
        }
    }
    pack.motions
        .iter()
        .find(|m| Some(m.slot) != exclude_slot && m.frames_count >= 4)
}

impl PokemonAnimator {
    #[allow(clippy::too_many_arguments)]
    fn build_from_clips(
        skinned: &ExtractedBchSkinnedModel,
        mesh_textures: &[Option<Scene3DTexture>],
        mesh_alpha: &[bool],
        mesh_masks: &[Option<Scene3DTexture>],
        idle_clip: Option<ResolvedMotion>,
        sm_walk_clip: Option<ResolvedMotion>,
        sm_run_clip: Option<ResolvedMotion>,
        cheer_clip: Option<ResolvedMotion>,
        clip_count: usize,
        sm_pm_id: u16,
        has_sm_idle: bool,
    ) -> Option<Self> {
        let mut bone_metas = Vec::with_capacity(skinned.bones.len());
        let mut rest_eulers = Vec::with_capacity(skinned.bones.len());
        let mut rest_poses = Vec::with_capacity(skinned.bones.len());
        let mut wing_sides = Vec::with_capacity(skinned.bones.len());
        for b in &skinned.bones {
            let pose = BonePose {
                trans: b.translation,
                rot: euler_zyx_to_quat(b.rotation[0], b.rotation[1], b.rotation[2]),
                scale: b.scale,
            };
            bone_metas.push(SkinBoneMeta {
                flags: b.flags,
                parent: b.parent,
                rest_euler: b.rotation,
                inv_bind: b.inv_bind,
            });
            wing_sides.push(wing_bone_side(&b.name));
            rest_eulers.push(b.rotation);
            rest_poses.push(pose);
        }

        let num_bones = bone_metas.len();
        let mut prepared_meshes = Vec::with_capacity(skinned.meshes.len());
        let mut submeshes = Vec::with_capacity(skinned.meshes.len());

        for pass_alpha in [false, true] {
            for (mi, mesh) in skinned.meshes.iter().enumerate() {
                let alpha_blend = mesh_alpha.get(mi).copied().unwrap_or(false);
                if alpha_blend != pass_alpha {
                    continue;
                }
                let mask_tex = mesh_masks.get(mi).and_then(|t| t.clone());
                let has_mask =
                    mask_tex.is_some() && mesh.alpha_mask_uvs.len() == mesh.bind_positions.len();

                let mut bind_pos = Vec::new();
                let mut bind_nrm = Vec::new();
                let mut uvs = Vec::new();
                let mut mask_uvs =
                    Vec::with_capacity(if has_mask { mesh.bind_positions.len() } else { 0 });
                let mut indices = Vec::new();
                let mut skin_mode = Vec::new();
                let mut bone_idx = Vec::new();
                let mut bone_wt = Vec::new();

                for sm in &mesh.submeshes {
                    let base_v = bind_pos.len() as u32;
                    let pal = &sm.bone_palette;
                    for vi in 0..mesh.bind_positions.len() {
                        bind_pos.push(mesh.bind_positions[vi]);
                        bind_nrm.push(mesh.bind_normals[vi]);
                        uvs.push(mesh.uvs[vi]);
                        if has_mask {
                            mask_uvs.push(mesh.alpha_mask_uvs[vi]);
                        }

                        let eff_mode = if num_bones == 0 || pal.is_empty() {
                            0u8
                        } else {
                            sm.skinning
                        };
                        skin_mode.push(eff_mode);

                        let raw_i = mesh.bone_indices[vi];
                        let raw_w = mesh.bone_weights[vi];
                        let mut g_idx = [0u16; 4];
                        if !pal.is_empty() && num_bones > 0 {
                            for k in 0..4 {
                                let pal_slot = (raw_i[k] as usize).min(pal.len() - 1);
                                g_idx[k] = (pal[pal_slot] as usize).min(num_bones - 1) as u16;
                            }
                        }
                        bone_idx.push(g_idx);

                        let mut wt = if eff_mode == 1 {
                            let mut w = raw_w;
                            for (c, v) in w.iter_mut().enumerate() {
                                if c >= mesh.weight_elements as usize {
                                    *v = 0.0;
                                }
                            }
                            w
                        } else {
                            [1.0, 0.0, 0.0, 0.0]
                        };
                        let sum: f32 = wt.iter().sum();
                        if sum > 1e-6 {
                            for v in &mut wt {
                                *v /= sum;
                            }
                        } else {
                            wt = [1.0, 0.0, 0.0, 0.0];
                        }
                        bone_wt.push(wt);
                    }
                    for &idx in &sm.indices {
                        indices.push(base_v + idx);
                    }
                }
                if indices.len() < 3 {
                    continue;
                }
                submeshes.push(Scene3DSubMesh {
                    positions: bind_pos.clone(),
                    normals: bind_nrm.clone(),
                    uvs,
                    colors: Vec::new(),
                    indices,
                    texture: mesh_textures.get(mi).and_then(|t| t.clone()),
                    alpha_blend,
                    wrap_s: mesh.wrap_s,
                    wrap_t: mesh.wrap_t,
                    alpha_mask_texture: if has_mask { mask_tex } else { None },
                    alpha_mask_uvs: mask_uvs,
                    alpha_mask_wrap_s: mesh.alpha_mask_wrap_s,
                    alpha_mask_wrap_t: mesh.alpha_mask_wrap_t,
                });
                prepared_meshes.push(PreparedSkinMesh {
                    bind_pos,
                    bind_nrm,
                    skin_mode,
                    bone_idx,
                    bone_wt,
                });
            }
        }
        if submeshes.is_empty() {
            return None;
        }

        let has_sm_walk = sm_walk_clip.is_some() || sm_run_clip.is_some();
        let sm_walk_tracks = sm_walk_clip.as_ref().map_or(0, ResolvedMotion::track_count);
        let sm_walk_frames = sm_walk_clip
            .as_ref()
            .map_or(0, |c| c.frames_count.round() as u32);
        let sm_run_tracks = sm_run_clip.as_ref().map_or(0, ResolvedMotion::track_count);

        let working_model = Scene3DModel {
            submeshes,
            min_y: 0.0,
            height: 1.0,
            max_radius: 1.0,
        };
        let blend_poses = rest_poses.clone();
        let tmp_poses = rest_poses.clone();
        let world_mats = vec![identity_3x4(); num_bones];
        let skin_mats = vec![identity_3x4(); num_bones];
        let last_snapshot = Arc::new(working_model.clone());

        let mut anim = Self {
            bones: bone_metas,
            prepared_meshes,
            working_model,
            idle_clip,
            sm_walk_clip,
            sm_run_clip,
            cheer_clip,
            clip_count,
            has_sm_walk,
            idle_airborne: false,
            walk_airborne: false,
            run_airborne: false,
            walk_min_y: 0.0,
            run_min_y: 0.0,
            sm_pm_id,
            sm_walk_tracks,
            sm_walk_frames,
            sm_run_tracks,
            idle_frame: 0.0,
            walk_frame: 0.0,
            run_frame: 0.0,
            cheer_frame: 0.0,
            cheer_active: false,
            force_pose: false,
            cheer_blend: 0.0,
            walk_blend: 0.0,
            run_blend: 0.0,
            frame_div: 0,
            rest_eulers,
            rest_poses,
            blend_poses,
            tmp_poses,
            world_mats,
            skin_mats,
            last_snapshot,
        };

        anim.skin_current_pose();
        let (min_y, max_y, max_r, frame0_x_span) =
            compute_bounds_with_x_span(&anim.working_model.submeshes);
        anim.working_model.min_y = min_y;
        anim.working_model.height = (max_y - min_y).max(0.01);
        anim.working_model.max_radius = max_r.max(0.01);

        let idle_taken = anim.idle_clip.take();
        let (idle_airborne, _, idle_x_span) = if let Some(ref ic) = idle_taken {
            anim.profile_clip_airborne(ic, &wing_sides, has_sm_idle, None)
        } else {
            (anim.working_model.min_y > 1.0, anim.working_model.min_y, frame0_x_span)
        };
        anim.idle_clip = idle_taken;

        let walk_taken = anim.sm_walk_clip.take();
        let (walk_airborne, walk_min_y) = if let Some(ref wc) = walk_taken {
            let (ab, my, _) = anim.profile_clip_airborne(wc, &wing_sides, true, Some(idle_x_span));
            (ab, my)
        } else {
            (idle_airborne, anim.working_model.min_y)
        };
        anim.sm_walk_clip = walk_taken;

        let run_taken = anim.sm_run_clip.take();
        let (run_airborne, run_min_y) = if let Some(ref rc) = run_taken {
            let (ab, my, _) = anim.profile_clip_airborne(rc, &wing_sides, true, Some(idle_x_span));
            (ab, my)
        } else {
            (walk_airborne, walk_min_y)
        };
        anim.sm_run_clip = run_taken;

        anim.idle_airborne = idle_airborne;
        anim.walk_airborne = walk_airborne;
        anim.run_airborne = run_airborne;
        anim.walk_min_y = walk_min_y;
        anim.run_min_y = run_min_y;

        anim.skin_current_pose();
        anim.last_snapshot = Arc::new(anim.working_model.clone());

        Some(anim)
    }

    pub fn build(
        skinned: &ExtractedBchSkinnedModel,
        mesh_textures: &[Option<Scene3DTexture>],
        mesh_alpha: &[bool],
        mesh_masks: &[Option<Scene3DTexture>],
        pb_pack: Option<&Gf1MotionPack>,
        pk_pack: Option<&Gf1MotionPack>,
        sm_clips: Option<&SmMotionSet>,
    ) -> Option<Self> {
        let mut idle_slot_picked: Option<u16> = None;
        let idle_raw = pb_pack
            .and_then(|p| p.find_slot(1).or_else(|| p.first_non_empty()))
            .inspect(|m| {
                if pb_pack.is_some() {
                    idle_slot_picked = Some(m.slot);
                }
            })
            .or_else(|| pk_pack.and_then(|p| p.find_slot(1).or_else(|| p.first_non_empty())));

        let cheer_raw = pk_pack
            .and_then(pick_amie_cheer)
            .or_else(|| pb_pack.and_then(|p| pick_cheer_clip(p, idle_slot_picked)));

        let has_bones = !skinned.bones.is_empty();
        let sm_walk_clip = sm_clips
            .and_then(|s| s.walk.as_ref())
            .filter(|_| has_bones)
            .map(|m| ResolvedMotion::from_gfl2(m, &skinned.bones, true))
            .filter(|rm| rm.track_count() >= 2);
        let sm_run_clip = sm_clips
            .and_then(|s| s.run.as_ref())
            .filter(|_| has_bones)
            .map(|m| ResolvedMotion::from_gfl2(m, &skinned.bones, true))
            .filter(|rm| rm.track_count() >= 2);
        let has_sm_walk = sm_walk_clip.is_some() || sm_run_clip.is_some();

        let sm_idle_clip = sm_clips
            .and_then(|s| s.idle.as_ref())
            .filter(|_| has_bones && has_sm_walk)
            .map(|m| ResolvedMotion::from_gfl2(m, &skinned.bones, false))
            .filter(|rm| rm.track_count() >= 2);

        let sm_pm_id = if has_sm_walk {
            sm_clips.map_or(0, |s| s.matched_pm_id)
        } else {
            0
        };
        let has_sm_idle = sm_idle_clip.is_some();
        let idle_clip = sm_idle_clip.or_else(|| {
            idle_raw
                .filter(|_| has_bones)
                .map(|m| ResolvedMotion::from_gf1(m, &skinned.bones))
        });
        let cheer_clip = cheer_raw
            .filter(|_| has_bones)
            .map(|m| ResolvedMotion::from_gf1(m, &skinned.bones));

        let mut clip_count = 0usize;
        if let Some(p) = pb_pack {
            clip_count += p.motions.len();
        }
        if let Some(p) = pk_pack {
            clip_count += p.motions.len();
        }

        Self::build_from_clips(
            skinned,
            mesh_textures,
            mesh_alpha,
            mesh_masks,
            idle_clip,
            sm_walk_clip,
            sm_run_clip,
            cheer_clip,
            clip_count,
            sm_pm_id,
            has_sm_idle,
        )
    }

    /// Evaluates the base clip at an explicit frame without advancing counters (used by native grass).
    pub(crate) fn eval_idle_frame_snapshot(&mut self, frame: f32) -> &mut Scene3DModel {
        let max_f = self
            .idle_clip
            .as_ref()
            .map_or(1.0, |c| c.frames_count);
        self.idle_frame = frame.clamp(0.0, max_f);
        self.skin_current_pose();
        &mut self.working_model
    }

    pub fn has_skeletal_clips(&self) -> bool {
        self.idle_clip.is_some() || self.has_sm_walk
    }

    pub fn has_sm_walk_clips(&self) -> bool {
        self.has_sm_walk
    }

    pub fn is_idle_airborne(&self) -> bool {
        self.idle_airborne
    }

    pub fn is_walk_airborne(&self) -> bool {
        self.walk_airborne
    }

    pub fn is_run_airborne(&self) -> bool {
        self.run_airborne
    }

    /// Computes `(airborne_blend, anim_extra_lift)` dynamically across the current Idle / Walk / Run blend
    /// so flightless species stay planted while flight-capable birds lift off whenever their active clip flies.
    pub fn airborne_hover_state(&self, is_flying: bool, species: u16, scale: f32) -> (f32, f32) {
        if !is_flying || crate::pokexy_models::is_flightless_flying_species(species) {
            return (0.0, 0.0);
        }
        let w_walk = if self.sm_walk_clip.is_some() {
            self.walk_blend.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let w_run = if self.sm_run_clip.is_some() {
            self.run_blend.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let run_w = w_run;
        let walk_w = w_walk * (1.0 - run_w);
        let idle_w = (1.0 - w_walk) * (1.0 - run_w);
        let blend = idle_w * (self.idle_airborne as u8 as f32)
            + walk_w * (self.walk_airborne as u8 as f32)
            + run_w * (self.run_airborne as u8 as f32);
        let blended_min_y =
            idle_w * self.working_model.min_y + walk_w * self.walk_min_y + run_w * self.run_min_y;
        let anim_extra_lift = (blended_min_y - self.working_model.min_y).max(0.0) * scale;
        (blend.clamp(0.0, 1.0), anim_extra_lift)
    }

    fn profile_clip_airborne(
        &mut self,
        clip: &ResolvedMotion,
        wing_sides: &[Option<u8>],
        is_sm_clip: bool,
        idle_x_span: Option<f32>,
    ) -> (bool, f32, f32) {
        let mut min_y_lowest = f32::INFINITY;
        let mut min_y_sum = 0.0f32;
        let mut x_span_sum = 0.0f32;
        let mut wing_samples: Vec<(u8, Vec<[f32; 4]>)> = wing_sides
            .iter()
            .enumerate()
            .filter_map(|(bi, s)| s.map(|side| (bi, side)))
            .map(|(_, side)| (side, Vec::with_capacity(4)))
            .collect();
        let wing_bone_indices: Vec<usize> = wing_sides
            .iter()
            .enumerate()
            .filter_map(|(bi, s)| s.map(|_| bi))
            .collect();

        for k in 0..4 {
            let f = clip.frames_count * (k as f32) * 0.25;
            self.blend_poses.copy_from_slice(&self.rest_poses);
            clip.apply_at(f, &self.rest_eulers, &self.rest_poses, &mut self.blend_poses);
            for (slot, &bi) in wing_bone_indices.iter().enumerate() {
                wing_samples[slot].1.push(self.blend_poses[bi].rot);
            }
            self.skin_from_blend_poses(Some(&clip.world_space_flags));
            let (my, _, _, xs) = compute_bounds_with_x_span(&self.working_model.submeshes);
            min_y_lowest = min_y_lowest.min(my);
            min_y_sum += my;
            x_span_sum += xs;
        }

        if !min_y_lowest.is_finite() {
            min_y_lowest = 0.0;
        }
        let min_y_mean = min_y_sum * 0.25;
        let mean_x_span = x_span_sum * 0.25;

        let mut max_l_rot = 0.0f32;
        let mut max_r_rot = 0.0f32;
        for (side, rots) in &wing_samples {
            for i in 0..rots.len() {
                for j in (i + 1)..rots.len() {
                    let dot = (rots[i][0] * rots[j][0]
                        + rots[i][1] * rots[j][1]
                        + rots[i][2] * rots[j][2]
                        + rots[i][3] * rots[j][3])
                        .abs()
                        .clamp(0.0, 1.0);
                    let ang = 2.0 * dot.acos();
                    if *side == 0 {
                        max_l_rot = max_l_rot.max(ang);
                    } else {
                        max_r_rot = max_r_rot.max(ang);
                    }
                }
            }
        }

        let elevated = min_y_lowest > 0.8 && min_y_mean > 1.0;
        let sym_wing_flap = is_sm_clip && max_l_rot >= 0.55 && max_r_rot >= 0.55;
        let wings_spread =
            is_sm_clip && idle_x_span.is_some_and(|ix| ix > 1.0 && mean_x_span >= ix * 1.35);
        let airborne = elevated || sym_wing_flap || wings_spread;
        (airborne, min_y_lowest, mean_x_span)
    }

    pub fn sm_diag_tag(&self) -> Option<String> {
        if self.has_sm_walk {
            Some(format!(
                "pm{}:w{}b/{}f,r{}b",
                self.sm_pm_id, self.sm_walk_tracks, self.sm_walk_frames, self.sm_run_tracks
            ))
        } else {
            None
        }
    }

    pub fn has_cheer_clip(&self) -> bool {
        self.cheer_clip.is_some()
    }

    pub fn rest_snapshot(&self) -> Arc<Scene3DModel> {
        Arc::clone(&self.last_snapshot)
    }

    /// Evaluates an exact frame of the Pokémon's idle clip (no walk/run/cheer blend)
    /// for 3D UI portrait & Party/Summary animated model rendering.
    pub fn sample_idle_frame(&mut self, frame_index: u32) -> Arc<Scene3DModel> {
        self.walk_blend = 0.0;
        self.run_blend = 0.0;
        self.cheer_blend = 0.0;
        self.cheer_active = false;
        if let Some(idle) = &self.idle_clip {
            if idle.frames_count > 0.0 {
                self.idle_frame = (frame_index as f32) % idle.frames_count;
            } else {
                self.idle_frame = 0.0;
            }
            self.skin_current_pose();
            self.last_snapshot = Arc::new(self.working_model.clone());
            return Arc::clone(&self.last_snapshot);
        }
        self.rest_snapshot()
    }

    pub(crate) fn idle_frames_count(&self) -> f32 {
        self.idle_clip
            .as_ref()
            .map(|c| c.frames_count)
            .unwrap_or(0.0)
    }

    pub fn trigger_cheer(&mut self) {
        if self.cheer_clip.is_some() && !self.cheer_active {
            self.cheer_active = true;
            self.cheer_frame = 0.0;
            self.force_pose = true;
        }
    }

    /// Advances authentic Idle / Walk / Run / Cheer playback at 30 Hz from follower speed.
    pub fn step(&mut self, is_walking: bool, move_speed: f32) -> Arc<Scene3DModel> {
        let moving = is_walking || move_speed > 0.12;
        let running = moving && move_speed >= 1.55 && self.sm_run_clip.is_some();
        let target_walk = if moving { 1.0 } else { 0.0 };
        let target_run = if running { 1.0 } else { 0.0 };
        self.walk_blend += (target_walk - self.walk_blend) * 0.22;
        self.run_blend += (target_run - self.run_blend) * 0.18;

        if !self.has_skeletal_clips() && !self.cheer_active && self.cheer_blend <= 0.0 {
            return Arc::clone(&self.last_snapshot);
        }

        self.frame_div = self.frame_div.wrapping_add(1);
        let forced = self.force_pose;
        self.force_pose = false;
        if !self.frame_div.is_multiple_of(2) && !forced {
            return Arc::clone(&self.last_snapshot);
        }

        let dt_frames = 1.0f32;
        if let Some(idle) = &self.idle_clip {
            let speed = if self.has_sm_walk {
                1.0
            } else {
                1.0 + self.walk_blend * 0.35
            };
            self.idle_frame = (self.idle_frame + dt_frames * speed) % idle.frames_count;
        }
        if let Some(walk) = &self.sm_walk_clip {
            let pace = (0.90 + move_speed * 0.45).clamp(0.90, 1.85);
            self.walk_frame = (self.walk_frame + dt_frames * pace) % walk.frames_count;
        }
        if let Some(run) = &self.sm_run_clip {
            let pace = (0.95 + move_speed * 0.35).clamp(0.95, 1.95);
            self.run_frame = (self.run_frame + dt_frames * pace) % run.frames_count;
        }

        if self.cheer_active {
            if let Some(cheer) = &self.cheer_clip {
                self.cheer_frame += dt_frames;
                let fade_in = (self.cheer_frame / 5.0).clamp(0.0, 1.0);
                let fade_out = ((cheer.frames_count - self.cheer_frame) / 6.0).clamp(0.0, 1.0);
                self.cheer_blend = fade_in.min(fade_out);
                if self.cheer_frame >= cheer.frames_count {
                    self.cheer_active = false;
                    self.cheer_blend = 0.0;
                }
            } else {
                self.cheer_active = false;
                self.cheer_blend = 0.0;
            }
        } else if self.cheer_blend > 0.0 {
            self.cheer_blend = (self.cheer_blend - 0.16).max(0.0);
        }

        self.skin_current_pose();
        self.last_snapshot = Arc::new(self.working_model.clone());
        Arc::clone(&self.last_snapshot)
    }

    fn skin_current_pose(&mut self) {
        if self.bones.is_empty() {
            return;
        }

        // 1. Base Idle pose (Sun/Moon overworld idle when Walk/Run active, else XY battle idle)
        self.blend_poses.copy_from_slice(&self.rest_poses);
        if let Some(idle) = &self.idle_clip {
            idle.apply_at(
                self.idle_frame,
                &self.rest_eulers,
                &self.rest_poses,
                &mut self.blend_poses,
            );
        }

        // 2. Smooth quaternion NLERP into genuine Sun/Moon Walk cycle
        if self.walk_blend > 0.005 {
            if let Some(walk) = &self.sm_walk_clip {
                self.tmp_poses.copy_from_slice(&self.rest_poses);
                walk.apply_at(
                    self.walk_frame,
                    &self.rest_eulers,
                    &self.rest_poses,
                    &mut self.tmp_poses,
                );
                blend_poses(&mut self.blend_poses, &self.tmp_poses, self.walk_blend);
            }
        }

        // 3. Smooth quaternion NLERP into Sun/Moon Run cycle at high speeds / skates
        if self.run_blend > 0.005 {
            if let Some(run) = &self.sm_run_clip {
                self.tmp_poses.copy_from_slice(&self.rest_poses);
                run.apply_at(
                    self.run_frame,
                    &self.rest_eulers,
                    &self.rest_poses,
                    &mut self.tmp_poses,
                );
                blend_poses(&mut self.blend_poses, &self.tmp_poses, self.run_blend);
            }
        }

        // 4. Cross-fade in-game Amie / battle cheer clip on A-button interact
        if self.cheer_blend > 0.005 {
            if let Some(cheer) = &self.cheer_clip {
                self.tmp_poses.copy_from_slice(&self.rest_poses);
                cheer.apply_at(
                    self.cheer_frame,
                    &self.rest_eulers,
                    &self.rest_poses,
                    &mut self.tmp_poses,
                );
                blend_poses(&mut self.blend_poses, &self.tmp_poses, self.cheer_blend);
            }
        }

        // 5. Forward kinematics + skinning matrices (exact 3DS IsSegmentScaleCompensate + IsWorldSpace)
        let active_motion = if self.cheer_blend > 0.5 {
            self.cheer_clip.as_ref()
        } else if self.has_sm_walk && self.run_blend > 0.5 {
            self.sm_run_clip.as_ref()
        } else if self.has_sm_walk && self.walk_blend > 0.5 {
            self.sm_walk_clip.as_ref()
        } else {
            self.idle_clip.as_ref()
        };
        let is_world_flags = active_motion.map(|m| m.world_space_flags.clone());
        self.skin_from_blend_poses(is_world_flags.as_deref());
    }

    /// Runs forward kinematics and linear-blend skinning directly from `self.blend_poses`.
    pub(crate) fn skin_from_blend_poses(&mut self, world_space_flags: Option<&[bool]>) {
        if self.bones.is_empty() {
            return;
        }
        for (bi, meta) in self.bones.iter().enumerate() {
            let p = &self.blend_poses[bi];
            let has_parent = meta.parent >= 0 && (meta.parent as usize) < bi;
            let parent_idx = meta.parent as usize;

            let local = if has_parent && (meta.flags & H3D_BONE_FLAG_SEGMENT_SCALE_COMPENSATE) != 0 {
                let ps = &self.blend_poses[parent_idx].scale;
                let mut rs = quat_trs_to_3x4(p.scale, p.rot, [0.0; 3]);
                for r in 0..3 {
                    let inv = if ps[r].abs() > 1e-6 { 1.0 / ps[r] } else { 1.0 };
                    rs[r * 4] *= inv;
                    rs[r * 4 + 1] *= inv;
                    rs[r * 4 + 2] *= inv;
                    rs[r * 4 + 3] = p.trans[r];
                }
                rs
            } else {
                quat_trs_to_3x4(p.scale, p.rot, p.trans)
            };

            let mut wm = if has_parent {
                mul_3x4(&self.world_mats[parent_idx], &local)
            } else {
                local
            };
            let is_world = world_space_flags
                .and_then(|f| f.get(bi).copied())
                .unwrap_or(false);
            if is_world {
                wm[3] = p.trans[0];
                wm[7] = p.trans[1];
                wm[11] = p.trans[2];
            }
            self.world_mats[bi] = wm;
            self.skin_mats[bi] = mul_3x4(&wm, &meta.inv_bind);
        }

        // 6. Linear blend skinning across all submeshes (zero allocations)
        for (mi, prep) in self.prepared_meshes.iter().enumerate() {
            let dst_sub = &mut self.working_model.submeshes[mi];
            for vi in 0..prep.bind_pos.len() {
                let p0 = prep.bind_pos[vi];
                let n0 = prep.bind_nrm[vi];
                let mode = prep.skin_mode[vi];
                if mode == 0 {
                    dst_sub.positions[vi] = p0;
                    dst_sub.normals[vi] = n0;
                    continue;
                }
                if mode == 2 {
                    let b = prep.bone_idx[vi][0] as usize;
                    let m = &self.world_mats[b];
                    dst_sub.positions[vi] = [
                        m[0] * p0[0] + m[1] * p0[1] + m[2] * p0[2] + m[3],
                        m[4] * p0[0] + m[5] * p0[1] + m[6] * p0[2] + m[7],
                        m[8] * p0[0] + m[9] * p0[1] + m[10] * p0[2] + m[11],
                    ];
                    let nx = m[0] * n0[0] + m[1] * n0[1] + m[2] * n0[2];
                    let ny = m[4] * n0[0] + m[5] * n0[1] + m[6] * n0[2];
                    let nz = m[8] * n0[0] + m[9] * n0[1] + m[10] * n0[2];
                    let len = (nx * nx + ny * ny + nz * nz).sqrt();
                    dst_sub.normals[vi] = if len > 1e-5 {
                        [nx / len, ny / len, nz / len]
                    } else {
                        n0
                    };
                    continue;
                }

                // mode == 1: smooth multi-bone linear blend skinning (`world * inv_bind`)
                let idxs = prep.bone_idx[vi];
                let wts = prep.bone_wt[vi];
                let mut px = 0.0f32;
                let mut py = 0.0f32;
                let mut pz = 0.0f32;
                let mut nx = 0.0f32;
                let mut ny = 0.0f32;
                let mut nz = 0.0f32;
                for c in 0..4 {
                    let w = wts[c];
                    if c > 0 && w <= 0.0 {
                        continue;
                    }
                    let m = &self.skin_mats[idxs[c] as usize];
                    px += w * (m[0] * p0[0] + m[1] * p0[1] + m[2] * p0[2] + m[3]);
                    py += w * (m[4] * p0[0] + m[5] * p0[1] + m[6] * p0[2] + m[7]);
                    pz += w * (m[8] * p0[0] + m[9] * p0[1] + m[10] * p0[2] + m[11]);
                    nx += w * (m[0] * n0[0] + m[1] * n0[1] + m[2] * n0[2]);
                    ny += w * (m[4] * n0[0] + m[5] * n0[1] + m[6] * n0[2]);
                    nz += w * (m[8] * n0[0] + m[9] * n0[1] + m[10] * n0[2]);
                }
                dst_sub.positions[vi] = [px, py, pz];
                let len = (nx * nx + ny * ny + nz * nz).sqrt();
                dst_sub.normals[vi] = if len > 1e-5 {
                    [nx / len, ny / len, nz / len]
                } else {
                    n0
                };
            }
        }
    }
}

/// Native 3D encounter-grass disturbance animator (`a/2/3/0` `grassXX_sswing` BCH + 4-quadrant parting).
/// Native 3D encounter-grass disturbance animator (`a/0/6/6` `EffectEncKusa` 12-clip BCH +
/// `a/2/3/0` `grassXX_sswing` fallback).
#[derive(Debug, Clone)]
pub struct NativeGrassAnimator {
    anim: PokemonAnimator,
    frames_count: f32,
    tile_scale: f32,
    quad_bones: [Option<usize>; 4],
    quad_dirs: [[f32; 2]; 4],
    quad_centers_world: [[f32; 2]; 4],
    quad_parent_inv_rot: [[[f32; 3]; 3]; 4],
    /// Native `EffectEncKusa` per-quadrant banks: `[0]=t00 (brush), [1]=t01 (step-in), [2]=t02 (spring-out)`.
    kusa_clips: Option<Box<[[ResolvedMotion; 4]; 3]>>,
    uses_enhana_tex: Vec<bool>,
}

fn find_quad_bones(bones: &[crate::pokexy_bch::BchBone]) -> [Option<usize>; 4] {
    const SUFFIXES: [&str; 4] = ["_a0jt", "_a1jt", "_a2jt", "_a3jt"];
    const LEGACY_NAMES: [&str; 4] = ["enkusa_a0", "enkusa_a1", "enkusa_a2", "enkusa_a3"];
    let mut out = [None; 4];
    for q in 0..4 {
        out[q] = bones.iter().position(|b| {
            let bl = b.name.to_ascii_lowercase();
            bl == LEGACY_NAMES[q] || bl.ends_with(SUFFIXES[q])
        });
    }
    out
}

impl NativeGrassAnimator {
    fn init_grass_core(
        model_bch: &[u8],
        idle_clip: Option<ResolvedMotion>,
    ) -> Option<(Self, Vec<crate::pokexy_bch::BchBone>)> {
        let skinned = crate::pokexy_bch::extract_bch_skinned_model(model_bch)?;
        let tex_map = crate::pokexy_bch::extract_bch_textures(model_bch);
        let fallback_tex = tex_map
            .iter()
            .find(|(k, _)| !k.ends_with("_s"))
            .map(|(_, t)| t.clone());
        let mut mesh_textures = Vec::with_capacity(skinned.meshes.len());
        let mut mesh_alpha = Vec::with_capacity(skinned.meshes.len());
        let mut mesh_masks = Vec::with_capacity(skinned.meshes.len());
        let mut uses_enhana_tex = Vec::with_capacity(skinned.meshes.len());
        for m in &skinned.meshes {
            let key = m.material_tex_name.to_ascii_lowercase();
            uses_enhana_tex.push(key.contains("enhana") || key.is_empty());
            let tex = tex_map
                .get(&key)
                .or_else(|| {
                    tex_map
                        .iter()
                        .find(|(k, _)| key.starts_with(k.as_str()) || k.starts_with(key.as_str()))
                        .map(|(_, t)| t)
                })
                .cloned()
                .or_else(|| fallback_tex.clone());
            mesh_textures.push(tex);
            mesh_alpha.push(false);
            mesh_masks.push(None);
        }
        let frames_count = idle_clip.as_ref().map_or(10.0, |c| c.frames_count);
        let mut anim = PokemonAnimator::build_from_clips(
            &skinned,
            &mesh_textures,
            &mesh_alpha,
            &mesh_masks,
            idle_clip,
            None,
            None,
            None,
            1,
            0,
            false,
        )?;

        let span_xz = (anim.working_model.max_radius * 2.0).max(1.0);
        let raw_scale = 18.0 / span_xz;
        let tile_scale = if (0.85..=1.15).contains(&raw_scale) {
            1.0
        } else if (0.42..=0.58).contains(&raw_scale) {
            0.5
        } else {
            raw_scale.clamp(0.45, 1.25)
        };

        // Lighten root grass AO to match bright static Route grass cleanly.
        let max_y = anim
            .working_model
            .submeshes
            .iter()
            .flat_map(|sm| sm.positions.iter())
            .map(|p| p[1])
            .fold(14.0f32, f32::max);
        let tip_y = (max_y * 0.68).max(12.0);
        const ROOT_RGB: [f32; 3] = [0.72, 0.86, 0.66];
        for sm in &mut anim.working_model.submeshes {
            sm.wrap_s = 0;
            sm.wrap_t = 0;
            let (pad_u, pad_v) = match sm.texture.as_ref() {
                Some(t) if t.width > 2 && t.height > 2 => {
                    (0.5 / (t.width as f32), 0.5 / (t.height as f32))
                }
                _ => (0.004, 0.004),
            };
            for uv in &mut sm.uvs {
                uv[0] = uv[0].clamp(pad_u, 1.0 - pad_u);
                uv[1] = uv[1].clamp(pad_v, 1.0 - pad_v);
            }
            sm.colors = sm
                .positions
                .iter()
                .map(|p| {
                    let t = (p[1] / tip_y).clamp(0.0, 1.0);
                    let smooth = t * (2.0 - t);
                    let r_xz = (p[0] * p[0] + p[2] * p[2]).sqrt();
                    let rim = (r_xz / 18.0).clamp(0.0, 1.0) * 0.18;
                    let k = (smooth + rim * (1.0 - smooth)).clamp(0.0, 1.0);
                    [
                        ROOT_RGB[0] + (1.0 - ROOT_RGB[0]) * k,
                        ROOT_RGB[1] + (1.0 - ROOT_RGB[1]) * k,
                        ROOT_RGB[2] + (1.0 - ROOT_RGB[2]) * k,
                        1.0,
                    ]
                })
                .collect();
        }

        const FALLBACK_DIRS: [[f32; 2]; 4] = [
            [-0.70710677, -0.70710677],
            [0.70710677, -0.70710677],
            [-0.70710677, 0.70710677],
            [0.70710677, 0.70710677],
        ];
        const IDENT3: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

        anim.blend_poses.copy_from_slice(&anim.rest_poses);
        anim.skin_from_blend_poses(None);

        let quad_bones = find_quad_bones(&skinned.bones);
        let mut sum_x = [0.0f32; 4];
        let mut sum_z = [0.0f32; 4];
        let mut sum_w = [0.0f32; 4];

        let mut bone_quad = vec![None; anim.bones.len()];
        for bi in 0..anim.bones.len() {
            let mut cur = bi as i16;
            let mut hops = 0;
            while cur >= 0 && (cur as usize) < anim.bones.len() && hops < 32 {
                if let Some(q) = quad_bones.iter().position(|&qb| qb == Some(cur as usize)) {
                    bone_quad[bi] = Some(q);
                    break;
                }
                cur = anim.bones[cur as usize].parent;
                hops += 1;
            }
        }

        for (mi, prep) in anim.prepared_meshes.iter().enumerate() {
            let skinned_pos = &anim.working_model.submeshes[mi].positions;
            for vi in 0..prep.bind_pos.len() {
                let mode = prep.skin_mode[vi];
                if mode == 0 {
                    continue;
                }
                let p = skinned_pos[vi];
                for c in 0..4 {
                    let wt = if mode == 2 {
                        if c == 0 { 1.0 } else { 0.0 }
                    } else {
                        prep.bone_wt[vi][c]
                    };
                    if wt <= 0.05 {
                        continue;
                    }
                    let b_idx = prep.bone_idx[vi][c] as usize;
                    if let Some(q) = bone_quad.get(b_idx).and_then(|&v| v) {
                        sum_x[q] += p[0] * wt;
                        sum_z[q] += p[2] * wt;
                        sum_w[q] += wt;
                    }
                }
            }
        }

        let mut quad_dirs = FALLBACK_DIRS;
        let mut quad_centers_world = FALLBACK_DIRS.map(|d| [d[0] * 4.5, d[1] * 4.5]);
        let mut quad_parent_inv_rot = [IDENT3; 4];

        for q in 0..4 {
            let Some(bi) = quad_bones[q] else {
                continue;
            };
            let wm = anim.world_mats[bi];
            let (cx, cz) = if sum_w[q] > 0.1 {
                (sum_x[q] / sum_w[q], sum_z[q] / sum_w[q])
            } else {
                (wm[3], wm[11])
            };
            let len = (cx * cx + cz * cz).sqrt();
            if len > 0.25 {
                let dir = [cx / len, cz / len];
                quad_dirs[q] = dir;
                quad_centers_world[q] = [
                    (cx * tile_scale).clamp(-6.0, 6.0),
                    (cz * tile_scale).clamp(-6.0, 6.0),
                ];
            }
            let parent = anim.bones[bi].parent;
            if parent >= 0 && (parent as usize) < anim.world_mats.len() {
                let pm = anim.world_mats[parent as usize];
                let c0 = [pm[0], pm[4], pm[8]];
                let c1 = [pm[1], pm[5], pm[9]];
                let c2 = [pm[2], pm[6], pm[10]];
                let n0 = (c0[0] * c0[0] + c0[1] * c0[1] + c0[2] * c0[2]).sqrt().max(1e-5);
                let n1 = (c1[0] * c1[0] + c1[1] * c1[1] + c1[2] * c1[2]).sqrt().max(1e-5);
                let n2 = (c2[0] * c2[0] + c2[1] * c2[1] + c2[2] * c2[2]).sqrt().max(1e-5);
                quad_parent_inv_rot[q] = [
                    [c0[0] / n0, c0[1] / n0, c0[2] / n0],
                    [c1[0] / n1, c1[1] / n1, c1[2] / n1],
                    [c2[0] / n2, c2[1] / n2, c2[2] / n2],
                ];
            }
        }

        let bones = skinned.bones.clone();
        Some((
            Self {
                anim,
                frames_count,
                tile_scale,
                quad_bones,
                quad_dirs,
                quad_centers_world,
                quad_parent_inv_rot,
                kusa_clips: None,
                uses_enhana_tex,
            },
            bones,
        ))
    }

    /// Loads `EffectEncKusa`'s exact model and 12 per-quadrant skeletal clips (`4 x brush`,
    /// `4 x step-in`, `4 x spring-out`) from `a/0/6/6[0]`.
    pub fn from_effect_enc_kusa(model_bch: &[u8], clip_bchs: [&[u8]; 12]) -> Option<Self> {
        let mut parsed_clips = Vec::with_capacity(12);
        for cb in clip_bchs {
            parsed_clips.push(parse_bch_skeletal_animation(cb)?);
        }
        let (mut base, bones) = Self::init_grass_core(model_bch, None)?;
        let resolve = |idx: usize| {
            let rm = ResolvedMotion::from_gf1(&parsed_clips[idx], &bones);
            (rm.track_count() > 0).then_some(rm)
        };
        let banks = [
            [resolve(0)?, resolve(1)?, resolve(2)?, resolve(3)?],
            [resolve(4)?, resolve(5)?, resolve(6)?, resolve(7)?],
            [resolve(8)?, resolve(9)?, resolve(10)?, resolve(11)?],
        ];
        base.frames_count = banks[0][0].frames_count;
        base.kusa_clips = Some(Box::new(banks));
        Some(base)
    }

    pub fn from_bch(model_bch: &[u8], anim_bch: &[u8]) -> Option<Self> {
        let skinned = crate::pokexy_bch::extract_bch_skinned_model(model_bch)?;
        let motion = parse_bch_skeletal_animation(anim_bch)?;
        let resolved = ResolvedMotion::from_gf1(&motion, &skinned.bones);
        if resolved.track_count() == 0 {
            return None;
        }
        Self::init_grass_core(model_bch, Some(resolved)).map(|(g, _)| g)
    }

    pub fn has_effect_enc_kusa_clips(&self) -> bool {
        self.kusa_clips.is_some()
    }

    pub fn tile_scale(&self) -> f32 {
        self.tile_scale
    }

    pub fn kusa_clip_frames(&self, state: u8, quad: usize) -> f32 {
        if let Some(clips) = &self.kusa_clips {
            let q = quad.min(3);
            let bank = match state {
                0 => 1,
                1 => 2,
                _ => 0,
            };
            clips[bank][q].frames_count
        } else {
            self.frames_count
        }
    }

    pub fn frames_count(&self) -> f32 {
        self.frames_count
    }

    pub fn quad_centers_world(&self) -> [[f32; 2]; 4] {
        self.quad_centers_world
    }

    /// Evaluates native 4-quadrant `EffectEncKusa` clips (`0=step-in, 1=spring-out, 2=brush, 3=idle`).
    pub fn eval_kusa_quadrants(
        &mut self,
        quad_state: [u8; 4],
        quad_frame: [f32; 4],
        seasonal_enhana: Option<&Scene3DTexture>,
    ) -> Arc<Scene3DModel> {
        let Some(clips) = &self.kusa_clips else {
            let mut quad_push = [0.0f32; 4];
            let mut max_f = 0.0f32;
            let mut sway_amp = 0.0f32;
            for q in 0..4 {
                match quad_state[q] {
                    0 => quad_push[q] = 1.0,
                    1 => {
                        let t = (quad_frame[q] / 4.0).clamp(0.0, 1.0);
                        quad_push[q] = 1.0 - t;
                        sway_amp = sway_amp.max(0.5);
                        max_f = max_f.max(quad_frame[q]);
                    }
                    2 => {
                        sway_amp = 1.0;
                        max_f = max_f.max(quad_frame[q]);
                    }
                    _ => {}
                }
            }
            return self.eval_at_quadrant_parting(max_f, quad_push, sway_amp);
        };

        self.anim.blend_poses.copy_from_slice(&self.anim.rest_poses);
        let state_to_bank = |st: u8| -> Option<usize> {
            match st {
                0 => Some(1), // t01_aniXX: crush / step down
                1 => Some(2), // t02_aniXX: spring back up
                2 => Some(0), // t00_aniXX: brush sway
                _ => None,
            }
        };

        // Shared center/top bones follow the single highest-priority active quadrant.
        let mut best_shared: Option<(u8, f32, usize, usize)> = None;
        for q in 0..4 {
            let Some(bank) = state_to_bank(quad_state[q]) else {
                continue;
            };
            let prio = quad_state[q];
            let f = quad_frame[q];
            if best_shared.is_none_or(|(bp, bf, _, _)| prio < bp || (prio == bp && f < bf)) {
                best_shared = Some((prio, f, bank, q));
            }
        }
        let quad_bones = self.quad_bones;
        if let Some((_, f, bank, q)) = best_shared {
            let clip = &clips[bank][q];
            let cf = f.clamp(0.0, clip.frames_count.max(1.0));
            clip.apply_filtered_at(
                cf,
                &self.anim.rest_eulers,
                &self.anim.rest_poses,
                &mut self.anim.blend_poses,
                |bi| !quad_bones.contains(&Some(bi)),
            );
        }
        // Apply each quadrant's own clip strictly to its `a{q}JT` bone so quadrants never clobber one another.
        for q in 0..4 {
            let (Some(bank), Some(qb)) = (state_to_bank(quad_state[q]), quad_bones[q]) else {
                continue;
            };
            let clip = &clips[bank][q];
            let cf = quad_frame[q].clamp(0.0, clip.frames_count.max(1.0));
            clip.apply_filtered_at(
                cf,
                &self.anim.rest_eulers,
                &self.anim.rest_poses,
                &mut self.anim.blend_poses,
                |bi| bi == qb,
            );
        }

        self.anim.skin_from_blend_poses(None);
        let mut model = self.anim.working_model.clone();
        for (mi, sm) in model.submeshes.iter_mut().enumerate() {
            sm.normals.clear();
            if let Some(tex) = seasonal_enhana {
                if self.uses_enhana_tex.get(mi).copied().unwrap_or(false) {
                    sm.texture = Some(tex.clone());
                }
            }
        }
        Arc::new(model)
    }

    pub fn eval_at_quadrant_parting(
        &mut self,
        frame: f32,
        quad_push: [f32; 4],
        sway_amp: f32,
    ) -> Arc<Scene3DModel> {
        self.anim.blend_poses.copy_from_slice(&self.anim.rest_poses);
        let clip_ref = self
            .kusa_clips
            .as_ref()
            .map(|c| &c[0][0])
            .or(self.anim.idle_clip.as_ref());
        let sway = sway_amp.clamp(0.0, 1.0);
        if sway > 0.005 {
            if let Some(idle) = clip_ref {
                let f = frame.clamp(0.0, idle.frames_count.max(1.0));
                if sway >= 0.995 {
                    idle.apply_at(
                        f,
                        &self.anim.rest_eulers,
                        &self.anim.rest_poses,
                        &mut self.anim.blend_poses,
                    );
                } else {
                    self.anim.tmp_poses.copy_from_slice(&self.anim.rest_poses);
                    idle.apply_at(
                        f,
                        &self.anim.rest_eulers,
                        &self.anim.rest_poses,
                        &mut self.anim.tmp_poses,
                    );
                    blend_poses(&mut self.anim.blend_poses, &self.anim.tmp_poses, sway);
                }
            }
        }

        for q in 0..4 {
            let Some(bi) = self.quad_bones[q] else {
                continue;
            };
            let p = quad_push[q].clamp(0.0, 1.0);
            if p <= 0.005 {
                continue;
            }
            let theta = p * 0.72;
            let [dir_x, dir_z] = self.quad_dirs[q];
            // World axis `(dir_z, 0, -dir_x)` satisfies `w_ax x (0, 1, 0) = (dir_x, 0, dir_z)`
            let w_ax = [dir_z, 0.0, -dir_x];
            let m = &self.quad_parent_inv_rot[q];
            let lx = m[0][0] * w_ax[0] + m[0][1] * w_ax[1] + m[0][2] * w_ax[2];
            let ly = m[1][0] * w_ax[0] + m[1][1] * w_ax[1] + m[1][2] * w_ax[2];
            let lz = m[2][0] * w_ax[0] + m[2][1] * w_ax[1] + m[2][2] * w_ax[2];
            let len = (lx * lx + ly * ly + lz * lz).sqrt().max(1e-5);
            let (s, c) = (theta * 0.5).sin_cos();
            let q_bend = [(lx / len) * s, (ly / len) * s, (lz / len) * s, c];
            self.anim.blend_poses[bi].rot = quat_mul(q_bend, self.anim.blend_poses[bi].rot);
        }

        let is_world = clip_ref.map(|m| m.world_space_flags.clone());
        self.anim.skin_from_blend_poses(is_world.as_deref());
        let mut model = self.anim.working_model.clone();
        // Clear normals on the snapshot so `flush_scene3d` uses pure baked AO without artificial darkening.
        for sm in &mut model.submeshes {
            sm.normals.clear();
        }
        Arc::new(model)
    }

    pub fn eval_at_frame(
        &mut self,
        frame: f32,
        seasonal_enhana: Option<&Scene3DTexture>,
    ) -> Arc<Scene3DModel> {
        if self.kusa_clips.is_some() {
            self.eval_kusa_quadrants([2; 4], [frame; 4], seasonal_enhana)
        } else {
            self.eval_at_quadrant_parting(frame, [0.0; 4], 1.0)
        }
    }
}

fn wing_bone_side(name: &str) -> Option<u8> {
    let nl = name.to_ascii_lowercase();
    let is_wing = ["wing", "arm", "hand", "feather", "shld", "shoulder", "hane", "fin"]
        .iter()
        .any(|kw| nl.contains(kw));
    if !is_wing {
        return None;
    }
    if nl.starts_with('l') || nl.ends_with('l') {
        Some(0)
    } else if nl.starts_with('r') || nl.ends_with('r') {
        Some(1)
    } else {
        None
    }
}

fn compute_bounds_with_x_span(submeshes: &[Scene3DSubMesh]) -> (f32, f32, f32, f32) {
    let mut raw_min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut min_z, mut max_z) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut ref_ys: Vec<f32> = Vec::new();
    for sm in submeshes {
        for &vi in &sm.indices {
            if let Some(p) = sm.positions.get(vi as usize) {
                if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() {
                    raw_min_y = raw_min_y.min(p[1]);
                    max_y = max_y.max(p[1]);
                    min_x = min_x.min(p[0]);
                    max_x = max_x.max(p[0]);
                    min_z = min_z.min(p[2]);
                    max_z = max_z.max(p[2]);
                    ref_ys.push(p[1]);
                }
            }
        }
    }
    if !raw_min_y.is_finite() || !max_y.is_finite() || ref_ys.is_empty() {
        return (0.0, 1.0, 1.0, 0.0);
    }
    let min_y = if ref_ys.len() >= 32 {
        ref_ys.sort_by(|a, b| a.total_cmp(b));
        let p01 = ref_ys[ref_ys.len() / 100];
        if raw_min_y < p01 - 0.15 * (max_y - p01).max(1.0) {
            p01
        } else {
            raw_min_y
        }
    } else {
        raw_min_y
    };
    let x_span = (max_x - min_x).max(0.0);
    let half_span = 0.5 * x_span.max(max_z - min_z).max(0.0);
    (min_y, max_y, half_span.max(0.01), x_span)
}

#[cfg(test)]
pub(crate) mod test_helpers {
    pub fn build_synthetic_gf1_motion_pack(tx_linear_end: f32, ty_hermite_end: f32) -> Vec<u8> {
        let mut pack = Vec::new();
        // Header: anims_count = 2 (slot 0 = skel, slot 1 = idle clip), ptr table = 12 bytes
        let anims_count = 2u32;
        pack.extend_from_slice(&anims_count.to_le_bytes());
        let skel_off_pos = pack.len();
        pack.extend_from_slice(&0u32.to_le_bytes()); // skeleton offset placeholder
        let clip1_off_pos = pack.len();
        pack.extend_from_slice(&0u32.to_le_bytes()); // clip 1 offset placeholder

        // Skeleton at skel_off (BonesCount = 2: Origin + Child)
        let skel_off = pack.len() as u32;
        pack[skel_off_pos..skel_off_pos + 4].copy_from_slice(&skel_off.to_le_bytes());
        pack.push(2); // BonesCount
        pack.push(0); // FirstSkeletonBoneIndex
        // Bone 1 ("Child"): parent=0, flags=0, childs=0
        pack.push(0);
        pack.push(0);
        pack.push(0);
        pack.extend_from_slice(b"Child\0");
        while (pack.len() & 3) != 0 {
            pack.push(0);
        }
        // Rest transforms for 2 bones (28 bytes each): pos=(0,0,0), quat=(0,0,0,1)
        for _ in 0..2 {
            for _ in 0..6 {
                pack.extend_from_slice(&0.0f32.to_le_bytes());
            }
            pack.extend_from_slice(&1.0f32.to_le_bytes());
        }

        // Clip 1 (idle) at clip1_off
        let clip1_off = pack.len() as u32;
        pack[clip1_off_pos..clip1_off_pos + 4].copy_from_slice(&clip1_off.to_le_bytes());
        let octals_count = 16u16; // indices 2..=15 -> 14 steps covering bone 0 skip + bone 1
        let frames_count = 10u16;
        pack.extend_from_slice(&octals_count.to_le_bytes());
        pack.extend_from_slice(&frames_count.to_le_bytes());

        // 16 3-bit octals packed in two u24 words:
        // oct[0..2] = 0,0 (ignored because OctalIndex starts at 2)
        // oct[2..5] = 1,1,1 (skip 9 channels of bone 0 -> elem=9)
        // oct[5] = 6 (bone 1 Tx = Linear)
        // oct[6] = 7 (bone 1 Ty = Hermite)
        // oct[7] = 5 (bone 1 Tz = Const(f32 = 1.5))
        // oct[8] = 2 (bone 1 Rx = +PI/2)
        // oct[9..11] = 0,0 (Ry=0, Rz=0)
        // oct[11..14] = 1 (skip Sx,Sy,Sz -> elem += 3)
        let mut octs = [0u8; 16];
        octs[2] = 1;
        octs[3] = 1;
        octs[4] = 1;
        octs[5] = 6;
        octs[6] = 7;
        octs[7] = 5;
        octs[8] = 2;
        octs[9] = 0;
        octs[10] = 0;
        octs[11] = 1;
        // octs[12..16] unused since we want clean termination: set skip or const on next unused bone?
        // Easier: use octals_count = 12 (indices 2..=11 exact!)
        pack.truncate(clip1_off as usize);
        let octals_count = 12u16;
        pack.extend_from_slice(&octals_count.to_le_bytes());
        pack.extend_from_slice(&frames_count.to_le_bytes());
        for chunk in 0..2 {
            let mut word = 0u32;
            for b in 0..8 {
                let idx = chunk * 8 + b;
                if idx < octals_count as usize {
                    word |= (octs[idx] as u32) << (b * 3);
                }
            }
            pack.push((word & 0xFF) as u8);
            pack.push(((word >> 8) & 0xFF) as u8);
            pack.push(((word >> 16) & 0xFF) as u8);
        }

        // Keyframe lists for oct[5]=6 and oct[6]=7 (frame16=false -> u8 count = 0 intermediate keyframes)
        pack.push(0); // list 0 (frames [0, 10])
        pack.push(0); // list 1 (frames [0, 10])
        while (pack.len() & 3) != 0 {
            pack.push(0);
        }

        // Channel payloads:
        // oct[5]=6 Linear (2 floats: f=0 -> 0.0, f=10 -> tx_linear_end)
        pack.extend_from_slice(&0.0f32.to_le_bytes());
        pack.extend_from_slice(&tx_linear_end.to_le_bytes());
        // oct[6]=7 Hermite (2 pairs: (0,0), (ty_hermite_end, 0))
        pack.extend_from_slice(&0.0f32.to_le_bytes());
        pack.extend_from_slice(&0.0f32.to_le_bytes());
        pack.extend_from_slice(&ty_hermite_end.to_le_bytes());
        pack.extend_from_slice(&0.0f32.to_le_bytes());
        // oct[7]=5 Const(1.5)
        pack.extend_from_slice(&1.5f32.to_le_bytes());

        pack
    }

    pub fn build_synthetic_gfl2_motion(
        bone_name: &str,
        tx_end: f32,
        axis_angle_ry_end: f32,
        ty_quant_end: f32,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x0006_0000u32.to_le_bytes()); // Magic
        out.extend_from_slice(&2u32.to_le_bytes()); // Section count: SubHeader + SkeletalAnim
        // Section 0 (offset 8..20), Section 1 (offset 20..32)
        let sub_addr = 32u32;
        let skel_addr = 60u32;
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&sub_addr.to_le_bytes());

        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&skel_addr.to_le_bytes());

        // SubHeader at offset 32 (16 bytes + 12 pad = 28 bytes -> offset 60): FramesCount = 10
        out.extend_from_slice(&10u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        while out.len() < skel_addr as usize {
            out.push(0);
        }

        // SkeletalAnim at offset 60
        out.extend_from_slice(&1u32.to_le_bytes()); // BoneNamesCount = 1
        let name_bytes = bone_name.as_bytes();
        let names_len_raw = 1 + name_bytes.len();
        let names_len_aligned = (names_len_raw + 3) & !3;
        out.extend_from_slice(&(names_len_aligned as u32).to_le_bytes());
        out.push(name_bytes.len() as u8);
        out.extend_from_slice(name_bytes);
        while out.len() < (skel_addr as usize + 8 + names_len_aligned) {
            out.push(0);
        }

        // Bone track: IsAxisAngle (bit 31 = 0),
        // elem 4 (Ry) = Const(axis_angle_ry_end) (mode 3 << 12),
        // elem 6 (Tx) = Float32 Hermite (mode 5 << 18),
        // elem 7 (Ty) = Quant u16 Hermite (mode 4 << 21)
        let flags: u32 = (3u32 << (4 * 3)) | (5u32 << (6 * 3)) | (4u32 << (7 * 3));
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // length

        // Elem 4 (Const f32)
        out.extend_from_slice(&axis_angle_ry_end.to_le_bytes());

        // Elem 6 (Float32 Hermite: 2 keys frames 0, 10 -> Tx 0..tx_end)
        out.extend_from_slice(&2u32.to_le_bytes());
        out.push(0);
        out.push(10);
        while (out.len() & 3) != 0 {
            out.push(0);
        }
        out.extend_from_slice(&0.0f32.to_le_bytes());
        out.extend_from_slice(&0.0f32.to_le_bytes());
        out.extend_from_slice(&tx_end.to_le_bytes());
        out.extend_from_slice(&0.0f32.to_le_bytes());

        // Elem 7 (Quantized u16 Hermite: frames 0, 10 -> Ty 0..ty_quant_end)
        out.extend_from_slice(&2u32.to_le_bytes());
        out.push(0);
        out.push(10);
        while (out.len() & 3) != 0 {
            out.push(0);
        }
        out.extend_from_slice(&ty_quant_end.to_le_bytes()); // val_scale
        out.extend_from_slice(&0.0f32.to_le_bytes()); // val_offset
        out.extend_from_slice(&0.0f32.to_le_bytes()); // slope_scale
        out.extend_from_slice(&0.0f32.to_le_bytes()); // slope_offset
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokexy_bch::{
        BchBone, ExtractedBchSkinnedModel, ExtractedSkinnedMesh, ExtractedSkinnedSubMesh,
    };

    #[test]
    fn parses_synthetic_gf1_motion_pack_and_evaluates_const_linear_hermite_channels() {
        let raw = test_helpers::build_synthetic_gf1_motion_pack(4.0, 2.0);
        let pack = parse_gf1_motion_pack(&raw).expect("valid GF1MotionPack");
        let clip = pack.find_slot(1).expect("slot 1 idle clip");
        assert_eq!(clip.frames_count, 10);
        let child = clip.bones.iter().find(|b| b.name == "Child").expect("Child track");

        // Linear Tx: 0 -> 4 over frames 0..10
        assert!((child.channels[0].as_ref().unwrap().eval(0.0) - 0.0).abs() < 1e-5);
        assert!((child.channels[0].as_ref().unwrap().eval(5.0) - 2.0).abs() < 1e-5);
        assert!((child.channels[0].as_ref().unwrap().eval(10.0) - 4.0).abs() < 1e-5);

        // Hermite Ty (zero slopes -> smoothstep 0..2, midpoint = 1.0)
        assert!((child.channels[1].as_ref().unwrap().eval(0.0) - 0.0).abs() < 1e-5);
        assert!((child.channels[1].as_ref().unwrap().eval(5.0) - 1.0).abs() < 1e-5);
        assert!((child.channels[1].as_ref().unwrap().eval(10.0) - 2.0).abs() < 1e-5);

        // Const Tz = 1.5, Const Rx = +PI/2
        assert!((child.channels[2].as_ref().unwrap().eval(3.0) - 1.5).abs() < 1e-5);
        assert!((child.channels[3].as_ref().unwrap().eval(3.0) - FRAC_PI_2).abs() < 1e-5);
    }

    #[test]
    fn skins_smooth_rigid_and_segment_scale_compensate_with_gf1_clip() {
        // Two bones: Origin (0, scaleY=2.0) and Child (1, SegmentScaleCompensate, ty=2.0, inv_bind ty=-2.0)
        let bones = vec![
            BchBone {
                name: "Origin".to_owned(),
                flags: 0,
                parent: -1,
                scale: [1.0, 2.0, 1.0],
                rotation: [0.0; 3],
                translation: [0.0; 3],
                inv_bind: identity_3x4(),
            },
            BchBone {
                name: "Child".to_owned(),
                flags: H3D_BONE_FLAG_SEGMENT_SCALE_COMPENSATE,
                parent: 0,
                scale: [1.0, 1.0, 1.0],
                rotation: [0.0; 3],
                translation: [0.0, 2.0, 0.0],
                inv_bind: [
                    1.0, 0.0, 0.0, 0.0, //
                    0.0, 1.0, 0.0, -2.0, //
                    0.0, 0.0, 1.0, 0.0,
                ],
            },
        ];
        let skinned = ExtractedBchSkinnedModel {
            bones,
            meshes: vec![ExtractedSkinnedMesh {
                material_tex_name: String::new(),
                is_fx_overlay: false,
                bind_positions: vec![[0.0, 2.0, 0.0], [1.0, 2.0, 0.0], [0.0, 3.0, 0.0]],
                bind_normals: vec![[0.0, 1.0, 0.0]; 3],
                uvs: vec![[0.0, 0.0]; 3],
                bone_indices: vec![[0, 1, 0, 0], [0, 1, 0, 0], [1, 0, 0, 0]],
                bone_weights: vec![
                    [0.5, 0.5, 0.0, 0.0],
                    [0.5, 0.5, 0.0, 0.0],
                    [1.0, 0.0, 0.0, 0.0],
                ],
                weight_elements: 2,
                submeshes: vec![
                    ExtractedSkinnedSubMesh {
                        skinning: 1,
                        bone_palette: vec![0, 1],
                        indices: vec![0, 1, 2],
                    },
                    ExtractedSkinnedSubMesh {
                        skinning: 2,
                        bone_palette: vec![1],
                        indices: vec![0, 1, 2],
                    },
                ],
                wrap_s: 2,
                wrap_t: 2,
                alpha_blend: false,
                alpha_mask_tex_name: String::new(),
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            }],
        };

        let pb = Gf1MotionPack {
            _skeleton: Vec::new(),
            motions: vec![Gf1Motion {
                slot: 1,
                frames_count: 10,
                bones: vec![Gf1BoneTrack {
                    name: "Child".to_owned(),
                    is_world_space: false,
                    channels: [
                        Some(MotCurve::Linear(vec![(0.0, 0.0), (10.0, 4.0)])),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    ],
                }],
            }],
        };
        let mut animator =
            PokemonAnimator::build(&skinned, &[None], &[false], &[None], Some(&pb), None, None)
            .expect("animator");
        assert!(animator.has_skeletal_clips());

        // Frame 0: SegmentScaleCompensate keeps child local +1y under parent scaleY=2 at 4.0 + 1.0 = 5.0 (NOT 6.0!),
        // and rigid submesh transforms local [0,2,0] by world[Child] without inv_bind -> 4.0 + 2.0 = 6.0.
        let f0 = animator.rest_snapshot();
        assert!((f0.submeshes[0].positions[2][1] - 5.0).abs() < 1e-4);
        assert!((f0.submeshes[0].positions[3][1] - 6.0).abs() < 1e-4);

        // Advancing real GF1 clip moves smooth vertex 2 along Child's animated Linear Tx track
        for _ in 0..4 {
            animator.step(true, 1.2);
        }
        let stepped = animator.step(true, 1.2);
        assert!(stepped.submeshes[0].positions[2][0] > 0.25);
    }

    #[test]
    fn blends_sm_walk_and_run_clips_and_rejects_under_two_bone_tracks() {
        let bones = vec![
            BchBone {
                name: "Origin".to_owned(),
                flags: 0,
                parent: -1,
                scale: [1.0, 1.0, 1.0],
                rotation: [0.0; 3],
                translation: [0.0; 3],
                inv_bind: identity_3x4(),
            },
            BchBone {
                name: "Child".to_owned(),
                flags: 0,
                parent: 0,
                scale: [1.0, 1.0, 1.0],
                rotation: [0.0; 3],
                translation: [0.0; 3],
                inv_bind: identity_3x4(),
            },
        ];
        let skinned = ExtractedBchSkinnedModel {
            bones,
            meshes: vec![ExtractedSkinnedMesh {
                material_tex_name: String::new(),
                is_fx_overlay: false,
                bind_positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                bind_normals: vec![[0.0, 1.0, 0.0]; 3],
                uvs: vec![[0.0, 0.0]; 3],
                bone_indices: vec![[1, 0, 0, 0]; 3],
                bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
                weight_elements: 1,
                submeshes: vec![ExtractedSkinnedSubMesh {
                    skinning: 2,
                    bone_palette: vec![0, 1],
                    indices: vec![0, 1, 2],
                }],
                wrap_s: 2,
                wrap_t: 2,
                alpha_blend: false,
                alpha_mask_tex_name: String::new(),
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            }],
        };

        // 1. Rejects SM set with < 2 matched bone tracks
        let single_track = Gfl2Motion {
            frames_count: 10,
            bones: vec![Gfl2BoneTrack {
                name: "Child".to_owned(),
                is_axis_angle: true,
                channels: [
                    Some(MotCurve::Const(3.0)),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                ],
            }],
        };
        let bad_sm = SmMotionSet {
            matched_pm_id: 720,
            idle: None,
            walk: Some(single_track),
            run: None,
        };
        let bad_anim =
            PokemonAnimator::build(&skinned, &[None], &[false], &[None], None, None, Some(&bad_sm))
                .expect("animator");
        assert!(!bad_anim.has_sm_walk_clips());
        assert!(bad_anim.sm_diag_tag().is_none());

        // 2. Accepts 2+ tracks and smoothly blends Idle -> Walk (0.55) -> Run (1.8)
        let make_mot = |tx: f32| Gfl2Motion {
            frames_count: 10,
            bones: vec![
                Gfl2BoneTrack {
                    name: "Origin".to_owned(),
                    is_axis_angle: true,
                    channels: [None, None, None, None, None, None, None, None, None],
                },
                Gfl2BoneTrack {
                    name: "Child".to_owned(),
                    is_axis_angle: true,
                    channels: [
                        Some(MotCurve::Const(tx)),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    ],
                },
            ],
        };
        let good_sm = SmMotionSet {
            matched_pm_id: 653,
            idle: Some(make_mot(0.0)),
            walk: Some(make_mot(2.0)),
            run: Some(make_mot(6.0)),
        };
        let mut anim =
            PokemonAnimator::build(&skinned, &[None], &[false], &[None], None, None, Some(&good_sm))
            .expect("animator");
        assert!(anim.has_sm_walk_clips());
        assert_eq!(anim.sm_diag_tag().as_deref(), Some("pm653:w2b/10f,r2b"));

        let mut pos_walk = anim.rest_snapshot();
        for _ in 0..16 {
            pos_walk = anim.step(true, 0.55);
        }
        let walk_x = pos_walk.submeshes[0].positions[0][0];
        assert!(
            walk_x > 1.5 && walk_x < 2.5,
            "walk speed 0.55 should blend toward Walk tx=2.0, got {walk_x}"
        );

        let mut pos_run = pos_walk;
        for _ in 0..20 {
            pos_run = anim.step(true, 1.8);
        }
        let run_x = pos_run.submeshes[0].positions[0][0];
        assert!(
            run_x > 4.8,
            "run speed 1.8 should blend toward Run tx=6.0, got {run_x}"
        );
    }

    #[test]
    fn parses_synthetic_gfl2_motion_axis_angle_and_quantized_hermite() {
        // Axis-angle half-vector with len = FRAC_PI_2 / 2 rotates +Z -> +X (pi/2 around Y)
        let half_ry = FRAC_PI_2 * 0.5;
        let raw = test_helpers::build_synthetic_gfl2_motion("Child", 3.0, half_ry, 6.0);
        let mot = parse_gfl2_motion(&raw).expect("valid GFL2 GFMotion");
        assert_eq!(mot.frames_count, 10);
        assert_eq!(mot.bones.len(), 1);
        assert!(mot.bones[0].is_axis_angle);
        assert!((mot.bones[0].channels[0].as_ref().unwrap().eval(10.0) - 3.0).abs() < 1e-4);
        assert!((mot.bones[0].channels[1].as_ref().unwrap().eval(10.0) - 6.0).abs() < 1e-3);

        // Verify root-XZ lock preserves rest Tx/Tz on Origin while rotating Child via AxisAngle
        let bch_bones = vec![
            BchBone {
                name: "Origin".to_owned(),
                flags: 0,
                parent: -1,
                scale: [1.0, 1.0, 1.0],
                rotation: [0.0; 3],
                translation: [0.0; 3],
                inv_bind: identity_3x4(),
            },
            BchBone {
                name: "Child".to_owned(),
                flags: 0,
                parent: 0,
                scale: [1.0, 1.0, 1.0],
                rotation: [0.0; 3],
                translation: [0.0; 3],
                inv_bind: identity_3x4(),
            },
        ];
        let origin_raw = test_helpers::build_synthetic_gfl2_motion("Origin", 10.0, half_ry, 2.0);
        let origin_mot = parse_gfl2_motion(&origin_raw).expect("valid Origin motion");
        let resolved = ResolvedMotion::from_gfl2(&origin_mot, &bch_bones, true);
        let rest_eulers = vec![[0.0; 3]; 2];
        let rest_poses = vec![
            BonePose {
                trans: [0.0; 3],
                rot: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
            };
            2
        ];
        let mut out = rest_poses.clone();
        resolved.apply_at(10.0, &rest_eulers, &rest_poses, &mut out);
        // Root Tx stays locked at 0.0 while Ty (2.0) and AxisAngle pi/2 quat apply!
        assert!(out[0].trans[0].abs() < 1e-5);
        assert!((out[0].trans[1] - 2.0).abs() < 1e-3);
        let expected_q = axis_angle_half_to_quat(0.0, half_ry, 0.0);
        assert!((out[0].rot[1] - expected_q[1]).abs() < 1e-4);
        assert!((out[0].rot[3] - expected_q[3]).abs() < 1e-4);
    }

    #[test]
    fn smooth_skinning_normalizes_unnormalized_weights_without_doubling_position() {
        let bones = vec![
            BchBone {
                name: "Origin".to_owned(),
                flags: 0,
                parent: -1,
                scale: [1.0, 1.0, 1.0],
                rotation: [0.0; 3],
                translation: [0.0; 3],
                inv_bind: identity_3x4(),
            },
            BchBone {
                name: "Head".to_owned(),
                flags: 0,
                parent: 0,
                scale: [1.0, 1.0, 1.0],
                rotation: [0.0; 3],
                translation: [0.0, 5.0, 0.0],
                inv_bind: [
                    1.0, 0.0, 0.0, 0.0, //
                    0.0, 1.0, 0.0, -5.0, //
                    0.0, 0.0, 1.0, 0.0,
                ],
            },
        ];
        // Simulates a single-bone eye submesh whose BoneWeight had unnormalized trailing W=1.0
        let skinned = ExtractedBchSkinnedModel {
            bones,
            meshes: vec![ExtractedSkinnedMesh {
                material_tex_name: String::new(),
                is_fx_overlay: false,
                bind_positions: vec![[0.0, 5.0, 1.0], [0.5, 5.0, 1.0], [0.0, 5.5, 1.0]],
                bind_normals: vec![[0.0, 0.0, 1.0]; 3],
                uvs: vec![[0.0, 0.0]; 3],
                bone_indices: vec![[0, 1, 1, 1]; 3],
                bone_weights: vec![[1.0, 0.0, 0.0, 1.0]; 3],
                weight_elements: 4,
                submeshes: vec![ExtractedSkinnedSubMesh {
                    skinning: 1,
                    bone_palette: vec![1, 0],
                    indices: vec![0, 1, 2],
                }],
                wrap_s: 2,
                wrap_t: 2,
                alpha_blend: false,
                alpha_mask_tex_name: String::new(),
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            }],
        };

        let anim = PokemonAnimator::build(&skinned, &[None], &[false], &[None], None, None, None)
            .expect("animator");
        let f0 = anim.rest_snapshot();
        assert!((f0.submeshes[0].positions[0][1] - 5.0).abs() < 1e-4);
        assert!((f0.submeshes[0].positions[0][2] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn airborne_hover_state_detects_sm_wing_flap_and_elevated_clips_for_pidgey_only() {
        let mk_bone = |name: &str, parent: i16| BchBone {
            name: name.to_owned(),
            flags: 0,
            parent,
            scale: [1.0, 1.0, 1.0],
            rotation: [0.0; 3],
            translation: [0.0; 3],
            inv_bind: identity_3x4(),
        };
        let bones = vec![
            mk_bone("Origin", -1),
            mk_bone("LArm", 0),
            mk_bone("RArm", 0),
        ];
        let skinned = ExtractedBchSkinnedModel {
            bones,
            meshes: vec![ExtractedSkinnedMesh {
                material_tex_name: String::new(),
                is_fx_overlay: false,
                bind_positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                bind_normals: vec![[0.0, 1.0, 0.0]; 3],
                uvs: vec![[0.0, 0.0]; 3],
                bone_indices: vec![[0, 1, 2, 0]; 3],
                bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
                weight_elements: 1,
                submeshes: vec![ExtractedSkinnedSubMesh {
                    skinning: 2,
                    bone_palette: vec![0, 1, 2],
                    indices: vec![0, 1, 2],
                }],
                wrap_s: 2,
                wrap_t: 2,
                alpha_blend: false,
                alpha_mask_tex_name: String::new(),
                alpha_mask_uvs: Vec::new(),
                alpha_mask_wrap_s: 2,
                alpha_mask_wrap_t: 2,
            }],
        };

        // Case A: Grounded SM idle + SM walk clip with symmetric LArm/RArm wing flapping
        let grounded_idle = Gfl2Motion {
            frames_count: 10,
            bones: vec![
                Gfl2BoneTrack {
                    name: "Origin".to_owned(),
                    is_axis_angle: true,
                    channels: [None, None, None, None, None, None, None, None, None],
                },
                Gfl2BoneTrack {
                    name: "LArm".to_owned(),
                    is_axis_angle: true,
                    channels: [None, None, None, None, None, None, None, None, None],
                },
            ],
        };
        let wing_flap_curve = || MotCurve::Linear(vec![(0.0, 0.0), (5.0, 0.8), (10.0, 0.0)]);
        let flapping_walk = Gfl2Motion {
            frames_count: 10,
            bones: vec![
                Gfl2BoneTrack {
                    name: "LArm".to_owned(),
                    is_axis_angle: true,
                    channels: [
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(wing_flap_curve()),
                        None,
                        None,
                        None,
                    ],
                },
                Gfl2BoneTrack {
                    name: "RArm".to_owned(),
                    is_axis_angle: true,
                    channels: [
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(wing_flap_curve()),
                        None,
                        None,
                        None,
                    ],
                },
            ],
        };
        let sm_flap = SmMotionSet {
            matched_pm_id: 16,
            idle: Some(grounded_idle.clone()),
            walk: Some(flapping_walk),
            run: None,
        };
        let mut anim_flap =
            PokemonAnimator::build(&skinned, &[None], &[false], &[None], None, None, Some(&sm_flap))
                .expect("animator");
        assert!(!anim_flap.is_idle_airborne());
        assert!(anim_flap.is_walk_airborne());
        assert_eq!(anim_flap.airborne_hover_state(true, 16, 1.0), (0.0, 0.0));
        for _ in 0..20 {
            anim_flap.step(true, 0.6);
        }
        let (blend_pidgey, _) = anim_flap.airborne_hover_state(true, 16, 1.0);
        assert!(blend_pidgey > 0.85, "Pidgey should become airborne while wing-flapping, got {blend_pidgey}");
        assert_eq!(anim_flap.airborne_hover_state(true, 83, 1.0), (0.0, 0.0));

        // Case B: Elevated SM idle clip -> Pidgey hovers even at idle
        let elevated_idle = Gfl2Motion {
            frames_count: 10,
            bones: vec![
                Gfl2BoneTrack {
                    name: "Origin".to_owned(),
                    is_axis_angle: true,
                    channels: [
                        None,
                        Some(MotCurve::Const(5.0)),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    ],
                },
                Gfl2BoneTrack {
                    name: "LArm".to_owned(),
                    is_axis_angle: true,
                    channels: [None, None, None, None, None, None, None, None, None],
                },
            ],
        };
        let sm_elev_idle = SmMotionSet {
            matched_pm_id: 16,
            idle: Some(elevated_idle),
            walk: Some(grounded_idle.clone()),
            run: None,
        };
        let anim_elev_idle = PokemonAnimator::build(
            &skinned,
            &[None],
            &[false],
            &[None],
            None,
            None,
            Some(&sm_elev_idle),
        )
        .expect("animator");
        assert!(anim_elev_idle.is_idle_airborne());
        let (idle_blend, _) = anim_elev_idle.airborne_hover_state(true, 16, 1.0);
        assert!((idle_blend - 1.0).abs() < 1e-4);

        // Case C: Grounded SM idle + elevated SM walk clip (walk_min_y = 20.0) -> extra_lift > 0
        let lifted_walk = Gfl2Motion {
            frames_count: 10,
            bones: vec![
                Gfl2BoneTrack {
                    name: "Origin".to_owned(),
                    is_axis_angle: true,
                    channels: [
                        None,
                        Some(MotCurve::Const(20.0)),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    ],
                },
                Gfl2BoneTrack {
                    name: "LArm".to_owned(),
                    is_axis_angle: true,
                    channels: [None, None, None, None, None, None, None, None, None],
                },
            ],
        };
        let sm_lifted_walk = SmMotionSet {
            matched_pm_id: 16,
            idle: Some(grounded_idle),
            walk: Some(lifted_walk),
            run: None,
        };
        let mut anim_lifted = PokemonAnimator::build(
            &skinned,
            &[None],
            &[false],
            &[None],
            None,
            None,
            Some(&sm_lifted_walk),
        )
        .expect("animator");
        for _ in 0..20 {
            anim_lifted.step(true, 0.6);
        }
        let (lift_blend, extra_lift) = anim_lifted.airborne_hover_state(true, 16, 1.0);
        assert!(lift_blend > 0.5 && extra_lift > 10.0, "got blend={lift_blend}, extra_lift={extra_lift}");
    }
}
