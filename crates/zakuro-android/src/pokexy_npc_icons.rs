//! Auto-generated 16-bit DS pixel-art NPC & Trainer minimap head icons from `a/0/2/1` + `a/0/2/2`,
//! paired with the custom Grayscale green-beanie player head icon.

use crate::garc::GarcIndex;
use crate::pokexy_bch::{
    decompress_lz11, extract_bch_all_textures, extract_bch_skinned_parts, find_bch_ranges,
    mul_3x4, parse_gf_container_slots, trs_to_3x4, BchBone,
};
use crate::pokexy_model_render::render_scene3d_head_argb;
use crate::pokexy_trainer_render::{render_cached_trainer_head_argb, render_trainer_head_from_garc};
use crate::pokexy_fashion::FashionFields;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use zakuro_fs::Title;
use zakuro_gpu::scene3d::{Scene3DModel, Scene3DSubMesh, Scene3DTexture};

pub const ICON_SIZE: u32 = 20;
const H3D_BONE_FLAG_SEGMENT_SCALE_COMPENSATE: u32 = 1u32 << 22;

/// Front-facing 20x20 16-bit head extracted verbatim from the Pokémon Grayscale custom player sheet
/// (`WALK_CELLS[3]` Down-Stand, rows 1..=16, cleanly closed chin outline).
pub const GRAYSCALE_PLAYER_HEAD_ARGB: [u32; 400] = [
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0xFF080808, 0xFF103818, 0xFF387848,
    0xFF103818, 0xFF080808, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0xFF080808, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848,
    0xFF387848, 0xFF387848, 0xFF387848, 0xFF080808, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848,
    0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0xFF103818, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848,
    0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF103818, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xFF080808, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF103818, 0xFF103818, 0xFF103818, 0xFF103818,
    0xFF103818, 0xFF103818, 0xFF103818, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF080808, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xFF103818, 0xFF103818, 0xFF103818, 0xFF387848, 0xFF387848, 0xFF103818, 0xFF387848, 0xFF387848,
    0xFF387848, 0xFF103818, 0xFF387848, 0xFF387848, 0xFF103818, 0xFF103818, 0xFF103818, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xFF103818, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF103818, 0xFF387848, 0xFF387848,
    0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF387848, 0xFF103818, 0xFF103818, 0xFF080808, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xFF103818, 0xFF387848, 0xFF387848, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF080808,
    0xFF080808, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF387848, 0xFF387848, 0xFF103818, 0xFF080808, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xFF103818, 0xFF080808, 0xFF080808, 0xFF502818, 0xFF502818, 0xFF502818, 0xFF502818, 0xFF502818,
    0xFF502818, 0xFF502818, 0xFF502818, 0xFF502818, 0xFF080808, 0xFF080808, 0xFF103818, 0xFF080808, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xFF080808, 0xFF502818, 0xFF080808, 0xFF502818, 0xFF502818, 0xFF502818, 0xFF080808, 0xFF502818,
    0xFF080808, 0xFFE0A878, 0xFFA86840, 0xFF080808, 0xFF080808, 0xFF502818, 0xFF080808, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xFF080808, 0xFF080808, 0xFF502818, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF502818,
    0xFFE0A878, 0xFF502818, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF502818, 0xFF080808, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xFFA86840, 0xFF502818, 0xFF502818, 0xFF502818, 0xFFF0F0F8, 0xFF080808, 0xFFE0A878, 0xFFE0A878,
    0xFFE0A878, 0xFFE0A878, 0xFF080808, 0xFFF0F0F8, 0xFF502818, 0xFF502818, 0xFFA86840, 0xFF080808, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xFF080808, 0xFF502818, 0xFF502818, 0xFFE0A878, 0xFFF0F0F8, 0xFF188890, 0xFFE0A878, 0xFFE0A878,
    0xFFE0A878, 0xFFE0A878, 0xFF188890, 0xFFF0F0F8, 0xFFE0A878, 0xFF502818, 0xFF502818, 0xFF080808, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0xFF080808, 0xFF804828, 0xFFE0A878, 0xFFA86840, 0xFFE0A878, 0xFFE0A878, 0xFFA86840,
    0xFFE0A878, 0xFFE0A878, 0xFFE0A878, 0xFFA86840, 0xFFE0A878, 0xFF804828, 0xFF080808, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0xFF080808, 0xFF080808, 0xFFE0A878, 0xFFE0A878, 0xFFE0A878, 0xFFE0A878, 0xFFE0A878,
    0xFFE0A878, 0xFFE0A878, 0xFFE0A878, 0xFFE0A878, 0xFFE0A878, 0xFF080808, 0xFF080808, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0xFF080808, 0xFF080808, 0xFF502818, 0xFFA86840, 0xFFE0A878, 0xFFE0A878, 0xFFA86840,
    0xFFE0A878, 0xFFE0A878, 0xFFA86840, 0xFF080808, 0xFF080808, 0xFF080808, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF080808,
    0xFF080808, 0xFF080808, 0xFF080808, 0xFF080808, 0xFF080808, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacedRole {
    Npc,
    Trainer,
    Both,
}

impl PlacedRole {
    pub fn tag(self) -> &'static str {
        match self {
            PlacedRole::Npc => "NPC",
            PlacedRole::Trainer => "TR",
            PlacedRole::Both => "TR+N",
        }
    }
}

#[derive(Debug, Clone)]
pub struct GeneratedNpcHeadIcon {
    pub model_id: u16,
    pub garc_idx: usize,
    pub label: String,
    pub role: PlacedRole,
    pub count: usize,
    pub pixels: Vec<u32>, // 20x20 ARGB
}

fn is_tr_id_tag(lower: &str) -> bool {
    let b = lower.as_bytes();
    b.len() >= 6 && &b[0..2] == b"tr" && b[2..6].iter().all(|c| c.is_ascii_digit())
}

fn is_pm_id_tag(lower: &str) -> bool {
    let b = lower.as_bytes();
    b.len() >= 6 && &b[0..2] == b"pm" && b[5] == b'_'
}

fn is_ob_id_tag(lower: &str) -> bool {
    let b = lower.as_bytes();
    b.len() >= 5 && &b[0..2] == b"ob" && b[2..5].iter().all(|c| c.is_ascii_digit())
}

fn contains_ascii_prefix_tag(bytes: &[u8]) -> Option<String> {
    let mut best: Option<String> = None;
    let mut saw_dummy_model = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if i - start >= 4 && i - start <= 28 {
                if let Ok(s) = std::str::from_utf8(&bytes[start..i]) {
                    let lower = s.to_ascii_lowercase();
                    if is_tr_id_tag(&lower) || lower.starts_with("f1_") || lower.starts_with("f2_") {
                        return Some(lower);
                    }
                    if is_pm_id_tag(&lower) || is_ob_id_tag(&lower) {
                        if best.is_none() {
                            best = Some(lower);
                        }
                    } else if lower == "dummy_head" || lower == "dummy_body" || lower == "npc_bodymat" {
                        saw_dummy_model = true;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    best.or_else(|| saw_dummy_model.then(|| "dummy_model".to_owned()))
}

fn classify_human_entry(
    raw_bch_slots: &[&[u8]],
    tex_names: &[String],
    bone_names: &[String],
    mesh_tex_names: &[String],
) -> (bool, String) {
    let mut has_human = false;
    let mut has_nonhuman = false;
    let mut is_dummy_model = false;
    let mut label = String::new();

    for name in mesh_tex_names.iter().chain(tex_names.iter()) {
        let l = name.to_ascii_lowercase();
        if l == "npc_bodymat" || l.starts_with("dummy_") {
            is_dummy_model = true;
        }
        if is_tr_id_tag(&l) || l.starts_with("f1_") || l.starts_with("f2_") {
            has_human = true;
            if label.is_empty() {
                label = l.split('_').take(2).collect::<Vec<_>>().join("_");
            }
        } else if is_pm_id_tag(&l) || is_ob_id_tag(&l) {
            has_nonhuman = true;
            if label.is_empty() {
                label = l;
            }
        }
    }

    for &bch in raw_bch_slots {
        if let Some(tag) = contains_ascii_prefix_tag(bch) {
            if tag == "dummy_model" {
                is_dummy_model = true;
            } else if is_tr_id_tag(&tag) || tag.starts_with("f1_") || tag.starts_with("f2_") {
                has_human = true;
                if label.is_empty() {
                    label = tag.split('_').take(2).collect::<Vec<_>>().join("_");
                }
            } else if is_pm_id_tag(&tag) || is_ob_id_tag(&tag) {
                has_nonhuman = true;
                if label.is_empty() {
                    label = tag;
                }
            }
        }
    }

    if is_dummy_model && !has_human {
        return (false, "dummy".to_owned());
    }

    // Bone-based human fallback only if textures had no non-human prefix and Waist+Head+Neck skeleton exists
    if !has_human && !has_nonhuman {
        let has_head = bone_names.iter().any(|b| b.eq_ignore_ascii_case("Head"));
        let has_neck = bone_names.iter().any(|b| b.eq_ignore_ascii_case("Neck"));
        let has_waist = bone_names
            .iter()
            .any(|b| b.eq_ignore_ascii_case("Waist") || b.eq_ignore_ascii_case("Hips"));
        if has_head && has_neck && has_waist {
            has_human = true;
        }
    }

    if label.is_empty() {
        label = "human".to_owned();
    }
    (has_human && !has_nonhuman, label)
}

fn build_rest_pose_mats(bones: &[BchBone]) -> (Vec<[f32; 12]>, Vec<[f32; 12]>) {
    let mut world: Vec<[f32; 12]> = Vec::with_capacity(bones.len());
    let mut skin_mats: Vec<[f32; 12]> = Vec::with_capacity(bones.len());
    for b in bones {
        let local = trs_to_3x4(b.scale, b.rotation, b.translation);
        let wm = if b.parent >= 0 && (b.parent as usize) < world.len() {
            let p_idx = b.parent as usize;
            let ps = bones[p_idx].scale;
            if (b.flags & H3D_BONE_FLAG_SEGMENT_SCALE_COMPENSATE) != 0
                && (ps[0] - 1.0).abs().max((ps[1] - 1.0).abs()).max((ps[2] - 1.0).abs()) > 1e-4
            {
                let inv = [
                    if ps[0].abs() > 1e-5 { 1.0 / ps[0] } else { 1.0 },
                    if ps[1].abs() > 1e-5 { 1.0 / ps[1] } else { 1.0 },
                    if ps[2].abs() > 1e-5 { 1.0 / ps[2] } else { 1.0 },
                ];
                let comp = trs_to_3x4(inv, [0.0; 3], [0.0; 3]);
                mul_3x4(&world[p_idx], &mul_3x4(&comp, &local))
            } else {
                mul_3x4(&world[p_idx], &local)
            }
        } else {
            local
        };
        skin_mats.push(mul_3x4(&wm, &b.inv_bind));
        world.push(wm);
    }
    (world, skin_mats)
}

fn is_head_material_name(lower: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "head", "face", "hair", "hat", "cap", "eye", "mouth", "glass", "megane", "boushi",
        "acc", "ear", "mask", "beard", "helm", "hood", "crown", "bow",
    ];
    KEYWORDS.iter().any(|kw| lower.contains(kw))
}

fn find_texture<'a>(
    textures: &'a HashMap<String, Scene3DTexture>,
    name: &str,
) -> Option<&'a Scene3DTexture> {
    if name.is_empty() {
        return None;
    }
    if let Some(t) = textures.get(name) {
        return Some(t);
    }
    textures
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}

fn is_secondary_expression_face(lower: &str, has_primary_face: bool) -> bool {
    if !has_primary_face {
        return false;
    }
    lower.contains("face2")
        || lower.contains("face3")
        || lower.contains("face4")
        || lower.contains("eye2")
        || lower.contains("blink")
        || lower.contains("close")
}

fn render_bch_slots_head_hi(bch_slots: &[&[u8]], size_hi: u32) -> Option<(u32, u32, Vec<u32>)> {
    let mut textures: HashMap<String, Scene3DTexture> = HashMap::new();
    for &bch in bch_slots {
        for (k, v) in extract_bch_all_textures(bch) {
            textures.entry(k).or_insert(v);
        }
    }

    let primary_bch = bch_slots
        .iter()
        .copied()
        .max_by_key(|b| b.len())?;
    let skinned = extract_bch_skinned_parts(primary_bch)?;
    let (world, skin_mats) = build_rest_pose_mats(&skinned.bones);

    let mut head_bone_pos: Option<[f32; 3]> = None;
    let mut neck_bone_y: Option<f32> = None;
    let mut loc_head_y: Option<f32> = None;
    let mut loc_eye_xz: Option<[f32; 2]> = None;
    for (bi, b) in skinned.bones.iter().enumerate() {
        let wx = world[bi][3];
        let wy = world[bi][7];
        let wz = world[bi][11];
        if !wy.is_finite() {
            continue;
        }
        let bl = b.name.to_ascii_lowercase();
        if bl == "head" || bl.ends_with("_head") {
            head_bone_pos = Some([wx, wy, wz]);
        } else if bl == "neck" || bl.ends_with("_neck") {
            neck_bone_y = Some(neck_bone_y.map_or(wy, |prev| prev.max(wy)));
        } else if bl == "loc_head" {
            loc_head_y = Some(loc_head_y.map_or(wy, |prev| prev.max(wy)));
        } else if bl == "loc_eye" {
            loc_eye_xz = Some([wx, wz]);
        }
    }

    let has_primary_face = skinned.parts.iter().any(|p| {
        let l = p.mesh.material_tex_name.to_ascii_lowercase();
        l.contains("face") && !is_secondary_expression_face(&l, true)
    });

    struct BuiltMesh {
        is_head: bool,
        is_face: bool,
        positions: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        uvs: Vec<[f32; 2]>,
        indices: Vec<u32>,
        tex: Option<Scene3DTexture>,
        mask_tex: Option<Scene3DTexture>,
        alpha_mask_uvs: Vec<[f32; 2]>,
        wrap_s: u8,
        wrap_t: u8,
        alpha_mask_wrap_s: u8,
        alpha_mask_wrap_t: u8,
        alpha_blend: bool,
    }

    let mut built = Vec::new();
    let mut model_min_y = f32::INFINITY;
    let mut model_max_y = f32::NEG_INFINITY;

    for part in &skinned.parts {
        let mesh = &part.mesh;
        let lower_tex = mesh.material_tex_name.to_ascii_lowercase();
        if lower_tex.contains("dummy")
            || lower_tex.contains("shadow")
            || lower_tex.contains("projection")
            || lower_tex.contains("paint")
            || is_secondary_expression_face(&lower_tex, has_primary_face)
        {
            continue;
        }
        let is_body = lower_tex.contains("_body") || lower_tex.ends_with("body");
        let is_face = lower_tex.contains("face");
        let is_head = is_head_material_name(&lower_tex) && !is_body;

        let tex = find_texture(&textures, &mesh.material_tex_name).cloned();
        let mask_tex = find_texture(&textures, &mesh.alpha_mask_tex_name).cloned();
        let alpha_blend = mesh.alpha_blend
            || tex
                .as_ref()
                .is_some_and(|t| t.texels.iter().any(|p| p[3] > 2 && p[3] < 248));

        for sm in &mesh.submeshes {
            let mut positions = Vec::with_capacity(mesh.bind_positions.len());
            let mut normals = Vec::with_capacity(mesh.bind_normals.len());
            for (vi, &p0) in mesh.bind_positions.iter().enumerate() {
                let n0 = mesh.bind_normals.get(vi).copied().unwrap_or([0.0, 1.0, 0.0]);
                if sm.bone_palette.is_empty() || skin_mats.is_empty() {
                    positions.push(p0);
                    normals.push(n0);
                    continue;
                }
                let idxs = mesh.bone_indices[vi];
                let wts = mesh.bone_weights[vi];
                if sm.skinning == 2 {
                    let pal_slot = (idxs[0] as usize).min(sm.bone_palette.len() - 1);
                    let b_idx = (sm.bone_palette[pal_slot] as usize).min(world.len() - 1);
                    let m = &world[b_idx];
                    let p = [
                        m[0] * p0[0] + m[1] * p0[1] + m[2] * p0[2] + m[3],
                        m[4] * p0[0] + m[5] * p0[1] + m[6] * p0[2] + m[7],
                        m[8] * p0[0] + m[9] * p0[1] + m[10] * p0[2] + m[11],
                    ];
                    let nx = m[0] * n0[0] + m[1] * n0[1] + m[2] * n0[2];
                    let ny = m[4] * n0[0] + m[5] * n0[1] + m[6] * n0[2];
                    let nz = m[8] * n0[0] + m[9] * n0[1] + m[10] * n0[2];
                    let len = (nx * nx + ny * ny + nz * nz).sqrt();
                    positions.push(p);
                    normals.push(if len > 1e-5 { [nx / len, ny / len, nz / len] } else { n0 });
                } else {
                    let mut px = 0.0f32;
                    let mut py = 0.0f32;
                    let mut pz = 0.0f32;
                    let mut nx = 0.0f32;
                    let mut ny = 0.0f32;
                    let mut nz = 0.0f32;
                    let mut wsum = 0.0f32;
                    for c in 0..4 {
                        let w = wts[c];
                        if c > 0 && w <= 0.0 {
                            continue;
                        }
                        let pal_slot = (idxs[c] as usize).min(sm.bone_palette.len() - 1);
                        let b_idx = (sm.bone_palette[pal_slot] as usize).min(skin_mats.len() - 1);
                        let m = &skin_mats[b_idx];
                        px += w * (m[0] * p0[0] + m[1] * p0[1] + m[2] * p0[2] + m[3]);
                        py += w * (m[4] * p0[0] + m[5] * p0[1] + m[6] * p0[2] + m[7]);
                        pz += w * (m[8] * p0[0] + m[9] * p0[1] + m[10] * p0[2] + m[11]);
                        nx += w * (m[0] * n0[0] + m[1] * n0[1] + m[2] * n0[2]);
                        ny += w * (m[4] * n0[0] + m[5] * n0[1] + m[6] * n0[2]);
                        nz += w * (m[8] * n0[0] + m[9] * n0[1] + m[10] * n0[2]);
                        wsum += w;
                    }
                    if wsum <= 1e-5 {
                        positions.push(p0);
                        normals.push(n0);
                    } else {
                        positions.push([px, py, pz]);
                        let len = (nx * nx + ny * ny + nz * nz).sqrt();
                        normals.push(if len > 1e-5 { [nx / len, ny / len, nz / len] } else { n0 });
                    }
                }
            }

            for &vi in &sm.indices {
                if let Some(&p) = positions.get(vi as usize) {
                    if p[1].is_finite() {
                        model_min_y = model_min_y.min(p[1]);
                        model_max_y = model_max_y.max(p[1]);
                    }
                }
            }

            built.push(BuiltMesh {
                is_head,
                is_face,
                positions,
                normals,
                uvs: mesh.uvs.clone(),
                indices: sm.indices.clone(),
                tex: tex.clone(),
                mask_tex: mask_tex.clone(),
                alpha_mask_uvs: mesh.alpha_mask_uvs.clone(),
                wrap_s: mesh.wrap_s,
                wrap_t: mesh.wrap_t,
                alpha_mask_wrap_s: mesh.alpha_mask_wrap_s,
                alpha_mask_wrap_t: mesh.alpha_mask_wrap_t,
                alpha_blend,
            });
        }
    }

    if built.is_empty() || !model_min_y.is_finite() || !model_max_y.is_finite() {
        return None;
    }

    let model_h = (model_max_y - model_min_y).max(1.0);
    let head_base_y = if let Some(ny) = neck_bone_y.filter(|&y| y >= model_min_y + model_h * 0.42 && y <= model_min_y + model_h * 0.88) {
        ny
    } else if let Some(hp) = head_bone_pos.filter(|p| p[1] >= model_min_y + model_h * 0.45) {
        hp[1] - model_h * 0.04
    } else {
        model_min_y + model_h * 0.60
    };
    let head_top_y = loc_head_y
        .filter(|&y| y > head_base_y + 2.0)
        .unwrap_or_else(|| head_base_y + model_h * 0.34);
    let head_span_y = (head_top_y - head_base_y).max(6.0);
    let head_cx = head_bone_pos.map_or(0.0, |p| p[0]);
    let head_cz = head_bone_pos.map_or(0.0, |p| p[2]);

    let has_explicit_head = built
        .iter()
        .any(|bm| bm.is_head || bm.is_face);

    // Anatomical head crop bounds: cuts cloaks/twin-tails/wings/trays/shoulders cleanly.
    let clip_min_y = head_base_y - head_span_y * 0.06;
    let clip_max_y = head_top_y + head_span_y * 0.28;
    let body_max_horiz = head_span_y * 0.65;

    let mut submeshes = Vec::new();
    let mut final_min_y = f32::INFINITY;
    let mut final_max_y = f32::NEG_INFINITY;

    for bm in built {
        if has_explicit_head && !bm.is_head && !bm.is_face {
            continue;
        }
        let kept_indices: Vec<u32> = if bm.is_face {
            bm.indices
                .chunks_exact(3)
                .filter(|tri| {
                    let ya = bm.positions[tri[0] as usize][1];
                    let yb = bm.positions[tri[1] as usize][1];
                    let yc = bm.positions[tri[2] as usize][1];
                    let cy = (ya + yb + yc) / 3.0;
                    cy >= clip_min_y - head_span_y * 0.10 && cy <= clip_max_y
                })
                .flat_map(|t| t.iter().copied())
                .collect()
        } else if bm.is_head {
            bm.indices
                .chunks_exact(3)
                .filter(|tri| {
                    let ya = bm.positions[tri[0] as usize][1];
                    let yb = bm.positions[tri[1] as usize][1];
                    let yc = bm.positions[tri[2] as usize][1];
                    let cy = (ya + yb + yc) / 3.0;
                    cy >= clip_min_y && cy <= clip_max_y
                })
                .flat_map(|t| t.iter().copied())
                .collect()
        } else {
            let body_cut_y = head_base_y + head_span_y * 0.04;
            bm.indices
                .chunks_exact(3)
                .filter(|tri| {
                    let pa = bm.positions[tri[0] as usize];
                    let pb = bm.positions[tri[1] as usize];
                    let pc = bm.positions[tri[2] as usize];
                    let cy = (pa[1] + pb[1] + pc[1]) / 3.0;
                    let cx = (pa[0] + pb[0] + pc[0]) / 3.0;
                    let cz = (pa[2] + pb[2] + pc[2]) / 3.0;
                    cy >= body_cut_y
                        && cy <= clip_max_y
                        && pa[1].min(pb[1]).min(pc[1]) >= clip_min_y
                        && (cx - head_cx).abs() <= body_max_horiz
                        && (cz - head_cz).abs() <= body_max_horiz
                })
                .flat_map(|t| t.iter().copied())
                .collect()
        };

        if kept_indices.len() < 3 {
            continue;
        }
        for &vi in &kept_indices {
            if let Some(&p) = bm.positions.get(vi as usize) {
                if p[1].is_finite() {
                    final_min_y = final_min_y.min(p[1]);
                    final_max_y = final_max_y.max(p[1]);
                }
            }
        }
        submeshes.push(Scene3DSubMesh {
            positions: bm.positions,
            normals: bm.normals,
            uvs: bm.uvs,
            colors: Vec::new(),
            indices: kept_indices,
            texture: bm.tex,
            alpha_blend: bm.alpha_blend,
            wrap_s: bm.wrap_s,
            wrap_t: bm.wrap_t,
            alpha_mask_texture: bm.mask_tex,
            alpha_mask_uvs: bm.alpha_mask_uvs,
            alpha_mask_wrap_s: bm.alpha_mask_wrap_s,
            alpha_mask_wrap_t: bm.alpha_mask_wrap_t,
        });
    }

    if submeshes.is_empty() || !final_min_y.is_finite() || !final_max_y.is_finite() {
        return None;
    }

    let auto_yaw_deg = if let Some([ex, ez]) = loc_eye_xz {
        let dx = ex - head_cx;
        let dz = ez - head_cz;
        if dx * dx + dz * dz > 1e-4 {
            (-dx).atan2(dz).to_degrees()
        } else {
            0.0
        }
    } else {
        0.0
    };

    let model = Scene3DModel {
        submeshes,
        min_y: final_min_y,
        height: (final_max_y - final_min_y).max(1.0),
        max_radius: 1.0,
    };
    Some(render_scene3d_head_argb(
        &model,
        size_hi,
        auto_yaw_deg,
        final_min_y,
        final_max_y,
    ))
}

#[inline]
fn snap_rgb555(c: [u8; 3]) -> [u8; 3] {
    [
        (c[0] & 0xF8) | (c[0] >> 5),
        (c[1] & 0xF8) | (c[1] >> 5),
        (c[2] & 0xF8) | (c[2] >> 5),
    ]
}

fn boost_pixel_saturation(r: u8, g: u8, b: u8, sat_mul: f32) -> [u8; 3] {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let lum = 0.299 * rf + 0.587 * gf + 0.114 * bf;
    // Gentle contrast curve + saturation boost for DS sprite vibrancy
    let contrast = |v: f32| -> f32 {
        let s = (v - lum) * sat_mul + lum;
        let c = (s - 0.5) * 1.06 + 0.5;
        (c * 255.0).clamp(0.0, 255.0)
    };
    [contrast(rf) as u8, contrast(gf) as u8, contrast(bf) as u8]
}

fn quantize_ds_palette_12(pixels: &mut [u32]) {
    let mut unique: HashMap<[u8; 3], u32> = HashMap::new();
    for &p in pixels.iter() {
        if (p >> 24) < 128 {
            continue;
        }
        let c = snap_rgb555([((p >> 16) & 0xFF) as u8, ((p >> 8) & 0xFF) as u8, (p & 0xFF) as u8]);
        *unique.entry(c).or_insert(0) += 1;
    }
    if unique.is_empty() {
        return;
    }
    if unique.len() <= 12 {
        for p in pixels.iter_mut() {
            if (*p >> 24) >= 128 {
                let c = snap_rgb555([
                    ((*p >> 16) & 0xFF) as u8,
                    ((*p >> 8) & 0xFF) as u8,
                    (*p & 0xFF) as u8,
                ]);
                *p = 0xFF00_0000 | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32);
            }
        }
        return;
    }

    // Median-cut splitting into up to 12 weighted color buckets
    let mut buckets: Vec<Vec<([u8; 3], u32)>> = vec![unique.into_iter().collect()];
    while buckets.len() < 12 {
        let mut best_bi = None;
        let mut best_score = 0u64;
        let mut best_chan = 0usize;
        for (bi, bkt) in buckets.iter().enumerate() {
            if bkt.len() < 2 {
                continue;
            }
            let mut min_c = [255u8; 3];
            let mut max_c = [0u8; 3];
            let mut weight = 0u64;
            for &(c, w) in bkt {
                weight += w as u64;
                for k in 0..3 {
                    min_c[k] = min_c[k].min(c[k]);
                    max_c[k] = max_c[k].max(c[k]);
                }
            }
            let spans = [
                (max_c[0] - min_c[0]) as u64,
                (max_c[1] - min_c[1]) as u64,
                (max_c[2] - min_c[2]) as u64,
            ];
            let (chan, max_span) = if spans[0] >= spans[1] && spans[0] >= spans[2] {
                (0, spans[0])
            } else if spans[1] >= spans[2] {
                (1, spans[1])
            } else {
                (2, spans[2])
            };
            let score = max_span * max_span * (weight.min(64) + 4);
            if max_span > 0 && score > best_score {
                best_score = score;
                best_bi = Some(bi);
                best_chan = chan;
            }
        }
        let Some(bi) = best_bi else {
            break;
        };
        let mut bkt = buckets.swap_remove(bi);
        bkt.sort_by_key(|&(c, _)| (c[best_chan], c[0], c[1], c[2]));
        let mid = bkt.len() / 2;
        let right = bkt.split_off(mid);
        buckets.push(bkt);
        buckets.push(right);
    }

    let palette: Vec<[u8; 3]> = buckets
        .into_iter()
        .map(|bkt| {
            let mut sr = 0u64;
            let mut sg = 0u64;
            let mut sb = 0u64;
            let mut sw = 0u64;
            for (c, w) in bkt {
                let wu = w as u64;
                sr += c[0] as u64 * wu;
                sg += c[1] as u64 * wu;
                sb += c[2] as u64 * wu;
                sw += wu;
            }
            let sw = sw.max(1);
            snap_rgb555([
                (sr / sw) as u8,
                (sg / sw) as u8,
                (sb / sw) as u8,
            ])
        })
        .collect();

    for p in pixels.iter_mut() {
        if (*p >> 24) < 128 {
            continue;
        }
        let r = ((*p >> 16) & 0xFF) as i32;
        let g = ((*p >> 8) & 0xFF) as i32;
        let b = (*p & 0xFF) as i32;
        let mut best_c = palette[0];
        let mut best_d = i32::MAX;
        for &pc in &palette {
            let dr = r - pc[0] as i32;
            let dg = g - pc[1] as i32;
            let db = b - pc[2] as i32;
            let d = dr * dr * 3 + dg * dg * 4 + db * db * 2;
            if d < best_d {
                best_d = d;
                best_c = pc;
            }
        }
        *p = 0xFF00_0000
            | ((best_c[0] as u32) << 16)
            | ((best_c[1] as u32) << 8)
            | (best_c[2] as u32);
    }
}

/// Converts a high-resolution transparent head render (`hi_w x hi_h` ARGB) into a crisp
/// 20x20 16-bit DS pixel-art head icon with preserved eyes, RGB555 12-color palette, and 1px outline.
pub fn stylize_head_16bit_20x20(hi_w: u32, hi_h: u32, hi_argb: &[u32]) -> Vec<u32> {
    let mut out = vec![0u32; (ICON_SIZE * ICON_SIZE) as usize];
    if hi_w == 0 || hi_h == 0 || hi_argb.len() < (hi_w * hi_h) as usize {
        return out;
    }

    let mut min_x = hi_w as i32;
    let mut max_x = -1i32;
    let mut min_y = hi_h as i32;
    let mut max_y = -1i32;
    for y in 0..hi_h as i32 {
        for x in 0..hi_w as i32 {
            let a = (hi_argb[(y as u32 * hi_w + x as u32) as usize] >> 24) & 0xFF;
            if a >= 128 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if max_x < min_x || max_y < min_y {
        return out;
    }

    let src_w = (max_x - min_x + 1) as f32;
    let src_h = (max_y - min_y + 1) as f32;
    // Target inner sprite size matches Grayscale head (~16x16 inside 20x20 so 1px outline always fits).
    let max_inner = 16.0f32;
    let scale = (max_inner / src_w).min(max_inner / src_h);
    let dst_w = (src_w * scale).round().clamp(6.0, 17.0) as i32;
    let dst_h = (src_h * scale).round().clamp(6.0, 17.0) as i32;
    let off_x = (ICON_SIZE as i32 - dst_w) / 2;
    let off_y = (ICON_SIZE as i32 - dst_h) / 2;

    for ty in 0..dst_h {
        let sy0 = min_y + ((ty as f32 / dst_h as f32) * src_h).floor() as i32;
        let sy1 = (min_y + (((ty + 1) as f32 / dst_h as f32) * src_h).ceil() as i32 - 1)
            .max(sy0)
            .min(max_y);
        let rel_y = (ty as f32 + 0.5) / dst_h as f32;

        for tx in 0..dst_w {
            let sx0 = min_x + ((tx as f32 / dst_w as f32) * src_w).floor() as i32;
            let sx1 = (min_x + (((tx + 1) as f32 / dst_w as f32) * src_w).ceil() as i32 - 1)
                .max(sx0)
                .min(max_x);
            let rel_x = (tx as f32 + 0.5) / dst_w as f32;

            let mut total_cnt = 0usize;
            let mut opaque_samples: Vec<([u8; 3], f32)> = Vec::new();
            for sy in sy0..=sy1 {
                for sx in sx0..=sx1 {
                    total_cnt += 1;
                    let p = hi_argb[(sy as u32 * hi_w + sx as u32) as usize];
                    if ((p >> 24) & 0xFF) >= 128 {
                        let r = ((p >> 16) & 0xFF) as u8;
                        let g = ((p >> 8) & 0xFF) as u8;
                        let b = (p & 0xFF) as u8;
                        let lum = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0;
                        opaque_samples.push((boost_pixel_saturation(r, g, b, 1.18), lum));
                    }
                }
            }
            if total_cnt == 0 || opaque_samples.len() * 100 < total_cnt * 42 {
                continue;
            }

            let in_face_band = (0.36..=0.76).contains(&rel_y) && (0.20..=0.80).contains(&rel_x);
            let dark_cnt = opaque_samples.iter().filter(|&&(_, l)| l < 0.42).count();
            let chosen = if in_face_band && dark_cnt * 100 >= opaque_samples.len() * 20 {
                // Preserve crisp eye/brow dark detail instead of blurring into skin
                let mut sr = 0u32;
                let mut sg = 0u32;
                let mut sb = 0u32;
                let mut dc = 0u32;
                for &(c, l) in &opaque_samples {
                    if l < 0.44 {
                        sr += c[0] as u32;
                        sg += c[1] as u32;
                        sb += c[2] as u32;
                        dc += 1;
                    }
                }
                let dc = dc.max(1);
                [(sr / dc) as u8, (sg / dc) as u8, (sb / dc) as u8]
            } else {
                // Mean color snapped to nearest actual sample to keep clean comic edges
                let n = opaque_samples.len() as f32;
                let mr = opaque_samples.iter().map(|s| s.0[0] as f32).sum::<f32>() / n;
                let mg = opaque_samples.iter().map(|s| s.0[1] as f32).sum::<f32>() / n;
                let mb = opaque_samples.iter().map(|s| s.0[2] as f32).sum::<f32>() / n;
                let mut best = opaque_samples[0].0;
                let mut best_d = f32::INFINITY;
                for &(c, _) in &opaque_samples {
                    let dr = c[0] as f32 - mr;
                    let dg = c[1] as f32 - mg;
                    let db = c[2] as f32 - mb;
                    let d = dr * dr + dg * dg + db * db;
                    if d < best_d {
                        best_d = d;
                        best = c;
                    }
                }
                best
            };

            let gx = off_x + tx;
            let gy = off_y + ty;
            if (0..ICON_SIZE as i32).contains(&gx) && (0..ICON_SIZE as i32).contains(&gy) {
                out[(gy as u32 * ICON_SIZE + gx as u32) as usize] = 0xFF00_0000
                    | ((chosen[0] as u32) << 16)
                    | ((chosen[1] as u32) << 8)
                    | (chosen[2] as u32);
            }
        }
    }

    quantize_ds_palette_12(&mut out);

    // Add crisp 1px dark Gen-5 sprite outline (#14141C) on 4-connected neighbors
    let fill_snap = out.clone();
    for y in 0..ICON_SIZE as i32 {
        for x in 0..ICON_SIZE as i32 {
            let idx = (y as u32 * ICON_SIZE + x as u32) as usize;
            if fill_snap[idx] != 0 {
                continue;
            }
            let has_opaque = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(dx, dy)| {
                let nx = x + dx;
                let ny = y + dy;
                (0..ICON_SIZE as i32).contains(&nx)
                    && (0..ICON_SIZE as i32).contains(&ny)
                    && fill_snap[(ny as u32 * ICON_SIZE + nx as u32) as usize] != 0
            });
            if has_opaque {
                out[idx] = 0xFF14_141C;
            }
        }
    }

    out
}

struct NpcIconState {
    a021_bytes: Vec<u8>,
    a021_index: GarcIndex,
    model_to_garc: HashMap<u16, usize>,
    cache: HashMap<u16, Option<Vec<u32>>>,
}

static NPC_ICONS: Mutex<Option<NpcIconState>> = Mutex::new(None);

fn parse_model_to_garc_map(a022: &[u8], idx022: &GarcIndex) -> HashMap<u16, usize> {
    let mut model_to_garc = HashMap::new();
    for ei in 0..idx022.entries().len() {
        if let Some(raw) = idx022.entry_slice(a022, ei) {
            if raw.len() >= 22 {
                let mid = u16::from_le_bytes([raw[0], raw[1]]);
                let gidx = u16::from_le_bytes([raw[20], raw[21]]) as usize;
                model_to_garc.insert(mid, gidx);
            }
        }
    }
    model_to_garc
}

/// Mounts `a/0/2/1` and `a/0/2/2` for lazy runtime 16-bit NPC/Trainer head icon generation.
pub fn attach_title(title: &Title) {
    let mounted = (|| -> Option<NpcIconState> {
        let a021_bytes = title.read_romfs_file("a/0/2/1")?;
        let a021_index = GarcIndex::parse(&a021_bytes).ok()?;
        let a022 = title.romfs_file_slice("a/0/2/2")?;
        let idx022 = GarcIndex::parse(a022).ok()?;
        let model_to_garc = parse_model_to_garc_map(a022, &idx022);
        Some(NpcIconState {
            a021_bytes,
            a021_index,
            model_to_garc,
            cache: HashMap::new(),
        })
    })();
    let mut guard = NPC_ICONS.lock().unwrap_or_else(|e| e.into_inner());
    *guard = mounted;
}

/// Releases cached NPC/Trainer head icons when stopping or switching games.
pub fn clear() {
    let mut guard = NPC_ICONS.lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

fn render_garc_entry_head_icon(
    a021: &[u8],
    idx021: &GarcIndex,
    garc_idx: usize,
    a089_pair: Option<(&[u8], &GarcIndex)>,
) -> Option<(String, Vec<u32>)> {
    let raw = idx021.entry_slice(a021, garc_idx)?;
    let decomp;
    let payload = if raw.first() == Some(&0x11) {
        decomp = decompress_lz11(raw, 6 * 1024 * 1024);
        decomp.as_deref()?
    } else {
        raw
    };
    let bch_ranges = find_bch_ranges(payload);
    if bch_ranges.is_empty() {
        return None;
    }
    let bch_slots: Vec<&[u8]> = bch_ranges.iter().map(|&(s, e)| &payload[s..e]).collect();
    let mut tex_names = Vec::new();
    for &b in &bch_slots {
        for k in extract_bch_all_textures(b).into_keys() {
            tex_names.push(k);
        }
    }
    let primary_bch = bch_slots.iter().copied().max_by_key(|b| b.len())?;
    let skinned_opt = extract_bch_skinned_parts(primary_bch);
    let bone_names: Vec<String> = skinned_opt
        .as_ref()
        .map(|m| m.bones.iter().map(|b| b.name.clone()).collect())
        .unwrap_or_default();
    let mesh_tex_names: Vec<String> = skinned_opt
        .as_ref()
        .map(|m| {
            m.parts
                .iter()
                .map(|p| p.mesh.material_tex_name.clone())
                .collect()
        })
        .unwrap_or_default();

    let (is_human, mut label) =
        classify_human_entry(&bch_slots, &tex_names, &bone_names, &mesh_tex_names);
    if !is_human {
        return None;
    }

    let render_dressup = |fields: &FashionFields| -> Option<(u32, u32, Vec<u32>)> {
        if let Some((a089, i089)) = a089_pair {
            render_trainer_head_from_garc(a089, i089, fields, 80, 0.0)
        } else {
            render_cached_trainer_head_argb(fields, 80, 0.0)
        }
    };

    // Rival / player dress-up stub fallback (`tr0001` female Serena / `tr0002` male Calem / `f2_`)
    let hi = if label.starts_with("tr0001") || label.starts_with("f1_") {
        label = "serena".to_owned();
        let fields = FashionFields {
            gender: 1,
            skin: 1,
            hair_color: 2,
            hair_style: 2,
            hair_front: 1,
            hat: 2,
            ..FashionFields::default()
        };
        render_dressup(&fields).or_else(|| render_bch_slots_head_hi(&bch_slots, 80))
    } else if label.starts_with("tr0002") || label.starts_with("f2_") {
        let is_stub = bch_slots.iter().all(|b| b.len() < 16384) || label.starts_with("f2_");
        if is_stub {
            let (fields, lbl) = if label.starts_with("f2_") {
                (
                    FashionFields {
                        gender: 1,
                        skin: 1,
                        hair_color: 1,
                        hair_style: 1,
                        hair_front: 1,
                        hat: 1,
                        ..FashionFields::default()
                    },
                    "f2_hero".to_owned(),
                )
            } else {
                (
                    FashionFields {
                        gender: 0,
                        skin: 1,
                        hair_color: 1,
                        hair_style: 1,
                        hair_front: 1,
                        hat: 2,
                        ..FashionFields::default()
                    },
                    "calem".to_owned(),
                )
            };
            label = lbl;
            render_dressup(&fields).or_else(|| render_bch_slots_head_hi(&bch_slots, 80))
        } else {
            render_bch_slots_head_hi(&bch_slots, 80)
        }
    } else {
        render_bch_slots_head_hi(&bch_slots, 80)
    };

    let (hw, hh, hpx) = hi?;
    let icon = stylize_head_16bit_20x20(hw, hh, &hpx);
    let opaque = icon.iter().filter(|&&p| (p >> 24) >= 128).count();
    if opaque < 25 {
        return None;
    }
    Some((label, icon))
}

/// Returns a `20x20` `ARGB_8888` 16-bit head icon (`model_id < 0` => Grayscale player head;
/// `0 <= model_id < 0x1000` => cached human NPC/Trainer head from `a/0/2/1`).
pub fn get_npc_head_icon_argb(model_id: i32) -> Option<(u32, u32, Vec<u32>)> {
    if model_id < 0 {
        return Some((ICON_SIZE, ICON_SIZE, GRAYSCALE_PLAYER_HEAD_ARGB.to_vec()));
    }
    if model_id >= 0x1000 {
        return None;
    }
    let mid = model_id as u16;
    let mut guard = NPC_ICONS.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.as_mut()?;
    if let Some(cached) = state.cache.get(&mid) {
        return cached.clone().map(|px| (ICON_SIZE, ICON_SIZE, px));
    }
    let pixels = state.model_to_garc.get(&mid).and_then(|&garc_idx| {
        render_garc_entry_head_icon(&state.a021_bytes, &state.a021_index, garc_idx, None)
            .map(|(_, px)| px)
    });
    state.cache.insert(mid, pixels.clone());
    pixels.map(|px| (ICON_SIZE, ICON_SIZE, px))
}

/// Discovers all placed human NPC/Trainer models across Kalos (`a/0/1/2`, `a/0/2/2`, `a/0/2/1`)
/// and generates a crisp `20x20` 16-bit head icon for each unique human `model_id`.
pub fn generate_placed_npc_head_icons(title: &Title) -> Vec<GeneratedNpcHeadIcon> {
    let Some(a021) = title.romfs_file_slice("a/0/2/1") else {
        return Vec::new();
    };
    let Some(a022) = title.romfs_file_slice("a/0/2/2") else {
        return Vec::new();
    };
    let Some(a012) = title.romfs_file_slice("a/0/1/2") else {
        return Vec::new();
    };
    let Ok(idx021) = GarcIndex::parse(a021) else {
        return Vec::new();
    };
    let Ok(idx022) = GarcIndex::parse(a022) else {
        return Vec::new();
    };
    let Ok(idx012) = GarcIndex::parse(a012) else {
        return Vec::new();
    };

    let model_to_garc = parse_model_to_garc_map(a022, &idx022);

    // Scan placed entities across every zone in a/0/1/2
    struct PlacementStats {
        count: usize,
        seen_trainer: bool,
        seen_npc: bool,
    }
    let mut placed: BTreeMap<u16, PlacementStats> = BTreeMap::new();
    for zi in 0..idx012.entries().len() {
        let Some(zone_raw) = idx012.entry_slice(a012, zi) else {
            continue;
        };
        let decomp;
        let zone_buf = if zone_raw.first() == Some(&0x11) {
            decomp = decompress_lz11(zone_raw, 4 * 1024 * 1024);
            decomp.as_deref().unwrap_or(zone_raw)
        } else {
            zone_raw
        };
        let Some(slots) = parse_gf_container_slots(zone_buf) else {
            continue;
        };
        let Some(Some((es, ee))) = slots.get(1) else {
            continue;
        };
        let ent = &zone_buf[*es..*ee];
        if ent.len() < 12 {
            continue;
        }
        let furn_cnt = ent[4] as usize;
        let npc_cnt = ent[5] as usize;
        let mut cur = 12 + furn_cnt * 0x14;
        for _ in 0..npc_cnt {
            let Some(rec) = ent.get(cur..cur + 0x30) else {
                break;
            };
            cur += 0x30;
            let model_id = u16::from_le_bytes([rec[2], rec[3]]);
            let script = u16::from_le_bytes([rec[0x0A], rec[0x0B]]);
            let sight = u16::from_le_bytes([rec[0x0E], rec[0x0F]]);
            if model_id >= 0x1000
                || (7000..=7999).contains(&script)
                || matches!(model_id, 0x001D)
            {
                continue;
            }
            let st = placed.entry(model_id).or_insert(PlacementStats {
                count: 0,
                seen_trainer: false,
                seen_npc: false,
            });
            st.count += 1;
            if sight > 0 && sight <= 20 {
                st.seen_trainer = true;
            } else {
                st.seen_npc = true;
            }
        }
    }

    // Optional a/0/8/9 dressup fallback for rival stubs (tr0001/tr0002)
    let a089_pair: Option<(&[u8], GarcIndex)> = title
        .romfs_file_slice("a/0/8/9")
        .and_then(|s| GarcIndex::parse(s).ok().map(|i| (s, i)));

    let mut out = Vec::new();
    let mut garc_cache: HashMap<usize, Option<(String, Vec<u32>)>> = HashMap::new();

    for (model_id, st) in placed {
        let Some(&garc_idx) = model_to_garc.get(&model_id) else {
            continue;
        };
        let role = match (st.seen_trainer, st.seen_npc) {
            (true, true) => PlacedRole::Both,
            (true, false) => PlacedRole::Trainer,
            (false, _) => PlacedRole::Npc,
        };

        if !garc_cache.contains_key(&garc_idx) {
            let entry_res = render_garc_entry_head_icon(
                a021,
                &idx021,
                garc_idx,
                a089_pair.as_ref().map(|(s, i)| (*s, i)),
            );
            garc_cache.insert(garc_idx, entry_res);
        }

        if let Some(Some((label, pixels))) = garc_cache.get(&garc_idx) {
            out.push(GeneratedNpcHeadIcon {
                model_id,
                garc_idx,
                label: label.clone(),
                role,
                count: st.count,
                pixels: pixels.clone(),
            });
        }
    }

    // Deduplicate only if needed? Keep per model_id sorted by garc_idx then model_id?
    // Keep sorted by model_id so sheet matches ROM placement IDs cleanly.
    let _unique_garc: HashSet<usize> = out.iter().map(|e| e.garc_idx).collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokexy_trainer_render::save_argb_png;

    fn blend_pixel(dst: &mut u32, src: u32) {
        let sa = (src >> 24) & 0xFF;
        if sa == 0 {
            return;
        }
        if sa == 255 {
            *dst = src;
            return;
        }
        let inv = 255 - sa;
        let dr = (*dst >> 16) & 0xFF;
        let dg = (*dst >> 8) & 0xFF;
        let db = *dst & 0xFF;
        let sr = (src >> 16) & 0xFF;
        let sg = (src >> 8) & 0xFF;
        let sb = src & 0xFF;
        let r = (sr * sa + dr * inv) / 255;
        let g = (sg * sa + dg * inv) / 255;
        let b = (sb * sa + db * inv) / 255;
        *dst = 0xFF00_0000 | (r << 16) | (g << 8) | b;
    }

    fn fill_rect(buf: &mut [u32], bw: u32, bh: u32, x0: i32, y0: i32, x1: i32, y1: i32, col: u32) {
        let sx0 = x0.max(0);
        let sy0 = y0.max(0);
        let sx1 = x1.min(bw as i32);
        let sy1 = y1.min(bh as i32);
        for y in sy0..sy1 {
            for x in sx0..sx1 {
                blend_pixel(&mut buf[(y as u32 * bw + x as u32) as usize], col);
            }
        }
    }

    fn draw_circle_fill(buf: &mut [u32], bw: u32, bh: u32, cx: f32, cy: f32, r: f32, col: u32) {
        let x0 = (cx - r - 1.0).floor() as i32;
        let x1 = (cx + r + 1.0).ceil() as i32;
        let y0 = (cy - r - 1.0).floor() as i32;
        let y1 = (cy + r + 1.0).ceil() as i32;
        let r2 = r * r;
        for y in y0.max(0)..=y1.min(bh as i32 - 1) {
            let dy = (y as f32 + 0.5) - cy;
            for x in x0.max(0)..=x1.min(bw as i32 - 1) {
                let dx = (x as f32 + 0.5) - cx;
                if dx * dx + dy * dy <= r2 {
                    blend_pixel(&mut buf[(y as u32 * bw + x as u32) as usize], col);
                }
            }
        }
    }

    fn draw_circle_ring(
        buf: &mut [u32],
        bw: u32,
        bh: u32,
        cx: f32,
        cy: f32,
        r_out: f32,
        r_in: f32,
        col: u32,
    ) {
        let x0 = (cx - r_out - 1.0).floor() as i32;
        let x1 = (cx + r_out + 1.0).ceil() as i32;
        let y0 = (cy - r_out - 1.0).floor() as i32;
        let y1 = (cy + r_out + 1.0).ceil() as i32;
        let ro2 = r_out * r_out;
        let ri2 = r_in * r_in;
        for y in y0.max(0)..=y1.min(bh as i32 - 1) {
            let dy = (y as f32 + 0.5) - cy;
            for x in x0.max(0)..=x1.min(bw as i32 - 1) {
                let dx = (x as f32 + 0.5) - cx;
                let d2 = dx * dx + dy * dy;
                if d2 <= ro2 && d2 >= ri2 {
                    blend_pixel(&mut buf[(y as u32 * bw + x as u32) as usize], col);
                }
            }
        }
    }

    fn blit_sprite_scaled(
        buf: &mut [u32],
        bw: u32,
        bh: u32,
        sprite: &[u32],
        sw: u32,
        sh: u32,
        dx: i32,
        dy: i32,
        scale: u32,
    ) {
        for sy in 0..sh {
            for sx in 0..sw {
                let p = sprite[(sy * sw + sx) as usize];
                if (p >> 24) < 128 {
                    continue;
                }
                for oy in 0..scale {
                    let py = dy + (sy * scale + oy) as i32;
                    if !(0..bh as i32).contains(&py) {
                        continue;
                    }
                    for ox in 0..scale {
                        let px = dx + (sx * scale + ox) as i32;
                        if (0..bw as i32).contains(&px) {
                            buf[(py as u32 * bw + px as u32) as usize] = p;
                        }
                    }
                }
            }
        }
    }

    fn blit_sprite_fit(
        buf: &mut [u32],
        bw: u32,
        bh: u32,
        sprite: &[u32],
        sw: u32,
        sh: u32,
        cx: i32,
        cy: i32,
        target_size: i32,
    ) {
        let x0 = cx - target_size / 2;
        let y0 = cy - target_size / 2;
        for py in 0..target_size {
            let sy = ((py * sh as i32) / target_size).clamp(0, sh as i32 - 1) as u32;
            let dy = y0 + py;
            if !(0..bh as i32).contains(&dy) {
                continue;
            }
            for px in 0..target_size {
                let sx = ((px * sw as i32) / target_size).clamp(0, sw as i32 - 1) as u32;
                let dx = x0 + px;
                if !(0..bw as i32).contains(&dx) {
                    continue;
                }
                let p = sprite[(sy * sw + sx) as usize];
                if (p >> 24) >= 128 {
                    buf[(dy as u32 * bw + dx as u32) as usize] = p;
                }
            }
        }
    }

    fn glyph_5x7(ch: char) -> [u8; 7] {
        match ch.to_ascii_uppercase() {
            '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
            '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
            '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
            '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
            '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
            '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
            '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
            '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
            '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
            '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
            'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
            'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
            'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
            'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
            'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
            'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
            'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
            'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
            'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
            'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
            'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
            'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
            'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
            'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
            'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
            'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
            'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
            'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
            'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
            'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
            'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
            'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
            'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
            'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
            'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
            'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
            '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
            '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
            '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
            ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
            '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
            '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
            ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
            '[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
            ']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
            '#' => [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000],
            '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
            _ => [0; 7],
        }
    }

    fn draw_text(buf: &mut [u32], bw: u32, bh: u32, text: &str, x: i32, y: i32, scale: i32, col: u32) {
        let mut cx = x;
        for ch in text.chars() {
            if ch != ' ' {
                let g = glyph_5x7(ch);
                for (ry, &bits) in g.iter().enumerate() {
                    for rx in 0..5 {
                        if (bits & (1 << (4 - rx))) != 0 {
                            fill_rect(
                                buf,
                                bw,
                                bh,
                                cx + rx * scale,
                                y + (ry as i32) * scale,
                                cx + (rx + 1) * scale,
                                y + ((ry as i32) + 1) * scale,
                                col,
                            );
                        }
                    }
                }
            }
            cx += 6 * scale;
        }
    }

    fn draw_map_token(
        buf: &mut [u32],
        bw: u32,
        bh: u32,
        cx: i32,
        cy: i32,
        sprite_sz: i32,
        pixels: &[u32],
        kind: u8, // 0=player, 1=trainer, 2=npc
    ) {
        let cxf = cx as f32;
        let cyf = cy as f32;
        let r = sprite_sz as f32 * 0.56;
        match kind {
            0 => {
                // Soft sky-blue halo around Player green-beanie head (no arrow)
                draw_circle_fill(buf, bw, bh, cxf, cyf, r + 5.0, 0x3838_BDF8);
                draw_circle_ring(buf, bw, bh, cxf, cyf, r + 2.5, r, 0xD0F8_FAFC);
            }
            1 => {
                // Trainer sight cone pointing down + red badge ring
                for row in 0..40 {
                    let half = 6 + (row * 16) / 40;
                    fill_rect(
                        buf,
                        bw,
                        bh,
                        cx - half,
                        cy + row,
                        cx + half,
                        cy + row + 1,
                        0x44EF_4444,
                    );
                }
                draw_circle_fill(buf, bw, bh, cxf, cyf, r + 1.5, 0xCC0B_1324);
                draw_circle_ring(buf, bw, bh, cxf, cyf, r + 2.5, r - 0.5, 0xFFEF_4444);
            }
            _ => {
                // Friendly NPC subtle dark neutral ring
                draw_circle_fill(buf, bw, bh, cxf, cyf, r + 1.0, 0xB80F_172A);
                draw_circle_ring(buf, bw, bh, cxf, cyf, r + 1.8, r - 0.2, 0xFF47_5569);
            }
        }
        blit_sprite_fit(
            buf,
            bw,
            bh,
            pixels,
            ICON_SIZE,
            ICON_SIZE,
            cx,
            cy,
            sprite_sz,
        );
    }

    fn render_sheet(
        icons: &[GeneratedNpcHeadIcon],
        with_banner: bool,
        title_line: &str,
        cols: usize,
        out_path: &std::path::Path,
    ) {
        let card_w = 132i32;
        let card_h = 118i32;
        let pad = 14i32;
        let header_h = 40i32;
        let banner_h = if with_banner { 260i32 } else { 0i32 };
        let rows = ((icons.len() + cols - 1) / cols).max(1) as i32;
        let w = (pad * 2 + cols as i32 * card_w) as u32;
        let h = (header_h + banner_h + rows * card_h + pad) as u32;
        let mut buf = vec![0xFF0B_1324u32; (w * h) as usize];

        fill_rect(&mut buf, w, h, 0, 0, w as i32, header_h, 0xFF11_1C33);
        draw_text(&mut buf, w, h, title_line, pad, 13, 2, 0xFFF8_FAFC);

        if with_banner {
            let by = header_h + 10;
            // Left box: Player green-beanie preview at 1x, 4x, 6x
            fill_rect(&mut buf, w, h, pad, by, 390, by + 236, 0xFF13_203B);
            draw_text(&mut buf, w, h, "PLAYER (GRAYSCALE HEAD)", pad + 14, by + 12, 2, 0xFF7D_D3FC);
            draw_text(&mut buf, w, h, "1X   4X       6X", pad + 18, by + 38, 2, 0xFF94_A3B8);
            blit_sprite_scaled(&mut buf, w, h, &GRAYSCALE_PLAYER_HEAD_ARGB, ICON_SIZE, ICON_SIZE, pad + 18, by + 72, 1);
            blit_sprite_scaled(&mut buf, w, h, &GRAYSCALE_PLAYER_HEAD_ARGB, ICON_SIZE, ICON_SIZE, pad + 72, by + 64, 4);
            blit_sprite_scaled(&mut buf, w, h, &GRAYSCALE_PLAYER_HEAD_ARGB, ICON_SIZE, ICON_SIZE, pad + 184, by + 56, 6);
            draw_text(&mut buf, w, h, "NO DIRECTIONAL ARROW", pad + 14, by + 206, 2, 0xFF38_BDF8);

            // Right box: Simulated Kalos tiles showing Minimap + Companion scales
            let mx = 408i32;
            let mw = w as i32 - pad;
            fill_rect(&mut buf, w, h, mx, by, mw, by + 236, 0xFF1B_4332);
            // Cobblestone road band across middle + checkerboard grass tiles
            for ty in 0..8 {
                for tx in 0..24 {
                    let gx = mx + tx * 28;
                    let gy = by + ty * 29;
                    if gx + 28 > mw {
                        continue;
                    }
                    let is_path = ty == 3 || ty == 4 || tx == 10 || tx == 11;
                    let col = if is_path {
                        if (tx + ty) % 2 == 0 { 0xFF78_6858 } else { 0xFF6B_5C4D }
                    } else if (tx + ty) % 2 == 0 {
                        0xFF2D_6A4F
                    } else {
                        0xFF27_5D45
                    };
                    fill_rect(&mut buf, w, h, gx, gy, (gx + 27).min(mw), (gy + 28).min(by + 236), col);
                }
            }
            fill_rect(&mut buf, w, h, mx, by, mw, by + 28, 0xCC0B_1324);
            draw_text(&mut buf, w, h, "MAP PREVIEW: MINIMAP (LEFT)  /  COMPANION (RIGHT)", mx + 12, by + 7, 2, 0xFFF8_FAFC);

            let trainers: Vec<&GeneratedNpcHeadIcon> = icons
                .iter()
                .filter(|i| matches!(i.role, PlacedRole::Trainer | PlacedRole::Both))
                .take(4)
                .collect();
            let npcs: Vec<&GeneratedNpcHeadIcon> = icons
                .iter()
                .filter(|i| i.role == PlacedRole::Npc)
                .take(4)
                .collect();

            // Minimap scale (~24px)
            draw_text(&mut buf, w, h, "MINI", mx + 20, by + 36, 2, 0xFFE2_E8F0);
            draw_map_token(&mut buf, w, h, mx + 90, by + 135, 24, &GRAYSCALE_PLAYER_HEAD_ARGB, 0);
            if let Some(t0) = trainers.first() {
                draw_map_token(&mut buf, w, h, mx + 170, by + 95, 24, &t0.pixels, 1);
            }
            if let Some(t1) = trainers.get(1) {
                draw_map_token(&mut buf, w, h, mx + 250, by + 165, 24, &t1.pixels, 1);
            }
            if let Some(n0) = npcs.first() {
                draw_map_token(&mut buf, w, h, mx + 165, by + 175, 24, &n0.pixels, 2);
            }
            if let Some(n1) = npcs.get(1) {
                draw_map_token(&mut buf, w, h, mx + 255, by + 90, 24, &n1.pixels, 2);
            }

            // Companion scale (~40px)
            let mid_x = (mx + mw) / 2 + 20;
            draw_text(&mut buf, w, h, "COMPANION", mid_x, by + 36, 2, 0xFFE2_E8F0);
            draw_map_token(&mut buf, w, h, mid_x + 70, by + 135, 40, &GRAYSCALE_PLAYER_HEAD_ARGB, 0);
            if let Some(t2) = trainers.get(2).or_else(|| trainers.first()) {
                draw_map_token(&mut buf, w, h, mid_x + 175, by + 95, 40, &t2.pixels, 1);
            }
            if let Some(t3) = trainers.get(3).or_else(|| trainers.get(1)) {
                draw_map_token(&mut buf, w, h, mid_x + 280, by + 145, 40, &t3.pixels, 1);
            }
            if let Some(n2) = npcs.get(2).or_else(|| npcs.first()) {
                draw_map_token(&mut buf, w, h, mid_x + 185, by + 185, 40, &n2.pixels, 2);
            }
            if let Some(n3) = npcs.get(3).or_else(|| npcs.get(1)) {
                draw_map_token(&mut buf, w, h, mid_x + 340, by + 95, 40, &n3.pixels, 2);
            }
        }

        let grid_y = header_h + banner_h + 6;
        for (i, icon) in icons.iter().enumerate() {
            let col_i = (i % cols) as i32;
            let row_i = (i / cols) as i32;
            let cx = pad + col_i * card_w;
            let cy = grid_y + row_i * card_h;
            let ring_col = match icon.role {
                PlacedRole::Trainer => 0xFFEF_4444,
                PlacedRole::Both => 0xFFF5_9E0B,
                PlacedRole::Npc => 0xFF47_5569,
            };
            fill_rect(&mut buf, w, h, cx + 4, cy + 4, cx + card_w - 4, cy + card_h - 4, 0xFF13_203B);
            fill_rect(&mut buf, w, h, cx + 4, cy + 4, cx + card_w - 4, cy + 7, ring_col);

            // Checkerboard backdrop behind 4x sprite (80x80) to show crisp alpha & 1px outline
            let sx = cx + (card_w - 80) / 2;
            let sy = cy + 12;
            for py in 0..8 {
                for px in 0..8 {
                    let bg = if (px + py) % 2 == 0 { 0xFF1E_293B } else { 0xFF27_3549 };
                    fill_rect(&mut buf, w, h, sx + px * 10, sy + py * 10, sx + (px + 1) * 10, sy + (py + 1) * 10, bg);
                }
            }
            blit_sprite_scaled(&mut buf, w, h, &icon.pixels, ICON_SIZE, ICON_SIZE, sx, sy, 4);

            let short_lbl: String = icon.label.chars().take(10).collect();
            let top_lbl = format!("M{:04X} {}", icon.model_id, icon.role.tag());
            draw_text(&mut buf, w, h, &top_lbl, cx + 8, cy + 96, 1, ring_col);
            draw_text(&mut buf, w, h, &short_lbl, cx + 8, cy + 105, 1, 0xFFCB_D5E1);
        }

        save_argb_png(out_path, w, h, &buf);
    }

    #[test]
    fn runtime_cache_serves_player_and_human_npc_heads_only() {
        let (pw, ph, ppx) = get_npc_head_icon_argb(-1).expect("player Grayscale head");
        assert_eq!((pw, ph, ppx.len()), (ICON_SIZE, ICON_SIZE, 400));
        assert!(get_npc_head_icon_argb(0x1017).is_none());

        let rom_path =
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        attach_title(&title);
        let (nw, nh, npx) = get_npc_head_icon_argb(0x0003).expect("npc model 0x0003 head");
        assert_eq!((nw, nh, npx.len()), (ICON_SIZE, ICON_SIZE, 400));
        // Cached hit returns identical pixels
        assert_eq!(get_npc_head_icon_argb(0x0003).unwrap().2, npx);
        clear();
    }

    #[test]
    fn generates_and_dumps_npc_head_previews_when_requested() {
        // Always unit-test the Grayscale player head constant & stylize_head_16bit_20x20 silhouette + outline
        assert_eq!(GRAYSCALE_PLAYER_HEAD_ARGB.len(), 400);
        let mut synthetic = vec![0u32; 80 * 80];
        for y in 16..64 {
            for x in 16..64 {
                let dx = x as i32 - 40;
                let dy = y as i32 - 40;
                if dx * dx + dy * dy <= 22 * 22 {
                    synthetic[y * 80 + x] = 0xFFE8_B488;
                }
            }
        }
        // Dark eye spots
        for y in 36..44 {
            for x in 28..34 {
                synthetic[y * 80 + x] = 0xFF10_1018;
                synthetic[y * 80 + (x + 18)] = 0xFF10_1018;
            }
        }
        let icon = stylize_head_16bit_20x20(80, 80, &synthetic);
        assert_eq!(icon.len(), 400);
        assert_eq!(icon[0], 0);
        assert!(icon.iter().any(|&p| p == 0xFF14_141C), "missing 1px outline");

        if std::env::var_os("POKEZ_DUMP_NPC_ICON_PREVIEWS").is_none() {
            return;
        }
        let rom_path =
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        let icons = generate_placed_npc_head_icons(&title);
        println!("Generated {} placed NPC/Trainer head icons", icons.len());
        assert!(!icons.is_empty(), "expected placed human NPC head icons");

        // Group unique garc_idx OR keep all model_ids (dedupe identical garc_idx on sheet or keep all)
        // Keeping all placed model_ids sorted by garc_idx so duplicates with different roles are clear,
        // or deduplicate by garc_idx merging roles for the visual catalog:
        let mut by_garc: BTreeMap<usize, GeneratedNpcHeadIcon> = BTreeMap::new();
        for ic in &icons {
            by_garc
                .entry(ic.garc_idx)
                .and_modify(|existing| {
                    existing.count += ic.count;
                    if existing.role != ic.role {
                        existing.role = PlacedRole::Both;
                    }
                })
                .or_insert_with(|| ic.clone());
        }
        let unique_icons: Vec<GeneratedNpcHeadIcon> = by_garc.into_values().collect();
        println!(
            "Unique 3D human visuals (a/0/2/1 entries): {} across {} model_ids",
            unique_icons.len(),
            icons.len()
        );
        for ic in &unique_icons {
            println!(
                "  garc={:3} model=0x{:04X} role={:4} count={:3} label={}",
                ic.garc_idx,
                ic.model_id,
                ic.role.tag(),
                ic.count,
                ic.label
            );
        }

        let out_dir = std::path::Path::new(
            "/home/SteveMcK01/.gemini/antigravity/brain/ed655f3b-1cd3-4aa0-93c6-2be6e468f57c",
        );
        let mid = (unique_icons.len() + 1) / 2;
        render_sheet(
            &unique_icons[..mid],
            true,
            &format!(
                "POKEMON Z - 16-BIT NPC HEAD ICONS PREVIEW (1/2 : {} OF {} UNIQUE HUMANS)",
                mid,
                unique_icons.len()
            ),
            8,
            &out_dir.join("npc_heads_preview_1.png"),
        );
        render_sheet(
            &unique_icons[mid..],
            false,
            &format!(
                "POKEMON Z - 16-BIT NPC HEAD ICONS PREVIEW (2/2 : {} OF {} UNIQUE HUMANS)",
                unique_icons.len() - mid,
                unique_icons.len()
            ),
            8,
            &out_dir.join("npc_heads_preview_2.png"),
        );
    }
}
