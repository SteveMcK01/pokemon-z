//! BYOD Pokémon Sun/Moon & Ultra Sun/Ultra Moon Overworld Walk/Run Importer (`a/0/9/4` File 7).
//!
//! Reads a user-provided decrypted SM/USUM ROM (`.3ds`/`.cci`/`.cia`/`.cxi`) or extracted `a/0/9/4`
//! GARC via zero-copy `mmap`, locates each Pokémon's `GFModel` `pmXXXX_YY` tag and File 7 (`i + 6`)
//! Overworld motion pack (`Idle = slot 0`, `Walk = slot 1`, `Run = slot 2`), and caches the raw
//! `GFL2` `GFMotion` (`0x00060000`) blobs in `<filesDir>/companion/sm_walk_anims.pkz` (`SMWK` v1).

use crate::garc::GarcIndex;
use crate::pokexy_anim::{self, Gfl2Motion, SmMotionSet};
use crate::pokexy_bch;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use zakuro_fs::{RomImage, Title};

const SMWK_MAGIC: &[u8; 4] = b"SMWK";
const SMWK_VERSION: u32 = 2;
const SMWK_HEADER_LEN: usize = 12;
const SMWK_ROW_LEN: usize = 32;
const GFL2_MODEL_MAGIC: u32 = 0x1512_2117;
const GFL2_MOTION_MAGIC: u32 = 0x0006_0000;

static SM_PACK_GENERATION: AtomicU32 = AtomicU32::new(1);

pub fn pack_generation() -> u32 {
    SM_PACK_GENERATION.load(Ordering::Acquire)
}

pub fn default_cache_path(files_dir: &Path) -> PathBuf {
    files_dir.join("companion").join("sm_walk_anims.pkz")
}

#[derive(Debug, Clone, Serialize)]
pub struct SmImportSummary {
    pub ok: bool,
    pub species_count: usize,
    pub form_count: usize,
    pub bytes_written: usize,
    pub message: String,
}

#[inline]
fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn decompress_if_lz11<'a>(slice: &'a [u8], scratch: &'a mut Option<Vec<u8>>) -> &'a [u8] {
    if slice.first() == Some(&0x11) {
        if let Some(d) = pokexy_bch::decompress_lz11(slice, 8 * 1024 * 1024) {
            *scratch = Some(d);
            return scratch.as_deref().unwrap_or(slice);
        }
    }
    slice
}

fn extract_gfl2_motion_slice(raw: &[u8]) -> Option<Vec<u8>> {
    let mut tmp = None;
    let slice = decompress_if_lz11(raw, &mut tmp);
    if read_u32_le(slice, 0) == Some(GFL2_MOTION_MAGIC) {
        return Some(slice.to_vec());
    }
    None
}

/// Checks whether a Sun/Moon `a/0/9/4` entry is a `GFModel` (`0x15122117` in section 0) and
/// extracts its `(pm_id, form)` tag if found.
fn inspect_sm_model_entry(entry: &[u8]) -> Option<Option<(u16, u8)>> {
    let mut tmp = None;
    let unpacked = decompress_if_lz11(entry, &mut tmp);
    if read_u32_le(unpacked, 0) == Some(GFL2_MODEL_MAGIC) {
        return Some(pokexy_bch::extract_pm_tag_in_bytes(unpacked));
    }
    let slots = pokexy_bch::parse_gf_container_slots(unpacked)?;
    let (s0, e0) = slots.first().copied().flatten()?;
    let mut sec_tmp = None;
    let sec0 = decompress_if_lz11(&unpacked[s0..e0], &mut sec_tmp);
    if read_u32_le(sec0, 0) != Some(GFL2_MODEL_MAGIC) {
        return None;
    }
    let tag = pokexy_bch::extract_pm_tag_in_bytes(sec0)
        .or_else(|| pokexy_bch::extract_pm_tag_in_bytes(unpacked));
    Some(tag)
}

/// Extracts `(idle, walk, run)` raw `0x00060000` blobs from Sun/Moon `a/0/9/4` File 7 (`i + 6`).
fn extract_sm_overworld_motions(entry: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>) {
    let mut tmp = None;
    let data = decompress_if_lz11(entry, &mut tmp);

    // Format A: GameFreak `PC` mini-container preserving empty slots
    // (`0 = Idle, 1 = Walk, 2 = Turn/Transition, 3 = Run`)
    if let Some(slots) = pokexy_bch::parse_gf_container_slots(data) {
        let get_slot = |idx: usize| -> Option<Vec<u8>> {
            let (s, e) = slots.get(idx).copied().flatten()?;
            extract_gfl2_motion_slice(&data[s..e])
        };
        let idle = get_slot(0);
        let walk = get_slot(1).or_else(|| get_slot(2));
        let run = get_slot(3)
            .or_else(|| get_slot(2))
            .or_else(|| walk.clone());
        return (idle, walk, run);
    }

    // Format B: Raw `GFL2` `GFMotionPack` (`u32 count`, `u32 offsets[count]` rel to `+4`)
    if let Some(count) = read_u32_le(data, 0).map(|v| v as usize) {
        if (1..=64).contains(&count) && 4 + count * 4 <= data.len() {
            let base = 4usize;
            let offs: Vec<usize> = (0..count)
                .filter_map(|k| read_u32_le(data, 4 + k * 4).map(|o| o as usize))
                .collect();
            let get_pack_slot = |idx: usize| -> Option<Vec<u8>> {
                let rel = *offs.get(idx)?;
                if rel == 0 || base + rel + 8 > data.len() {
                    return None;
                }
                let start = base + rel;
                let end = offs
                    .iter()
                    .copied()
                    .filter(|&o| o > rel && base + o <= data.len())
                    .map(|o| base + o)
                    .min()
                    .unwrap_or(data.len());
                extract_gfl2_motion_slice(&data[start..end])
            };
            let idle = get_pack_slot(0);
            let walk = get_pack_slot(1).or_else(|| get_pack_slot(2));
            let run = get_pack_slot(3)
                .or_else(|| get_pack_slot(2))
                .or_else(|| walk.clone());
            if idle.is_some() || walk.is_some() || run.is_some() {
                return (idle, walk, run);
            }
        }
    }

    (None, None, None)
}

fn scan_sm_a094_garc(
    garc_slice: &[u8],
) -> Result<BTreeMap<(u16, u8), (Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>)>, String> {
    let index = GarcIndex::parse(garc_slice).map_err(|e| format!("Invalid a/0/9/4 GARC: {e}"))?;
    let n = index.entries().len();
    let mut map: BTreeMap<(u16, u8), (Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>)> =
        BTreeMap::new();

    for i in 0..n {
        if i + 6 >= n {
            break;
        }
        let Some(model_entry) = index.entry_slice(garc_slice, i) else {
            continue;
        };
        let Some(mut tag) = inspect_sm_model_entry(model_entry) else {
            continue;
        };
        if tag.is_none() {
            if let Some(tex_entry) = index.entry_slice(garc_slice, i + 1) {
                let mut tmp = None;
                let unp = decompress_if_lz11(tex_entry, &mut tmp);
                tag = pokexy_bch::extract_pm_tag_in_bytes(unp);
            }
        }
        let Some(ow_entry) = index.entry_slice(garc_slice, i + 6) else {
            continue;
        };
        let (idle, walk, run) = extract_sm_overworld_motions(ow_entry);
        if idle.is_none() && walk.is_none() && run.is_none() {
            continue;
        }
        let tag = match tag {
            Some(t) => t,
            None => {
                // Fallback: check GFL2 bone names for pmXXXX_YY
                let sample = walk.as_deref().or(idle.as_deref()).unwrap_or(&[]);
                match pokexy_bch::extract_pm_tag_in_bytes(sample) {
                    Some(t) => t,
                    None => continue,
                }
            }
        };
        // Only insert first matching motion block per (pm_id, form) with at least Walk or Run
        if walk.is_some() || run.is_some() {
            map.entry(tag).or_insert((idle, walk, run));
        }
    }

    if map.is_empty() {
        return Err("No Sun/Moon Overworld Walk/Run animations (a/0/9/4 File 7) found".to_owned());
    }
    Ok(map)
}

fn write_smwk_cache(
    map: &BTreeMap<(u16, u8), (Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>)>,
    out_path: &Path,
) -> Result<SmImportSummary, String> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create cache dir: {e}"))?;
    }
    let count = map.len();
    let payload_start = SMWK_HEADER_LEN + count * SMWK_ROW_LEN;
    let total_payload: usize = map
        .values()
        .map(|(i, w, r)| {
            i.as_ref().map_or(0, Vec::len)
                + w.as_ref().map_or(0, Vec::len)
                + r.as_ref().map_or(0, Vec::len)
        })
        .sum();

    let mut buf = Vec::with_capacity(payload_start + total_payload);
    buf.extend_from_slice(SMWK_MAGIC);
    buf.extend_from_slice(&SMWK_VERSION.to_le_bytes());
    buf.extend_from_slice(&(count as u32).to_le_bytes());
    buf.resize(payload_start, 0);

    let mut species_set = BTreeSet::new();
    for (row_idx, (&(pm_id, form), (idle, walk, run))) in map.iter().enumerate() {
        species_set.insert(pm_id);
        let mut append_blob = |opt: &Option<Vec<u8>>| -> (u32, u32) {
            match opt {
                Some(b) if !b.is_empty() => {
                    let off = buf.len() as u32;
                    buf.extend_from_slice(b);
                    (off, b.len() as u32)
                }
                _ => (0, 0),
            }
        };
        let (io, il) = append_blob(idle);
        let (wo, wl) = append_blob(walk);
        let (ro, rl) = append_blob(run);

        let r = SMWK_HEADER_LEN + row_idx * SMWK_ROW_LEN;
        buf[r..r + 2].copy_from_slice(&pm_id.to_le_bytes());
        buf[r + 2] = form;
        buf[r + 4..r + 8].copy_from_slice(&io.to_le_bytes());
        buf[r + 8..r + 12].copy_from_slice(&il.to_le_bytes());
        buf[r + 12..r + 16].copy_from_slice(&wo.to_le_bytes());
        buf[r + 16..r + 20].copy_from_slice(&wl.to_le_bytes());
        buf[r + 20..r + 24].copy_from_slice(&ro.to_le_bytes());
        buf[r + 24..r + 28].copy_from_slice(&rl.to_le_bytes());
    }

    let tmp_path = out_path.with_extension("pkz.tmp");
    fs::write(&tmp_path, &buf).map_err(|e| format!("Failed writing SMWK cache: {e}"))?;
    fs::rename(&tmp_path, out_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed finalizing SMWK cache: {e}")
    })?;

    SM_PACK_GENERATION.fetch_add(1, Ordering::Release);
    let species_count = species_set.len();
    let msg = format!("Imported SM/USUM Walk/Run clips ({species_count} species, {count} forms)!");
    Ok(SmImportSummary {
        ok: true,
        species_count,
        form_count: count,
        bytes_written: buf.len(),
        message: msg,
    })
}

/// Imports BYOD Sun/Moon or Ultra Sun/Ultra Moon walk/run animations from either a raw `a/0/9/4`
/// GARC slice or a full decrypted `.3ds`/`.cci`/`.cia` slice.
pub fn import_sm_walk_pack_from_bytes(
    source: &[u8],
    out_path: &Path,
) -> Result<SmImportSummary, String> {
    if GarcIndex::parse(source).is_ok() {
        let map = scan_sm_a094_garc(source)?;
        return write_smwk_cache(&map, out_path);
    }
    Err("Not a raw a/0/9/4 GARC; use ROM file import for .3ds/.cci/.cia".to_owned())
}

#[cfg(unix)]
pub fn import_sm_walk_pack_from_fd(
    raw_fd: i32,
    out_path: &Path,
) -> Result<SmImportSummary, String> {
    use std::os::unix::io::FromRawFd;
    if raw_fd < 0 {
        return Err("Invalid file descriptor".to_owned());
    }
    // SAFETY: Caller detached ownership of raw_fd via ParcelFileDescriptor.detachFd().
    let file = unsafe { fs::File::from_raw_fd(raw_fd) };
    let image = Arc::new(
        RomImage::from_file(PathBuf::from("sm_usum_import"), file)
            .map_err(|e| format!("Cannot mmap file: {e}"))?,
    );
    let map = if GarcIndex::parse(image.data()).is_ok() {
        scan_sm_a094_garc(image.data())?
    } else {
        let title = Title::load_image(Arc::clone(&image))
            .map_err(|e| format!("Not a decrypted SM/USUM ROM or GARC: {e}"))?;
        let (garc_img, start, len) = title
            .romfs_file_location("a/0/9/4")
            .ok_or_else(|| "a/0/9/4 missing — select Sun, Moon, Ultra Sun, or Ultra Moon".to_owned())?;
        let slice = garc_img
            .data()
            .get(start..start + len)
            .ok_or_else(|| "Truncated a/0/9/4 inside ROM".to_owned())?;
        scan_sm_a094_garc(slice)?
    };
    write_smwk_cache(&map, out_path)
}

#[cfg(not(unix))]
pub fn import_sm_walk_pack_from_fd(
    _raw_fd: i32,
    _out_path: &Path,
) -> Result<SmImportSummary, String> {
    Err("File descriptor import requires a Unix host".to_owned())
}

#[derive(Debug, Clone, Copy)]
struct SmwkRow {
    pm_id: u16,
    form: u8,
    idle: (u32, u32),
    walk: (u32, u32),
    run: (u32, u32),
}

pub struct SmWalkPackLibrary {
    image: RomImage,
    version: u32,
    rows: Vec<SmwkRow>,
}

impl SmWalkPackLibrary {
    pub fn open(path: &Path) -> Option<Self> {
        if !path.is_file() {
            return None;
        }
        let image = RomImage::open(path).ok()?;
        let data = image.data();
        if data.get(0..4) != Some(SMWK_MAGIC) {
            return None;
        }
        let ver = read_u32_le(data, 4)?;
        if ver != 1 && ver != SMWK_VERSION {
            return None;
        }
        let count = read_u32_le(data, 8)? as usize;
        let table_end = SMWK_HEADER_LEN.checked_add(count * SMWK_ROW_LEN)?;
        if table_end > data.len() {
            return None;
        }
        let mut rows = Vec::with_capacity(count);
        for i in 0..count {
            let r = SMWK_HEADER_LEN + i * SMWK_ROW_LEN;
            let pm_id = u16::from_le_bytes([data[r], data[r + 1]]);
            let form = data[r + 2];
            rows.push(SmwkRow {
                pm_id,
                form,
                idle: (read_u32_le(data, r + 4)?, read_u32_le(data, r + 8)?),
                walk: (read_u32_le(data, r + 12)?, read_u32_le(data, r + 16)?),
                run: (read_u32_le(data, r + 20)?, read_u32_le(data, r + 24)?),
            });
        }
        Some(Self {
            image,
            version: ver,
            rows,
        })
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn form_count(&self) -> usize {
        self.rows.len()
    }

    fn decode_span(&self, span: (u32, u32)) -> Option<Gfl2Motion> {
        let (off, len) = (span.0 as usize, span.1 as usize);
        if off == 0 || len < 20 {
            return None;
        }
        let slice = self.image.data().get(off..off + len)?;
        pokexy_anim::parse_gfl2_motion(slice)
    }

    fn find_row(&self, key_id: u16, key_form: u8) -> Option<&SmwkRow> {
        self.rows
            .iter()
            .find(|r| r.pm_id == key_id && r.form == key_form)
            .or_else(|| self.rows.iter().find(|r| r.pm_id == key_id && r.form == 0))
    }

    fn decode_row(&self, row: &SmwkRow) -> Option<SmMotionSet> {
        let idle = self.decode_span(row.idle);
        let walk = self.decode_span(row.walk);
        let run = self.decode_span(row.run);
        if idle.is_none() && walk.is_none() && run.is_none() {
            return None;
        }
        Some(SmMotionSet {
            matched_pm_id: row.pm_id,
            idle,
            walk,
            run,
        })
    }

    /// Resolves `(Idle, Walk, Run)` `GFL2` animations with National Dex `(species, form)` first
    /// (Sun/Moon `a/0/9/4` is indexed by National Dex ID) and `xy_pm_tag` as candidate fallback,
    /// scoring multiple candidates by skeletal bone-name overlap against `bch_bones` when available.
    pub fn get_motions_for_bones(
        &self,
        species: u16,
        form: u8,
        xy_pm_tag: Option<(u16, u8)>,
        bch_bones: &[pokexy_bch::BchBone],
    ) -> Option<SmMotionSet> {
        let mut candidates: Vec<&SmwkRow> = Vec::with_capacity(2);

        if let Some(row) = self.find_row(species, form) {
            candidates.push(row);
        }
        if let Some((id, f)) = xy_pm_tag {
            if let Some(row) = self.find_row(id, f).or_else(|| self.find_row(id, form)) {
                if !candidates
                    .iter()
                    .any(|c| c.pm_id == row.pm_id && c.form == row.form)
                {
                    candidates.push(row);
                }
            }
        }
        if candidates.is_empty() {
            return None;
        }
        if bch_bones.is_empty() || candidates.len() == 1 {
            return candidates.into_iter().find_map(|r| self.decode_row(r));
        }

        let bone_set: HashSet<String> = bch_bones
            .iter()
            .filter(|b| !b.name.is_empty())
            .map(|b| b.name.to_ascii_lowercase())
            .collect();

        let mut best_set: Option<SmMotionSet> = None;
        let mut best_score: Option<usize> = None;
        for row in candidates {
            let Some(set) = self.decode_row(row) else {
                continue;
            };
            let sample = set
                .walk
                .as_ref()
                .or(set.run.as_ref())
                .or(set.idle.as_ref());
            let score = sample.map_or(0, |mot| {
                mot.bones
                    .iter()
                    .filter(|bt| bone_set.contains(&bt.name.to_ascii_lowercase()))
                    .count()
            });
            if best_score.is_none_or(|b| score > b) {
                best_score = Some(score);
                best_set = Some(set);
            }
        }
        best_set
    }

    pub fn get_motions(
        &self,
        species: u16,
        form: u8,
        xy_pm_tag: Option<(u16, u8)>,
    ) -> Option<SmMotionSet> {
        self.get_motions_for_bones(species, form, xy_pm_tag, &[])
    }
}

pub fn status_json(cache_path: &Path) -> String {
    if let Some(lib) = SmWalkPackLibrary::open(cache_path) {
        let status = if lib.version() == 1 {
            format!(
                "Sun/Moon Walk/Run Active ({} forms, v1 — re-import for Run)",
                lib.form_count()
            )
        } else {
            format!("Sun/Moon Walk/Run Active ({} forms imported)", lib.form_count())
        };
        serde_json::json!({
            "imported": true,
            "form_count": lib.form_count(),
            "status": status,
        })
        .to_string()
    } else {
        serde_json::json!({
            "imported": false,
            "form_count": 0,
            "status": "Sun/Moon Walk/Run Pack: Not imported (optional decrypted SM/USUM ROM or a/0/9/4)",
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::garc::tests::build_test_garc;
    use crate::pokexy_anim::test_helpers::build_synthetic_gfl2_motion;

    fn wrap_pc(chunks: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"PC");
        out.extend_from_slice(&(chunks.len() as u16).to_le_bytes());
        let mut cursor = 4 + (chunks.len() + 1) * 4;
        out.extend_from_slice(&(cursor as u32).to_le_bytes());
        for ch in chunks {
            cursor += ch.len();
            out.extend_from_slice(&(cursor as u32).to_le_bytes());
        }
        for ch in chunks {
            out.extend_from_slice(ch);
        }
        out
    }

    #[test]
    fn imports_synthetic_sm_a094_garc_into_smwk_cache_and_loads_walk_run() {
        // Entry 0: GFModel PC with National Dex Fennekin `pm0653_00` (slot 3 = Run)
        let make_gfmodel = |tag: &[u8]| {
            let mut m = Vec::new();
            m.extend_from_slice(&GFL2_MODEL_MAGIC.to_le_bytes());
            m.extend_from_slice(&1u32.to_le_bytes());
            m.extend_from_slice(tag);
            wrap_pc(&[&m])
        };
        let e0_fennekin = make_gfmodel(b"pm0653_00_Body1\0");
        let e0_hoopa = make_gfmodel(b"pm0720_00_Body1\0");

        // Fennekin File 7: Idle (slot 0), Walk (slot 1), Turn (slot 2), Run (slot 3)
        let mot_idle = build_synthetic_gfl2_motion("FeLeg", 0.5, 0.0, 1.0);
        let mot_walk = build_synthetic_gfl2_motion("FeLeg", 2.0, 0.2, 2.0);
        let mot_turn = build_synthetic_gfl2_motion("FeLeg", 1.0, 0.1, 1.5);
        let mot_run = build_synthetic_gfl2_motion("FeLeg", 4.5, 0.5, 3.0);
        let e6_fennekin = wrap_pc(&[&mot_idle, &mot_walk, &mot_turn, &mot_run]);

        // Hoopa File 7: only 3 slots (fallback slot 2 -> run) with different bone names
        let h_idle = build_synthetic_gfl2_motion("HoopaRing", 0.1, 0.0, 0.5);
        let h_walk = build_synthetic_gfl2_motion("HoopaRing", 7.0, 0.0, 0.5);
        let h_run = build_synthetic_gfl2_motion("HoopaRing", 9.0, 0.0, 0.5);
        let e6_hoopa = wrap_pc(&[&h_idle, &h_walk, &h_run]);

        let empty = vec![0u8; 8];
        let garc = build_test_garc(&[
            &e0_fennekin,
            &empty,
            &empty,
            &empty,
            &empty,
            &empty,
            &e6_fennekin,
            &empty,
            &empty,
            &e0_hoopa,
            &empty,
            &empty,
            &empty,
            &empty,
            &empty,
            &e6_hoopa,
            &empty,
            &empty,
        ]);

        let tmp = std::env::temp_dir().join(format!(
            "pokez_sm_test_{}_{}.pkz",
            std::process::id(),
            pack_generation()
        ));
        let summary = import_sm_walk_pack_from_bytes(&garc, &tmp).expect("import synthetic a/0/9/4");
        assert!(summary.ok);
        assert_eq!(summary.species_count, 2);
        assert_eq!(summary.form_count, 2);

        let lib = SmWalkPackLibrary::open(&tmp).expect("open cached SMWK");
        assert_eq!(lib.version(), 2);

        // Slot 3 must be preferred over slot 2 for Run; falls back to slot 2 when slot 3 absent
        let set_fen = lib
            .get_motions(653, 0, Some((720, 0)))
            .expect("resolve Fennekin #653");
        assert_eq!(set_fen.matched_pm_id, 653);
        let walk = set_fen.walk.expect("Walk motion present");
        let run = set_fen.run.expect("Run motion present");
        assert!((walk.bones[0].channels[0].as_ref().unwrap().eval(10.0) - 2.0).abs() < 1e-4);
        assert!((run.bones[0].channels[0].as_ref().unwrap().eval(10.0) - 4.5).abs() < 1e-4);

        let set_hoopa_fallback = lib
            .get_motions(720, 0, None)
            .expect("resolve Hoopa with 3-slot Run fallback");
        assert!(
            (set_hoopa_fallback
                .run
                .expect("run fallback")
                .bones[0]
                .channels[0]
                .as_ref()
                .unwrap()
                .eval(10.0)
                - 9.0)
                .abs()
                < 1e-4
        );

        // Bone-overlap scoring: picks Fennekin (#653) when FeLeg matches, and Hoopa (#720) when HoopaRing matches
        let make_bone = |n: &str| pokexy_bch::BchBone {
            name: n.to_owned(),
            flags: 0,
            parent: -1,
            scale: [1.0; 3],
            rotation: [0.0; 3],
            translation: [0.0; 3],
            inv_bind: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        };
        let fen_pick = lib
            .get_motions_for_bones(653, 0, Some((720, 0)), &[make_bone("FeLeg")])
            .expect("bone-scored Fennekin");
        assert_eq!(fen_pick.matched_pm_id, 653);
        let hoopa_pick = lib
            .get_motions_for_bones(653, 0, Some((720, 0)), &[make_bone("HoopaRing")])
            .expect("bone-scored Hoopa");
        assert_eq!(hoopa_pick.matched_pm_id, 720);

        // Backward compatibility: v1 SMWK cache header remains readable
        let mut raw_v1 = fs::read(&tmp).expect("read cached bytes");
        raw_v1[4..8].copy_from_slice(&1u32.to_le_bytes());
        fs::write(&tmp, &raw_v1).expect("write v1 cache");
        let lib_v1 = SmWalkPackLibrary::open(&tmp).expect("open v1 SMWK cache");
        assert_eq!(lib_v1.version(), 1);
        assert_eq!(lib_v1.form_count(), 2);
        let _ = fs::remove_file(&tmp);
    }
}
