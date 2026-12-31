//! ROM-driven Kalos Pokédex, Move, Learnset, Evolution & Encounter extractor.
//! Reads live from `title.read_romfs_file(...)` AFTER `pokexy_qol::apply_romfs_qol`
//! so Companion lookup reflects active Trade Evolution Fixes and Gotta Catch 'Em All patches.

use crate::garc::GarcIndex;
use crate::pokexy_config::PokeZConfig;
use crate::pokexy_qol::{TITLE_POKEMON_X, TITLE_POKEMON_Y};
use crate::pokexy_text::{
    parse_text_file, TEXT_ABILITIES, TEXT_ITEMS, TEXT_LOCATIONS, TEXT_MOVES, TEXT_MOVE_DESCS,
    TEXT_SPECIES,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

pub const DEX_CACHE_SCHEMA_VERSION: u32 = 14;
const MAX_XY_SPECIES: usize = 721;
const PERSONAL_SIZE: usize = 0x40;

pub const FIELD_BIT_CUT: u16 = 1 << 0;
pub const FIELD_BIT_FLY: u16 = 1 << 1;
pub const FIELD_BIT_SURF: u16 = 1 << 2;
pub const FIELD_BIT_STRENGTH: u16 = 1 << 3;
pub const FIELD_BIT_WATERFALL: u16 = 1 << 4;
pub const FIELD_BIT_ROCK_SMASH: u16 = 1 << 5;
pub const FIELD_BIT_DIG: u16 = 1 << 6;
pub const FIELD_BIT_FLASH: u16 = 1 << 7;
pub const FIELD_BIT_SWEET_SCENT: u16 = 1 << 8;
const MOVE_SIZE: usize = 0x22;
const EVO_FILE_SIZE: usize = 48;
const ENC_SLOTS: usize = 94;
const ENC_BYTES: usize = ENC_SLOTS * 4;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DexEvo {
    pub sp: u16,
    pub m: u16,
    pub a: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DexMove {
    pub id: u16,
    pub name: String,
    pub t: u8,
    pub cat: u8,
    pub pwr: u8,
    pub acc: u8,
    pub pp: u8,
    #[serde(default)]
    pub tgt: u8,
    #[serde(default)]
    pub dist: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DexSpecies {
    pub id: u16,
    pub name: String,
    pub t1: u8,
    pub t2: u8,
    pub stats: [u8; 6], // [HP, ATK, DEF, SPE, SPA, SPD]
    pub abl: [u8; 3],
    pub hatch: u8,
    pub catch_rate: u8,
    #[serde(default)]
    pub exp_growth: u8,
    #[serde(default)]
    pub field_hm_mask: u16,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub flavor: String,
    #[serde(default)]
    pub height_cm: u16,
    #[serde(default)]
    pub weight_hg: u16,
    #[serde(default)]
    pub form_count: u8,
    #[serde(default)]
    pub gender_ratio: u8,
    #[serde(default)]
    pub kalos_region: u8,
    #[serde(default)]
    pub kalos_num: u16,
    #[serde(default)]
    pub tm_mask: String,
    #[serde(default)]
    pub has_female: bool,
    pub evos: Vec<DexEvo>,
    pub learnset: Vec<[u16; 2]>, // [level, move_id]
    pub zones: Vec<u16>,
}

/// Verified Gen 6 `PersonalInfoXY` (`a/2/1/8`, bytes `0x28..0x36`) TM/HM compatibility table:
/// TM01..TM92 (`0..92`), TM93..TM100 (`92..100`), HM01..HM05 (`100..105`).
pub const XY_TMHM_MOVES: [u16; 105] = [
    468, 337, 473, 347, 46, 92, 258, 339, 474, 237,  // TM01..TM10
    241, 269, 58, 59, 63, 113, 182, 240, 355, 219,   // TM11..TM20
    218, 76, 479, 85, 87, 89, 216, 91, 94, 247,      // TM21..TM30
    280, 104, 115, 482, 53, 188, 201, 126, 317, 332, // TM31..TM40
    259, 263, 488, 156, 213, 168, 490, 496, 497, 315,// TM41..TM50
    211, 411, 412, 206, 503, 374, 451, 507, 510, 511,// TM51..TM60
    261, 512, 373, 153, 421, 371, 514, 416, 397, 148,// TM61..TM70
    444, 521, 86, 360, 14, 522, 244, 523, 524, 157,  // TM71..TM80
    404, 525, 611, 398, 138, 447, 207, 214, 369, 164,// TM81..TM90
    430, 433,                                         // TM91..TM92
    528, 249, 555,                                    // TM93..TM95
    267, 399, 612, 605, 590,                          // TM96..TM100
    15, 19, 57, 70, 127,                              // HM01..HM05
];

/// Resolves `(personal_tm_bit, move_id)` for any Gen 6 TM/HM item ID (`328..=424`, `618..=620`, `690..=694`).
pub fn xy_tmhm_info_for_item(item_id: u16) -> Option<(usize, u16)> {
    let bit = match item_id {
        328..=419 => (item_id - 328) as usize,
        618..=620 => 92 + (item_id - 618) as usize,
        690..=694 => 95 + (item_id - 690) as usize,
        420..=424 => 100 + (item_id - 420) as usize,
        _ => return None,
    };
    XY_TMHM_MOVES.get(bit).copied().map(|mv| (bit, mv))
}

/// Returns all 105 Gen 6 TM/HM tuples as `[item_id, move_id, tm_bit]`.
pub fn xy_tmhm_table() -> Vec<[u16; 3]> {
    let mut out = Vec::with_capacity(105);
    for (item_id, bit) in (328u16..=419)
        .zip(0usize..92)
        .chain((618u16..=620).zip(92usize..95))
        .chain((690u16..=694).zip(95usize..100))
        .chain((420u16..=424).zip(100usize..105))
    {
        out.push([item_id, XY_TMHM_MOVES[bit], bit as u16]);
    }
    out
}

static SPECIES_GROWTH: RwLock<[u8; MAX_XY_SPECIES + 1]> = RwLock::new([0; MAX_XY_SPECIES + 1]);
static SPECIES_BASE_STATS: RwLock<[[u8; 6]; MAX_XY_SPECIES + 1]> =
    RwLock::new([[50; 6]; MAX_XY_SPECIES + 1]);
static SPECIES_FIELD_MASK: RwLock<[u16; MAX_XY_SPECIES + 1]> = RwLock::new([0; MAX_XY_SPECIES + 1]);
static SPECIES_TM_MASK: RwLock<[[u8; 14]; MAX_XY_SPECIES + 1]> =
    RwLock::new([[0u8; 14]; MAX_XY_SPECIES + 1]);
static SPECIES_TYPES: RwLock<[[u8; 2]; MAX_XY_SPECIES + 1]> = RwLock::new([[0; 2]; MAX_XY_SPECIES + 1]);
static SPECIES_HEIGHTS_CM: RwLock<[u16; MAX_XY_SPECIES + 1]> = RwLock::new([0; MAX_XY_SPECIES + 1]);
static SPECIES_NAMES: RwLock<Vec<String>> = RwLock::new(Vec::new());
static MOVE_BASE_PP: RwLock<[u8; 622]> = RwLock::new([10; 622]);
static MOVE_NAMES: RwLock<Vec<String>> = RwLock::new(Vec::new());
static ZONE_ENCOUNTERS: RwLock<BTreeMap<u16, Vec<DexZoneSlot>>> = RwLock::new(BTreeMap::new());
static ZONE_NAMES: RwLock<Vec<String>> = RwLock::new(Vec::new());
static LOC_NAMES: RwLock<Vec<String>> = RwLock::new(Vec::new());
static ITEM_NAMES: RwLock<Vec<String>> = RwLock::new(Vec::new());

pub fn species_can_learn_tmhm(species: u16, tm_bit: usize) -> bool {
    let idx = species as usize;
    if !(1..=MAX_XY_SPECIES).contains(&idx) || tm_bit >= 105 {
        return false;
    }
    SPECIES_TM_MASK
        .read()
        .map(|m| (m[idx][tm_bit >> 3] & (1u8 << (tm_bit & 7))) != 0)
        .unwrap_or(false)
}

pub fn move_base_pp(move_id: u16) -> u8 {
    let idx = move_id as usize;
    if idx == 0 || idx >= 622 {
        return 10;
    }
    MOVE_BASE_PP
        .read()
        .map(|pp| pp[idx].max(1))
        .unwrap_or(10)
}

pub fn cached_move_name(move_id: u16) -> String {
    let idx = move_id as usize;
    if idx > 0 {
        if let Ok(guard) = MOVE_NAMES.read() {
            if let Some(n) = guard.get(idx).filter(|s| !s.is_empty()) {
                return n.clone();
            }
        }
    }
    format!("Move #{move_id}")
}

pub fn cached_loc_names() -> Vec<String> {
    LOC_NAMES.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn cached_item_names() -> Vec<String> {
    ITEM_NAMES.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn species_is_flying(species: u16) -> bool {
    let idx = species as usize;
    if !(1..=MAX_XY_SPECIES).contains(&idx) {
        return false;
    }
    let guard = SPECIES_TYPES.read().unwrap_or_else(|e| e.into_inner());
    let [t1, t2] = guard[idx];
    t1 == 2 || t2 == 2
}

pub fn species_height_cm(species: u16) -> u16 {
    let idx = species as usize;
    if !(1..=MAX_XY_SPECIES).contains(&idx) {
        return 0;
    }
    let guard = SPECIES_HEIGHTS_CM.read().unwrap_or_else(|e| e.into_inner());
    guard[idx]
}

pub fn species_name(species: u16) -> String {
    let idx = species as usize;
    if (1..=MAX_XY_SPECIES).contains(&idx) {
        let guard = SPECIES_NAMES.read().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = guard.get(idx).filter(|s| !s.is_empty()) {
            return n.clone();
        }
    }
    format!("#{species:03}")
}

pub fn cached_zone_encounters(zone_id: u16) -> Vec<DexZoneSlot> {
    ZONE_ENCOUNTERS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(&zone_id)
        .cloned()
        .unwrap_or_default()
}

/// Extracts the 9-bit Kalos field-move compatibility bitmask from `PersonalInfoXY` (`0x28..0x38`) and level-up moves.
pub fn extract_field_hm_mask(personal_slice: &[u8], learnset: &[[u16; 2]]) -> u16 {
    let mut mask = 0u16;
    if let Some(tmhm) = personal_slice.get(0x28..0x38) {
        for (bit_idx, out_bit) in [
            (100usize, FIELD_BIT_CUT),
            (101usize, FIELD_BIT_FLY),
            (102usize, FIELD_BIT_SURF),
            (103usize, FIELD_BIT_STRENGTH),
            (104usize, FIELD_BIT_WATERFALL),
            (93usize, FIELD_BIT_ROCK_SMASH),
            (27usize, FIELD_BIT_DIG),
            (69usize, FIELD_BIT_FLASH),
        ] {
            if (tmhm[bit_idx >> 3] & (1u8 << (bit_idx & 7))) != 0 {
                mask |= out_bit;
            }
        }
    }
    if learnset.iter().any(|pair| pair[1] == 230) {
        mask |= FIELD_BIT_SWEET_SCENT;
    }
    mask
}

/// Returns the cached 9-bit Kalos field-move compatibility mask (`FIELD_BIT_*`) for `species`.
pub fn species_field_hm_mask(species: u16) -> u16 {
    let idx = species as usize;
    if idx == 0 || idx > MAX_XY_SPECIES {
        return 0;
    }
    SPECIES_FIELD_MASK
        .read()
        .map(|m| m[idx])
        .unwrap_or(0)
}

/// Returns the cached Gen 6 EXP growth rate index (`0..=5`) for `species`, defaulting to Medium Fast (`0`).
pub fn species_growth_rate(species: u16) -> u8 {
    let idx = species as usize;
    if idx == 0 || idx > MAX_XY_SPECIES {
        return 0;
    }
    SPECIES_GROWTH
        .read()
        .map(|g| g[idx].min(5))
        .unwrap_or(0)
}

/// Returns the cached Gen 6 base stats `[HP, ATK, DEF, SPE, SPA, SPD]` for `species`.
pub fn species_base_stats(species: u16) -> [u8; 6] {
    let idx = species as usize;
    if idx == 0 || idx > MAX_XY_SPECIES {
        return [50; 6];
    }
    SPECIES_BASE_STATS
        .read()
        .map(|s| s[idx])
        .unwrap_or([50; 6])
}

/// Returns cached Kalos zone names keyed by zone index.
pub fn cached_zone_names() -> Vec<String> {
    ZONE_NAMES
        .read()
        .map(|z| z.clone())
        .unwrap_or_default()
}

/// Returns the highest level `1..=100` whose minimum EXP threshold does not exceed `exp`.
pub fn level_for_exp(growth: u8, exp: u32) -> u8 {
    let mut lv = 1u8;
    for next in 2..=100u8 {
        if min_exp_for_level(growth, next) <= exp {
            lv = next;
        } else {
            break;
        }
    }
    lv
}

/// Hardcore Nuzlocke Kalos Gym Ace + Champion level caps keyed by badge count (`0..=8`).
pub fn kalos_level_cap_for_badges(badges: u8) -> u8 {
    match badges {
        0 => 12, // Viola (Vivillon)
        1 => 25, // Grant (Tyrunt / Amaura)
        2 => 32, // Korrina (Hawlucha)
        3 => 34, // Ramos (Gogoat)
        4 => 37, // Clemont (Heliolisk)
        5 => 42, // Valerie (Sylveon)
        6 => 48, // Olympia (Meowstic)
        7 => 59, // Wulfric (Avalugg)
        _ => 68, // Diantha (Mega Gardevoir)
    }
}

/// Canonical Pokémon EXP threshold at `level` (`1..=100`) for growth rate (`0..=5`).
pub fn min_exp_for_level(growth: u8, level: u8) -> u32 {
    let l = level.min(100) as i64;
    if l <= 1 {
        return 0;
    }
    let n3 = l * l * l;
    let exp = match growth {
        // 0: Medium Fast (n^3)
        0 => n3,
        // 1: Erratic
        1 => {
            if l < 50 {
                (n3 * (100 - l)) / 50
            } else if l < 68 {
                (n3 * (150 - l)) / 100
            } else if l < 98 {
                (n3 * ((1911 - 10 * l) / 3)) / 500
            } else {
                (n3 * (160 - l)) / 100
            }
        }
        // 2: Fluctuating
        2 => {
            if l < 15 {
                (n3 * (((l + 1) / 3) + 24)) / 50
            } else if l < 36 {
                (n3 * (l + 14)) / 50
            } else {
                (n3 * ((l / 2) + 32)) / 50
            }
        }
        // 3: Medium Slow (6/5 n^3 - 15 n^2 + 100 n - 140)
        3 => (6 * n3) / 5 - 15 * l * l + 100 * l - 140,
        // 4: Fast (4 n^3 / 5)
        4 => (4 * n3) / 5,
        // 5: Slow (5 n^3 / 4)
        5 => (5 * n3) / 4,
        _ => n3,
    };
    exp.max(0) as u32
}

fn decode_tm_mask_hex(hex: &str) -> [u8; 14] {
    let mut out = [0u8; 14];
    let bytes = hex.as_bytes();
    for i in 0..14 {
        let Some(&hi) = bytes.get(i * 2) else { break };
        let Some(&lo) = bytes.get(i * 2 + 1) else { break };
        let h = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        };
        if let (Some(a), Some(b)) = (h(hi), h(lo)) {
            out[i] = (a << 4) | b;
        }
    }
    out
}

fn populate_species_cache(
    species: &[DexSpecies],
    moves: &[DexMove],
    zone_names: &[String],
    loc_names: &[String],
    zones: &[DexZone],
    item_names: &[String],
) {
    if let Ok(mut guard) = SPECIES_GROWTH.write() {
        for s in species {
            let idx = s.id as usize;
            if (1..=MAX_XY_SPECIES).contains(&idx) {
                guard[idx] = s.exp_growth.min(5);
            }
        }
    }
    if let Ok(mut guard) = SPECIES_BASE_STATS.write() {
        for s in species {
            let idx = s.id as usize;
            if (1..=MAX_XY_SPECIES).contains(&idx) {
                guard[idx] = s.stats;
            }
        }
    }
    if let Ok(mut guard) = SPECIES_FIELD_MASK.write() {
        for s in species {
            let idx = s.id as usize;
            if (1..=MAX_XY_SPECIES).contains(&idx) {
                guard[idx] = s.field_hm_mask;
            }
        }
    }
    if let Ok(mut guard) = SPECIES_TM_MASK.write() {
        for s in species {
            let idx = s.id as usize;
            if (1..=MAX_XY_SPECIES).contains(&idx) {
                guard[idx] = decode_tm_mask_hex(&s.tm_mask);
            }
        }
    }
    if let Ok(mut guard) = MOVE_BASE_PP.write() {
        for m in moves {
            let idx = m.id as usize;
            if (1..622).contains(&idx) && m.pp > 0 {
                guard[idx] = m.pp;
            }
        }
    }
    if let Ok(mut guard) = MOVE_NAMES.write() {
        if guard.len() < 622 {
            guard.resize(622, String::new());
        }
        for m in moves {
            let idx = m.id as usize;
            if (1..622).contains(&idx) && !m.name.is_empty() {
                guard[idx] = m.name.clone();
            }
        }
    }
    if let Ok(mut guard) = SPECIES_TYPES.write() {
        for s in species {
            let idx = s.id as usize;
            if (1..=MAX_XY_SPECIES).contains(&idx) {
                guard[idx] = [s.t1, s.t2];
            }
        }
    }
    if let Ok(mut guard) = SPECIES_HEIGHTS_CM.write() {
        for s in species {
            let idx = s.id as usize;
            if (1..=MAX_XY_SPECIES).contains(&idx) {
                guard[idx] = s.height_cm;
            }
        }
    }
    if let Ok(mut guard) = SPECIES_NAMES.write() {
        if guard.len() <= MAX_XY_SPECIES {
            guard.resize(MAX_XY_SPECIES + 1, String::new());
        }
        for s in species {
            let idx = s.id as usize;
            if (1..=MAX_XY_SPECIES).contains(&idx) && !s.name.is_empty() {
                guard[idx] = s.name.clone();
            }
        }
    }
    if let Ok(mut guard) = ZONE_ENCOUNTERS.write() {
        guard.clear();
        for z in zones {
            guard.insert(z.id, z.slots.clone());
        }
    }
    if let Ok(mut guard) = ZONE_NAMES.write() {
        *guard = zone_names.to_vec();
    }
    if let Ok(mut guard) = LOC_NAMES.write() {
        *guard = loc_names.to_vec();
    }
    if !item_names.is_empty() {
        if let Ok(mut guard) = ITEM_NAMES.write() {
            *guard = item_names.to_vec();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DexZoneSlot {
    pub method: String,
    pub sp: u16,
    pub min: u8,
    pub max: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DexZone {
    pub id: u16,
    pub loc: String,
    pub slots: Vec<DexZoneSlot>,
}

pub fn gametext_path_for_3ds_lang(lang: u8) -> &'static str {
    match lang {
        0 => "a/0/7/3", // Japanese (Kanji / Standard)
        1 => "a/0/7/4", // English
        2 => "a/0/7/5", // French
        3 => "a/0/7/7", // German
        4 => "a/0/7/6", // Italian
        5 => "a/0/7/8", // Spanish
        7 => "a/0/7/9", // Korean
        _ => "a/0/7/4", // Default English
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DexCache {
    pub schema_version: u32,
    pub title_id: String,
    pub language: u8,
    pub trade_evo_fixes: bool,
    pub catch_em_all: bool,
    pub abilities: Vec<String>,
    pub items: Vec<String>,
    #[serde(default)]
    pub item_descs: Vec<String>,
    #[serde(default)]
    pub move_descs: Vec<String>,
    pub zone_names: Vec<String>,
    #[serde(default)]
    pub loc_names: Vec<String>,
    pub moves: Vec<DexMove>,
    #[serde(default)]
    pub tm_moves: Vec<[u16; 3]>,
    pub species: Vec<DexSpecies>,
    pub zones: Vec<DexZone>,
}

/// Strict dsdecmp-flavor LZ-0x11 decompressor matching pk3DS; returns `None` to keep raw bytes on mismatch.
pub fn try_decompress_lz11(input: &[u8]) -> Option<Vec<u8>> {
    if input.first() != Some(&0x11) || input.len() < 4 {
        return None;
    }
    let mut size = (input[1] as usize) | ((input[2] as usize) << 8) | ((input[3] as usize) << 16);
    let mut i = 4usize;
    if size == 0 {
        if input.len() < 8 {
            return None;
        }
        size = (input[4] as usize)
            | ((input[5] as usize) << 8)
            | ((input[6] as usize) << 16)
            | ((input[7] as usize) << 24);
        i = 8;
    }
    if size == 0 || size > (16 << 20) {
        return None;
    }

    let mut out = Vec::with_capacity(size.min(1 << 20));
    let mut flags = 0u8;
    let mut mask = 0u8;
    while out.len() < size {
        if mask == 0 {
            flags = *input.get(i)?;
            i += 1;
            mask = 0x80;
        }
        let bit_set = (flags & mask) != 0;
        mask >>= 1;
        if !bit_set {
            out.push(*input.get(i)?);
            i += 1;
            continue;
        }
        let b0 = *input.get(i)?;
        let (len, disp, advance) = match b0 >> 4 {
            0 => {
                let b1 = *input.get(i + 1)?;
                let b2 = *input.get(i + 2)?;
                (
                    (((b0 & 0xF) as usize) << 4 | (b1 >> 4) as usize) + 0x11,
                    (((b1 & 0xF) as usize) << 8 | b2 as usize) + 1,
                    3,
                )
            }
            1 => {
                let b1 = *input.get(i + 1)?;
                let b2 = *input.get(i + 2)?;
                let b3 = *input.get(i + 3)?;
                (
                    (((b0 & 0xF) as usize) << 12 | (b1 as usize) << 4 | (b2 >> 4) as usize) + 0x111,
                    (((b2 & 0xF) as usize) << 8 | b3 as usize) + 1,
                    4,
                )
            }
            s => (
                (s as usize) + 1,
                (((b0 & 0xF) as usize) << 8 | (*input.get(i + 1)?) as usize) + 1,
                2,
            ),
        };
        i += advance;
        if disp > out.len() || len == 0 || out.len() + len > size + 0x1000 {
            return None;
        }
        let pos = out.len() - disp;
        for k in 0..len {
            let b = out[pos + k];
            out.push(b);
        }
    }
    if input.len().saturating_sub(i) > 7 {
        return None;
    }
    out.truncate(size);
    Some(out)
}

fn entry_decoded<'a>(garc: &'a [u8], index: &GarcIndex, entry: usize) -> Option<Cow<'a, [u8]>> {
    let raw = index.entry_slice(garc, entry)?;
    if let Some(dec) = try_decompress_lz11(raw) {
        Some(Cow::Owned(dec))
    } else {
        Some(Cow::Borrowed(raw))
    }
}

fn load_text_entry(garc: &[u8], index: &GarcIndex, entry: usize) -> Vec<String> {
    let Some(bytes) = entry_decoded(garc, index, entry) else {
        return Vec::new();
    };
    parse_text_file(&bytes).unwrap_or_default()
}

fn enc_method_label(slot: usize) -> &'static str {
    match slot {
        0..=11 => "Grass",
        12..=23 => "Yellow Flowers",
        24..=35 => "Purple Flowers",
        36..=47 => "Red Flowers",
        48..=59 => "Rough Terrain",
        60..=64 => "Surf",
        65..=69 => "Rock Smash",
        70..=72 => "Old Rod",
        73..=75 => "Good Rod",
        76..=78 => "Super Rod",
        _ => "Horde",
    }
}

#[derive(Default, Clone, Copy)]
struct MetaFlags {
    schema_version: u32,
    trade_evo_fixes: bool,
    catch_em_all: bool,
}

fn cache_path(data_dir: &Path, title_id: u64) -> PathBuf {
    data_dir
        .join("companion")
        .join(format!("{title_id:016X}"))
        .join("dex_cache.json")
}

fn hydrate_growth_from_cache_if_matching(path: &Path, cfg: &PokeZConfig, language: u8) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    #[derive(Deserialize)]
    struct GrowthEntry {
        id: u16,
        #[serde(default)]
        name: String,
        #[serde(default)]
        t1: u8,
        #[serde(default)]
        t2: u8,
        #[serde(default)]
        exp_growth: u8,
        #[serde(default)]
        field_hm_mask: u16,
        #[serde(default)]
        height_cm: u16,
        #[serde(default)]
        stats: [u8; 6],
        #[serde(default)]
        tm_mask: String,
    }
    #[derive(Deserialize)]
    struct HydrateMove {
        id: u16,
        #[serde(default)]
        name: String,
        #[serde(default)]
        pp: u8,
    }
    #[derive(Deserialize)]
    struct PartialCache {
        schema_version: u32,
        language: u8,
        trade_evo_fixes: bool,
        catch_em_all: bool,
        #[serde(default)]
        zone_names: Vec<String>,
        #[serde(default)]
        loc_names: Vec<String>,
        #[serde(default)]
        items: Vec<String>,
        #[serde(default)]
        moves: Vec<HydrateMove>,
        #[serde(default)]
        species: Vec<GrowthEntry>,
        #[serde(default)]
        zones: Vec<DexZone>,
    }
    let Ok(c) = serde_json::from_str::<PartialCache>(&text) else {
        return false;
    };
    let matches = c.schema_version == DEX_CACHE_SCHEMA_VERSION
        && c.language == language
        && c.trade_evo_fixes == cfg.trade_evo_fixes
        && c.catch_em_all == cfg.catch_em_all;
    if matches {
        if let Ok(mut guard) = SPECIES_GROWTH.write() {
            for s in &c.species {
                let idx = s.id as usize;
                if (1..=MAX_XY_SPECIES).contains(&idx) {
                    guard[idx] = s.exp_growth.min(5);
                }
            }
        }
        if let Ok(mut guard) = SPECIES_BASE_STATS.write() {
            for s in &c.species {
                let idx = s.id as usize;
                if (1..=MAX_XY_SPECIES).contains(&idx) && s.stats != [0; 6] {
                    guard[idx] = s.stats;
                }
            }
        }
        if let Ok(mut guard) = SPECIES_FIELD_MASK.write() {
            for s in &c.species {
                let idx = s.id as usize;
                if (1..=MAX_XY_SPECIES).contains(&idx) {
                    guard[idx] = s.field_hm_mask;
                }
            }
        }
        if let Ok(mut guard) = SPECIES_TM_MASK.write() {
            for s in &c.species {
                let idx = s.id as usize;
                if (1..=MAX_XY_SPECIES).contains(&idx) {
                    guard[idx] = decode_tm_mask_hex(&s.tm_mask);
                }
            }
        }
        if let Ok(mut guard) = MOVE_BASE_PP.write() {
            for m in &c.moves {
                let idx = m.id as usize;
                if (1..622).contains(&idx) && m.pp > 0 {
                    guard[idx] = m.pp;
                }
            }
        }
        if let Ok(mut guard) = MOVE_NAMES.write() {
            if guard.len() < 622 {
                guard.resize(622, String::new());
            }
            for m in &c.moves {
                let idx = m.id as usize;
                if (1..622).contains(&idx) && !m.name.is_empty() {
                    guard[idx] = m.name.clone();
                }
            }
        }
        if let Ok(mut guard) = SPECIES_TYPES.write() {
            for s in &c.species {
                let idx = s.id as usize;
                if (1..=MAX_XY_SPECIES).contains(&idx) {
                    guard[idx] = [s.t1, s.t2];
                }
            }
        }
        if let Ok(mut guard) = SPECIES_HEIGHTS_CM.write() {
            for s in &c.species {
                let idx = s.id as usize;
                if (1..=MAX_XY_SPECIES).contains(&idx) {
                    guard[idx] = s.height_cm;
                }
            }
        }
        if let Ok(mut guard) = SPECIES_NAMES.write() {
            if guard.len() <= MAX_XY_SPECIES {
                guard.resize(MAX_XY_SPECIES + 1, String::new());
            }
            for s in &c.species {
                let idx = s.id as usize;
                if (1..=MAX_XY_SPECIES).contains(&idx) && !s.name.is_empty() {
                    guard[idx] = s.name.clone();
                }
            }
        }
        if let Ok(mut guard) = ZONE_ENCOUNTERS.write() {
            guard.clear();
            for z in c.zones {
                guard.insert(z.id, z.slots);
            }
        }
        if let Ok(mut guard) = ZONE_NAMES.write() {
            *guard = c.zone_names;
        }
        if let Ok(mut guard) = LOC_NAMES.write() {
            *guard = c.loc_names;
        }
        if !c.items.is_empty() {
            if let Ok(mut guard) = ITEM_NAMES.write() {
                *guard = c.items;
            }
        }
    }
    matches
}

pub struct RawRomGarcs<'a> {
    pub gametext: &'a [u8],
    pub personal: &'a [u8],
    pub evolution: &'a [u8],
    pub levelup: &'a [u8],
    pub moves: &'a [u8],
    pub encdata: Option<&'a [u8]>,
    pub pokedex: Option<&'a [u8]>,
    pub a007_entry0: Option<&'a [u8]>,
}

/// Parses Pokémon X/Y's `a/1/3/9` entry `1` (`"TM"` container) to extract `(kalos_region, kalos_num)`
/// indexed by National Dex ID (`1..=721`), where `kalos_region` is `1=Central`, `2=Coastal`,
/// `3=Mountain`, or `0` for National-only Pokémon.
pub fn parse_kalos_regional_dex(raw_garc: &[u8]) -> Option<Vec<(u8, u16)>> {
    let idx = GarcIndex::parse(raw_garc).ok()?;
    let raw = entry_decoded(raw_garc, &idx, 1)?;
    if raw.len() < 24 || raw.get(0..2) != Some(b"TM".as_slice()) {
        return None;
    }
    let cnt = u16::from_le_bytes([raw[2], raw[3]]) as usize;
    if cnt < 4 {
        return None;
    }
    let read_off = |slot: usize| -> Option<usize> {
        let base = 4 + slot * 4;
        let b = raw.get(base..base + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let off2 = read_off(2)?;
    let off3 = read_off(3)?;
    let off4 = read_off(4)?;
    if !(off2 < off3 && off3 < off4 && off4 <= raw.len()) {
        return None;
    }
    let nums = &raw[off2..off3];
    let regs = &raw[off3..off4];
    let mut out = vec![(0u8, 0u16); MAX_XY_SPECIES + 1];
    for sp in 1..=MAX_XY_SPECIES {
        let Some(nb) = nums.get(sp * 2..sp * 2 + 2) else {
            break;
        };
        let Some(rb) = regs.get(sp * 2..sp * 2 + 2) else {
            break;
        };
        let num = u16::from_le_bytes([nb[0], nb[1]]);
        let reg = u16::from_le_bytes([rb[0], rb[1]]);
        if (1..=3).contains(&reg) && num > 0 && num != 0xFFFF {
            out[sp] = (reg as u8, num);
        }
    }
    Some(out)
}

fn resolve_parent_loc_name(zd: &[u8], ind: usize, loc_names: &[String], zone_id: usize) -> String {
    let name = zd.get(ind..ind + 2).and_then(|b| {
        let parent = (u16::from_le_bytes([b[0], b[1]]) & 0x03FF) as usize;
        loc_names
            .get(parent)
            .filter(|s| !s.is_empty())
            .or_else(|| loc_names.get(parent & !1).filter(|s| !s.is_empty()))
            .cloned()
    });
    name.unwrap_or_else(|| format!("Kalos Zone #{zone_id:03}"))
}

fn clean_dex_line(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_move_desc_table(lines: &[String]) -> bool {
    if !(600..=680).contains(&lines.len()) {
        return false;
    }
    let l1 = clean_dex_line(&lines[1]);
    let l52 = clean_dex_line(&lines[52]);
    l1.chars().count() >= 24
        && l52.chars().count() >= 24
        && l1.contains(' ')
        && l52.contains(' ')
}

fn find_move_descriptions(gametext: &[u8], text_idx: &GarcIndex) -> Vec<String> {
    let normalize = |lines: Vec<String>| -> Vec<String> {
        lines
            .into_iter()
            .take(640)
            .map(|s| clean_dex_line(&s))
            .collect()
    };

    if let Some(raw) = text_idx.entry_slice(gametext, TEXT_MOVE_DESCS) {
        if let Ok(lines) = parse_text_file(raw) {
            if is_move_desc_table(&lines) {
                return normalize(lines);
            }
        }
    }

    // Scan strictly AFTER TEXT_MOVES (entries 6/7 are Pokédex flavors with 722 lines!)
    let start = TEXT_MOVES + 1;
    let end = text_idx.entries().len().min(35);
    for entry_id in start..end {
        if entry_id == TEXT_MOVE_DESCS {
            continue;
        }
        let Some(raw) = text_idx.entry_slice(gametext, entry_id) else {
            continue;
        };
        let Ok(lines) = parse_text_file(raw) else {
            continue;
        };
        if is_move_desc_table(&lines) {
            return normalize(lines);
        }
    }
    Vec::new()
}

fn find_item_descriptions(gametext: &[u8], text_idx: &GarcIndex) -> Vec<String> {
    let start = 85usize;
    let end = text_idx.entries().len().min(125);
    for entry_id in start..end {
        if entry_id == TEXT_ITEMS {
            continue;
        }
        let Some(raw) = text_idx.entry_slice(gametext, entry_id) else {
            continue;
        };
        let Ok(lines) = parse_text_file(raw) else {
            continue;
        };
        if lines.len() < 710 {
            continue;
        }
        let l1 = clean_dex_line(&lines[1]);
        let l17 = clean_dex_line(&lines[17]);
        if l1.chars().count() >= 24
            && l17.chars().count() >= 24
            && l1.contains(' ')
            && l17.contains(' ')
        {
            return lines
                .into_iter()
                .take(760)
                .map(|s| clean_dex_line(&s))
                .collect();
        }
    }
    Vec::new()
}

fn find_dex_category_and_flavor(
    gametext: &[u8],
    text_idx: &GarcIndex,
    title_id: u64,
) -> (Vec<String>, Vec<String>) {
    let n_entries = text_idx.entries().len();
    let mut categories: Vec<String> = Vec::new();
    let mut flavor_tables: Vec<Vec<String>> = Vec::new();

    for entry_id in (0..n_entries.min(20)).chain(97..n_entries.min(170)) {
        let Some(raw) = text_idx.entry_slice(gametext, entry_id) else {
            continue;
        };
        let Ok(lines) = parse_text_file(raw) else {
            continue;
        };
        if lines.len() < 722 {
            continue;
        }
        let l1 = clean_dex_line(&lines[1]);
        let l25 = clean_dex_line(&lines[25]);
        if l1.is_empty() || l25.is_empty() {
            continue;
        }
        let len1 = l1.chars().count();
        let len25 = l25.chars().count();

        if len1 >= 38 && len25 >= 38 {
            flavor_tables.push(lines);
        } else if categories.is_empty()
            && len1 <= 36
            && len25 <= 36
            && !l1.contains('.')
            && !l25.contains('.')
            && (l1.contains("Pokémon")
                || l1.contains("Pokemon")
                || l25.contains("Pokémon")
                || (l1.split_whitespace().count() <= 3 && l25.split_whitespace().count() <= 3))
        {
            categories = lines;
        }
    }

    let flavor = if title_id == TITLE_POKEMON_Y && flavor_tables.len() >= 2 {
        flavor_tables.swap_remove(1)
    } else if !flavor_tables.is_empty() {
        flavor_tables.swap_remove(0)
    } else {
        Vec::new()
    };
    (categories, flavor)
}

/// Pure buffer-driven builder for `DexCache`, testable cleanly on host without an NCCH image.
pub fn extract_dex_cache_from_buffers(
    title_id: u64,
    language: u8,
    cfg: &PokeZConfig,
    rom: &RawRomGarcs<'_>,
) -> Result<DexCache, String> {
    let text_idx = GarcIndex::parse(rom.gametext)?;
    let move_names = load_text_entry(rom.gametext, &text_idx, TEXT_MOVES);
    let ability_names = load_text_entry(rom.gametext, &text_idx, TEXT_ABILITIES);
    let loc_names = load_text_entry(rom.gametext, &text_idx, TEXT_LOCATIONS);
    let species_names = load_text_entry(rom.gametext, &text_idx, TEXT_SPECIES);
    let item_names = load_text_entry(rom.gametext, &text_idx, TEXT_ITEMS);
    let move_descs = find_move_descriptions(rom.gametext, &text_idx);
    let item_descs = find_item_descriptions(rom.gametext, &text_idx);
    let (dex_categories, dex_flavors) =
        find_dex_category_and_flavor(rom.gametext, &text_idx, title_id);

    let personal_idx = GarcIndex::parse(rom.personal)?;
    let personal_count = personal_idx.entries().len();
    if personal_count == 0 {
        return Err("empty personal GARC".to_owned());
    }
    let last_personal = entry_decoded(rom.personal, &personal_idx, personal_count - 1);
    let combined_personal = last_personal
        .as_ref()
        .filter(|b| b.len() >= PERSONAL_SIZE * 2 && b.len() % PERSONAL_SIZE == 0)
        .map(|b| b.as_ref());

    let evo_idx = GarcIndex::parse(rom.evolution)?;
    let lvl_idx = GarcIndex::parse(rom.levelup)?;
    let move_idx = GarcIndex::parse(rom.moves)?;
    let kalos_map = rom.pokedex.and_then(parse_kalos_regional_dex);

    let max_species = MAX_XY_SPECIES.min(
        combined_personal
            .map(|t| t.len() / PERSONAL_SIZE)
            .unwrap_or(personal_count)
            .saturating_sub(1),
    );

    let mut zone_names = Vec::new();
    let mut zones = Vec::new();
    let mut species_zones: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
    if let Some(enc_garc) = rom.encdata {
        if let Ok(enc_idx) = GarcIndex::parse(enc_garc) {
            let n_entries = enc_idx.entries().len();
            let is_master_zonedata = |b: &[u8]| {
                !b.starts_with(b"ZO") && b.len() >= 56 && b.len() % 56 == 0
            };
            let zd_at_0 = entry_decoded(enc_garc, &enc_idx, 0).filter(|b| is_master_zonedata(b));
            let (zonedata, zo_start, zo_end) = if zd_at_0.is_some() {
                (zd_at_0, 1usize, n_entries)
            } else {
                let last = n_entries
                    .checked_sub(1)
                    .and_then(|i| entry_decoded(enc_garc, &enc_idx, i))
                    .filter(|b| is_master_zonedata(b));
                let end = if last.is_some() {
                    n_entries.saturating_sub(1)
                } else {
                    n_entries
                };
                (last, 0usize, end)
            };
            if let Some(zd) = zonedata.as_ref() {
                let zcount = zd.len() / 56;
                zone_names.reserve(zcount);
                for z in 0..zcount {
                    let ind = z * 56 + 0x1C;
                    zone_names.push(resolve_parent_loc_name(zd, ind, &loc_names, z));
                }
            }
            for e in zo_start..zo_end {
                let Some(ed_raw) = entry_decoded(enc_garc, &enc_idx, e) else {
                    continue;
                };
                if ed_raw.len() < 0x14 {
                    continue;
                }
                let off = u32::from_le_bytes([ed_raw[0x10], ed_raw[0x11], ed_raw[0x12], ed_raw[0x13]])
                    as usize
                    + 0x10;
                let Some(ed) = ed_raw.get(off..off + ENC_BYTES) else {
                    continue;
                };

                let zone_id = (e - zo_start) as u16;
                let loc_name = zonedata
                    .as_ref()
                    .map(|zd| resolve_parent_loc_name(zd, (zone_id as usize) * 56 + 0x1C, &loc_names, zone_id as usize))
                    .unwrap_or_else(|| format!("Kalos Zone #{zone_id:03}"));

                let mut merged: BTreeMap<(&'static str, u16), (u8, u8)> = BTreeMap::new();
                for slot in 0..ENC_SLOTS {
                    let s_off = slot * 4;
                    let word = u16::from_le_bytes([ed[s_off], ed[s_off + 1]]);
                    let sp = word & 0x7FF;
                    if sp == 0 {
                        continue;
                    }
                    let lo = ed[s_off + 2];
                    let hi = ed[s_off + 3];
                    let method = enc_method_label(slot);
                    merged
                        .entry((method, sp))
                        .and_modify(|(cur_lo, cur_hi)| {
                            *cur_lo = (*cur_lo).min(lo);
                            *cur_hi = (*cur_hi).max(hi);
                        })
                        .or_insert((lo, hi));
                }

                if merged.is_empty() {
                    continue;
                }
                let mut slots = Vec::with_capacity(merged.len());
                for ((method, sp), (min, max)) in merged {
                    species_zones.entry(sp).or_default().push(zone_id);
                    slots.push(DexZoneSlot {
                        method: method.to_owned(),
                        sp,
                        min,
                        max,
                    });
                }
                for zs in species_zones.values_mut() {
                    zs.dedup();
                }
                zones.push(DexZone {
                    id: zone_id,
                    loc: loc_name,
                    slots,
                });
            }
        }
    }

    let mut moves_out = Vec::with_capacity(move_idx.entries().len());
    for m_id in 1..move_idx.entries().len() {
        let Some(m_bytes) = entry_decoded(rom.moves, &move_idx, m_id) else {
            continue;
        };
        if m_bytes.len() < MOVE_SIZE {
            continue;
        }
        let name = move_names
            .get(m_id)
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Move #{m_id}"));
        moves_out.push(DexMove {
            id: m_id as u16,
            name,
            t: m_bytes[0x00],
            cat: m_bytes[0x02],
            pwr: m_bytes[0x03],
            acc: m_bytes[0x04],
            pp: m_bytes[0x05],
            tgt: m_bytes[0x14],
            dist: (m_bytes[0x21] & 0x08) != 0,
        });
    }

    let mut species_out = Vec::with_capacity(max_species);
    for sp in 1..=max_species {
        let p_owned;
        let p_slice: &[u8] = if let Some(table) = combined_personal {
            let start = sp * PERSONAL_SIZE;
            &table[start..start + PERSONAL_SIZE]
        } else {
            match entry_decoded(rom.personal, &personal_idx, sp) {
                Some(b) if b.len() >= PERSONAL_SIZE => {
                    p_owned = b.into_owned();
                    &p_owned[..PERSONAL_SIZE]
                }
                _ => continue,
            }
        };

        let mut evos = Vec::new();
        if let Some(evo_bytes) = entry_decoded(rom.evolution, &evo_idx, sp) {
            if evo_bytes.len() >= EVO_FILE_SIZE {
                for slot in 0..8 {
                    let off = slot * 6;
                    let m = u16::from_le_bytes([evo_bytes[off], evo_bytes[off + 1]]);
                    let a = u16::from_le_bytes([evo_bytes[off + 2], evo_bytes[off + 3]]);
                    let target = u16::from_le_bytes([evo_bytes[off + 4], evo_bytes[off + 5]]);
                    if m != 0 && target != 0 {
                        evos.push(DexEvo { sp: target, m, a });
                    }
                }
            }
        }

        let mut learnset = Vec::new();
        if let Some(lvl_bytes) = entry_decoded(rom.levelup, &lvl_idx, sp) {
            for chunk in lvl_bytes.chunks_exact(4) {
                if chunk == [0xFF, 0xFF, 0xFF, 0xFF] {
                    break;
                }
                let mv = u16::from_le_bytes([chunk[0], chunk[1]]);
                let lv = u16::from_le_bytes([chunk[2], chunk[3]]);
                if mv != 0 && mv != 0xFFFF {
                    learnset.push([lv, mv]);
                }
            }
        }

        let name = species_names
            .get(sp)
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Pokémon #{sp}"));
        let t1 = p_slice[0x06];
        let t2 = if p_slice[0x07] == t1 { 255 } else { p_slice[0x07] };
        let field_hm_mask = extract_field_hm_mask(p_slice, &learnset);
        let height_cm = u16::from_le_bytes([p_slice[0x24], p_slice[0x25]]);
        let weight_hg = u16::from_le_bytes([p_slice[0x26], p_slice[0x27]]);
        let form_count = p_slice[0x20].max(1);
        let gender_ratio = p_slice[0x12];
        let category = dex_categories
            .get(sp)
            .map(|s| clean_dex_line(s))
            .unwrap_or_default();
        let flavor = dex_flavors
            .get(sp)
            .map(|s| clean_dex_line(s))
            .unwrap_or_default();

        let (kalos_region, kalos_num) = kalos_map
            .as_ref()
            .and_then(|m| m.get(sp).copied())
            .unwrap_or((0, 0));
        let tm_mask = p_slice
            .get(0x28..0x36)
            .map(|bytes| {
                let mut s = String::with_capacity(28);
                for &b in bytes {
                    use std::fmt::Write;
                    let _ = write!(s, "{b:02x}");
                }
                s
            })
            .unwrap_or_default();
        let has_female = rom
            .a007_entry0
            .and_then(|e0| e0.get((sp - 1) * 4 + 3))
            .is_some_and(|&flg| (flg & 0x02) != 0);

        species_out.push(DexSpecies {
            id: sp as u16,
            name,
            t1,
            t2,
            stats: [
                p_slice[0x00],
                p_slice[0x01],
                p_slice[0x02],
                p_slice[0x03],
                p_slice[0x04],
                p_slice[0x05],
            ],
            abl: [p_slice[0x18], p_slice[0x19], p_slice[0x1A]],
            hatch: p_slice[0x13],
            catch_rate: p_slice[0x08],
            exp_growth: p_slice[0x15].min(5),
            field_hm_mask,
            category,
            flavor,
            height_cm,
            weight_hg,
            form_count,
            gender_ratio,
            kalos_region,
            kalos_num,
            tm_mask,
            has_female,
            evos,
            learnset,
            zones: species_zones.remove(&(sp as u16)).unwrap_or_default(),
        });
    }

    let capped_items: Vec<String> = item_names.into_iter().take(760).collect();
    populate_species_cache(&species_out, &moves_out, &zone_names, &loc_names, &zones, &capped_items);

    let _meta = MetaFlags {
        schema_version: DEX_CACHE_SCHEMA_VERSION,
        trade_evo_fixes: cfg.trade_evo_fixes,
        catch_em_all: cfg.catch_em_all,
    };

    Ok(DexCache {
        schema_version: _meta.schema_version,
        title_id: format!("{title_id:016X}"),
        language,
        trade_evo_fixes: _meta.trade_evo_fixes,
        catch_em_all: _meta.catch_em_all,
        abilities: ability_names.into_iter().take(200).collect(),
        items: capped_items,
        item_descs,
        move_descs,
        zone_names,
        loc_names,
        moves: moves_out,
        tm_moves: xy_tmhm_table(),
        species: species_out,
        zones,
    })
}

/// Extracts Pokédex/Move/Learnset/Habitat cache directly from active RomFS layers (after QoL patches).
pub fn build_and_cache_dex(title: &zakuro_fs::Title, data_dir: &Path, cfg: &PokeZConfig, language: u8) {
    let pid = title.program_id();
    if pid != TITLE_POKEMON_X && pid != TITLE_POKEMON_Y {
        return;
    }
    let out_path = cache_path(data_dir, pid);
    if hydrate_growth_from_cache_if_matching(&out_path, cfg, language) {
        return;
    }

    let gametext_path = gametext_path_for_3ds_lang(language);
    let gametext_opt = title
        .read_romfs_file(gametext_path)
        .or_else(|| title.read_romfs_file("a/0/7/4"))
        .or_else(|| title.read_romfs_file("a/0/7/2"));

    let (Some(gametext), Some(personal), Some(evolution), Some(levelup), Some(moves)) = (
        gametext_opt,
        title.read_romfs_file("a/2/1/8"),
        title.read_romfs_file("a/2/1/5"),
        title.read_romfs_file("a/2/1/4"),
        title.read_romfs_file("a/2/1/2"),
    ) else {
        log::warn!("DexCache: missing core X/Y GARCs in RomFS, skipping cache build");
        return;
    };
    let encdata = title.read_romfs_file("a/0/1/2");
    let pokedex = title.read_romfs_file("a/1/3/9");
    let a007_entry0 = title.romfs_file_location("a/0/0/7").and_then(|(img, start, len)| {
        let garc = img.data().get(start..start + len)?;
        let idx = GarcIndex::parse(garc).ok()?;
        let raw0 = idx.entry_slice(garc, 0)?;
        Some(try_decompress_lz11(raw0).unwrap_or_else(|| raw0.to_vec()))
    });
    let raw = RawRomGarcs {
        gametext: &gametext,
        personal: &personal,
        evolution: &evolution,
        levelup: &levelup,
        moves: &moves,
        encdata: encdata.as_deref(),
        pokedex: pokedex.as_deref(),
        a007_entry0: a007_entry0.as_deref(),
    };

    let cache = match extract_dex_cache_from_buffers(pid, language, cfg, &raw) {
        Ok(c) => c,
        Err(e) => {
            log::warn!("DexCache: failed to parse RomFS GARCs: {e}");
            return;
        }
    };

    if let Some(parent) = out_path.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            log::warn!("DexCache: mkdir failed: {e}");
            return;
        }
    }
    let tmp_path = out_path.with_extension("json.tmp");
    match serde_json::to_vec(&cache) {
        Ok(bytes) => {
            if let Err(e) = fs::write(&tmp_path, bytes) {
                log::warn!("DexCache: write tmp failed: {e}");
                return;
            }
            if let Err(e) = fs::rename(&tmp_path, &out_path) {
                let _ = fs::remove_file(&tmp_path);
                log::warn!("DexCache: rename failed: {e}");
            } else {
                log::info!(
                    "DexCache: wrote {} species, {} moves, {} zones -> {}",
                    cache.species.len(),
                    cache.moves.len(),
                    cache.zones.len(),
                    out_path.display()
                );
            }
        }
        Err(e) => log::warn!("DexCache: serialize failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::garc::tests::build_test_garc;
    use crate::pokexy_text::tests::build_test_text_file;

    #[test]
    fn extracts_dex_moves_evos_learnsets_and_zones() {
        let mut text_entries = vec![build_test_text_file(&["---"]); 102];
        text_entries[TEXT_MOVES] = build_test_text_file(&["---", "Pound", "Vine Whip"]);
        text_entries[TEXT_ABILITIES] = build_test_text_file(&["---", "Overgrow", "Chlorophyll"]);
        text_entries[TEXT_LOCATIONS] = build_test_text_file(&["---", "Route 2"]);
        text_entries[TEXT_SPECIES] = build_test_text_file(&["---", "Bulbasaur", "Ivysaur"]);
        text_entries[TEXT_ITEMS] = build_test_text_file(&["---", "Potion"]);

        let mut dex_flavor_x = vec!["A wild Pokémon description with many words to fill 722 entries."; 722];
        dex_flavor_x[1] = "A strange seed was planted on its\nback at birth. It grows with this Pokémon.";
        dex_flavor_x[52] = "Adores round objects. It wanders the streets on a nightly basis to look for dropped loose change.";
        text_entries[6] = build_test_text_file(&dex_flavor_x);
        let mut dex_flavor_y = vec!["Another wild Pokemon found across the Kalos region today."; 722];
        dex_flavor_y[1] = "For some time after its birth, it grows by gaining nourishment from the seed on its back.";
        dex_flavor_y[52] = "Adores round objects. It wanders the streets on a nightly basis to look for dropped loose change.";
        text_entries[7] = build_test_text_file(&dex_flavor_y);

        let mut move_desc_lines = vec!["A standard attack used during Pokémon battles."; 625];
        move_desc_lines[1] = "The target is physically pounded with a long tail or a foreleg, etc.";
        move_desc_lines[52] = "The target is attacked with small flames. This may also leave the target with a burn.";
        text_entries[14] = build_test_text_file(&move_desc_lines);

        let mut item_desc_lines = vec!["A useful item carried in the Trainer's Bag."; 720];
        item_desc_lines[1] = "The best Poké Ball with the ultimate level of performance.";
        item_desc_lines[17] = "A spray-type medicine for treating wounds. It restores HP by 20 points.";
        text_entries[95] = build_test_text_file(&item_desc_lines);

        let mut cat_lines = vec!["Unknown Pokémon"; 722];
        cat_lines[1] = "Seed Pokémon";
        cat_lines[25] = "Mouse Pokémon";
        text_entries[98] = build_test_text_file(&cat_lines);

        let mut flavor_x = vec!["A wild Pokemon found roaming across the Kalos region."; 722];
        flavor_x[1] = "A strange seed was planted on its\nback at birth. It grows with this Pokémon.";
        text_entries[99] = build_test_text_file(&flavor_x);

        let mut flavor_y = vec!["Another wild Pokemon found across the Kalos region today."; 722];
        flavor_y[1] = "For some time after its birth, it grows by gaining nourishment from the seed on its back.";
        text_entries[100] = build_test_text_file(&flavor_y);

        let text_refs: Vec<&[u8]> = text_entries.iter().map(Vec::as_slice).collect();
        let gametext = build_test_garc(&text_refs);

        // Combined personal table with 3 entries (0, Bulbasaur=1, Ivysaur=2)
        let mut ptable = vec![0u8; PERSONAL_SIZE * 3];
        let b = &mut ptable[PERSONAL_SIZE..PERSONAL_SIZE * 2];
        b[0x00..0x06].copy_from_slice(&[45, 49, 49, 45, 65, 65]);
        b[0x06] = 11; // Grass
        b[0x07] = 3; // Poison
        b[0x08] = 45;
        b[0x12] = 31; // 12.5% female
        b[0x13] = 20;
        b[0x18..0x1B].copy_from_slice(&[1, 1, 2]);
        b[0x20] = 2; // form count
        b[0x24..0x26].copy_from_slice(&70u16.to_le_bytes()); // 0.7 m
        b[0x26..0x28].copy_from_slice(&69u16.to_le_bytes()); // 6.9 kg
        let personal = build_test_garc(&[&[0u8; 4][..], &ptable[..]]);

        let mut evo1 = [0u8; EVO_FILE_SIZE];
        evo1[0..2].copy_from_slice(&4u16.to_le_bytes());
        evo1[2..4].copy_from_slice(&16u16.to_le_bytes());
        evo1[4..6].copy_from_slice(&2u16.to_le_bytes());
        let evolution = build_test_garc(&[&[0u8; EVO_FILE_SIZE][..], &evo1[..], &[0u8; EVO_FILE_SIZE][..]]);

        let mut lvl1 = Vec::new();
        lvl1.extend_from_slice(&1u16.to_le_bytes());
        lvl1.extend_from_slice(&1u16.to_le_bytes());
        lvl1.extend_from_slice(&2u16.to_le_bytes());
        lvl1.extend_from_slice(&7u16.to_le_bytes());
        lvl1.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
        let levelup = build_test_garc(&[&[0xFFu8; 4][..], &lvl1[..], &[0xFFu8; 4][..]]);

        let mut m1 = [0u8; MOVE_SIZE];
        m1[0x00] = 0; // Normal
        m1[0x02] = 1; // Physical
        m1[0x03] = 40;
        m1[0x04] = 100;
        m1[0x05] = 35;
        m1[0x14] = 5; // All adjacent foes
        m1[0x21] = 0x08; // Triple distance flag
        let moves = build_test_garc(&[&[0u8; MOVE_SIZE][..], &m1[..], &m1[..]]);

        let mut zonedata = vec![0u8; 56];
        zonedata[0x1C] = 1; // metlist[1] = "Route 2"
        let mut enc1_proper = vec![0u8; 0x20 + ENC_BYTES];
        enc1_proper[0x10..0x14].copy_from_slice(&0x10u32.to_le_bytes());
        enc1_proper[0x20..0x22].copy_from_slice(&1u16.to_le_bytes()); // Bulbasaur
        enc1_proper[0x22] = 3;
        enc1_proper[0x23] = 4;
        let encdata = build_test_garc(&[&zonedata[..], &enc1_proper[..]]);

        let cfg = PokeZConfig::default();
        assert_eq!(gametext_path_for_3ds_lang(1), "a/0/7/4");
        assert_eq!(gametext_path_for_3ds_lang(2), "a/0/7/5");
        let cache = extract_dex_cache_from_buffers(
            TITLE_POKEMON_X,
            1,
            &cfg,
            &RawRomGarcs {
                gametext: &gametext,
                personal: &personal,
                evolution: &evolution,
                levelup: &levelup,
                moves: &moves,
                encdata: Some(&encdata),
                pokedex: None,
                a007_entry0: None,
            },
        )
        .expect("extract dex cache");

        assert_eq!(cache.language, 1);
        assert_eq!(cache.zone_names, vec!["Route 2".to_owned()]);
        assert_eq!(
            cache.item_descs.get(17).map(String::as_str),
            Some("A spray-type medicine for treating wounds. It restores HP by 20 points.")
        );
        assert_eq!(
            cache.move_descs.get(52).map(String::as_str),
            Some("The target is attacked with small flames. This may also leave the target with a burn.")
        );
        assert_eq!(cache.moves[0].tgt, 5);
        assert!(cache.moves[0].dist);

        assert_eq!(cache.species.len(), 2);
        let bulba = &cache.species[0];
        assert_eq!(bulba.name, "Bulbasaur");
        assert_eq!(bulba.t1, 11);
        assert_eq!(bulba.t2, 3);
        assert_eq!(bulba.category, "Seed Pokémon");
        assert_eq!(
            bulba.flavor,
            "A strange seed was planted on its back at birth. It grows with this Pokémon."
        );
        assert_eq!(bulba.height_cm, 70);
        assert_eq!(bulba.weight_hg, 69);
        assert_eq!(bulba.form_count, 2);
        assert_eq!(bulba.gender_ratio, 31);
        assert_eq!(bulba.evos, vec![DexEvo { sp: 2, m: 4, a: 16 }]);
        assert_eq!(bulba.learnset, vec![[1, 1], [7, 2]]);
        assert_eq!(bulba.zones, vec![0]);
        assert_eq!(cache.zones.len(), 1);
        assert_eq!(cache.zones[0].loc, "Route 2");
        assert_eq!(cache.zones[0].slots[0].method, "Grass");
    }

    #[test]
    fn exp_curves_and_kalos_badge_caps_match_canonical_values() {
        assert_eq!(kalos_level_cap_for_badges(0), 12);
        assert_eq!(kalos_level_cap_for_badges(1), 25);
        assert_eq!(kalos_level_cap_for_badges(2), 32);
        assert_eq!(kalos_level_cap_for_badges(3), 34);
        assert_eq!(kalos_level_cap_for_badges(4), 37);
        assert_eq!(kalos_level_cap_for_badges(5), 42);
        assert_eq!(kalos_level_cap_for_badges(6), 48);
        assert_eq!(kalos_level_cap_for_badges(7), 59);
        assert_eq!(kalos_level_cap_for_badges(8), 68);

        for g in 0..=5 {
            assert_eq!(min_exp_for_level(g, 1), 0);
        }
        assert_eq!(min_exp_for_level(0, 100), 1_000_000);
        assert_eq!(min_exp_for_level(1, 100), 600_000);
        assert_eq!(min_exp_for_level(2, 100), 1_640_000);
        assert_eq!(min_exp_for_level(3, 100), 1_059_860);
        assert_eq!(min_exp_for_level(4, 100), 800_000);
        assert_eq!(min_exp_for_level(5, 100), 1_250_000);

        assert_eq!(min_exp_for_level(0, 12), 1728);
        assert_eq!(min_exp_for_level(3, 12), 973);

        for g in 0..=5u8 {
            for &lv in &[1u8, 5, 12, 37, 50, 99, 100] {
                let exp = min_exp_for_level(g, lv);
                assert_eq!(level_for_exp(g, exp), lv);
            }
        }
    }

    #[test]
    fn extracts_all_nine_field_move_bits_from_personal_and_learnset() {
        let mut p = [0u8; PERSONAL_SIZE];
        for bit in [27usize, 69, 93, 100, 101, 102, 103, 104] {
            p[0x28 + (bit >> 3)] |= 1u8 << (bit & 7);
        }
        let learnset_with_scent = [[1u16, 15], [14u16, 230]];
        let all = extract_field_hm_mask(&p, &learnset_with_scent);
        assert_eq!(
            all,
            FIELD_BIT_CUT
                | FIELD_BIT_FLY
                | FIELD_BIT_SURF
                | FIELD_BIT_STRENGTH
                | FIELD_BIT_WATERFALL
                | FIELD_BIT_ROCK_SMASH
                | FIELD_BIT_DIG
                | FIELD_BIT_FLASH
                | FIELD_BIT_SWEET_SCENT
        );
        assert_eq!(extract_field_hm_mask(&[0u8; PERSONAL_SIZE], &[[5, 52]]), 0);
    }

    #[test]
    fn real_rom_a139_parses_kalos_central_coastal_mountain_dex_numbers() {
        let rom_path = Path::new(
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds",
        );
        if !rom_path.is_file() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("open Pokemon X ROM");
        let a139 = title.read_romfs_file("a/1/3/9").expect("read a/1/3/9");
        let map = parse_kalos_regional_dex(&a139).expect("parse Kalos regional dex");
        assert_eq!(map.len(), MAX_XY_SPECIES + 1);

        let mut counts = [0usize; 4];
        for &(reg, _) in &map[1..=MAX_XY_SPECIES] {
            counts[reg as usize] += 1;
        }
        assert_eq!(counts[0], 264, "National-only count");
        assert_eq!(counts[1], 153, "Central Kalos count");
        assert_eq!(counts[2], 153, "Coastal Kalos count");
        assert_eq!(counts[3], 151, "Mountain Kalos count");

        assert_eq!(map[650], (1, 1)); // Chespin
        assert_eq!(map[1], (1, 80)); // Bulbasaur
        assert_eq!(map[721], (1, 153)); // Volcanion
        assert_eq!(map[425], (2, 1)); // Drifloon
        assert_eq!(map[146], (2, 153)); // Moltres
        assert_eq!(map[50], (3, 1)); // Diglett
        assert_eq!(map[150], (3, 151)); // Mewtwo
        assert_eq!(map[495], (0, 0)); // Snivy (National-only)
    }

    #[test]
    fn real_rom_move_descriptions_match_moves_not_pokedex() {
        let rom_path = Path::new(
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds",
        );
        if !rom_path.is_file() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("open Pokemon X ROM");
        let gametext = title.read_romfs_file("a/0/7/4").expect("read English a/0/7/4");
        let text_idx = GarcIndex::parse(&gametext).expect("parse GameText GARC");

        let move_descs = find_move_descriptions(&gametext, &text_idx);
        let (dex_categories, dex_flavors) =
            find_dex_category_and_flavor(&gametext, &text_idx, TITLE_POKEMON_X);

        let d1 = move_descs.get(1).expect("Pound move description");
        let d33 = move_descs.get(33).expect("Tackle move description");
        let d52 = move_descs.get(52).expect("Ember move description");
        let d145 = move_descs.get(145).expect("Bubble move description");

        assert!(d1.to_lowercase().contains("pounded"), "unexpected d1: {d1}");
        assert!(!d1.to_lowercase().contains("seed"), "d1 is pokedex entry: {d1}");
        assert!(d33.to_lowercase().contains("charges"), "unexpected d33: {d33}");
        assert!(!d33.to_lowercase().contains("venom"), "d33 is pokedex entry: {d33}");
        assert!(d52.to_lowercase().contains("flames"), "unexpected d52: {d52}");
        assert!(
            !d52.to_lowercase().contains("round objects"),
            "d52 is pokedex entry: {d52}"
        );
        assert!(d145.to_lowercase().contains("bubbles"), "unexpected d145: {d145}");
        assert!(
            !d145.to_lowercase().contains("thunderclouds"),
            "d145 is pokedex entry: {d145}"
        );

        assert_eq!(dex_categories.get(1).map(String::as_str), Some("Seed Pokémon"));
        let f52 = dex_flavors.get(52).expect("Meowth dex flavor");
        assert!(f52.to_lowercase().contains("round objects"), "unexpected f52: {f52}");
    }

    #[test]
    fn real_rom_moves_extract_target_scopes_and_distance_flag() {
        let rom_path = Path::new(
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds",
        );
        if !rom_path.is_file() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("open Pokemon X ROM");
        let moves = title.read_romfs_file("a/2/1/2").expect("read a/2/1/2");
        let move_idx = GarcIndex::parse(&moves).expect("parse move GARC");

        let read_mv = |id: usize| -> (u8, bool) {
            let b = entry_decoded(&moves, &move_idx, id).expect("move entry");
            assert!(b.len() >= MOVE_SIZE);
            (b[0x14], (b[0x21] & 0x08) != 0)
        };

        assert_eq!(read_mv(33), (0, false)); // Tackle: Single adj
        assert_eq!(read_mv(45).0, 5); // Growl: All adj foes
        assert_eq!(read_mv(57).0, 4); // Surf: All adj
        assert_eq!(read_mv(270).0, 2); // Helping Hand: 1 ally
        assert_eq!(read_mv(367).0, 1); // Acupressure: Ally or self
        assert_eq!(read_mv(526).0, 7); // Work Up: Self
        assert_eq!(read_mv(195).0, 8); // Perish Song: All on field
        assert_eq!(read_mv(240).0, 10); // Rain Dance: Entire field
        assert_eq!(read_mv(446).0, 11); // Stealth Rock: Foe side
        assert_eq!(read_mv(366).0, 12); // Tailwind: User side
        assert_eq!(read_mv(399), (0, true)); // Dark Pulse: Single + Triple distance flag
    }

    #[test]
    fn real_rom_tmhm_table_and_female_model_flags() {
        let rom_path = Path::new(
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds",
        );
        if !rom_path.is_file() {
            return;
        }
        let table = xy_tmhm_table();
        assert_eq!(table.len(), 105);
        for &[item_id, move_id, tm_bit] in &table {
            let (resolved_bit, resolved_move) =
                xy_tmhm_info_for_item(item_id).expect("item_id must map to TM/HM");
            assert_eq!(resolved_bit as u16, tm_bit);
            assert_eq!(resolved_move, move_id);
            assert_eq!(XY_TMHM_MOVES[resolved_bit], move_id);
        }
        assert_eq!(xy_tmhm_info_for_item(328), Some((0, 468))); // TM01 Hone Claws
        assert_eq!(xy_tmhm_info_for_item(410), Some((82, 611))); // TM83 Infestation
        assert_eq!(xy_tmhm_info_for_item(618), Some((92, 528))); // TM93 Wild Charge
        assert_eq!(xy_tmhm_info_for_item(619), Some((93, 249))); // TM94 Rock Smash
        assert_eq!(xy_tmhm_info_for_item(694), Some((99, 590))); // TM100 Confide
        assert_eq!(xy_tmhm_info_for_item(420), Some((100, 15))); // HM01 Cut
        assert_eq!(xy_tmhm_info_for_item(422), Some((102, 57))); // HM03 Surf

        let title = zakuro_fs::Title::load(rom_path).expect("open Pokemon X ROM");
        let tmp_dir = std::path::PathBuf::from("/tmp/pokexy_dex_tm_female_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let _ = std::fs::create_dir_all(&tmp_dir);
        build_and_cache_dex(
            &title,
            &tmp_dir,
            &crate::pokexy_config::PokeZConfig::default(),
            0,
        );
        let out_path = cache_path(&tmp_dir, title.program_id());
        let cache: DexCache =
            serde_json::from_slice(&std::fs::read(&out_path).expect("read cached dex json"))
                .expect("parse dex cache");
        assert_eq!(cache.tm_moves.len(), 105);
        assert_eq!(cache.tm_moves, table);

        // Verify PersonalInfoXY TM/HM bits from a/2/1/8 match cached hex masks and move names exist
        let personal = title.read_romfs_file("a/2/1/8").expect("read a/2/1/8");
        let p_idx = GarcIndex::parse(&personal).expect("parse a/2/1/8");
        for sp_id in [3u16, 6, 25, 450, 521, 592, 593, 663, 668, 678] {
            let sp = cache
                .species
                .iter()
                .find(|s| s.id == sp_id)
                .expect("species present in dex cache");
            let pb = entry_decoded(&personal, &p_idx, sp_id as usize).expect("Personal entry");
            assert!(pb.len() >= PERSONAL_SIZE);
            let raw_hex: String = pb[0x28..0x28 + 14]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            assert_eq!(sp.tm_mask, raw_hex, "tm_mask mismatch for #{sp_id:03}");
        }
        // Female model dimorphism flags from a/0/0/7 entry 0
        for sp_id in [668u16, 521, 592, 593, 450, 3, 25, 678] {
            let sp = cache.species.iter().find(|s| s.id == sp_id).unwrap();
            assert!(sp.has_female, "#{sp_id:03} should have has_female=true");
        }
        for sp_id in [6u16, 663] {
            let sp = cache.species.iter().find(|s| s.id == sp_id).unwrap();
            assert!(!sp.has_female, "#{sp_id:03} should have has_female=false");
        }
        // PersonalInfoXY TM/HM bit compatibility verification
        assert!(species_can_learn_tmhm(6, 100)); // Charizard HM01 Cut
        assert!(species_can_learn_tmhm(6, 101)); // Charizard HM02 Fly
        assert!(species_can_learn_tmhm(658, 102)); // Greninja HM03 Surf
        assert!(!species_can_learn_tmhm(668, 102)); // Pyroar cannot Surf
        assert!(!species_can_learn_tmhm(129, 99)); // Magikarp cannot Confide
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn real_rom_kalos_zones_and_encounter_counts() {
        let rom_path = Path::new(
            "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds",
        );
        if !rom_path.is_file() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("open Pokemon X ROM");
        let tmp_dir = std::path::PathBuf::from("/tmp/pokexy_dex_zones_audit");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let _ = std::fs::create_dir_all(&tmp_dir);
        build_and_cache_dex(
            &title,
            &tmp_dir,
            &crate::pokexy_config::PokeZConfig::default(),
            1,
        );
        let out_path = cache_path(&tmp_dir, title.program_id());
        let cache: DexCache =
            serde_json::from_slice(&std::fs::read(&out_path).expect("read cached dex json"))
                .expect("parse dex cache");

        let mut by_loc: BTreeMap<String, Vec<(u16, usize)>> = BTreeMap::new();
        for z in &cache.zones {
            let mut uniq: Vec<u16> = z.slots.iter().map(|s| s.sp).collect();
            uniq.sort_unstable();
            uniq.dedup();
            by_loc.entry(z.loc.clone()).or_default().push((z.id, uniq.len()));
        }
        assert!(!by_loc.contains_key("Route 1"), "Route 1 has no wild spawns");
        for r in 2..=22u8 {
            let key = format!("Route {r}");
            let entries = by_loc
                .get(&key)
                .unwrap_or_else(|| panic!("missing encounter zone for {key}"));
            assert_eq!(entries.len(), 1, "expected 1 encounter zone for {key}, got {entries:?}");
            assert!(entries[0].1 > 0, "expected wild slots for {key}");
        }
        assert_eq!(by_loc.get("Santalune Forest").map(Vec::len), Some(1));
        assert_eq!(by_loc.get("Azure Bay").map(Vec::len), Some(1));
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
