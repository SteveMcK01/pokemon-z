//! Boot-time RomFS GARC builder & patcher for:
//! 1. **3D Pokémon Grayscale Custom Boy** (Forest Green beanie `hatknit`, Charcoal/Navy-Black
//!    hoodie w/ white drawstrings `topssweat`/`hoodie`, across battle & overworld dress-up GARCs).
//! 2. **3D Skateboard replacing the Bicycle** (in-place procedural 3D Skateboard BCH mesh + 4-quadrant
//!    material atlas + English GameText/StoryText `Bicycle` -> `Skateboard` replacement).

use crate::garc::{self, GarcIndex};
use crate::pokexy_bch;
use crate::pokexy_config::PokeZConfig;
use crate::pokexy_text;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::RwLock;
use zakuro_fs::Title;

const MAX_GARC_SCAN_BYTES: usize = 64 * 1024 * 1024;

/// Candidate Pokémon X/Y RomFS GARC paths housing overworld entities, player/dress-up BCHs,
/// and trainer models (skipped cleanly if absent or > 64 MiB).
const CANDIDATE_MODEL_GARCS: &[&str] = &[
    "a/0/2/1", // Overworld entity models (MM BCH — includes player overworld & Bicycle!)
    "a/0/2/2",
    "a/0/8/8", // Battle/Boutique trainer dress-up clothing BCHs
    "a/0/8/9", // Player trainer models / battle skeletons & outfits
    "a/0/9/0",
    "a/0/9/1",
    "a/0/9/2",
    "a/0/9/3",
    "a/0/1/5",
    "a/0/1/6",
    "a/0/2/0",
    "a/0/2/3",
    "a/0/8/5",
    "a/0/8/6",
    "a/0/8/7",
];

#[derive(Debug, Clone, Default, Serialize)]
pub struct CustomAssetsStatus {
    pub custom_boy_enabled: bool,
    pub skateboard_enabled: bool,
    pub custom_boy_textures_patched: usize,
    pub custom_boy_garcs_patched: usize,
    pub skateboard_models_patched: usize,
    pub skateboard_texts_patched: usize,
    pub follower_status: String,
    pub wild_status: String,
    pub sprite_status: String,
}

static STATUS: RwLock<Option<CustomAssetsStatus>> = RwLock::new(None);
static ACTIVE_SKATEBOARD_STYLE: RwLock<Option<pokexy_bch::SkateboardStyle>> = RwLock::new(None);

pub fn active_skateboard_style() -> Option<pokexy_bch::SkateboardStyle> {
    *ACTIVE_SKATEBOARD_STYLE
        .read()
        .unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
pub fn set_active_skateboard_style_for_test(style: Option<pokexy_bch::SkateboardStyle>) {
    *ACTIVE_SKATEBOARD_STYLE
        .write()
        .unwrap_or_else(|e| e.into_inner()) = style;
}

pub fn status_json() -> String {
    let guard = STATUS.read().unwrap_or_else(|e| e.into_inner());
    let mut st = guard.clone().unwrap_or_default();
    st.follower_status = crate::pokexy_follower::status_summary();
    st.wild_status = crate::pokexy_wild::status_summary();
    st.sprite_status = crate::pokexy_sprites::status_summary();
    serde_json::to_string(&st).unwrap_or_else(|_| "{}".to_owned())
}

/// Scans XY clothing/overworld GARCs & English GameText/StoryText using zero-copy RomFS slices
/// and returns `(romfs_path, patched_garc_bytes)` overrides ready for `Title::lay_mods_and_memory`.
pub fn apply_custom_boy_and_skateboard(title: &Title, cfg: &PokeZConfig) -> Vec<(String, Vec<u8>)> {
    *ACTIVE_SKATEBOARD_STYLE
        .write()
        .unwrap_or_else(|e| e.into_inner()) = cfg.skateboard_mode.then_some(pokexy_bch::SkateboardStyle {
        board_color: cfg.skateboard_board_color,
        wheel_color: cfg.skateboard_wheel_color,
    });
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut status = CustomAssetsStatus {
        custom_boy_enabled: cfg.grayscale_custom_boy,
        skateboard_enabled: cfg.skateboard_mode,
        ..CustomAssetsStatus::default()
    };

    if !cfg.grayscale_custom_boy && !cfg.skateboard_mode {
        *STATUS.write().unwrap_or_else(|e| e.into_inner()) = Some(status);
        return out;
    }

    // 1. Replace Bicycle / Bike / Cycling terminology in English GameText (a/0/7/4) & StoryText (a/0/8/2)
    if cfg.skateboard_mode {
        for text_garc_path in ["a/0/7/4", "a/0/8/2"] {
            if let Some(garc_bytes) = title.romfs_file_slice(text_garc_path) {
                match pokexy_text::patch_garc_skateboard_text(garc_bytes) {
                    Ok(Some((rebuilt, n_files))) => {
                        log::info!(
                            "Skateboard Text: patched {n_files} TextFile entries in {text_garc_path}"
                        );
                        status.skateboard_texts_patched += n_files;
                        out.push((text_garc_path.to_owned(), rebuilt));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        log::warn!("Skateboard Text skipped {text_garc_path}: {e}");
                    }
                }
            }
        }
    }

    // 2. Scan candidate model/dress-up GARCs for Grayscale Custom Boy textures & Bicycle BCH meshes
    for &garc_path in CANDIDATE_MODEL_GARCS {
        let Some(garc_bytes) = title.romfs_file_slice(garc_path) else {
            continue;
        };
        if garc_bytes.len() > MAX_GARC_SCAN_BYTES {
            continue;
        }
        let Ok(index) = GarcIndex::parse(garc_bytes) else {
            continue;
        };

        let mut replacements: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
        let mut garc_boy_hits = 0usize;
        let mut garc_sk8_hits = 0usize;

        for (ei, entry_meta) in index.entries().iter().enumerate() {
            if entry_meta.len == 0 || entry_meta.len > 6 * 1024 * 1024 {
                continue;
            }
            let Some(slice) = index.entry_slice(garc_bytes, ei) else {
                continue;
            };
            // Quick filter before inspecting entry: BCH\0, LZ11 (0x11), or 2-uppercase GF container
            let looks_relevant = slice.starts_with(b"BCH\0")
                || slice.first() == Some(&0x11)
                || (slice.len() >= 12
                    && slice[0].is_ascii_uppercase()
                    && slice[1].is_ascii_uppercase());
            if !looks_relevant {
                continue;
            }

            let sk8_style = pokexy_bch::SkateboardStyle {
                board_color: cfg.skateboard_board_color,
                wheel_color: cfg.skateboard_wheel_color,
            };
            if let Some((new_bytes, tex_names, sk8_hit)) = pokexy_bch::process_garc_entry(
                slice,
                cfg.grayscale_custom_boy,
                cfg.skateboard_mode,
                sk8_style,
            ) {
                if !tex_names.is_empty() {
                    garc_boy_hits += tex_names.len();
                    log::info!(
                        "Custom Boy 3D: {garc_path}[{ei}] recolored {:?}",
                        tex_names
                    );
                }
                if sk8_hit {
                    garc_sk8_hits += 1;
                    log::info!(
                        "Skateboard 3D: {garc_path}[{ei}] replaced Bicycle mesh with 3D Skateboard"
                    );
                }
                replacements.insert(ei, new_bytes);
            }
        }

        if !replacements.is_empty() {
            match garc::rebuild_garc_with_replacements(garc_bytes, &replacements) {
                Ok(rebuilt) => {
                    if garc_boy_hits > 0 {
                        status.custom_boy_garcs_patched += 1;
                        status.custom_boy_textures_patched += garc_boy_hits;
                    }
                    status.skateboard_models_patched += garc_sk8_hits;
                    out.push((garc_path.to_owned(), rebuilt));
                }
                Err(e) => log::warn!("Custom Boy / Skateboard rebuild failed for {garc_path}: {e}"),
            }
        }
    }

    log::info!(
        "Custom Assets Summary: {} boy textures ({} GARCs), {} 3D skateboard model(s), {} text files",
        status.custom_boy_textures_patched,
        status.custom_boy_garcs_patched,
        status.skateboard_models_patched,
        status.skateboard_texts_patched
    );

    *STATUS.write().unwrap_or_else(|e| e.into_inner()) = Some(status);
    out
}
