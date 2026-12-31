//! Zero-copy all-721 Pokémon 3D model & normal/shiny texture loader from RomFS `a/0/0/7`.
//!
//! Uses `Title::romfs_file_location("a/0/0/7")` so the ~500 MiB archive stays backed by the
//! `Arc<RomImage>` without heap copying, resolving any `(species 1..=721, form, shiny)` in `O(log N)`
//! via binary search on `pmXXXX_YY` BCH string tags and caching decoded `Scene3DModel`s in memory.

use crate::garc::GarcIndex;
use crate::pokexy_anim::{self, Gf1MotionPack, PokemonAnimator};
use crate::pokexy_bch;
use crate::pokexy_sm_anim::{self, SmWalkPackLibrary};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zakuro_fs::{RomImage, Title};
use zakuro_gpu::scene3d::{Scene3DModel, Scene3DSubMesh, Scene3DTexture};

const MAX_CACHED_MODELS: usize = 24;

enum GarcBacking {
    Image(Arc<RomImage>, usize, usize),
    #[cfg(test)]
    Owned(Vec<u8>),
}

impl GarcBacking {
    fn slice(&self) -> &[u8] {
        match self {
            GarcBacking::Image(img, start, len) => &img.data()[*start..*start + *len],
            #[cfg(test)]
            GarcBacking::Owned(v) => v.as_slice(),
        }
    }
}

pub struct PokemonModelLibrary {
    backing: GarcBacking,
    index: GarcIndex,
    found_entries: HashMap<(u16, u8), Option<usize>>,
    cache: HashMap<(u16, u8, bool, bool), Option<Arc<Scene3DModel>>>,
    anim_cache: HashMap<(u16, u8, bool, bool), Option<PokemonAnimator>>,
    sm_pack_path: Option<PathBuf>,
    sm_walk: Option<SmWalkPackLibrary>,
    sm_gen: u32,
}

impl PokemonModelLibrary {
    /// Opens `a/0/0/7` zero-copy from the active Pokémon X/Y title RomFS.
    pub fn open(title: &Title) -> Option<Self> {
        let (image, garc_start, garc_len) = title.romfs_file_location("a/0/0/7")?;
        let slice = image.data().get(garc_start..garc_start + garc_len)?;
        let index = GarcIndex::parse(slice).ok()?;
        log::info!(
            "3D Model Library: indexed a/0/0/7 zero-copy ({} entries, {} MiB)",
            index.entries().len(),
            garc_len / (1024 * 1024)
        );
        Some(Self {
            backing: GarcBacking::Image(image, garc_start, garc_len),
            index,
            found_entries: HashMap::new(),
            cache: HashMap::new(),
            anim_cache: HashMap::new(),
            sm_pack_path: None,
            sm_walk: None,
            sm_gen: 0,
        })
    }

    pub fn attach_sm_walk_pack(&mut self, files_dir: &Path) {
        let path = pokexy_sm_anim::default_cache_path(files_dir);
        self.sm_walk = SmWalkPackLibrary::open(&path);
        self.sm_pack_path = Some(path);
        self.sm_gen = pokexy_sm_anim::pack_generation();
        self.anim_cache.clear();
    }

    pub fn check_sm_walk_pack_reload(&mut self) -> bool {
        let cur_gen = pokexy_sm_anim::pack_generation();
        if cur_gen == self.sm_gen {
            return false;
        }
        self.sm_gen = cur_gen;
        self.sm_walk = self.sm_pack_path.as_deref().and_then(SmWalkPackLibrary::open);
        self.anim_cache.clear();
        true
    }

    pub fn entry_count(&self) -> usize {
        self.index.entries().len()
    }

    #[cfg(test)]
    pub(crate) fn from_test_bytes(garc_bytes: Vec<u8>) -> Option<Self> {
        let index = GarcIndex::parse(&garc_bytes).ok()?;
        Some(Self {
            backing: GarcBacking::Owned(garc_bytes),
            index,
            found_entries: HashMap::new(),
            cache: HashMap::new(),
            anim_cache: HashMap::new(),
            sm_pack_path: None,
            sm_walk: None,
            sm_gen: 0,
        })
    }

    fn garc_slice(&self) -> &[u8] {
        self.backing.slice()
    }

    fn entry_bytes(&self, idx: usize) -> Option<&[u8]> {
        self.index.entry_slice(self.garc_slice(), idx)
    }

    fn nearest_tagged_entry(&self, center: usize) -> Option<(usize, (u16, u8))> {
        let count = self.index.entries().len();
        for dist in 0..=45usize {
            for cand in [center.checked_sub(dist), center.checked_add(dist)]
                .into_iter()
                .flatten()
            {
                if cand < count {
                    if let Some(bytes) = self.entry_bytes(cand) {
                        if let Some(tag) = pokexy_bch::probe_entry_species_tag(bytes) {
                            return Some((cand, tag));
                        }
                    }
                }
            }
        }
        None
    }

    fn find_mesh_entry_around(&self, hit: usize, species: u16, form: u8) -> Option<usize> {
        let count = self.index.entries().len();
        if count == 0 {
            return None;
        }
        let start = hit.saturating_sub(12);
        let end = (hit + 12).min(count - 1);
        // Pass 1: exact (species, form) with mesh geometry
        // Pass 2: (species, 0) fallback with mesh geometry
        for want_exact in [true, false] {
            if want_exact && form == 0 {
                continue;
            }
            for cand in start..=end {
                if let Some(bytes) = self.entry_bytes(cand) {
                    let mut has_mesh = false;
                    let mut matched_tag = false;
                    pokexy_bch::visit_entry_bchs(bytes, |bch| {
                        if let Some((sp, f)) = pokexy_bch::extract_bch_species_tag(bch) {
                            if sp == species && (if want_exact { f == form } else { f == 0 || f == form }) {
                                matched_tag = true;
                            }
                        }
                        if !pokexy_bch::extract_bch_meshes(bch).is_empty() {
                            has_mesh = true;
                        }
                    });
                    if matched_tag && has_mesh {
                        return Some(cand);
                    }
                }
            }
        }
        // Fallback: walk backward in the species block in case mesh BCH doesn't repeat pmXXXX tag
        let back_start = hit.saturating_sub(9);
        for cand in (back_start..=hit.min(count - 1)).rev() {
            if let Some(bytes) = self.entry_bytes(cand) {
                let mut has_mesh = false;
                pokexy_bch::visit_entry_bchs(bytes, |bch| {
                    if !pokexy_bch::extract_bch_meshes(bch).is_empty() {
                        has_mesh = true;
                    }
                });
                if has_mesh {
                    return Some(cand);
                }
            }
        }
        None
    }

    fn binary_search_species_hit(&self, species: u16) -> Option<usize> {
        let count = self.index.entries().len();
        if count == 0 {
            return None;
        }
        let mut lo = 0usize;
        let mut hi = count - 1;
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            let Some((found_idx, (sp, _))) = self.nearest_tagged_entry(mid) else {
                if mid + 10 >= hi {
                    break;
                }
                lo = mid + 1;
                continue;
            };
            if sp == species {
                return Some(found_idx);
            } else if sp < species {
                lo = found_idx.max(mid) + 1;
            } else {
                if found_idx.min(mid) == 0 {
                    break;
                }
                hi = found_idx.min(mid) - 1;
            }
        }
        None
    }

    /// Reads Pokémon X/Y's `a/0/0/7` entry `0` species index table (`4B` per species `1..=722`:
    /// `(first_model: u16, model_count: u8, flags: u8)`), returning `(model_entry, norm_tex_entry, shiny_tex_entry)`
    /// via `4 + 8 * m`, `6 + 8 * m`, and `7 + 8 * m`.
    fn lookup_entry0_model_slot(
        &self,
        species: u16,
        form: u8,
        female: bool,
    ) -> Option<(usize, usize, usize)> {
        let count = self.index.entries().len();
        if count < 4 + 8 * 722 || !(1..=721).contains(&species) {
            return None;
        }
        let raw0 = self.entry_bytes(0)?;
        let dec0;
        let e0 = if raw0.first() == Some(&0x11) {
            dec0 = pokexy_bch::decompress_lz11(raw0, 512 * 1024)?;
            dec0.as_slice()
        } else {
            raw0
        };
        if e0.len() < 722 * 4 {
            return None;
        }
        let off = (species as usize - 1) * 4;
        let first_model = u16::from_le_bytes([e0[off], e0[off + 1]]) as usize;
        let model_count = e0[off + 2] as usize;
        let flags = e0[off + 3];
        if model_count == 0 {
            return None;
        }
        // In X/Y `a/0/0/7` entry 0:
        // - Species with `flags & 0x02 != 0` place the Female form at offset 1 and any alternate
        //   forms (including the 10 Mega+Female species) starting at offset 2 (`1 + form`).
        // - Meowstic (#678) encodes gender as form 0/1 directly.
        let slot_offset = if species == 678 {
            if form > 0 || female { 1 } else { 0 }
        } else if (flags & 0x02) != 0 {
            if form == 0 {
                if female { 1 } else { 0 }
            } else {
                1 + (form as usize)
            }
        } else {
            form as usize
        };
        let m = first_model + slot_offset.min(model_count - 1);
        let model_entry = 4 + 8 * m;
        let norm_tex_entry = model_entry + 2;
        let shiny_tex_entry = model_entry + 3;
        if shiny_tex_entry >= count {
            return None;
        }
        Some((model_entry, norm_tex_entry, shiny_tex_entry))
    }

    /// Returns whether `a/0/0/7` entry 0 defines a separate female 3D model for `species`.
    pub fn species_has_female_model(&self, species: u16) -> bool {
        if !(1..=721).contains(&species) {
            return false;
        }
        let Some(raw0) = self.entry_bytes(0) else {
            return false;
        };
        let dec0;
        let e0 = if raw0.first() == Some(&0x11) {
            let Some(v) = pokexy_bch::decompress_lz11(raw0, 512 * 1024) else {
                return false;
            };
            dec0 = v;
            dec0.as_slice()
        } else {
            raw0
        };
        if e0.len() < 722 * 4 {
            return false;
        }
        let off = (species as usize - 1) * 4;
        e0[off + 2] > 1 && (e0[off + 3] & 0x02) != 0
    }

    /// One-shot diagnostic string explaining why a species failed to load (called only when `active_key` changes).
    pub fn diagnose_species(&mut self, species: u16, form: u8) -> String {
        if let Some((m_ent, _, _)) = self.lookup_entry0_model_slot(species, form, false) {
            let mut diag = String::new();
            let hdr4 = match self.entry_bytes(m_ent) {
                Some(b) if b.len() >= 4 => format!("{:02X}{:02X}{:02X}{:02X}", b[0], b[1], b[2], b[3]),
                Some(b) => format!("len{}", b.len()),
                None => "none".to_owned(),
            };
            if let Some(bytes) = self.entry_bytes(m_ent) {
                pokexy_bch::visit_entry_bchs(bytes, |bch| {
                    if diag.is_empty() {
                        diag = pokexy_bch::diagnose_bch_meshes(bch);
                    }
                });
            }
            if diag.is_empty() {
                diag = "noBch".to_owned();
            }
            return format!("e{m_ent}({hdr4} {diag}) f={form}");
        }
        let hit = self.binary_search_species_hit(species);
        let Some(h) = hit else {
            return format!("miss(lib={})", self.index.entries().len());
        };
        let count = self.index.entries().len();
        let start = h.saturating_sub(9);
        let end = (h + 2).min(count - 1);
        let mut diag = String::new();
        for cand in start..=end {
            if let Some(bytes) = self.entry_bytes(cand) {
                pokexy_bch::visit_entry_bchs(bytes, |bch| {
                    if diag.is_empty() {
                        diag = pokexy_bch::diagnose_bch_meshes(bch);
                    }
                });
                if !diag.is_empty() {
                    break;
                }
            }
        }
        if diag.is_empty() {
            diag = "noBchInWindow".to_owned();
        }
        format!("hit={h} {diag} f={form}")
    }

    /// Binary-searches `a/0/0/7` by `species` (so Megas before base form never misdirect search),
    /// then scans the local species block for `(species, form)` / `(species, 0)` with a bounded fallback.
    fn find_model_entry(&mut self, species: u16, form: u8) -> Option<usize> {
        if let Some(&cached) = self.found_entries.get(&(species, form)) {
            return cached;
        }
        let count = self.index.entries().len();
        if count == 0 {
            return None;
        }
        let hit_idx = self.binary_search_species_hit(species);
        let mut res = hit_idx.and_then(|hit| self.find_mesh_entry_around(hit, species, form));
        if res.is_none() {
            // Bounded strided fallback scan across a/0/0/7 entries
            let mut idx = 0usize;
            while idx < count {
                if let Some(bytes) = self.entry_bytes(idx) {
                    if let Some((sp, f)) = pokexy_bch::probe_entry_species_tag(bytes) {
                        if sp == species && (f == form || f == 0) {
                            if let Some(found) = self.find_mesh_entry_around(idx, species, form) {
                                res = Some(found);
                                break;
                            }
                        }
                    }
                }
                idx += 3;
            }
        }
        self.found_entries.insert((species, form), res);
        res
    }

    /// Loads & caches the real 3D `Scene3DModel` (all meshes + normal or shiny textures) for any
    /// Pokémon `#001..=#721` from `a/0/0/7`.
    pub fn load(&mut self, species: u16, form: u8, shiny: bool) -> Option<Arc<Scene3DModel>> {
        self.load_with_gender(species, form, false, shiny)
    }

    /// Loads & caches the real 3D `Scene3DModel` for `(species, form, female, shiny)`.
    pub fn load_with_gender(
        &mut self,
        species: u16,
        form: u8,
        female: bool,
        shiny: bool,
    ) -> Option<Arc<Scene3DModel>> {
        if !(1..=721).contains(&species) {
            return None;
        }
        let key = (species, form, female, shiny);
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }
        if self.cache.len() >= MAX_CACHED_MODELS {
            self.cache.clear();
        }

        let model = self
            .load_uncached(species, form, female, shiny)
            .map(Arc::new);
        self.cache.insert(key, model.clone());
        model
    }

    /// Loads & caches a skeletal-animated Pokémon instance (bind skinning + `PB`/`PK` `GF1MotionPack`).
    pub fn load_animated(
        &mut self,
        species: u16,
        form: u8,
        shiny: bool,
    ) -> Option<PokemonAnimator> {
        self.load_animated_with_gender(species, form, false, shiny)
    }

    /// Loads & caches a skeletal-animated Pokémon instance for `(species, form, female, shiny)`.
    pub fn load_animated_with_gender(
        &mut self,
        species: u16,
        form: u8,
        female: bool,
        shiny: bool,
    ) -> Option<PokemonAnimator> {
        if !(1..=721).contains(&species) {
            return None;
        }
        let key = (species, form, female, shiny);
        if let Some(cached) = self.anim_cache.get(&key) {
            return cached.clone();
        }
        if self.anim_cache.len() >= MAX_CACHED_MODELS {
            self.anim_cache.clear();
        }
        let anim = self.load_animated_uncached(species, form, female, shiny);
        self.anim_cache.insert(key, anim.clone());
        anim
    }

    fn resolve_model_slots(
        &mut self,
        species: u16,
        form: u8,
        female: bool,
    ) -> Option<(usize, usize, usize, bool)> {
        if let Some((m_ent, n_ent, s_ent)) = self.lookup_entry0_model_slot(species, form, female) {
            Some((m_ent, n_ent, s_ent, true))
        } else if let Some(m_ent) = self.find_model_entry(species, form) {
            Some((m_ent, m_ent + 1, m_ent + 2, false))
        } else {
            log::warn!(
                "3D Follower: no model entry matched species=#{species:03} form={form} female={female} in {} entries",
                self.index.entries().len()
            );
            None
        }
    }

    fn absorb_species_textures_with(
        &self,
        species: u16,
        model_entry: usize,
        norm_tex_entry: usize,
        shiny_tex_entry: usize,
        used_entry0_table: bool,
        shiny: bool,
        mask_filter: Option<&HashSet<String>>,
        tex_map: &mut HashMap<String, Scene3DTexture>,
    ) {
        let count = self.index.entries().len();
        let absorb_tex_entry =
            |entry_idx: usize, check_species_tag: bool, dst: &mut HashMap<String, Scene3DTexture>| {
                if entry_idx >= count {
                    return;
                }
                if let Some(bytes) = self.entry_bytes(entry_idx) {
                    pokexy_bch::visit_entry_bchs(bytes, |bch| {
                        if check_species_tag {
                            if let Some((sp, _)) = pokexy_bch::extract_bch_species_tag(bch) {
                                if sp != species {
                                    return;
                                }
                            }
                        }
                        let extracted = match mask_filter {
                            Some(wanted) => pokexy_bch::extract_bch_textures_by_names(bch, wanted),
                            None => pokexy_bch::extract_bch_textures(bch),
                        };
                        for (k, v) in extracted {
                            dst.insert(k, v);
                        }
                    });
                }
            };

        if mask_filter.is_some() {
            absorb_tex_entry(model_entry, !used_entry0_table, tex_map);
        }
        absorb_tex_entry(norm_tex_entry, !used_entry0_table, tex_map);
        if used_entry0_table && tex_map.is_empty() {
            absorb_tex_entry(model_entry + 1, false, tex_map);
        }
        if shiny {
            absorb_tex_entry(shiny_tex_entry, !used_entry0_table, tex_map);
        }
    }

    fn absorb_species_textures(
        &self,
        species: u16,
        model_entry: usize,
        norm_tex_entry: usize,
        shiny_tex_entry: usize,
        used_entry0_table: bool,
        shiny: bool,
        tex_map: &mut HashMap<String, Scene3DTexture>,
    ) {
        self.absorb_species_textures_with(
            species,
            model_entry,
            norm_tex_entry,
            shiny_tex_entry,
            used_entry0_table,
            shiny,
            None,
            tex_map,
        );
    }

    fn load_motion_pack(&self, entry_idx: usize) -> Option<Gf1MotionPack> {
        let bytes = self.entry_bytes(entry_idx)?;
        let sec0 = pokexy_bch::extract_gf_container_section0(bytes)?;
        pokexy_anim::parse_gf1_motion_pack(&sec0)
    }

    fn load_animated_uncached(
        &mut self,
        species: u16,
        form: u8,
        female: bool,
        shiny: bool,
    ) -> Option<PokemonAnimator> {
        let (model_entry, norm_tex_entry, shiny_tex_entry, used_entry0_table) =
            self.resolve_model_slots(species, form, female)?;

        let mut extracted_skinned = None;
        let mut xy_pm_tag = None;
        let mut tex_map: HashMap<String, Scene3DTexture> = HashMap::new();
        if let Some(bytes) = self.entry_bytes(model_entry) {
            pokexy_bch::visit_entry_bchs(bytes, |bch| {
                if xy_pm_tag.is_none() {
                    xy_pm_tag = pokexy_bch::extract_bch_pm_tag(bch);
                }
                if extracted_skinned.is_none() {
                    if let Some(sk) = pokexy_bch::extract_bch_skinned_model(bch) {
                        extracted_skinned = Some(sk);
                    }
                }
                for (k, v) in pokexy_bch::extract_bch_textures(bch) {
                    tex_map.insert(k, v);
                }
            });
        }
        let mut skinned = extracted_skinned?;
        self.absorb_species_textures(
            species,
            model_entry,
            norm_tex_entry,
            shiny_tex_entry,
            used_entry0_table,
            shiny,
            &mut tex_map,
        );

        skinned.meshes.retain(|m| !is_helper_mesh(&m.material_tex_name));
        if skinned.meshes.iter().any(|m| !m.is_fx_overlay) {
            skinned.meshes.retain(|m| !m.is_fx_overlay);
        }
        if skinned.meshes.is_empty() {
            return None;
        }
        let needed_masks: HashSet<String> = skinned
            .meshes
            .iter()
            .filter(|m| !m.alpha_mask_tex_name.is_empty())
            .map(|m| m.alpha_mask_tex_name.to_ascii_lowercase())
            .collect();
        let mut mask_tex_map: HashMap<String, Scene3DTexture> = HashMap::new();
        if !needed_masks.is_empty() {
            self.absorb_species_textures_with(
                species,
                model_entry,
                norm_tex_entry,
                shiny_tex_entry,
                used_entry0_table,
                shiny,
                Some(&needed_masks),
                &mut mask_tex_map,
            );
        }

        let fallback_tex = pick_fallback_tex(&tex_map);
        let mut mesh_textures = Vec::with_capacity(skinned.meshes.len());
        let mut mesh_alpha = Vec::with_capacity(skinned.meshes.len());
        let mut mesh_masks = Vec::with_capacity(skinned.meshes.len());
        for m in &skinned.meshes {
            let tex =
                resolve_texture(&tex_map, &m.material_tex_name).or_else(|| fallback_tex.clone());
            let lower = m.material_tex_name.to_ascii_lowercase();
            let alpha = m.alpha_blend
                || lower.contains("smoke")
                || lower.contains("flame")
                || lower.contains("glow");
            let mask = if !m.alpha_mask_tex_name.is_empty() {
                mask_tex_map
                    .get(&m.alpha_mask_tex_name.to_ascii_lowercase())
                    .cloned()
            } else {
                None
            };
            mesh_textures.push(tex);
            mesh_alpha.push(alpha);
            mesh_masks.push(mask);
        }

        let pb_pack = if used_entry0_table {
            self.load_motion_pack(model_entry + 5)
        } else {
            None
        };
        let pk_pack = if used_entry0_table {
            self.load_motion_pack(model_entry + 6)
        } else {
            None
        };
        let sm_clips = self
            .sm_walk
            .as_ref()
            .and_then(|s| s.get_motions_for_bones(species, form, xy_pm_tag, &skinned.bones));
        let anim = PokemonAnimator::build(
            &skinned,
            &mesh_textures,
            &mesh_alpha,
            &mesh_masks,
            pb_pack.as_ref(),
            pk_pack.as_ref(),
            sm_clips.as_ref(),
        )?;
        log::info!(
            "3D Follower: animated #{species:03} f{form} (entry {model_entry}) -> bones={} pb_clips={} pk_clips={} skeletal={}",
            skinned.bones.len(),
            pb_pack.as_ref().map_or(0, |p| p.motions.len()),
            pk_pack.as_ref().map_or(0, |p| p.motions.len()),
            anim.has_skeletal_clips()
        );
        Some(anim)
    }

    fn load_uncached(
        &mut self,
        species: u16,
        form: u8,
        female: bool,
        shiny: bool,
    ) -> Option<Scene3DModel> {
        let (model_entry, norm_tex_entry, shiny_tex_entry, used_entry0_table) =
            self.resolve_model_slots(species, form, female)?;

        let mut extracted_meshes = Vec::new();
        let mut tex_map: HashMap<String, Scene3DTexture> = HashMap::new();

        // Geometry BCH (first BCH with meshes = High-Poly) + embedded textures if any
        if let Some(bytes) = self.entry_bytes(model_entry) {
            pokexy_bch::visit_entry_bchs(bytes, |bch| {
                if extracted_meshes.is_empty() {
                    let meshes = pokexy_bch::extract_bch_meshes(bch);
                    if !meshes.is_empty() {
                        extracted_meshes = meshes;
                    }
                }
                for (k, v) in pokexy_bch::extract_bch_textures(bch) {
                    tex_map.insert(k, v);
                }
            });
        }
        if extracted_meshes.is_empty() {
            log::warn!("3D Follower: entry {model_entry} for #{species:03} yielded 0 meshes");
            return None;
        }

        self.absorb_species_textures(
            species,
            model_entry,
            norm_tex_entry,
            shiny_tex_entry,
            used_entry0_table,
            shiny,
            &mut tex_map,
        );

        // Measure rest-pose bounding box over ACTUALLY REFERENCED vertices only (never unreferenced buffer slots)
        let mut raw_min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut min_z, mut max_z) = (f32::INFINITY, f32::NEG_INFINITY);
        let mut valid_indices = Vec::new();
        let mut ref_ys: Vec<f32> = Vec::new();

        let has_non_fx = extracted_meshes
            .iter()
            .any(|m| !is_helper_mesh(&m.material_tex_name) && !m.is_fx_overlay);
        for (i, m) in extracted_meshes.iter().enumerate() {
            if is_helper_mesh(&m.material_tex_name) || (has_non_fx && m.is_fx_overlay) {
                continue;
            }
            valid_indices.push(i);
            for &vi in &m.indices {
                if let Some(p) = m.positions.get(vi as usize) {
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
        if valid_indices.is_empty() || !raw_min_y.is_finite() || !max_y.is_finite() {
            return None;
        }
        // Guard against a single stray outlier vertex far below the paws while preserving exact contact otherwise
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

        let needed_masks: HashSet<String> = valid_indices
            .iter()
            .map(|&i| extracted_meshes[i].alpha_mask_tex_name.as_str())
            .filter(|n| !n.is_empty())
            .map(|n| n.to_ascii_lowercase())
            .collect();
        let mut mask_tex_map: HashMap<String, Scene3DTexture> = HashMap::new();
        if !needed_masks.is_empty() {
            self.absorb_species_textures_with(
                species,
                model_entry,
                norm_tex_entry,
                shiny_tex_entry,
                used_entry0_table,
                shiny,
                Some(&needed_masks),
                &mut mask_tex_map,
            );
        }

        let fallback_tex = pick_fallback_tex(&tex_map);

        let mut submeshes = Vec::with_capacity(valid_indices.len());
        for pass_alpha in [false, true] {
            for &i in &valid_indices {
                let m = &extracted_meshes[i];
                let lower = m.material_tex_name.to_ascii_lowercase();
                let alpha_blend = m.alpha_blend
                    || lower.contains("smoke")
                    || lower.contains("flame")
                    || lower.contains("glow");
                if alpha_blend != pass_alpha {
                    continue;
                }
                let tex = resolve_texture(&tex_map, &m.material_tex_name)
                    .or_else(|| fallback_tex.clone());
                let alpha_mask_texture = if !m.alpha_mask_tex_name.is_empty()
                    && m.alpha_mask_uvs.len() == m.positions.len()
                {
                    mask_tex_map
                        .get(&m.alpha_mask_tex_name.to_ascii_lowercase())
                        .cloned()
                } else {
                    None
                };
                let alpha_mask_uvs = if alpha_mask_texture.is_some() {
                    m.alpha_mask_uvs.clone()
                } else {
                    Vec::new()
                };
                submeshes.push(Scene3DSubMesh {
                    positions: m.positions.clone(),
                    normals: m.normals.clone(),
                    uvs: m.uvs.clone(),
                    colors: Vec::new(),
                    indices: m.indices.clone(),
                    texture: tex,
                    alpha_blend,
                    wrap_s: m.wrap_s,
                    wrap_t: m.wrap_t,
                    alpha_mask_texture,
                    alpha_mask_uvs,
                    alpha_mask_wrap_s: m.alpha_mask_wrap_s,
                    alpha_mask_wrap_t: m.alpha_mask_wrap_t,
                });
            }
        }

        let height = (max_y - min_y).max(1.0);
        let half_span = 0.5 * (max_x - min_x).max(max_z - min_z).max(0.0);
        let vert_count: usize = submeshes.iter().map(|s| s.positions.len()).sum();
        log::info!(
            "3D Follower: loaded #{species:03} f{form} (entry {model_entry}) -> {} submeshes, {} verts, {} textures, h={height:.1}",
            submeshes.len(),
            vert_count,
            tex_map.len()
        );
        Some(Scene3DModel {
            submeshes,
            min_y,
            height,
            max_radius: half_span.max(1.0),
        })
    }
}

/// Computes realistic overworld `(scale, shadow_radius)` from a Gen 6 BCH model's true-cm envelope
/// (`height`, XZ span). Tiny Pokémon stay visible in tall grass while human-sized and giant species
/// scale proportionally so Onix/Steelix/Snorlax/Wailord tower cleanly instead of crushing to player size.
pub fn overworld_pokemon_scale(model: &Scene3DModel, _dex_height_cm: u16) -> (f32, f32) {
    let h = model.height.max(1.0);
    let diam = (model.max_radius * 2.0).max(1.0);
    let char_cm = h.max(diam * 0.65);
    let target_char = if char_cm <= 110.0 {
        let t = (char_cm.max(10.0) - 10.0) / 100.0;
        10.5 + 10.5 * t.powf(0.85)
    } else if char_cm <= 260.0 {
        21.0 + (char_cm - 110.0) * 0.135
    } else {
        41.25 + 24.0 * ((char_cm - 260.0) / 340.0).tanh()
    };

    let mut scale = target_char / char_cm.max(1.0);

    let raw_max = h.max(diam);
    if diam > h * 2.4 {
        let max_flat_d = if raw_max <= 165.0 {
            20.5
        } else if raw_max <= 260.0 {
            let t = (raw_max - 165.0) / 95.0;
            20.5 + t * (56.0 - 20.5)
        } else {
            96.0
        };
        scale = scale.min(max_flat_d / diam);
    }

    let max_d = if char_cm >= 320.0 {
        96.0
    } else if char_cm >= 180.0 {
        76.0
    } else {
        48.0
    };
    scale = scale
        .min(64.0 / h)
        .min(max_d / diam)
        .max(11.5 / raw_max);
    let shadow_radius = (model.max_radius * scale * 1.05).clamp(6.8, 32.0);
    (scale, shadow_radius)
}

/// Returns `true` for Gen 1–6 Flying-type Pokémon whose Pokémon X/Y 3D idle/walk models stand
/// on the ground (`min_y <= 0.1` in `a/0/0/7`), so they must not be artificially levitated.
pub fn is_grounded_flying_species(species: u16) -> bool {
    matches!(
        species,
        16 | 21 | 83 | 84 | 85 | 163 | 177 | 198 | 225 | 276 | 396 | 441 | 519 | 566 | 580
            | 627 | 629 | 661 | 701
    )
}

/// Strictly ground-walking / flightless Gen 1–6 Flying-type Pokémon whose overworld models
/// always walk, waddle, hop, or run on the ground even when using Sun/Moon Walk/Run clips.
pub fn is_flightless_flying_species(species: u16) -> bool {
    matches!(species, 83 | 84 | 85 | 177 | 225 | 566 | 580 | 629 | 701)
}

/// Computes `(hover_bob_y, shadow_radius_scale)` smoothly from `airborne_blend` (`0..=1`),
/// subtracting any `anim_extra_lift` already baked into an animated walk/run clip so Flyers
/// cleanly target player head level without double-lifting.
pub fn flying_hover_offset_blended(
    airborne_blend: f32,
    anim_extra_lift: f32,
    is_water: bool,
    phase: f32,
) -> (f32, f32) {
    let blend = airborne_blend.clamp(0.0, 1.0);
    if blend <= 0.001 {
        return (0.0, 1.0);
    }
    let (target_y, min_shadow) = if is_water {
        (14.5 + phase.sin() * 1.4, 0.58)
    } else {
        (17.0 + phase.sin() * 1.6, 0.66)
    };
    let hover_y = (target_y - anim_extra_lift.max(0.0)).max(0.0) * blend;
    let shadow_scale = 1.0 - (1.0 - min_shadow) * blend;
    (hover_y, shadow_scale)
}

/// Returns `(hover_bob_y, shadow_radius_scale)` for airborne Flying-type Pokémon.
/// Grounded walkers/standers stay planted at `y = 0`, while airborne flyers hover smoothly
/// off the ground (`bob_y`) with their contact shadow planted at `world_pos[1]`.
pub fn flying_hover_offset(is_flying: bool, species: u16, is_water: bool, phase: f32) -> (f32, f32) {
    if !is_flying || is_grounded_flying_species(species) {
        return (0.0, 1.0);
    }
    flying_hover_offset_blended(1.0, 0.0, is_water, phase)
}

fn is_helper_mesh(mat_name: &str) -> bool {
    let mat_l = mat_name.to_ascii_lowercase();
    mat_l.contains("shadow") || mat_l.contains("silhouette") || mat_l.contains("outline")
}

fn pick_fallback_tex(tex_map: &HashMap<String, Scene3DTexture>) -> Option<Scene3DTexture> {
    tex_map
        .iter()
        .filter(|(k, _)| !pokexy_bch::is_mask_or_helper_texture(k) && k.contains("body"))
        .min_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
        .or_else(|| {
            tex_map
                .iter()
                .filter(|(k, _)| !pokexy_bch::is_mask_or_helper_texture(k))
                .min_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
        })
        .or_else(|| {
            tex_map
                .iter()
                .min_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
        })
        .map(|(_, v)| v.clone())
}

fn resolve_texture(
    tex_map: &HashMap<String, Scene3DTexture>,
    mat_tex_name: &str,
) -> Option<Scene3DTexture> {
    if mat_tex_name.is_empty() {
        return None;
    }
    let key = mat_tex_name.to_ascii_lowercase();
    if let Some(t) = tex_map.get(&key) {
        return Some(t.clone());
    }
    // Strip common `1` / `_col` / prefix differences between model & shiny texture packs
    let stripped = key.trim_end_matches(|c: char| c.is_ascii_digit());
    if !stripped.is_empty() {
        if let Some((_, v)) = tex_map
            .iter()
            .filter(|(k, _)| !pokexy_bch::is_mask_or_helper_texture(k) && k.starts_with(stripped))
            .min_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
        {
            return Some(v.clone());
        }
    }
    // Match body-part keywords cleanly when prefix differs, avoiding normal/incandescence maps
    for kw in ["body", "eye", "mouth", "wing", "tail", "fire", "hair", "ear"] {
        if key.contains(kw) {
            if let Some((_, v)) = tex_map
                .iter()
                .filter(|(k, _)| !pokexy_bch::is_mask_or_helper_texture(k) && k.contains(kw))
                .min_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
            {
                return Some(v.clone());
            }
        }
    }
    // Match suffix token (`body1`, `eye1`, etc.)
    if let Some(suffix) = key.split('_').last() {
        if suffix.len() >= 3 {
            if let Some((_, v)) = tex_map
                .iter()
                .filter(|(k, _)| !pokexy_bch::is_mask_or_helper_texture(k) && k.contains(suffix))
                .min_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
            {
                return Some(v.clone());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::garc::tests::build_test_garc;
    use crate::pokexy_bch::tests::build_synthetic_bch;

    #[test]
    fn binary_searches_and_loads_normal_and_shiny_pokemon_models() {
        // Mon 1: Bulbasaur (#001) entries 0 (mesh), 1 (normal), 2 (shiny)
        let bulba_mesh = build_synthetic_bch("pm0001_00_BodyA1", 0, true);
        let bulba_norm = build_synthetic_bch("pm0001_00_BodyA1", 0, false);
        let mut bulba_shiny = build_synthetic_bch("pm0001_00_BodyA1", 0, false);
        // Distinct green-gold pixel in shiny texture (offset near end of BCH raw)
        let last = bulba_shiny.len() - 4;
        bulba_shiny[last..last + 4].copy_from_slice(&[0xFF, 0x10, 0xF0, 0xE0]);

        // Dummy filler entries 3..8 (like animation banks in a 9-entry block)
        let anim = vec![0xAAu8; 32];

        // Mon 2: Pikachu (#025) entries 9 (mesh), 10 (normal), 11 (shiny)
        let pika_mesh = build_synthetic_bch("pm0025_00_BodyA1", 0, true);
        let pika_norm = build_synthetic_bch("pm0025_00_BodyA1", 0, false);
        let mut pika_shiny = build_synthetic_bch("pm0025_00_BodyA1", 0, false);
        let p_last = pika_shiny.len() - 4;
        pika_shiny[p_last..p_last + 4].copy_from_slice(&[0xFF, 0x33, 0x77, 0xDD]);

        let garc = build_test_garc(&[
            &bulba_mesh,
            &bulba_norm,
            &bulba_shiny,
            &anim,
            &anim,
            &anim,
            &anim,
            &anim,
            &anim,
            &pika_mesh,
            &pika_norm,
            &pika_shiny,
        ]);

        let mut lib = PokemonModelLibrary::from_test_bytes(garc).expect("open test a/0/0/7");
        let pika = lib.load(25, 0, false).expect("load pikachu normal");
        assert_eq!(pika.submeshes.len(), 1);
        assert!(pika.height > 1.0);

        let pika_s = lib.load(25, 0, true).expect("load pikachu shiny");
        assert_eq!(pika_s.submeshes.len(), 1);
        let norm_last = *pika.submeshes[0].texture.as_ref().unwrap().texels.last().unwrap();
        let shiny_last = *pika_s.submeshes[0].texture.as_ref().unwrap().texels.last().unwrap();
        assert_ne!(norm_last, shiny_last);

        let bulba = lib.load(1, 0, false).expect("load bulbasaur");
        assert_eq!(bulba.submeshes.len(), 1);
        assert!(lib.load(999, 0, false).is_none());
    }

    #[test]
    fn resolves_species_via_xy_entry0_index_table() {
        let mut e0 = vec![0u8; 722 * 4];
        // Model 0 -> Bulbasaur (#001), Model 1 -> Fennekin (#653) at entries 4 + 8*1 = 12 (geom), 14 (norm), 15 (shiny)
        e0[0..2].copy_from_slice(&0u16.to_le_bytes());
        e0[2] = 1;
        let f_off = (653 - 1) * 4;
        e0[f_off..f_off + 2].copy_from_slice(&1u16.to_le_bytes());
        e0[f_off + 2] = 1;

        let fen_mesh = build_synthetic_bch("pm0653_00_BodyA1", 0, true);
        let fen_norm = build_synthetic_bch("pm0653_00_BodyA1", 0, false);
        let mut fen_shiny = build_synthetic_bch("pm0653_00_BodyA1", 0, false);
        let f_last = fen_shiny.len() - 4;
        fen_shiny[f_last..f_last + 4].copy_from_slice(&[0xFF, 0x22, 0x44, 0xEE]);

        let empty = vec![0u8; 8];
        let total_entries = 4 + 8 * 722;
        let mut slices: Vec<&[u8]> = vec![empty.as_slice(); total_entries];
        slices[0] = e0.as_slice();
        slices[12] = fen_mesh.as_slice();
        slices[14] = fen_norm.as_slice();
        slices[15] = fen_shiny.as_slice();

        let garc = build_test_garc(&slices);
        let mut lib = PokemonModelLibrary::from_test_bytes(garc).expect("open xy a/0/0/7 layout");
        let fen_n = lib.load(653, 0, false).expect("load fennekin via entry0 table");
        let fen_s = lib.load(653, 0, true).expect("load shiny fennekin via +3 slot");
        assert_ne!(
            fen_n.submeshes[0].texture.as_ref().unwrap().texels.last(),
            fen_s.submeshes[0].texture.as_ref().unwrap().texels.last()
        );
    }

    #[test]
    fn loads_gen6_entry0_textures_even_when_internal_pm_id_differs_from_dex_species() {
        let mut e0 = vec![0u8; 722 * 4];
        let f_off = (653 - 1) * 4;
        e0[f_off..f_off + 2].copy_from_slice(&1u16.to_le_bytes());
        e0[f_off + 2] = 1;

        // Fennekin (#653) uses internal GF id `pm0720` in X/Y `a/0/0/7`
        let fen_mesh = build_synthetic_bch("pm0720_00_Body1", 0, true);
        let mut fen_norm = build_synthetic_bch("pm0720_00_Body1", 0, false);
        let last = fen_norm.len() - 4;
        fen_norm[last..last + 4].copy_from_slice(&[0xFF, 0xAA, 0x55, 0x11]);

        let empty = vec![0u8; 8];
        let total_entries = 4 + 8 * 722;
        let mut slices: Vec<&[u8]> = vec![empty.as_slice(); total_entries];
        slices[0] = e0.as_slice();
        slices[12] = fen_mesh.as_slice();
        slices[14] = fen_norm.as_slice();

        let garc = build_test_garc(&slices);
        let mut lib = PokemonModelLibrary::from_test_bytes(garc).expect("open gen6 a/0/0/7");
        let model = lib.load(653, 0, false).expect("load fennekin #653 with pm0720 textures");
        let tex = model.submeshes[0]
            .texture
            .as_ref()
            .expect("entry0 texture with pm0720 != 653 must NOT be dropped");
        assert_eq!(*tex.texels.last().unwrap(), [0x11, 0x55, 0xAA, 0xFF]);
    }

    #[test]
    fn resolve_texture_deterministically_prefers_albedo_over_helpers() {
        let albedo = Scene3DTexture {
            width: 2,
            height: 2,
            texels: Arc::from(vec![[0xAA, 0x55, 0x11, 0xFF]; 4]),
        };
        let helper = Scene3DTexture {
            width: 2,
            height: 2,
            texels: Arc::from(vec![[0x7F, 0x7F, 0xFF, 0xFF]; 4]),
        };
        let mut map = HashMap::new();
        map.insert("pm0720_00_bodynor1".to_owned(), helper);
        map.insert("pm0720_00_body1".to_owned(), albedo);
        map.insert("pm0720_00_body_col1".to_owned(), Scene3DTexture {
            width: 2,
            height: 2,
            texels: Arc::from(vec![[0x01, 0x02, 0x03, 0xFF]; 4]),
        });
        let picked = resolve_texture(&map, "pm0720_00_Body2").expect("deterministic albedo match");
        assert_eq!(picked.texels[0], [0xAA, 0x55, 0x11, 0xFF]);
    }

    #[test]
    fn loads_animated_pokemon_asset_with_pb_gf1_motion_pack_at_entry_plus_5() {
        let mut e0 = vec![0u8; 722 * 4];
        let f_off = (653 - 1) * 4;
        e0[f_off..f_off + 2].copy_from_slice(&1u16.to_le_bytes()); // model 1 -> entry 12, PB at 12 + 5 = 17
        e0[f_off + 2] = 1;

        let fen_mesh = crate::pokexy_bch::tests::build_synthetic_skinned_bch();
        let fen_norm = build_synthetic_bch("BodyTex", 0, false);

        // Wrap synthetic GF1MotionPack inside a "PB" 1-section container at entry 17
        let gf1_pack = crate::pokexy_anim::test_helpers::build_synthetic_gf1_motion_pack(5.0, 2.0);
        let mut pb_container = Vec::new();
        pb_container.extend_from_slice(b"PB");
        pb_container.extend_from_slice(&1u16.to_le_bytes());
        let sec0_start = 12u32;
        let sec0_end = sec0_start + gf1_pack.len() as u32;
        pb_container.extend_from_slice(&sec0_start.to_le_bytes());
        pb_container.extend_from_slice(&sec0_end.to_le_bytes());
        pb_container.extend_from_slice(&gf1_pack);

        let empty = vec![0u8; 8];
        let total_entries = 4 + 8 * 722;
        let mut slices: Vec<&[u8]> = vec![empty.as_slice(); total_entries];
        slices[0] = e0.as_slice();
        slices[12] = fen_mesh.as_slice();
        slices[14] = fen_norm.as_slice();
        slices[17] = pb_container.as_slice();

        let garc = build_test_garc(&slices);
        let mut lib = PokemonModelLibrary::from_test_bytes(garc).expect("open gen6 a/0/0/7");
        let mut anim = lib
            .load_animated(653, 0, false)
            .expect("load animated #653 with PB motion pack at entry + 5");
        assert!(anim.has_skeletal_clips());
        assert_eq!(anim.clip_count, 1);

        let f0 = anim.rest_snapshot();
        let p0 = f0.submeshes[0].positions[0];
        let mut moved = anim.step(true, 1.2);
        for _ in 0..4 {
            moved = anim.step(true, 1.2);
        }
        assert_eq!(moved.submeshes.len(), f0.submeshes.len());
        let p1 = moved.submeshes[0].positions[0];
        let disp = ((p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2) + (p1[2] - p0[2]).powi(2)).sqrt();
        assert!(disp > 1e-2, "PB GF1 motion pack must animate vertices, disp={disp}");
    }

    #[test]
    fn overworld_scale_keeps_flat_long_and_tiny_species_balanced() {
        let make = |h: f32, half_span: f32| Scene3DModel {
            submeshes: Vec::new(),
            min_y: 0.0,
            height: h,
            max_radius: half_span,
        };
        // Dunsparce (150 cm, 49.1 tall x 143.6 long): <= ~1.1 tiles long, not 3 tiles
        let (s_dun, _) = overworld_pokemon_scale(&make(49.1, 71.8), 150);
        assert!((143.6 * s_dun) <= 21.0 && (49.1 * s_dun) <= 8.0, "dunsparce scale={s_dun}");

        // Stunfisk (70 cm, 8.2 tall x 74.7 wide): < 1.2 tiles wide, not 7.5 tiles
        let (s_stun, _) = overworld_pokemon_scale(&make(8.2, 37.35), 70);
        assert!((74.7 * s_stun) <= 21.0, "stunfisk scale={s_stun}");

        // Fennekin (40 cm, 55.0 tall x 58.7 span): clearly visible above ~10.5u tall grass
        let (s_fen, _) = overworld_pokemon_scale(&make(55.0, 29.35), 40);
        assert!((14.5..=18.5).contains(&(55.0 * s_fen)), "fennekin h={}", 55.0 * s_fen);

        // Froakie (30 cm) & Litleo (60 cm): clearly visible above ~10.5u tall grass
        let (s_fro, _) = overworld_pokemon_scale(&make(42.2, 23.95), 30);
        assert!(42.2 * s_fro >= 13.5, "froakie h={}", 42.2 * s_fro);
        let (s_lit, _) = overworld_pokemon_scale(&make(69.1, 38.6), 60);
        assert!(69.1 * s_lit >= 13.5, "litleo h={}", 69.1 * s_lit);

        // Joltik (10 cm, 10.0 tall x 14.8 span): visible small tier (~12..16.5u wide, >= 10u tall)
        let (s_jol, _) = overworld_pokemon_scale(&make(10.0, 7.4), 10);
        assert!(
            (12.0..=16.5).contains(&(14.8 * s_jol)) && (10.0 * s_jol) >= 10.0,
            "joltik span={} h={}",
            14.8 * s_jol,
            10.0 * s_jol
        );

        // Wide-wingspan & heavy species stay substantial instead of crushing below grass height
        let (s_gol, _) = overworld_pokemon_scale(&make(130.4, 238.9), 160);
        assert!(130.4 * s_gol >= 16.0, "golbat h={}", 130.4 * s_gol);
        let (s_sal, _) = overworld_pokemon_scale(&make(165.2, 244.3), 150);
        assert!(165.2 * s_sal >= 20.0, "salamence h={}", 165.2 * s_sal);
        let (s_sno, _) = overworld_pokemon_scale(&make(203.3, 115.75), 210);
        assert!(203.3 * s_sno >= 30.0, "snorlax h={}", 203.3 * s_sno);

        // Onix (880 cm) towers well above player (~32u) up to 64u cap
        let (s_onix, _) = overworld_pokemon_scale(&make(445.1, 219.25), 880);
        let onix_h = 445.1 * s_onix;
        assert!((48.0..=64.1).contains(&onix_h), "onix h={onix_h}");

        // Wailord (1450 cm, 583 tall x 1488.7 long): substantial giant capped at <= 96u span
        let (s_wai, _) = overworld_pokemon_scale(&make(583.0, 744.35), 1450);
        assert!(
            583.0 * s_wai >= 34.0 && (1488.7 * s_wai) <= 96.1,
            "wailord h={} d={}",
            583.0 * s_wai,
            1488.7 * s_wai
        );
    }

    #[test]
    fn real_rom_bulbasaur_extracts_alpha_blended_iris_with_eyenor_mask() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        let mut lib = PokemonModelLibrary::open(&title).expect("open a/0/0/7");

        let model = lib.load(1, 0, false).expect("load static Bulbasaur");
        let iris_subs: Vec<_> = model
            .submeshes
            .iter()
            .filter(|s| s.alpha_blend && s.alpha_mask_texture.is_some())
            .collect();
        assert_eq!(iris_subs.len(), 2, "Bulbasaur LIris and RIris must have alpha mask");
        for sm in &iris_subs {
            let mtex = sm.alpha_mask_texture.as_ref().unwrap();
            assert_eq!((mtex.width, mtex.height), (256, 256));
            assert_eq!(sm.alpha_mask_uvs.len(), sm.positions.len());
            assert!(
                sm.alpha_mask_uvs.iter().any(|uv| (uv[0].abs() + uv[1].abs()) > 0.01),
                "expected transformed EyeNor UVs"
            );
        }

        let mut anim = lib.load_animated(1, 0, false).expect("load animated Bulbasaur");
        let snap = anim.sample_idle_frame(0);
        let anim_iris_count = snap
            .submeshes
            .iter()
            .filter(|s| s.alpha_blend && s.alpha_mask_texture.is_some())
            .count();
        assert_eq!(anim_iris_count, 2);
    }

    #[test]
    fn flying_hover_offset_lifts_winged_flyers_while_keeping_grounded_species_planted() {
        let (hy_pidgeotto, sh_pidgeotto) = flying_hover_offset(true, 17, false, 0.0);
        assert!((hy_pidgeotto - 17.0).abs() < 1e-4 && sh_pidgeotto < 0.75);
        let (hy_talonflame, sh_talonflame) = flying_hover_offset(true, 663, true, 0.0);
        assert!((hy_talonflame - 14.5).abs() < 1e-4 && sh_talonflame < 0.7);
        for grounded_sp in [16u16, 21, 83, 84, 85, 580, 661, 701, 656] {
            let is_fly = grounded_sp != 656;
            assert_eq!(
                flying_hover_offset(is_fly, grounded_sp, false, 0.0),
                (0.0, 1.0),
                "species #{grounded_sp} should remain grounded"
            );
        }

        // Blended hover subtracts baked animation lift to avoid double-lifting and interpolates shadow
        let (hy_lifted, sh_lifted) = flying_hover_offset_blended(1.0, 10.0, false, 0.0);
        assert!((hy_lifted - 7.0).abs() < 1e-4);
        assert!((sh_lifted - 0.66).abs() < 1e-4);
        let (hy_half, sh_half) = flying_hover_offset_blended(0.5, 0.0, false, 0.0);
        assert!((hy_half - 8.5).abs() < 1e-4);
        assert!((sh_half - 0.83).abs() < 1e-4);
        assert_eq!(flying_hover_offset_blended(0.0, 10.0, false, 0.0), (0.0, 1.0));
        assert!(is_flightless_flying_species(83) && !is_flightless_flying_species(16));
    }

    #[test]
    fn real_rom_grounded_flying_species_match_animated_idle_bounds() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        let tmp_dir = std::path::PathBuf::from("/tmp/pokexy_fly_audit");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let _ = std::fs::create_dir_all(&tmp_dir);
        crate::pokexy_dex::build_and_cache_dex(
            &title,
            &tmp_dir,
            &crate::pokexy_config::PokeZConfig::default(),
            2,
        );
        let mut lib = PokemonModelLibrary::open(&title).expect("open a/0/0/7");

        let mut flying_count = 0usize;
        for sp in 1u16..=721 {
            if !crate::pokexy_dex::species_is_flying(sp) {
                continue;
            }
            flying_count += 1;
            let anim = lib
                .load_animated(sp, 0, false)
                .unwrap_or_else(|| panic!("animated model missing for #{sp:03}"));
            let f0_y = anim.rest_snapshot().min_y;
            assert_eq!(
                is_grounded_flying_species(sp),
                f0_y <= 1.0,
                "species #{sp:03} ({}) mismatch: f0_y={f0_y:.2}",
                crate::pokexy_dex::species_name(sp)
            );
            assert_eq!(
                anim.is_idle_airborne(),
                !is_grounded_flying_species(sp),
                "species #{sp:03} ({}) idle_airborne mismatch: f0_y={f0_y:.2}",
                crate::pokexy_dex::species_name(sp)
            );
        }
        assert_eq!(flying_count, 90);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn real_rom_all_721_overworld_model_sizes_stay_within_realistic_bounds() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        let tmp_dir = std::path::PathBuf::from("/tmp/pokexy_size_audit");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let _ = std::fs::create_dir_all(&tmp_dir);
        crate::pokexy_dex::build_and_cache_dex(
            &title,
            &tmp_dir,
            &crate::pokexy_config::PokeZConfig::default(),
            2,
        );
        let mut lib = PokemonModelLibrary::open(&title).expect("open a/0/0/7");

        let mut loaded = 0usize;
        let mut zero_dex = 0usize;
        let mut dims: HashMap<u16, (f32, f32)> = HashMap::new();

        for sp in 1u16..=721 {
            let m = lib
                .load_animated(sp, 0, false)
                .map(|a| a.rest_snapshot())
                .or_else(|| lib.load(sp, 0, false))
                .unwrap_or_else(|| panic!("missing model for #{sp:03}"));
            loaded += 1;
            let dex_cm = crate::pokexy_dex::species_height_cm(sp);
            if dex_cm == 0 {
                zero_dex += 1;
            }
            let (scale, shadow) = overworld_pokemon_scale(&m, dex_cm);
            assert!(scale.is_finite() && scale > 0.0, "invalid scale for #{sp:03}: {scale}");
            assert!(shadow.is_finite() && shadow >= 6.8, "invalid shadow for #{sp:03}: {shadow}");
            let vis_h = m.height * scale;
            let vis_d = m.max_radius * 2.0 * scale;
            assert!(
                vis_h <= 64.1 && vis_d <= 96.1 && vis_h.max(vis_d) >= 11.4,
                "out-of-bounds rendered size for #{sp:03}: vis_h={vis_h:.2} vis_d={vis_d:.2}"
            );
            dims.insert(sp, (vis_h, vis_d));
        }
        assert_eq!(loaded, 721);
        assert_eq!(zero_dex, 0);

        // Giants & tall Pokémon must tower above the ~32u player
        assert!(dims[&95].0 >= 48.0, "Onix #095 vis_h={}", dims[&95].0);
        assert!(dims[&208].0 >= 50.0, "Steelix #208 vis_h={}", dims[&208].0);
        assert!(dims[&130].0 >= 32.0, "Gyarados #130 vis_h={}", dims[&130].0);
        assert!(
            dims[&321].0 >= 34.0 && dims[&321].1 >= 85.0,
            "Wailord #321 vis_h={} vis_d={}",
            dims[&321].0,
            dims[&321].1
        );
        assert!(dims[&143].0 >= 30.0, "Snorlax #143 vis_h={}", dims[&143].0);
        assert!(dims[&248].0 >= 30.0, "Tyranitar #248 vis_h={}", dims[&248].0);
        assert!(dims[&6].0 >= 34.0, "Charizard #006 vis_h={}", dims[&6].0);

        // Previously over-compressed wide/winged species
        assert!(dims[&42].0 >= 16.0, "Golbat #042 vis_h={}", dims[&42].0);
        assert!(dims[&373].0 >= 20.0, "Salamence #373 vis_h={}", dims[&373].0);
        assert!(dims[&713].0 >= 22.0, "Avalugg #713 vis_h={}", dims[&713].0);
        assert!(dims[&357].0 >= 18.0, "Tropius #357 vis_h={}", dims[&357].0);
        assert!(dims[&382].0 >= 16.0, "Kyogre #382 vis_h={}", dims[&382].0);

        // Bounded flat/slender species
        assert!(dims[&206].1 <= 21.0, "Dunsparce #206 vis_d={}", dims[&206].1);
        assert!(dims[&618].1 <= 21.0, "Stunfisk #618 vis_d={}", dims[&618].1);
        assert!(dims[&23].1 <= 22.0, "Ekans #023 vis_d={}", dims[&23].1);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn real_rom_female_and_mega_female_model_slots() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        let mut lib = PokemonModelLibrary::open(&title).expect("open a/0/0/7");

        for sp in [668u16, 521, 592, 593] {
            assert!(
                lib.species_has_female_model(sp),
                "#{sp:03} should have female model flag"
            );
            let m_slot = lib
                .lookup_entry0_model_slot(sp, 0, false)
                .expect("male slot");
            let f_slot = lib
                .lookup_entry0_model_slot(sp, 0, true)
                .expect("female slot");
            assert_ne!(m_slot.0, f_slot.0, "#{sp:03} male/female must differ");
            assert!(lib.load_with_gender(sp, 0, false, false).is_some());
            assert!(lib.load_with_gender(sp, 0, true, false).is_some());
        }

        // All 10 flags==0x07 Mega+Female species must map Male=0, Female=1, Mega=2+
        for sp in [3u16, 65, 130, 212, 214, 229, 257, 308, 445, 460] {
            assert!(lib.species_has_female_model(sp));
            let s_male = lib.lookup_entry0_model_slot(sp, 0, false).unwrap();
            let s_fem = lib.lookup_entry0_model_slot(sp, 0, true).unwrap();
            let s_mega = lib.lookup_entry0_model_slot(sp, 1, false).unwrap();
            assert_ne!(s_male.0, s_fem.0, "#{sp:03} male vs female");
            assert_ne!(s_fem.0, s_mega.0, "#{sp:03} female vs mega");
            assert_ne!(s_male.0, s_mega.0, "#{sp:03} male vs mega");
            assert!(lib.load_with_gender(sp, 0, false, false).is_some());
            assert!(lib.load_with_gender(sp, 0, true, false).is_some());
            assert!(lib.load_with_gender(sp, 1, false, false).is_some());
        }
    }

    #[test]
    fn real_rom_drops_additive_fx_overlay_shells_on_marill_and_azumarill() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        let mut lib = PokemonModelLibrary::open(&title).expect("open a/0/0/7");

        for sp in [183u16, 184] {
            let static_m = lib.load(sp, 0, false).expect("static model");
            assert_eq!(
                static_m.submeshes.len(),
                4,
                "#{sp:03} static model must keep 4 clean meshes (Mouth, Body, Eye, BodyInc) without additive Pokabu_Tail FX shells"
            );
            let anim = lib.load_animated(sp, 0, false).expect("animated model");
            let snap = anim.rest_snapshot();
            assert_eq!(
                snap.submeshes.len(),
                4,
                "#{sp:03} animated model must keep 4 clean meshes without additive Pokabu_Tail FX shells"
            );
        }

        // Charmander (#004) uses opaque non-additive tail flame meshes (3x FireCoreA + FireStenA + Body/Eye)
        // and must retain all 7 submeshes
        let charmander = lib.load(4, 0, false).expect("Charmander #004 static");
        assert_eq!(charmander.submeshes.len(), 7);
    }
}
