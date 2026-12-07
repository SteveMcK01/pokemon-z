//! Pokémon X/Y `GF1MotionPack` Skeletal Motion Decoder & CPU Linear-Blend-Skinning Animator.
//!
//! Decodes GameFreak's `GF1` skeletal motion binary format (`a/0/0/7` `+5` `PB` battle packs and
//! `+6` `PK` overworld/Amie packs), evaluates constant/linear/Hermite keyframes with shortest-angle
//! cross-fading and layered anatomical walk cycles, and skins `BCH\0` bind meshes into
//! `zakuro_gpu::scene3d::Scene3DModel` at 30 Hz with zero heap churn in the skinning buffers.

use crate::pokexy_bch::{mul_3x4, trs_to_3x4, BchBone, ExtractedBchSkinnedModel};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;
use zakuro_gpu::scene3d::{Scene3DModel, Scene3DSubMesh, Scene3DTexture};

/// GameFreak stores GF1 Hermite slopes scaled at 30 ticks/s (matching SPICA `SlopeScale = 1/30f`).
const GF1_SLOPE_SCALE: f32 = 1.0 / 30.0;
const MAX_BONES: usize = 256;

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

#[derive(Debug, Clone)]
struct ResolvedBoneTrack {
    bone_idx: usize,
    is_world_space: bool,
    channels: [Option<MotCurve>; 9],
}

#[derive(Debug, Clone)]
pub struct ResolvedMotion {
    pub frames_count: f32,
    tracks: Vec<ResolvedBoneTrack>,
    world_space_flags: Vec<bool>,
}

impl ResolvedMotion {
    pub fn from_gf1(motion: &Gf1Motion, bch_bones: &[BchBone]) -> Self {
        let mut exact_map = HashMap::with_capacity(bch_bones.len());
        let mut lower_map = HashMap::with_capacity(bch_bones.len());
        for (i, b) in bch_bones.iter().enumerate() {
            if !b.name.is_empty() {
                exact_map.entry(b.name.as_str()).or_insert(i);
                lower_map
                    .entry(b.name.to_ascii_lowercase())
                    .or_insert(i);
            }
        }
        let mut tracks = Vec::with_capacity(motion.bones.len());
        let mut world_space_flags = vec![false; bch_bones.len()];
        for bt in &motion.bones {
            let mapped = exact_map
                .get(bt.name.as_str())
                .copied()
                .or_else(|| lower_map.get(&bt.name.to_ascii_lowercase()).copied());
            if let Some(bone_idx) = mapped {
                let has_all_trans =
                    bt.channels[0].is_some() && bt.channels[1].is_some() && bt.channels[2].is_some();
                if bt.is_world_space && has_all_trans {
                    world_space_flags[bone_idx] = true;
                }
                tracks.push(ResolvedBoneTrack {
                    bone_idx,
                    is_world_space: bt.is_world_space && has_all_trans,
                    channels: bt.channels.clone(),
                });
            }
        }
        Self {
            frames_count: motion.frames_count.max(1) as f32,
            tracks,
            world_space_flags,
        }
    }

    fn apply_at(&self, frame: f32, out_trs: &mut [[f32; 9]]) {
        for tr in &self.tracks {
            if let Some(slot) = out_trs.get_mut(tr.bone_idx) {
                for (ci, opt) in tr.channels.iter().enumerate() {
                    if let Some(curve) = opt {
                        slot[ci] = curve.eval(frame);
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WalkBoneRole {
    None,
    Waist,
    Chest,
    Head,
    Tail,
    LegLeft,
    LegRight,
    ArmLeft,
    ArmRight,
    EarLeft,
    EarRight,
}

fn detect_side(lower: &str) -> Option<bool> {
    // Returns Some(true) for left, Some(false) for right
    let is_left = lower.starts_with("l_")
        || lower.starts_with("l")
            && (lower.contains("thigh")
                || lower.contains("leg")
                || lower.contains("foot")
                || lower.contains("arm")
                || lower.contains("hand")
                || lower.contains("wing")
                || lower.contains("ear"))
        || lower.contains("_l_")
        || lower.ends_with("_l")
        || lower.contains("left");
    let is_right = lower.starts_with("r_")
        || lower.starts_with("r")
            && (lower.contains("thigh")
                || lower.contains("leg")
                || lower.contains("foot")
                || lower.contains("arm")
                || lower.contains("hand")
                || lower.contains("wing")
                || lower.contains("ear"))
        || lower.contains("_r_")
        || lower.ends_with("_r")
        || lower.contains("right");
    match (is_left, is_right) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

fn classify_walk_bone(name: &str) -> WalkBoneRole {
    if name.is_empty() {
        return WalkBoneRole::None;
    }
    let lower = name.to_ascii_lowercase();
    if lower == "origin" || lower == "root" || lower == "model" || lower.starts_with("pm") {
        return WalkBoneRole::None;
    }
    if lower.contains("thigh")
        || lower.contains("uleg")
        || lower.contains("hind")
        || lower.contains("hip")
        || lower.contains("leg")
        || lower.contains("shin")
        || lower.contains("calf")
        || lower.contains("foot")
        || lower.contains("ankle")
        || lower.contains("paw")
    {
        return match detect_side(&lower) {
            Some(true) => WalkBoneRole::LegLeft,
            Some(false) => WalkBoneRole::LegRight,
            None => WalkBoneRole::None,
        };
    }
    if lower.contains("arm")
        || lower.contains("shoulder")
        || lower.contains("forearm")
        || lower.contains("hand")
        || lower.contains("wing")
        || lower.contains("fin")
    {
        return match detect_side(&lower) {
            Some(true) => WalkBoneRole::ArmLeft,
            Some(false) => WalkBoneRole::ArmRight,
            None => WalkBoneRole::None,
        };
    }
    if lower.contains("ear") || lower.contains("feeler") || lower.contains("antenna") {
        return match detect_side(&lower) {
            Some(true) => WalkBoneRole::EarLeft,
            Some(false) => WalkBoneRole::EarRight,
            None => WalkBoneRole::None,
        };
    }
    if lower.contains("waist") || lower.contains("pelvis") || lower.contains("center") {
        return WalkBoneRole::Waist;
    }
    if lower.contains("spine") || lower.contains("chest") || lower.contains("torso") || lower.contains("body") {
        return WalkBoneRole::Chest;
    }
    if lower.contains("head") || lower.contains("neck") {
        return WalkBoneRole::Head;
    }
    if lower.contains("tail") {
        return WalkBoneRole::Tail;
    }
    WalkBoneRole::None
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
    parent: i16,
    rest_trs: [f32; 9],
    inv_bind: [f32; 12],
    walk_role: WalkBoneRole,
}

/// Animated 3D Pokémon instance holding bind-pose skinning buffers, pre-resolved `GF1` clips,
/// anatomical walk-cycle layering, and reusable scratch arrays for zero-churn 30 Hz skinning.
#[derive(Debug, Clone)]
pub struct PokemonAnimator {
    bones: Vec<SkinBoneMeta>,
    prepared_meshes: Vec<PreparedSkinMesh>,
    working_model: Scene3DModel,
    base_min_y: f32,
    base_height: f32,
    base_max_radius: f32,

    idle_clip: Option<ResolvedMotion>,
    cheer_clip: Option<ResolvedMotion>,
    pub clip_count: usize,

    idle_frame: f32,
    cheer_frame: f32,
    cheer_active: bool,
    force_pose: bool,
    cheer_blend: f32,
    walk_blend: f32,
    frame_div: u32,

    // Scratch buffers reused every 30 Hz skinning tick
    rest_trs: Vec<[f32; 9]>,
    blend_trs: Vec<[f32; 9]>,
    cheer_trs: Vec<[f32; 9]>,
    world_mats: Vec<[f32; 12]>,
    skin_mats: Vec<[f32; 12]>,
    last_snapshot: Arc<Scene3DModel>,
}

#[inline]
fn lerp_shortest_angle(a: f32, b: f32, t: f32) -> f32 {
    let d = (b - a + PI).rem_euclid(TAU) - PI;
    a + d * t
}

fn blend_trs_array(dst: &mut [[f32; 9]], other: &[[f32; 9]], weight: f32) {
    let one_m = 1.0 - weight;
    for (d, o) in dst.iter_mut().zip(other.iter()) {
        // Translation [0..3]
        for k in 0..3 {
            d[k] = d[k] * one_m + o[k] * weight;
        }
        // Euler rotation [3..6]
        for k in 3..6 {
            d[k] = lerp_shortest_angle(d[k], o[k], weight);
        }
        // Scale [6..9]
        for k in 6..9 {
            d[k] = d[k] * one_m + o[k] * weight;
        }
    }
}

fn identity_3x4() -> [f32; 12] {
    [
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0,
    ]
}

impl PokemonAnimator {
    /// Builds a ready-to-step skeletal animator from a skinned BCH model, resolved textures,
    /// and optional battle (`PB`) / overworld (`PK`) `GF1MotionPack` data.
    pub fn build(
        skinned: &ExtractedBchSkinnedModel,
        mesh_textures: &[Option<Scene3DTexture>],
        mesh_alpha: &[bool],
        pb_pack: Option<&Gf1MotionPack>,
        pk_pack: Option<&Gf1MotionPack>,
    ) -> Option<Self> {
        let mut bone_metas = Vec::with_capacity(skinned.bones.len());
        let mut rest_trs = Vec::with_capacity(skinned.bones.len());
        for b in &skinned.bones {
            let trs = [
                b.translation[0],
                b.translation[1],
                b.translation[2],
                b.rotation[0],
                b.rotation[1],
                b.rotation[2],
                b.scale[0],
                b.scale[1],
                b.scale[2],
            ];
            bone_metas.push(SkinBoneMeta {
                parent: b.parent,
                rest_trs: trs,
                inv_bind: b.inv_bind,
                walk_role: classify_walk_bone(&b.name),
            });
            rest_trs.push(trs);
        }

        let num_bones = bone_metas.len();
        let mut prepared_meshes = Vec::with_capacity(skinned.meshes.len());
        let mut submeshes = Vec::with_capacity(skinned.meshes.len());

        for (mi, mesh) in skinned.meshes.iter().enumerate() {
            let mut bind_pos = Vec::new();
            let mut bind_nrm = Vec::new();
            let mut uvs = Vec::new();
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
                    if wt.iter().sum::<f32>() <= 1e-6 {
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
                indices,
                texture: mesh_textures.get(mi).and_then(|t| t.clone()),
                alpha_blend: mesh_alpha.get(mi).copied().unwrap_or(false),
                wrap_s: mesh.wrap_s,
                wrap_t: mesh.wrap_t,
            });
            prepared_meshes.push(PreparedSkinMesh {
                bind_pos,
                bind_nrm,
                skin_mode,
                bone_idx,
                bone_wt,
            });
        }
        if submeshes.is_empty() {
            return None;
        }

        // Select idle clip (battle PB slot 1 -> PB first -> PK slot 1 -> PK first)
        // and cheer clip (battle PB slots 4, 5, 6, 2, 3 excluding idle -> PK fallback)
        let mut idle_slot_picked: Option<u16> = None;
        let idle_raw = pb_pack
            .and_then(|p| p.find_slot(1).or_else(|| p.first_non_empty()))
            .inspect(|m| {
                if pb_pack.is_some() {
                    idle_slot_picked = Some(m.slot);
                }
            })
            .or_else(|| pk_pack.and_then(|p| p.find_slot(1).or_else(|| p.first_non_empty())));

        let pick_cheer = |pack: &Gf1MotionPack, exclude_slot: Option<u16>| -> Option<&Gf1Motion> {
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
        };
        let cheer_raw = pb_pack
            .and_then(|p| pick_cheer(p, idle_slot_picked))
            .or_else(|| pk_pack.and_then(|p| pick_cheer(p, None)));

        let idle_clip = idle_raw
            .filter(|_| !skinned.bones.is_empty())
            .map(|m| ResolvedMotion::from_gf1(m, &skinned.bones));
        let cheer_clip = cheer_raw
            .filter(|_| !skinned.bones.is_empty())
            .map(|m| ResolvedMotion::from_gf1(m, &skinned.bones));

        let mut clip_count = 0usize;
        if let Some(p) = pb_pack {
            clip_count += p.motions.len();
        }
        if let Some(p) = pk_pack {
            clip_count += p.motions.len();
        }

        let working_model = Scene3DModel {
            submeshes,
            min_y: 0.0,
            height: 1.0,
            max_radius: 1.0,
        };
        let blend_trs = rest_trs.clone();
        let cheer_trs = rest_trs.clone();
        let world_mats = vec![identity_3x4(); num_bones];
        let skin_mats = vec![identity_3x4(); num_bones];
        let last_snapshot = Arc::new(working_model.clone());

        let mut anim = Self {
            bones: bone_metas,
            prepared_meshes,
            working_model,
            base_min_y: 0.0,
            base_height: 1.0,
            base_max_radius: 1.0,
            idle_clip,
            cheer_clip,
            clip_count,
            idle_frame: 0.0,
            cheer_frame: 0.0,
            cheer_active: false,
            force_pose: false,
            cheer_blend: 0.0,
            walk_blend: 0.0,
            frame_div: 0,
            rest_trs,
            blend_trs,
            cheer_trs,
            world_mats,
            skin_mats,
            last_snapshot,
        };

        // Evaluate initial frame (idle frame 0 or rest pose) and capture grounded bounding box once
        anim.skin_current_pose(0.0);
        let (min_y, max_y, max_r) = compute_bounds(&anim.working_model.submeshes);
        anim.base_min_y = min_y;
        anim.base_height = (max_y - min_y).max(0.01);
        anim.base_max_radius = max_r.max(0.01);
        anim.working_model.min_y = anim.base_min_y;
        anim.working_model.height = anim.base_height;
        anim.working_model.max_radius = anim.base_max_radius;
        anim.last_snapshot = Arc::new(anim.working_model.clone());

        Some(anim)
    }

    pub fn has_skeletal_clips(&self) -> bool {
        self.idle_clip.is_some()
    }

    pub fn rest_snapshot(&self) -> Arc<Scene3DModel> {
        Arc::clone(&self.last_snapshot)
    }

    pub fn trigger_cheer(&mut self) {
        if self.cheer_clip.is_some() && !self.cheer_active {
            self.cheer_active = true;
            self.cheer_frame = 0.0;
            self.force_pose = true;
        }
    }

    /// Advances skeletal playback and updates the skinned `Scene3DModel` snapshot at 30 Hz.
    pub fn step(&mut self, is_walking: bool, walk_phase: f32) -> Arc<Scene3DModel> {
        let target_walk = if is_walking { 1.0 } else { 0.0 };
        self.walk_blend += (target_walk - self.walk_blend) * 0.20;

        self.frame_div = self.frame_div.wrapping_add(1);
        let forced = self.force_pose;
        self.force_pose = false;
        if !self.frame_div.is_multiple_of(2) && !forced {
            return Arc::clone(&self.last_snapshot);
        }

        let dt_frames = 1.0f32;
        if let Some(idle) = &self.idle_clip {
            let speed = 1.0 + self.walk_blend * 0.35;
            self.idle_frame = (self.idle_frame + dt_frames * speed) % idle.frames_count;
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

        self.skin_current_pose(walk_phase);
        self.last_snapshot = Arc::new(self.working_model.clone());
        Arc::clone(&self.last_snapshot)
    }

    fn skin_current_pose(&mut self, walk_phase: f32) {
        if self.bones.is_empty() {
            return;
        }

        // 1. Evaluate base pose (idle clip or rest TRS)
        self.blend_trs.copy_from_slice(&self.rest_trs);
        if let Some(idle) = &self.idle_clip {
            idle.apply_at(self.idle_frame, &mut self.blend_trs);
        }

        // 2. Smoothly cross-fade cheer/interact clip if active
        if self.cheer_blend > 0.005 {
            if let Some(cheer) = &self.cheer_clip {
                self.cheer_trs.copy_from_slice(&self.rest_trs);
                cheer.apply_at(self.cheer_frame, &mut self.cheer_trs);
                blend_trs_array(&mut self.blend_trs, &self.cheer_trs, self.cheer_blend);
            }
        }

        // 3. Layer anatomical walk motion onto limbs/waist/head/tail/ears when walking
        let wb = self.walk_blend * (1.0 - self.cheer_blend * 0.8);
        if wb > 0.01 {
            let s = walk_phase.sin();
            let c = walk_phase.cos();
            let s2 = (walk_phase * 2.0).sin();
            for (bi, meta) in self.bones.iter().enumerate() {
                let trs = &mut self.blend_trs[bi];
                match meta.walk_role {
                    WalkBoneRole::Waist => {
                        trs[1] += s2.abs() * 0.35 * wb;
                        trs[3] += 0.06 * wb;
                        trs[5] += s * 0.04 * wb;
                    }
                    WalkBoneRole::Chest => {
                        trs[3] += 0.05 * wb;
                        trs[4] += s * 0.04 * wb;
                    }
                    WalkBoneRole::Head => {
                        trs[3] -= s2 * 0.04 * wb;
                        trs[4] -= s * 0.03 * wb;
                    }
                    WalkBoneRole::Tail => {
                        trs[3] += c * 0.10 * wb;
                        trs[4] += s * 0.16 * wb;
                    }
                    WalkBoneRole::LegLeft => {
                        trs[3] += s * 0.38 * wb;
                    }
                    WalkBoneRole::LegRight => {
                        trs[3] -= s * 0.38 * wb;
                    }
                    WalkBoneRole::ArmLeft => {
                        trs[3] -= s * 0.24 * wb;
                        trs[5] += c * 0.06 * wb;
                    }
                    WalkBoneRole::ArmRight => {
                        trs[3] += s * 0.24 * wb;
                        trs[5] -= c * 0.06 * wb;
                    }
                    WalkBoneRole::EarLeft => {
                        trs[3] += s2 * 0.08 * wb;
                        trs[5] += c * 0.06 * wb;
                    }
                    WalkBoneRole::EarRight => {
                        trs[3] += s2 * 0.08 * wb;
                        trs[5] -= c * 0.06 * wb;
                    }
                    WalkBoneRole::None => {}
                }
            }
        }

        // 4. Forward kinematics + skinning matrices (handling IsWorldSpace flags cleanly)
        let active_motion = if self.cheer_blend > 0.5 {
            self.cheer_clip.as_ref()
        } else {
            self.idle_clip.as_ref()
        };
        for (bi, meta) in self.bones.iter().enumerate() {
            let t = &self.blend_trs[bi];
            let local = trs_to_3x4([t[6], t[7], t[8]], [t[3], t[4], t[5]], [t[0], t[1], t[2]]);
            let is_world = active_motion
                .and_then(|m| m.world_space_flags.get(bi).copied())
                .unwrap_or(false);
            let wm = if !is_world && meta.parent >= 0 && (meta.parent as usize) < bi {
                mul_3x4(&self.world_mats[meta.parent as usize], &local)
            } else {
                local
            };
            self.world_mats[bi] = wm;
            self.skin_mats[bi] = mul_3x4(&wm, &meta.inv_bind);
        }

        // 5. Linear blend skinning across all submeshes (zero allocations)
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

fn compute_bounds(submeshes: &[Scene3DSubMesh]) -> (f32, f32, f32) {
    let mut raw_min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut max_r = 0.0f32;
    let mut ref_ys: Vec<f32> = Vec::new();
    for sm in submeshes {
        for &vi in &sm.indices {
            if let Some(p) = sm.positions.get(vi as usize) {
                if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() {
                    raw_min_y = raw_min_y.min(p[1]);
                    max_y = max_y.max(p[1]);
                    max_r = max_r.max((p[0] * p[0] + p[2] * p[2]).sqrt());
                    ref_ys.push(p[1]);
                }
            }
        }
    }
    if !raw_min_y.is_finite() || !max_y.is_finite() || ref_ys.is_empty() {
        return (0.0, 1.0, 1.0);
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
    (min_y, max_y, max_r.max(0.01))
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
    fn skins_smooth_and_rigid_vertices_with_inv_bind_and_walk_layer() {
        // Two bones: Origin (0, rest=I) and Child (1, ty=2.0, inv_bind ty=-2.0)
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
                name: "L_Leg".to_owned(),
                flags: 0,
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
        // Build clip rotating L_Leg not at all, translating L_Leg to y=4.0 (so delta +2.0 over inv_bind -2.0)
        let skinned = ExtractedBchSkinnedModel {
            bones,
            meshes: vec![ExtractedSkinnedMesh {
                material_tex_name: String::new(),
                bind_positions: vec![[0.0, 2.0, 0.0], [1.0, 2.0, 0.0], [0.0, 3.0, 0.0]],
                bind_normals: vec![[0.0, 1.0, 0.0]; 3],
                uvs: vec![[0.0, 0.0]; 3],
                // Vertex 2 is 1 unit above L_Leg pivot [0,2,0], plus rigid submesh (skinning == 2)
                bone_indices: vec![[0, 1, 0, 0], [0, 1, 0, 0], [1, 0, 0, 0]],
                bone_weights: vec![
                    [0.5, 0.5, 0.0, 0.0],
                    [0.5, 0.5, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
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
            }],
        };

        let mut animator =
            PokemonAnimator::build(&skinned, &[None], &[false], None, None).expect("animator");
        assert!(!animator.has_skeletal_clips());
        // Rest frame 0: smooth v2 stays at [0, 3, 0]; rigid submesh transforms local [0,2,0] by world[L_Leg] (+2y -> y=4.0)
        let rest = animator.rest_snapshot();
        assert!((rest.submeshes[0].positions[2][1] - 3.0).abs() < 1e-4);
        assert!((rest.submeshes[0].positions[3][1] - 4.0).abs() < 1e-4);

        // Walking engages anatomical L_Leg rotation -> v2 (above L_Leg pivot) swings off bind position!
        for _ in 0..4 {
            animator.step(true, 1.0);
        }
        let walked = animator.step(true, 1.2);
        let p_after = walked.submeshes[0].positions[2];
        let moved = (p_after[0].powi(2)
            + (p_after[1] - 3.0).powi(2)
            + p_after[2].powi(2))
        .sqrt();
        assert!(
            moved > 1e-3,
            "anatomical walk layer must articulate L_Leg vertex v2, moved={moved}"
        );
    }
}
