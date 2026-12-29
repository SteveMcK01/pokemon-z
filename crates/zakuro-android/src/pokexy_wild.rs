//! Roaming 3D Overworld Wild Pokémon controller (`Phase 4C`) — all 721 Gen 1–6 Pokémon.
//!
//! Spawns animated wild Pokémon on matching live Kalos Cartography habitat tiles (tall grass,
//! yellow/purple/red flowers, rough cave/sand terrain, and Surf water with Flying-type hover vs
//! partial submersion), scales effective spawn density by available habitat space, syncs live Shiny
//! Odds Multiplier, triggers battles cleanly on physical contact, and emits `WildEncounterCommand`
//! to `PokeZPatcher` (`DllField.cro` / `.text` + live `ZO` table sync).

use crate::garc::GarcIndex;
use crate::pokexy_anim::{NativeGrassAnimator, PokemonAnimator};
use crate::pokexy_bch::decompress_lz11;
use crate::pokexy_config::PokeZConfig;
use crate::pokexy_dex::{self, DexZoneSlot};
use crate::pokexy_live::SituationPose;
use crate::pokexy_map;
use crate::pokexy_models::PokemonModelLibrary;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, OnceLock, RwLock};
use zakuro_fs::Title;
use zakuro_gpu::scene3d::{Scene3DInstance, Scene3DModel, Scene3DSubMesh, Scene3DTexture};

const TILE_SIZE: f32 = 18.0;
const TILE_HALF: f32 = 9.0;
/// `EffectEncKusa` quadrant offsets relative to tile center (`DllField.cro:0x49E08/0x49E0C = ±4.5f`).
const KUSA_QUAD_CENTERS: [[f32; 2]; 4] = [[-4.5, -4.5], [4.5, -4.5], [-4.5, 4.5], [4.5, 4.5]];
const KUSA_RADIUS_STEP_IN: f32 = 6.0;
const KUSA_RADIUS_BRUSH: f32 = 10.0;
/// Native 30 Hz grass clip advancement per 60 FPS emulator frame.
const KUSA_ANIM_STEP: f32 = 0.5;
const NATIVE_GRASS_MODEL_SCALE: f32 = 0.50;
const MAX_DISTURBED_GRASS_TILES: usize = 24;
const MIN_PLAYER_SPAWN_DIST: f32 = 54.0;
const MIN_WILD_SEPARATION: f32 = 54.0;
const CONTACT_TRIGGER_DIST: f32 = 19.0;
const APPROACH_PREARM_DIST: f32 = 30.0;
const APPROACH_MIN_SPEED: f32 = 0.35;
const APPROACH_MIN_COS: f32 = 0.70;
const APPROACH_MAX_PERP: f32 = 14.5;
const ENGAGE_CANCEL_DIST: f32 = 26.0;
const CONTACT_NUDGE_DELAY_FRAMES: u32 = 2;
const CONTACT_NUDGE_MAX_FRAMES: u32 = 45;
const MAX_PATCH_BFS_TILES: usize = 160;
const OFFSCREEN_DESPAWN_DIST: f32 = 175.0; // ~9.7 tiles, outside Kalos camera viewport
const OFFSCREEN_GRACE_FRAMES: u32 = 420; // ~7 seconds at 60 FPS
const HARD_DESPAWN_DIST: f32 = 340.0; // ~18.9 tiles immediate far cleanup
const WILD_TTL_MIN_FRAMES: u32 = 2700; // ~45s at 60 FPS
const WILD_TTL_SPAN_FRAMES: u32 = 900; // 45..=60s randomized natural lifetime
const SHINY_TTL_FRAMES: u32 = 10_800; // ~3m (also protected while on screen)
const SPAWN_COOLDOWN_FRAMES: u32 = 25;
const POST_BATTLE_COOLDOWN_FRAMES: u32 = 150;
const TRIGGER_TTL_FRAMES: u32 = 120;
const WANDER_SPEED: f32 = 0.42;

static WILD_STATUS: RwLock<String> = RwLock::new(String::new());

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveWildPose {
    pub id: u32,
    pub species: u16,
    pub tile_x: f32,
    pub tile_y: f32,
    pub is_shiny: bool,
}

#[cfg(not(test))]
static LIVE_WILDS: RwLock<(i32, Vec<LiveWildPose>)> = RwLock::new((-1, Vec::new()));

#[cfg(test)]
thread_local! {
    static TEST_LIVE_WILDS: std::cell::RefCell<(i32, Vec<LiveWildPose>)> =
        const { std::cell::RefCell::new((-1, Vec::new())) };
}

fn set_live_wilds(zone: i32, poses: Vec<LiveWildPose>) {
    #[cfg(not(test))]
    {
        *LIVE_WILDS.write().unwrap_or_else(|e| e.into_inner()) = (zone, poses);
    }
    #[cfg(test)]
    {
        TEST_LIVE_WILDS.with(|cell| *cell.borrow_mut() = (zone, poses));
    }
}

fn with_live_wilds<R>(f: impl FnOnce(&(i32, Vec<LiveWildPose>)) -> R) -> R {
    #[cfg(not(test))]
    {
        let guard = LIVE_WILDS.read().unwrap_or_else(|e| e.into_inner());
        f(&guard)
    }
    #[cfg(test)]
    {
        TEST_LIVE_WILDS.with(|cell| f(&cell.borrow()))
    }
}

pub fn clear_live_wilds() {
    set_live_wilds(-1, Vec::new());
}

/// Packs up to `out.len() / 5` live wild Pokémon for `expected_zone_id` into `out` as 5 floats each:
/// `[id, species, tile_x, tile_y, is_shiny (1.0 or 0.0)]`.
pub fn live_wild_poses_fast(expected_zone_id: i32, out: &mut [f32]) -> usize {
    let max_wilds = out.len() / 5;
    if expected_zone_id < 0 || max_wilds == 0 {
        return 0;
    }
    with_live_wilds(|guard| {
        if guard.0 != expected_zone_id {
            return 0;
        }
        let count = guard.1.len().min(max_wilds);
        for (i, w) in guard.1.iter().take(count).enumerate() {
            let base = i * 5;
            out[base] = w.id as f32;
            out[base + 1] = w.species as f32;
            out[base + 2] = w.tile_x;
            out[base + 3] = w.tile_y;
            out[base + 4] = if w.is_shiny { 1.0 } else { 0.0 };
        }
        count
    })
}

pub fn status_summary() -> String {
    let s = WILD_STATUS.read().unwrap_or_else(|e| e.into_inner());
    if s.is_empty() {
        "Waiting for overworld".to_owned()
    } else {
        s.clone()
    }
}

fn set_status(msg: String) {
    *WILD_STATUS.write().unwrap_or_else(|e| e.into_inner()) = msg;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WildEncounterCommand {
    Vanilla,
    Suppress,
    Trigger {
        species: u16,
        form: u8,
        level: u8,
        is_shiny: bool,
    },
}

/// Maps compact Kalos Cartography tile class (`0..=18`) to matching `encdata` method names.
pub fn tile_to_methods(tile: u8) -> &'static [&'static str] {
    match tile {
        3 => &["Grass"],
        4 => &["Rough Terrain", "Grass"],
        5 => &["Yellow Flowers", "Grass"],
        6 => &["Purple Flowers", "Grass"],
        7 => &["Red Flowers", "Grass"],
        14 => &["Rough Terrain", "Grass"],
        15 => &["Rough Terrain"],
        8 => &["Surf"],
        _ => &[],
    }
}

/// Returns `true` when two terrain tiles belong to the same continuous wild habitat patch.
pub fn compatible_habitat(a: u8, b: u8) -> bool {
    a == b || (matches!(a, 14 | 15) && matches!(b, 14 | 15))
}

/// Scales effective wild spawn limit smoothly with available compatible habitat tiles so tiny
/// patches (e.g. Route 2 entrance) do not feel overcrowded while large areas reach `max_density`.
pub fn space_scaled_spawn_limit(habitat_tiles: usize, max_density: usize) -> usize {
    if habitat_tiles == 0 || max_density == 0 {
        return 0;
    }
    let by_space = match habitat_tiles {
        0 => 0,
        1..=22 => 1,
        23..=44 => 2,
        45..=70 => 3,
        71..=100 => 4,
        101..=135 => 5,
        _ => 6,
    };
    by_space.min(max_density)
}

fn count_connected_patch_tiles<P: WildDataProvider>(
    provider: &mut P,
    start_tx: i32,
    start_ty: i32,
    base_tile: u8,
    ref_y: f32,
    wilds: &[ActiveWild],
) -> (usize, usize) {
    let mut visited = HashSet::with_capacity(64);
    let mut queue = VecDeque::with_capacity(64);
    visited.insert((start_tx, start_ty));
    queue.push_back((start_tx, start_ty));

    while let Some((tx, ty)) = queue.pop_front() {
        if visited.len() >= MAX_PATCH_BFS_TILES {
            break;
        }
        for n in [(tx + 1, ty), (tx - 1, ty), (tx, ty + 1), (tx, ty - 1)] {
            if visited.len() >= MAX_PATCH_BFS_TILES {
                break;
            }
            if !visited.contains(&n)
                && compatible_habitat(base_tile, provider.tile_at_elevation(n.0, n.1, ref_y))
            {
                visited.insert(n);
                queue.push_back(n);
            }
        }
    }

    let wilds_in_patch = wilds
        .iter()
        .filter(|w| {
            compatible_habitat(base_tile, w.habitat_tile)
                && visited.contains(&world_to_tile(w.world_pos[0], w.world_pos[2]))
        })
        .count();

    (visited.len(), wilds_in_patch)
}

#[inline]
fn next_u32(state: &mut u64) -> u32 {
    // SplitMix-style xorshift64*
    let mut x = *state;
    if x == 0 {
        x = 0x9E37_79B9_7F4A_7C15;
    }
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    ((x.wrapping_mul(0x2545_F491_4F6C_DD1D)) >> 32) as u32
}

/// Rolls shiny status matching `PokeZConfig::shiny_odds_mode` (`0..=6`).
pub fn roll_shiny(rng: &mut u64, shiny_odds_mode: u8) -> bool {
    let denom = match shiny_odds_mode {
        0 => 4096,
        1 => 2048,
        2 => 1024,
        3 => 512,
        4 => 256,
        5 => 64,
        _ => return true,
    };
    next_u32(rng) % denom == 0
}

#[inline]
fn dist_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dz = a[2] - b[2];
    (dx * dx + dz * dz).sqrt()
}

#[inline]
fn world_to_tile(wx: f32, wz: f32) -> (i32, i32) {
    (
        ((wx - TILE_HALF) / TILE_SIZE).round() as i32,
        ((wz - TILE_HALF) / TILE_SIZE).round() as i32,
    )
}

#[inline]
fn tile_to_world_xz(tx: i32, ty: i32) -> (f32, f32) {
    (
        (tx as f32) * TILE_SIZE + TILE_HALF,
        (ty as f32) * TILE_SIZE + TILE_HALF,
    )
}

fn lerp_angle(cur: f32, target: f32, t: f32) -> f32 {
    let diff = (target - cur + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    cur + diff * t
}

impl ActiveWild {
    fn body_radius(&self) -> f32 {
        let (scale, _) =
            crate::pokexy_models::overworld_pokemon_scale(&self.model, self.dex_height_cm);
        (self.model.max_radius * scale).clamp(8.0, 48.0)
    }
}

#[inline]
fn pair_min_sep(r_a: f32, r_b: f32) -> f32 {
    (r_a + r_b + 8.0).max(26.0)
}

struct ActiveWild {
    id: u32,
    species: u16,
    dex_height_cm: u16,
    form: u8,
    level: u8,
    is_shiny: bool,
    habitat_tile: u8,
    is_water: bool,
    is_flying: bool,
    world_pos: [f32; 3],
    base_y: f32,
    water_surface_y: f32,
    yaw_rad: f32,
    target_pos: [f32; 3],
    state_timer: u32,
    is_walking: bool,
    offscreen_frames: u32,
    lifetime_frames: u32,
    hop_phase: f32,
    last_grass_tile: Option<(i32, i32)>,
    model: Arc<Scene3DModel>,
    animator: Option<PokemonAnimator>,
}

pub(crate) enum LoadedWildVisual {
    Animated(PokemonAnimator),
    Static(Arc<Scene3DModel>),
}

pub(crate) trait WildDataProvider {
    fn zone_encounters(&mut self, zone_id: u16) -> Vec<DexZoneSlot>;
    fn tile_at(&mut self, tx: i32, ty: i32) -> u8;
    fn tile_at_elevation(&mut self, tx: i32, ty: i32, _ref_y: f32) -> u8 {
        self.tile_at(tx, ty)
    }
    fn ground_y_at_world(&mut self, _wx: f32, _wz: f32) -> Option<f32> {
        None
    }
    fn ground_y_at_world_near(&mut self, wx: f32, wz: f32, _ref_y: f32) -> Option<f32> {
        self.ground_y_at_world(wx, wz)
    }
    fn has_map_data(&self) -> bool;
    fn allows_cave_floor_spawns(&self) -> bool {
        false
    }
    fn species_is_flying(&self, species: u16) -> bool;
    fn species_height_cm(&self, _species: u16) -> u16 {
        0
    }
    fn species_name(&self, species: u16) -> String;
    fn load_visual(&mut self, species: u16, form: u8, shiny: bool) -> Option<LoadedWildVisual>;
}

struct LiveWildProvider<'a> {
    library: Option<&'a mut PokemonModelLibrary>,
}

impl WildDataProvider for LiveWildProvider<'_> {
    fn zone_encounters(&mut self, zone_id: u16) -> Vec<DexZoneSlot> {
        pokexy_dex::cached_zone_encounters(zone_id)
    }

    fn tile_at(&mut self, tx: i32, ty: i32) -> u8 {
        pokexy_map::with_live_zone_map(|m| m.tile_at(tx, ty)).unwrap_or(0)
    }

    fn tile_at_elevation(&mut self, tx: i32, ty: i32, ref_y: f32) -> u8 {
        pokexy_map::with_live_zone_map(|m| m.tile_at_elevation(tx, ty, ref_y)).unwrap_or(0)
    }

    fn ground_y_at_world(&mut self, wx: f32, wz: f32) -> Option<f32> {
        pokexy_map::with_live_zone_map(|m| m.ground_y_at_world(wx, wz)).flatten()
    }

    fn ground_y_at_world_near(&mut self, wx: f32, wz: f32, ref_y: f32) -> Option<f32> {
        pokexy_map::with_live_zone_map(|m| m.ground_y_at_world_near(wx, wz, ref_y)).flatten()
    }

    fn has_map_data(&self) -> bool {
        pokexy_map::with_live_zone_map(|_| ()).is_some()
    }

    fn allows_cave_floor_spawns(&self) -> bool {
        pokexy_map::with_live_zone_map(|m| m.allows_cave_floor_wilds()).unwrap_or(false)
    }

    fn species_is_flying(&self, species: u16) -> bool {
        pokexy_dex::species_is_flying(species)
    }

    fn species_height_cm(&self, species: u16) -> u16 {
        pokexy_dex::species_height_cm(species)
    }

    fn species_name(&self, species: u16) -> String {
        pokexy_dex::species_name(species)
    }

    fn load_visual(&mut self, species: u16, form: u8, shiny: bool) -> Option<LoadedWildVisual> {
        let lib = self.library.as_deref_mut()?;
        if let Some(anim) = lib.load_animated(species, form, shiny) {
            Some(LoadedWildVisual::Animated(anim))
        } else {
            lib.load(species, form, shiny).map(LoadedWildVisual::Static)
        }
    }
}

const FALLBACK_QUAD_CENTERS: [[f32; 2]; 4] = [
    [-4.5, -4.5],
    [4.5, -4.5],
    [-4.5, 4.5],
    [4.5, 4.5],
];

/// Native `EffectEncKusa` encounter-grass models and 12-clip sets loaded from `a/0/6/6`
/// (with `a/2/3/0` `sswing` fallback).
pub struct NativeGrassLibrary {
    variants: [Option<NativeGrassAnimator>; 5],
}

impl NativeGrassLibrary {
    pub fn load_from_title(title: &Title) -> Option<Self> {
        if let Some(garc) = title.romfs_file_slice("a/0/6/6") {
            if let Ok(idx) = GarcIndex::parse(garc) {
                if let Some(entry0) = idx.entry_slice(garc, 0) {
                    let dec = if entry0.first() == Some(&0x11) {
                        decompress_lz11(entry0, 4 * 1024 * 1024)
                    } else {
                        Some(entry0.to_vec())
                    };
                    if let Some(subs) = dec.as_deref().and_then(|d| pokexy_map::unpack_mini(d, *b"TM")) {
                        // Exact `DllField.cro` `.rodata` (`0xf3588`) mapping for variants 0..4:
                        // 0 (tile 3 Grass): model 36, clips 37..=48
                        // 1 (tile 4 Very Tall): model 92, clips 93..=104
                        // 2 (tile 5 Yellow Flowers): model 50, clips 51..=62
                        // 3 (tile 6 Purple Flowers): model 64, clips 65..=76
                        // 4 (tile 7 Red Flowers): model 78, clips 79..=90
                        const MODEL_SUBS: [usize; 5] = [36, 92, 50, 64, 78];
                        let variants = MODEL_SUBS.map(|m_idx| {
                            let mb = subs.get(m_idx)?;
                            let mut clips = Vec::with_capacity(12);
                            for c_idx in (m_idx + 1)..=(m_idx + 12) {
                                clips.push(*subs.get(c_idx)?);
                            }
                            let clip_arr: [&[u8]; 12] = clips.try_into().ok()?;
                            NativeGrassAnimator::from_effect_enc_kusa(mb, clip_arr)
                        });
                        if variants.iter().any(Option::is_some) {
                            return Some(Self { variants });
                        }
                    }
                }
            }
        }

        let garc = title.romfs_file_slice("a/2/3/0")?;
        let idx = GarcIndex::parse(garc).ok()?;
        let entry0 = idx.entry_slice(garc, 0)?;
        let dec = if entry0.first() == Some(&0x11) {
            decompress_lz11(entry0, 2 * 1024 * 1024)?
        } else {
            entry0.to_vec()
        };
        let subs = pokexy_map::unpack_mini(&dec, *b"TM")?;
        const PAIRS: [(usize, usize); 5] = [(7, 6), (23, 22), (11, 10), (15, 14), (19, 18)];
        let variants = PAIRS.map(|(m_idx, a_idx)| {
            let mb = subs.get(m_idx)?;
            let ab = subs.get(a_idx)?;
            NativeGrassAnimator::from_bch(mb, ab)
        });
        variants.iter().any(Option::is_some).then_some(Self { variants })
    }

    pub fn variant_index_for_tile(tile_class: u8) -> usize {
        match tile_class {
            4 => 1,
            5 => 2,
            6 => 3,
            7 => 4,
            _ => 0,
        }
    }

    pub fn quad_centers_for_tile(&self, tile_class: u8) -> [[f32; 2]; 4] {
        let idx = Self::variant_index_for_tile(tile_class);
        self.variants
            .get(idx)
            .and_then(|v| v.as_ref())
            .filter(|v| !v.has_effect_enc_kusa_clips())
            .map(|v| v.quad_centers_world())
            .unwrap_or(KUSA_QUAD_CENTERS)
    }

    pub fn tile_scale_for_tile(&self, tile_class: u8) -> f32 {
        let idx = Self::variant_index_for_tile(tile_class);
        self.variants
            .get(idx)
            .and_then(|v| v.as_ref())
            .map_or(NATIVE_GRASS_MODEL_SCALE, |v| v.tile_scale())
    }

    pub fn kusa_clip_frames(&self, tile_class: u8, state: u8, quad: usize) -> f32 {
        let idx = Self::variant_index_for_tile(tile_class);
        self.variants
            .get(idx)
            .and_then(|v| v.as_ref())
            .map_or_else(
                || match state {
                    0 => 3.0,
                    1 => 4.0,
                    _ => 10.0,
                },
                |v| v.kusa_clip_frames(state, quad),
            )
    }

    pub fn eval_kusa_for_tile(
        &mut self,
        tile_class: u8,
        quad_state: [u8; 4],
        quad_frame: [f32; 4],
        seasonal_enhana: Option<&Scene3DTexture>,
    ) -> Option<Arc<Scene3DModel>> {
        let idx = Self::variant_index_for_tile(tile_class);
        let var = self.variants.get_mut(idx)?.as_mut()?;
        Some(var.eval_kusa_quadrants(quad_state, quad_frame, seasonal_enhana))
    }

    pub fn eval_parted_for_tile(
        &mut self,
        tile_class: u8,
        frame: f32,
        quad_push: [f32; 4],
        sway_amp: f32,
    ) -> Option<Arc<Scene3DModel>> {
        let idx = Self::variant_index_for_tile(tile_class);
        let var = self.variants.get_mut(idx)?.as_mut()?;
        Some(var.eval_at_quadrant_parting(frame, quad_push, sway_amp))
    }

    pub fn eval_for_tile(
        &mut self,
        tile_class: u8,
        frame: f32,
        seasonal_enhana: Option<&Scene3DTexture>,
    ) -> Option<Arc<Scene3DModel>> {
        let idx = Self::variant_index_for_tile(tile_class);
        let var = self.variants.get_mut(idx)?.as_mut()?;
        Some(var.eval_at_frame(frame, seasonal_enhana))
    }

    pub fn max_frames_for_tile(&self, tile_class: u8) -> Option<f32> {
        let idx = Self::variant_index_for_tile(tile_class);
        self.variants.get(idx)?.as_ref().map(|v| v.frames_count())
    }
}

struct ActiveGrassDisturbance {
    tx: i32,
    tz: i32,
    tile_wx: f32,
    tile_wy: f32,
    tile_wz: f32,
    tile_class: u8,
    /// Native `EffectEncKusa` per-quadrant states (`0=stepped-in, 1=spring-up, 2=brush, 3=idle`).
    quad_state: [u8; 4],
    quad_frame: [f32; 4],
}

/// Computes the Kalos outdoor foliage ambient tint for `(hour, minute)` (`0..=23, 0..=59`),
/// matching native `FieldH3dKusaModel` Route lighting across Day (`06:00..19:29` -> `[1, 1, 1]`),
/// Evening transition (`19:30..19:59`), Night (`20:00..03:59` -> `[0.49, 0.43, 0.58]`), and Dawn
/// (`04:00..05:59`).
pub fn kalos_outdoor_time_tint(hour: u32, minute: u32) -> [f32; 3] {
    const DAY: [f32; 3] = [1.0, 1.0, 1.0];
    const NIGHT: [f32; 3] = [0.49, 0.43, 0.58];
    let lerp3 = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
        let t = t.clamp(0.0, 1.0);
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    let h = hour % 24;
    let m = minute.min(59);
    match h {
        6..=18 => DAY,
        19 => {
            if m < 30 {
                DAY
            } else {
                lerp3(DAY, NIGHT, (m - 30) as f32 / 30.0)
            }
        }
        20..=23 | 0..=3 => NIGHT,
        4..=5 => {
            let mins = (h - 4) * 60 + m;
            lerp3(NIGHT, DAY, mins as f32 / 120.0)
        }
        _ => DAY,
    }
}

fn fallback_grass_blade_texture() -> Scene3DTexture {
    static FALLBACK: OnceLock<Scene3DTexture> = OnceLock::new();
    FALLBACK
        .get_or_init(|| {
            let w = 32usize;
            let h = 32usize;
            let mut texels = vec![[0u8, 0, 0, 0]; w * h];
            let blades: [(f32, f32, f32, [u8; 3]); 5] = [
                (6.0, -3.5, 4.0, [74, 176, 44]),
                (11.0, -1.5, 2.0, [88, 195, 52]),
                (16.0, 0.5, 1.0, [104, 212, 62]),
                (21.0, 2.0, 3.0, [86, 192, 50]),
                (26.0, 3.8, 5.0, [70, 168, 42]),
            ];
            for y in 0..h {
                let fy = (h - 1 - y) as f32 / (h - 1) as f32;
                for x in 0..w {
                    let fx = x as f32 + 0.5;
                    for &(bx, curve, top_y, base_rgb) in &blades {
                        let max_fy = (h as f32 - top_y) / (h - 1) as f32;
                        if fy > max_fy {
                            continue;
                        }
                        let t = (fy / max_fy).clamp(0.0, 1.0);
                        let cx = bx + curve * (t * t);
                        let half_w = 2.6 * (1.0 - t * 0.85);
                        if (fx - cx).abs() <= half_w {
                            let tip_shade = 0.84 + 0.16 * t;
                            let r = (base_rgb[0] as f32 * tip_shade).min(255.0) as u8;
                            let g = (base_rgb[1] as f32 * tip_shade).min(255.0) as u8;
                            let b = (base_rgb[2] as f32 * tip_shade).min(255.0) as u8;
                            texels[y * w + x] = [r, g, b, 255];
                        }
                    }
                }
            }
            Scene3DTexture {
                width: w as u32,
                height: h as u32,
                texels: Arc::from(texels),
            }
        })
        .clone()
}

fn build_fallback_disturbed_grass_instance(
    d: &ActiveGrassDisturbance,
    grass_tex: Option<&Scene3DTexture>,
    flower_tex: Option<&Scene3DTexture>,
    tint: [f32; 3],
) -> Scene3DInstance {
    let is_flower = matches!(d.tile_class, 5..=7);
    let chosen_tex = if is_flower {
        flower_tex
            .or(grass_tex)
            .cloned()
            .unwrap_or_else(fallback_grass_blade_texture)
    } else {
        grass_tex
            .cloned()
            .unwrap_or_else(fallback_grass_blade_texture)
    };

    let blade_h = if is_flower { 9.0f32 } else { 10.5f32 };
    let half_w = 4.2f32;
    let offsets = [
        [-4.2f32, -4.2f32],
        [4.2f32, -4.2f32],
        [-4.2f32, 4.2f32],
        [4.2f32, 4.2f32],
    ];
    let card_angles = [std::f32::consts::FRAC_PI_4, -std::f32::consts::FRAC_PI_4];

    let mut positions = Vec::with_capacity(4 * 2 * 6);
    let mut normals = Vec::with_capacity(4 * 2 * 6);
    let mut uvs = Vec::with_capacity(4 * 2 * 6);
    let mut indices = Vec::with_capacity(4 * 2 * 24);

    for (tuft_i, [ox, oz]) in offsets.iter().enumerate() {
        let a = (tuft_i as f32) * std::f32::consts::FRAC_PI_2 + 0.35;
        let (dir_x, dir_z) = (a.cos(), a.sin());
        let (q_bend, sway) = match d.quad_state[tuft_i] {
            0 => (((d.quad_frame[tuft_i] / 3.0).clamp(0.0, 1.0)) * 0.72, 0.0),
            1 => {
                let t = (d.quad_frame[tuft_i] / 4.0).clamp(0.0, 1.0);
                ((1.0 - t) * 0.72, 0.14 * (t * std::f32::consts::PI).sin())
            }
            2 => {
                let t = (d.quad_frame[tuft_i] / 10.0).clamp(0.0, 1.0);
                (0.18 * (1.0 - t), 0.22 * (1.0 - t) * (t * std::f32::consts::PI * 2.5).sin())
            }
            _ => (0.0, 0.0),
        };
        let bend = (q_bend + sway).clamp(-0.78, 0.85);
        let sin_b = bend.sin();
        let drop_1mcos = 1.0 - bend.cos();

        let mid_dx = dir_x * (blade_h * 0.22 * sin_b);
        let mid_dz = dir_z * (blade_h * 0.22 * sin_b);
        let mid_y = blade_h * (0.50 - 0.18 * drop_1mcos);

        let top_dx = dir_x * (blade_h * 0.62 * sin_b);
        let top_dz = dir_z * (blade_h * 0.62 * sin_b);
        let top_y = blade_h * (1.0 - 0.42 * drop_1mcos);

        for &ang in &card_angles {
            let rx = ang.cos() * half_w;
            let rz = ang.sin() * half_w;
            let base = positions.len() as u32;

            positions.push([ox - rx, 0.0, oz - rz]);
            positions.push([ox + rx, 0.0, oz + rz]);
            positions.push([ox - rx + mid_dx, mid_y, oz - rz + mid_dz]);
            positions.push([ox + rx + mid_dx, mid_y, oz + rz + mid_dz]);
            positions.push([ox - rx + top_dx, top_y, oz - rz + top_dz]);
            positions.push([ox + rx + top_dx, top_y, oz + rz + top_dz]);

            for _ in 0..6 {
                normals.push([0.0, 0.95, 0.15]);
            }

            uvs.push([0.0, 1.0]);
            uvs.push([1.0, 1.0]);
            uvs.push([0.0, 0.5]);
            uvs.push([1.0, 0.5]);
            uvs.push([0.0, 0.0]);
            uvs.push([1.0, 0.0]);

            indices.extend_from_slice(&[
                base, base + 1, base + 3,
                base, base + 3, base + 2,
                base, base + 3, base + 1,
                base, base + 2, base + 3,
                base + 2, base + 3, base + 5,
                base + 2, base + 5, base + 4,
                base + 2, base + 5, base + 3,
                base + 2, base + 4, base + 5,
            ]);
        }
    }

    let colors = positions
        .iter()
        .map(|p| {
            let k = (p[1] / blade_h.max(1.0)).clamp(0.0, 1.0);
            [
                0.72 + 0.28 * k,
                0.86 + 0.14 * k,
                0.66 + 0.34 * k,
                1.0,
            ]
        })
        .collect();
    let _ = normals;
    let model = Arc::new(Scene3DModel {
        submeshes: vec![Scene3DSubMesh {
            positions,
            normals: Vec::new(),
            uvs,
            colors,
            indices,
            texture: Some(chosen_tex),
            alpha_blend: false,
            wrap_s: 0,
            wrap_t: 0,
            alpha_mask_texture: None,
            alpha_mask_uvs: Vec::new(),
            alpha_mask_wrap_s: 0,
            alpha_mask_wrap_t: 0,
        }],
        min_y: 0.0,
        height: blade_h,
        max_radius: TILE_HALF,
    });

    Scene3DInstance {
        model,
        world_pos: [d.tile_wx, d.tile_wy + 0.04, d.tile_wz],
        yaw_rad: 0.0,
        scale: 1.0,
        bob_y: 0.0,
        tilt_rad: 0.0,
        shadow_radius: 0.0,
        tint,
        depth_bias: 0.65,
        water_clip_y: None,
    }
}

pub struct WildOverworldController {
    wilds: Vec<ActiveWild>,
    disturbed_grass: Vec<ActiveGrassDisturbance>,
    hidden_grass_tiles: HashMap<(i32, i32), [f32; 3]>,
    kusa_ops: VecDeque<(bool, [f32; 3])>,
    grass_lib: Option<NativeGrassLibrary>,
    native_kusa_active: bool,
    active_zone: i32,
    ground_ref_y: f32,
    has_ground_ref: bool,
    prev_raw_y: Option<f32>,
    stable_y_frames: u8,
    warp_settle_frames: u8,
    spawn_cooldown: u32,
    post_battle_cooldown: u32,
    was_in_battle: bool,
    engaged_id: Option<u32>,
    pending_trigger: Option<(WildEncounterCommand, u32)>,
    trigger_is_prearm: bool,
    contact_frames: u32,
    prev_player_pos: Option<[f32; 3]>,
    rng_state: u64,
    frame_tick: u32,
    next_id: u32,
    last_scan_tile: Option<(i32, i32, u16)>,
    cached_nearby_tiles: usize,
    cached_has_explicit: bool,
    hook_label: &'static str,
}

impl Default for WildOverworldController {
    fn default() -> Self {
        Self::new()
    }
}

impl WildOverworldController {
    pub fn new() -> Self {
        Self {
            wilds: Vec::with_capacity(6),
            disturbed_grass: Vec::with_capacity(MAX_DISTURBED_GRASS_TILES),
            hidden_grass_tiles: HashMap::with_capacity(MAX_DISTURBED_GRASS_TILES),
            kusa_ops: VecDeque::with_capacity(16),
            grass_lib: None,
            native_kusa_active: false,
            active_zone: -1,
            ground_ref_y: 0.0,
            has_ground_ref: false,
            prev_raw_y: None,
            stable_y_frames: 0,
            warp_settle_frames: 0,
            spawn_cooldown: 0,
            post_battle_cooldown: 0,
            was_in_battle: false,
            engaged_id: None,
            pending_trigger: None,
            trigger_is_prearm: false,
            contact_frames: 0,
            prev_player_pos: None,
            rng_state: 0x5A17_C0DE_4C3D_1234,
            frame_tick: 0,
            next_id: 1,
            last_scan_tile: None,
            cached_nearby_tiles: 0,
            cached_has_explicit: false,
            hook_label: "Init",
        }
    }

    pub fn attach_title(&mut self, title: &Title) {
        self.grass_lib = NativeGrassLibrary::load_from_title(title);
    }

    pub fn clear(&mut self) {
        self.wilds.clear();
        self.disturbed_grass.clear();
        self.hidden_grass_tiles.clear();
        self.kusa_ops.clear();
        self.active_zone = -1;
        self.ground_ref_y = 0.0;
        self.has_ground_ref = false;
        self.prev_raw_y = None;
        self.stable_y_frames = 0;
        self.warp_settle_frames = 0;
        self.spawn_cooldown = 0;
        self.post_battle_cooldown = 0;
        self.was_in_battle = false;
        self.engaged_id = None;
        self.pending_trigger = None;
        self.trigger_is_prearm = false;
        self.contact_frames = 0;
        self.prev_player_pos = None;
        self.frame_tick = 0;
        self.last_scan_tile = None;
        self.cached_nearby_tiles = 0;
        self.cached_has_explicit = false;
        clear_live_wilds();
        set_status("Waiting for overworld".to_owned());
    }

    fn publish_live_wilds(&self) {
        let poses: Vec<LiveWildPose> = self
            .wilds
            .iter()
            .map(|w| LiveWildPose {
                id: w.id,
                species: w.species,
                tile_x: (w.world_pos[0] - TILE_HALF) / TILE_SIZE,
                tile_y: (w.world_pos[2] - TILE_HALF) / TILE_SIZE,
                is_shiny: w.is_shiny,
            })
            .collect();
        set_live_wilds(self.active_zone, poses);
    }

    pub fn has_pending_kusa_op(&self) -> bool {
        !self.kusa_ops.is_empty()
    }

    pub fn pop_kusa_op(&mut self) -> Option<(bool, [f32; 3])> {
        self.kusa_ops.pop_front()
    }

    pub fn push_front_kusa_op(&mut self, op: (bool, [f32; 3])) {
        self.kusa_ops.push_front(op);
    }

    pub fn set_native_kusa_active(&mut self, active: bool) {
        self.native_kusa_active = active;
        if active {
            self.disturbed_grass.clear();
            for (_, wpos) in self.hidden_grass_tiles.drain() {
                self.kusa_ops.push_back((false, wpos));
            }
        }
    }

    /// Appends `(wild_id, world_pos, is_walking)` for all non-water roaming wilds sorted closest-first.
    pub fn collect_ground_grass_actors(
        &self,
        player_pos: [f32; 3],
        out: &mut Vec<(u32, [f32; 3], bool)>,
    ) {
        out.clear();
        for w in &self.wilds {
            if !w.is_water {
                out.push((
                    w.id,
                    [w.world_pos[0], w.base_y, w.world_pos[2]],
                    w.is_walking,
                ));
            }
        }
        out.sort_by(|a, b| {
            let da = (a.1[0] - player_pos[0]).powi(2) + (a.1[2] - player_pos[2]).powi(2);
            let db = (b.1[0] - player_pos[0]).powi(2) + (b.1[2] - player_pos[2]).powi(2);
            da.total_cmp(&db)
        });
    }

    pub fn step_frame(
        &mut self,
        library: Option<&mut PokemonModelLibrary>,
        pose: Option<SituationPose>,
        cfg: &PokeZConfig,
        in_battle: bool,
        player_input_xz: Option<[f32; 2]>,
        hook_label: &'static str,
    ) -> (Vec<Scene3DInstance>, WildEncounterCommand, Option<String>, Option<[f32; 2]>) {
        let mut provider = LiveWildProvider { library };
        self.step_with_provider(&mut provider, pose, cfg, in_battle, player_input_xz, hook_label)
    }

    pub(crate) fn step_with_provider<P: WildDataProvider>(
        &mut self,
        provider: &mut P,
        pose: Option<SituationPose>,
        cfg: &PokeZConfig,
        in_battle: bool,
        player_input_xz: Option<[f32; 2]>,
        hook_label: &'static str,
    ) -> (Vec<Scene3DInstance>, WildEncounterCommand, Option<String>, Option<[f32; 2]>) {
        self.frame_tick = self.frame_tick.wrapping_add(1);
        self.hook_label = hook_label;
        let update_diag = self.frame_tick.is_multiple_of(30);

        if !cfg.overworld_wilds {
            self.wilds.clear();
            self.disturbed_grass.clear();
            for (_, wpos) in self.hidden_grass_tiles.drain() {
                self.kusa_ops.push_back((false, wpos));
            }
            self.pending_trigger = None;
            self.trigger_is_prearm = false;
            self.engaged_id = None;
            self.contact_frames = 0;
            self.prev_player_pos = None;
            if update_diag {
                set_status("Disabled in Settings".to_owned());
            }
            clear_live_wilds();
            return (Vec::new(), WildEncounterCommand::Vanilla, None, None);
        }

        if in_battle {
            if !self.was_in_battle {
                if let Some(id) = self.engaged_id.take() {
                    // Remove only the engaged wild so all other roaming wilds survive battle
                    self.wilds.retain(|w| w.id != id);
                }
                self.disturbed_grass.clear();
                self.hidden_grass_tiles.clear();
                self.kusa_ops.clear();
                self.pending_trigger = None;
                self.trigger_is_prearm = false;
                self.contact_frames = 0;
                self.prev_player_pos = None;
                self.was_in_battle = true;
            }
            if update_diag {
                set_status(format!(
                    "Paused in battle ({} roaming kept)",
                    self.wilds.len()
                ));
            }
            clear_live_wilds();
            return (Vec::new(), WildEncounterCommand::Vanilla, None, None);
        } else if self.was_in_battle {
            self.was_in_battle = false;
            self.engaged_id = None;
            self.contact_frames = 0;
            self.post_battle_cooldown = POST_BATTLE_COOLDOWN_FRAMES;
        }

        let Some(pose) = pose else {
            if update_diag {
                set_status("Waiting for overworld".to_owned());
            }
            clear_live_wilds();
            return (Vec::new(), WildEncounterCommand::Vanilla, None, None);
        };

        let p_pos = [pose.world_x, pose.world_y, pose.world_z];
        let teleported = self
            .prev_player_pos
            .is_some_and(|prev| dist_xz(prev, p_pos) > HARD_DESPAWN_DIST);
        if pose.zone_id as i32 != self.active_zone || teleported {
            self.wilds.clear();
            self.disturbed_grass.clear();
            self.hidden_grass_tiles.clear();
            self.kusa_ops.clear();
            self.pending_trigger = None;
            self.trigger_is_prearm = false;
            self.engaged_id = None;
            self.contact_frames = 0;
            self.prev_player_pos = None;
            self.has_ground_ref = false;
            self.prev_raw_y = None;
            self.stable_y_frames = 0;
            self.warp_settle_frames = 18;
            self.last_scan_tile = None;
            self.cached_nearby_tiles = 0;
            self.cached_has_explicit = false;
            self.active_zone = pose.zone_id as i32;
            self.spawn_cooldown = 18;
        }

        let (ptx, pty) = world_to_tile(pose.world_x, pose.world_z);
        let has_map = provider.has_map_data();
        let ptile = if has_map {
            provider.tile_at_elevation(ptx, pty, pose.world_y)
        } else {
            1
        };
        self.warp_settle_frames = self.warp_settle_frames.saturating_sub(1);
        if pose.world_y.is_finite()
            && self
                .prev_raw_y
                .is_some_and(|py| (pose.world_y - py).abs() < 0.75)
        {
            self.stable_y_frames = self.stable_y_frames.saturating_add(1).min(10);
        } else {
            self.stable_y_frames = 0;
        }
        self.prev_raw_y = Some(pose.world_y);

        if pose.world_y.is_finite() && self.warp_settle_frames == 0 && self.stable_y_frames >= 3 {
            if !self.has_ground_ref || (pose.world_y - self.ground_ref_y).abs() > 14.0 {
                self.ground_ref_y = pose.world_y;
                self.has_ground_ref = true;
            } else if matches!(ptile, 0 | 1 | 3..=8 | 14 | 15 | 17 | 22 | 23 | 27 | 31 | 32) {
                self.ground_ref_y += (pose.world_y - self.ground_ref_y) * 0.25;
            }
        }

        let slots = provider.zone_encounters(pose.zone_id);
        let density = cfg.overworld_wild_density.clamp(1, 6) as usize;
        if slots.is_empty() {
            self.wilds.clear();
            self.pending_trigger = None;
            self.trigger_is_prearm = false;
            self.contact_frames = 0;
            if update_diag {
                set_status(format!("No wild pool in zone {}", pose.zone_id));
            }
            clear_live_wilds();
            return (Vec::new(), WildEncounterCommand::Vanilla, None, None);
        }

        self.spawn_cooldown = self.spawn_cooldown.saturating_sub(1);
        self.post_battle_cooldown = self.post_battle_cooldown.saturating_sub(1);

        let mut toast: Option<String> = None;

        // Detect nearby habitat footprint (cached per player tile) so effective spawn cap scales
        // smoothly with available grass/flower/water/terrain space.
        let cave_fallback_ok = provider.allows_cave_floor_spawns();
        if has_map {
            let scan_key = (ptx, pty, pose.zone_id);
            if self.last_scan_tile != Some(scan_key) {
                let mut has_explicit = false;
                let mut explicit_matching_tiles = 0usize;
                let mut cave_floor_tiles = 0usize;
                let cave_has_slot = cave_fallback_ok
                    && slots
                        .iter()
                        .any(|s| s.method == "Grass" || s.method == "Rough Terrain");

                for dy in -10..=10 {
                    for dx in -10..=10 {
                        let t = provider.tile_at_elevation(ptx + dx, pty + dy, self.ground_ref_y);
                        let methods = tile_to_methods(t);
                        if !methods.is_empty() {
                            has_explicit = true;
                            if slots.iter().any(|s| methods.contains(&s.method.as_str())) {
                                explicit_matching_tiles += 1;
                            }
                        } else if cave_fallback_ok && t == 1 {
                            cave_floor_tiles += 1;
                        }
                    }
                }
                self.cached_has_explicit = has_explicit;
                self.cached_nearby_tiles = if has_explicit {
                    explicit_matching_tiles
                } else if cave_has_slot {
                    cave_floor_tiles
                } else {
                    0
                };
                self.last_scan_tile = Some(scan_key);
            }
        } else {
            self.last_scan_tile = None;
            self.cached_has_explicit = false;
            self.cached_nearby_tiles = 0;
        }

        let allow_cave_fallback = !self.cached_has_explicit && cave_fallback_ok;
        let nearby_habitat_tiles = self.cached_nearby_tiles;
        let effective_cap = space_scaled_spawn_limit(nearby_habitat_tiles, density);

        // 1. Spawn up to `effective_cap` wilds (max 1 model load per SPAWN_COOLDOWN_FRAMES)
        if has_map
            && self.has_ground_ref
            && self.warp_settle_frames == 0
            && self.stable_y_frames >= 2
            && self.wilds.len() < effective_cap
            && self.spawn_cooldown == 0
        {
            self.spawn_cooldown = SPAWN_COOLDOWN_FRAMES;
            if let Some((w, spawn_toast)) = self.try_spawn_wild(
                provider,
                p_pos,
                ptx,
                pty,
                &slots,
                density,
                cfg.shiny_odds_mode,
                allow_cave_fallback,
            ) {
                self.wilds.push(w);
                if spawn_toast.is_some() {
                    toast = spawn_toast;
                }
            }
        }

        // 2. Update roaming kinematics, Grayscale despawn rules, staggered 20 Hz skinning
        let tick = self.frame_tick;
        let mut i = 0usize;
        while i < self.wilds.len() {
            let d_player = dist_xz(self.wilds[i].world_pos, p_pos);
            let mut should_despawn = d_player > HARD_DESPAWN_DIST;
            if !should_despawn {
                if d_player > OFFSCREEN_DESPAWN_DIST {
                    self.wilds[i].offscreen_frames = self.wilds[i].offscreen_frames.saturating_add(1);
                    if self.wilds[i].offscreen_frames > OFFSCREEN_GRACE_FRAMES {
                        should_despawn = true;
                    }
                } else {
                    self.wilds[i].offscreen_frames = 0;
                }
            }
            if !should_despawn && self.engaged_id != Some(self.wilds[i].id) {
                self.wilds[i].lifetime_frames = self.wilds[i].lifetime_frames.saturating_sub(1);
                if self.wilds[i].lifetime_frames == 0
                    && (!self.wilds[i].is_shiny || d_player > OFFSCREEN_DESPAWN_DIST)
                {
                    should_despawn = true;
                }
            }
            if should_despawn {
                if self.engaged_id == Some(self.wilds[i].id) {
                    self.engaged_id = None;
                    self.pending_trigger = None;
                    self.trigger_is_prearm = false;
                }
                self.wilds.swap_remove(i);
                continue;
            }

            let is_engaged = self.engaged_id == Some(self.wilds[i].id) && self.pending_trigger.is_some();
            if is_engaged {
                let to_px = p_pos[0] - self.wilds[i].world_pos[0];
                let to_pz = p_pos[2] - self.wilds[i].world_pos[2];
                if to_px * to_px + to_pz * to_pz > 0.25 {
                    self.wilds[i].yaw_rad = lerp_angle(self.wilds[i].yaw_rad, to_px.atan2(to_pz), 0.35);
                }
                self.wilds[i].is_walking = false;
            } else {
                let w = &mut self.wilds[i];
                if w.state_timer == 0 {
                    w.is_walking = !w.is_walking;
                    if w.is_walking {
                        w.state_timer = 35 + (next_u32(&mut self.rng_state) % 56);
                        let (cur_tx, cur_ty) = world_to_tile(w.world_pos[0], w.world_pos[2]);
                        let w_r = w.body_radius();
                        let cur_x = w.world_pos[0];
                        let cur_z = w.world_pos[2];
                        let my_id = w.id;
                        let my_hab = w.habitat_tile;
                        let my_surf_y = w.water_surface_y;
                        let mut chosen_target = None;
                        for _ in 0..8 {
                            let ox = (next_u32(&mut self.rng_state) % 5) as i32 - 2;
                            let oz = (next_u32(&mut self.rng_state) % 5) as i32 - 2;
                            if ox == 0 && oz == 0 {
                                continue;
                            }
                            let ntx = cur_tx + ox;
                            let nty = cur_ty + oz;
                            let cand_tile = provider.tile_at_elevation(ntx, nty, my_surf_y);
                            if compatible_habitat(my_hab, cand_tile) {
                                let (wx, wz) = tile_to_world_xz(ntx, nty);
                                let cand_pos = [wx, 0.0, wz];
                                if dist_xz(cand_pos, p_pos) < 24.0 {
                                    continue;
                                }
                                let mid_pos = [(cur_x + wx) * 0.5, 0.0, (cur_z + wz) * 0.5];
                                let blocked_by_other = self.wilds.iter().any(|other| {
                                    if other.id == my_id {
                                        return false;
                                    }
                                    let min_sep = pair_min_sep(w_r, other.body_radius());
                                    dist_xz(cand_pos, other.world_pos) < min_sep
                                        || dist_xz(cand_pos, other.target_pos) < min_sep
                                        || dist_xz(mid_pos, other.world_pos) < min_sep * 0.85
                                });
                                if !blocked_by_other {
                                    chosen_target = Some([wx, self.wilds[i].base_y, wz]);
                                    break;
                                }
                            }
                        }
                        if let Some(target) = chosen_target {
                            self.wilds[i].target_pos = target;
                        } else {
                            self.wilds[i].is_walking = false;
                            self.wilds[i].state_timer = 45 + (next_u32(&mut self.rng_state) % 60);
                        }
                    } else {
                        w.state_timer = 60 + (next_u32(&mut self.rng_state) % 91);
                    }
                } else {
                    w.state_timer -= 1;
                }

                if self.wilds[i].is_walking {
                    let cur_x = self.wilds[i].world_pos[0];
                    let cur_z = self.wilds[i].world_pos[2];
                    let dx = self.wilds[i].target_pos[0] - cur_x;
                    let dz = self.wilds[i].target_pos[2] - cur_z;
                    let rem = (dx * dx + dz * dz).sqrt();
                    if rem > 1.0 {
                        let step = WANDER_SPEED.min(rem);
                        let dir_x = dx / rem;
                        let dir_z = dz / rem;
                        let nx = cur_x + dir_x * step;
                        let nz = cur_z + dir_z * step;
                        let my_id = self.wilds[i].id;
                        let my_r = self.wilds[i].body_radius();
                        let my_hab = self.wilds[i].habitat_tile;
                        let my_surf_y = self.wilds[i].water_surface_y;

                        let collides_with_other = |cand_x: f32, cand_z: f32| -> Option<[f32; 2]> {
                            for other in &self.wilds {
                                if other.id == my_id {
                                    continue;
                                }
                                let min_sep = pair_min_sep(my_r, other.body_radius());
                                let ox = other.world_pos[0];
                                let oz = other.world_pos[2];
                                let cur_d = ((cur_x - ox).powi(2) + (cur_z - oz).powi(2)).sqrt();
                                let next_d = ((cand_x - ox).powi(2) + (cand_z - oz).powi(2)).sqrt();
                                if next_d < min_sep && next_d < cur_d {
                                    return Some([ox - cur_x, oz - cur_z]);
                                }
                            }
                            None
                        };

                        let (mut move_nx, mut move_nz, mut can_step) = (nx, nz, false);
                        if let Some([bx, bz]) = collides_with_other(nx, nz) {
                            let blen = (bx * bx + bz * bz).sqrt().max(1e-4);
                            let perp = [
                                (-bz / blen, bx / blen),
                                (bz / blen, -bx / blen),
                            ];
                            for (sx_dir, sz_dir) in perp {
                                let tx = cur_x + sx_dir * step;
                                let tz = cur_z + sz_dir * step;
                                let (ttx, tty) = world_to_tile(tx, tz);
                                let ttile = provider.tile_at_elevation(ttx, tty, my_surf_y);
                                if compatible_habitat(my_hab, ttile)
                                    && collides_with_other(tx, tz).is_none()
                                {
                                    move_nx = tx;
                                    move_nz = tz;
                                    can_step = true;
                                    break;
                                }
                            }
                        } else {
                            can_step = true;
                        }

                        if can_step {
                            let (ntx, nty) = world_to_tile(move_nx, move_nz);
                            let ntile = provider.tile_at_elevation(ntx, nty, my_surf_y);
                            if compatible_habitat(my_hab, ntile) {
                                let sdx = move_nx - cur_x;
                                let sdz = move_nz - cur_z;
                                self.wilds[i].world_pos[0] = move_nx;
                                self.wilds[i].world_pos[2] = move_nz;
                                self.wilds[i].yaw_rad =
                                    lerp_angle(self.wilds[i].yaw_rad, sdx.atan2(sdz), 0.18);
                            } else {
                                self.wilds[i].is_walking = false;
                                self.wilds[i].state_timer = 45;
                            }
                        } else {
                            self.wilds[i].is_walking = false;
                            self.wilds[i].state_timer = 40;
                        }
                    } else {
                        self.wilds[i].is_walking = false;
                        self.wilds[i].state_timer = 45 + (next_u32(&mut self.rng_state) % 60);
                    }
                }
            }

            let w_wx = self.wilds[i].world_pos[0];
            let w_wz = self.wilds[i].world_pos[2];
            let surface_y = resolve_ground_y(provider, w_wx, w_wz, p_pos, self.ground_ref_y);
            if (surface_y - p_pos[1]).abs() > 72.0 {
                if self.engaged_id == Some(self.wilds[i].id) {
                    self.engaged_id = None;
                    self.pending_trigger = None;
                    self.trigger_is_prearm = false;
                }
                self.wilds.swap_remove(i);
                continue;
            }
            self.wilds[i].water_surface_y = surface_y;
            let is_airborne = wild_is_airborne(
                self.wilds[i].animator.as_ref(),
                self.wilds[i].is_flying,
                self.wilds[i].species,
            );
            let target_base_y = surface_y
                + if self.wilds[i].is_water && !is_airborne {
                    let (scale, _) = crate::pokexy_models::overworld_pokemon_scale(
                        &self.wilds[i].model,
                        self.wilds[i].dex_height_cm,
                    );
                    -wild_water_submersion_depth(self.wilds[i].model.height * scale)
                } else {
                    wild_water_offset(self.wilds[i].is_water, is_airborne)
                };
            if (target_base_y - self.wilds[i].base_y).abs() > 14.0 {
                self.wilds[i].base_y = target_base_y;
            } else {
                self.wilds[i].base_y += (target_base_y - self.wilds[i].base_y) * 0.35;
            }
            self.wilds[i].world_pos[1] = self.wilds[i].base_y;

            if self.wilds[i].is_shiny {
                self.wilds[i].hop_phase = (self.wilds[i].hop_phase + 0.11) % std::f32::consts::TAU;
            } else {
                self.wilds[i].hop_phase = (self.wilds[i].hop_phase + 0.08) % std::f32::consts::TAU;
            }

            // Staggered CPU skinning at ~20 Hz across active wilds
            if (tick + self.wilds[i].id).is_multiple_of(3) {
                let is_walk = self.wilds[i].is_walking;
                if let Some(anim) = self.wilds[i].animator.as_mut() {
                    let speed = if is_walk { 0.45 } else { 0.0 };
                    self.wilds[i].model = anim.step(is_walk, speed);
                }
            }

            let w_wx_now = self.wilds[i].world_pos[0];
            let w_wz_now = self.wilds[i].world_pos[2];
            let (wtx, wtz) = world_to_tile(w_wx_now, w_wz_now);
            self.wilds[i].last_grass_tile =
                (!self.wilds[i].is_water && matches!(provider.tile_at(wtx, wtz), 3..=7))
                    .then_some((wtx, wtz));

            i += 1;
        }

        // Gentle habitat-safe pairwise separation pass so large/neighboring wilds never merge
        let nw = self.wilds.len();
        for a in 0..nw {
            for b in (a + 1)..nw {
                if self.engaged_id == Some(self.wilds[a].id)
                    || self.engaged_id == Some(self.wilds[b].id)
                {
                    continue;
                }
                let min_sep = pair_min_sep(self.wilds[a].body_radius(), self.wilds[b].body_radius());
                let dx = self.wilds[a].world_pos[0] - self.wilds[b].world_pos[0];
                let dz = self.wilds[a].world_pos[2] - self.wilds[b].world_pos[2];
                let cur_d = (dx * dx + dz * dz).sqrt();
                if cur_d < min_sep * 0.96 {
                    let (ux, uz) = if cur_d > 1e-3 {
                        (dx / cur_d, dz / cur_d)
                    } else {
                        (1.0, 0.0)
                    };
                    let push = ((min_sep - cur_d) * 0.25).min(0.8);
                    let ax = self.wilds[a].world_pos[0] + ux * push;
                    let az = self.wilds[a].world_pos[2] + uz * push;
                    let (atx, aty) = world_to_tile(ax, az);
                    if compatible_habitat(
                        self.wilds[a].habitat_tile,
                        provider.tile_at_elevation(atx, aty, self.wilds[a].water_surface_y),
                    ) {
                        self.wilds[a].world_pos[0] = ax;
                        self.wilds[a].world_pos[2] = az;
                    }
                    let bx = self.wilds[b].world_pos[0] - ux * push;
                    let bz = self.wilds[b].world_pos[2] - uz * push;
                    let (btx, bty) = world_to_tile(bx, bz);
                    if compatible_habitat(
                        self.wilds[b].habitat_tile,
                        provider.tile_at_elevation(btx, bty, self.wilds[b].water_surface_y),
                    ) {
                        self.wilds[b].world_pos[0] = bx;
                        self.wilds[b].world_pos[2] = bz;
                    }
                }
            }
        }

        // Exact `DllField.cro:0x49ACC` EffectEncKusa 4-quadrant state machine (skipped when native hook is live).
        if !self.native_kusa_active {
            let mut candidate_tiles: Vec<(i32, i32, u8)> = Vec::new();
            for w in &self.wilds {
                if w.is_water {
                    continue;
                }
                let (wtx, wtz) = world_to_tile(w.world_pos[0], w.world_pos[2]);
                for dz_t in -1..=1 {
                    for dx_t in -1..=1 {
                        let tx = wtx + dx_t;
                        let tz = wtz + dz_t;
                        let t_cls = provider.tile_at(tx, tz);
                        if matches!(t_cls, 3..=7)
                            && !candidate_tiles.iter().any(|&(cx, cz, _)| cx == tx && cz == tz)
                        {
                            candidate_tiles.push((tx, tz, t_cls));
                        }
                    }
                }
            }
            for (tx, tz, t_cls) in candidate_tiles {
                let (tile_wx, tile_wz) = tile_to_world_xz(tx, tz);
                let centers = self
                    .grass_lib
                    .as_ref()
                    .map(|lib| lib.quad_centers_for_tile(t_cls))
                    .unwrap_or(KUSA_QUAD_CENTERS);
                let mut desired = [3u8; 4];
                for q in 0..4 {
                    let qx = tile_wx + centers[q][0];
                    let qz = tile_wz + centers[q][1];
                    let mut min_d = f32::INFINITY;
                    for w in &self.wilds {
                        if !w.is_water {
                            let dq = ((w.world_pos[0] - qx).powi(2) + (w.world_pos[2] - qz).powi(2)).sqrt();
                            min_d = min_d.min(dq);
                        }
                    }
                    desired[q] = if min_d <= KUSA_RADIUS_STEP_IN {
                        0
                    } else if min_d <= KUSA_RADIUS_BRUSH {
                        2
                    } else {
                        3
                    };
                }
                if desired.iter().any(|&s| s != 3)
                    && !self
                        .disturbed_grass
                        .iter()
                        .any(|d| d.tx == tx && d.tz == tz)
                {
                    if self.disturbed_grass.len() >= MAX_DISTURBED_GRASS_TILES {
                        if let Some((evict_idx, _)) = self
                            .disturbed_grass
                            .iter()
                            .enumerate()
                            .find(|(_, d)| d.quad_state.iter().all(|&s| s == 3))
                        {
                            self.disturbed_grass.swap_remove(evict_idx);
                        } else {
                            self.disturbed_grass.swap_remove(0);
                        }
                    }
                    let tile_wy = resolve_ground_y(provider, tile_wx, tile_wz, p_pos, self.ground_ref_y);
                    self.disturbed_grass.push(ActiveGrassDisturbance {
                        tx,
                        tz,
                        tile_wx,
                        tile_wy,
                        tile_wz,
                        tile_class: t_cls,
                        quad_state: [3; 4],
                        quad_frame: [0.0; 4],
                    });
                }
            }

            for d in &mut self.disturbed_grass {
                let t_cls = provider.tile_at(d.tx, d.tz);
                if matches!(t_cls, 3..=7) {
                    d.tile_class = t_cls;
                }
                d.tile_wy = resolve_ground_y(provider, d.tile_wx, d.tile_wz, p_pos, self.ground_ref_y);
                let centers = self
                    .grass_lib
                    .as_ref()
                    .map(|lib| lib.quad_centers_for_tile(d.tile_class))
                    .unwrap_or(KUSA_QUAD_CENTERS);
                for q in 0..4 {
                    let qx = d.tile_wx + centers[q][0];
                    let qz = d.tile_wz + centers[q][1];
                    let mut min_d = f32::INFINITY;
                    for w in &self.wilds {
                        if !w.is_water {
                            let dq = ((w.world_pos[0] - qx).powi(2) + (w.world_pos[2] - qz).powi(2)).sqrt();
                            min_d = min_d.min(dq);
                        }
                    }
                    let desired = if min_d <= KUSA_RADIUS_STEP_IN {
                        0u8
                    } else if min_d <= KUSA_RADIUS_BRUSH {
                        2u8
                    } else {
                        3u8
                    };
                    let prev = d.quad_state[q];
                    let clip_dur = self
                        .grass_lib
                        .as_ref()
                        .map_or_else(
                            || match prev {
                                0 => 3.0,
                                1 => 4.0,
                                _ => 10.0,
                            },
                            |lib| lib.kusa_clip_frames(d.tile_class, prev, q),
                        );
                    if prev != 3 {
                        d.quad_frame[q] = (d.quad_frame[q] + KUSA_ANIM_STEP).min(clip_dur);
                    }
                    let done = d.quad_frame[q] >= clip_dur - 1e-3;
                    if desired == prev {
                        if prev == 1 && done {
                            d.quad_state[q] = 3;
                            d.quad_frame[q] = 0.0;
                        }
                    } else if desired == 0 {
                        d.quad_state[q] = 0;
                        d.quad_frame[q] = 0.0;
                    } else if prev == 0 {
                        d.quad_state[q] = 1;
                        d.quad_frame[q] = 0.0;
                    } else if prev == 1 {
                        if done {
                            d.quad_state[q] = if desired == 2 { 2 } else { 3 };
                            d.quad_frame[q] = 0.0;
                        }
                    } else if desired == 2 {
                        d.quad_state[q] = 2;
                        d.quad_frame[q] = 0.0;
                    } else if prev == 2 && done {
                        d.quad_state[q] = 3;
                        d.quad_frame[q] = 0.0;
                    }
                }
            }
            self.disturbed_grass
                .retain(|d| d.quad_state.iter().any(|&s| s != 3));
        }

        // 3. Evaluate physical-contact & predictive-approach wild battle initiation
        // Invisible random encounters are suppressed; 3D overworld wild Pokémon still engage on contact
        // even when `cfg.no_random_encounters` is enabled.
        let default_cmd = if self.wilds.is_empty()
            && nearby_habitat_tiles == 0
            && !self.cached_has_explicit
        {
            WildEncounterCommand::Vanilla
        } else {
            WildEncounterCommand::Suppress
        };

        let (vel_x, vel_z, speed) = match self.prev_player_pos {
            Some(prev) => {
                let vx = p_pos[0] - prev[0];
                let vz = p_pos[2] - prev[2];
                (vx, vz, (vx * vx + vz * vz).sqrt())
            }
            None => (0.0, 0.0, 0.0),
        };
        let (dir_x, dir_z, has_dir) = if let Some([ix, iz]) = player_input_xz {
            let ilen = (ix * ix + iz * iz).sqrt();
            if ilen >= 0.25 {
                (ix / ilen, iz / ilen, true)
            } else if speed >= APPROACH_MIN_SPEED {
                (vel_x / speed, vel_z / speed, true)
            } else {
                (0.0, 0.0, false)
            }
        } else if speed >= APPROACH_MIN_SPEED {
            (vel_x / speed, vel_z / speed, true)
        } else {
            (0.0, 0.0, false)
        };
        let approaching_wild = |w_pos: [f32; 3]| -> bool {
            let d = dist_xz(w_pos, p_pos);
            if !has_dir || d <= 1e-3 || d > APPROACH_PREARM_DIST {
                return false;
            }
            let to_x = w_pos[0] - p_pos[0];
            let to_z = w_pos[2] - p_pos[2];
            let fwd = to_x * dir_x + to_z * dir_z;
            if fwd <= 0.0 || (fwd / d) < APPROACH_MIN_COS {
                return false;
            }
            let perp = (to_x * dir_z - to_z * dir_x).abs();
            perp <= APPROACH_MAX_PERP
        };

        let mut cmd = default_cmd;
        if self.post_battle_cooldown == 0 {
            if self.pending_trigger.is_some() {
                let matched_idx = self
                    .engaged_id
                    .and_then(|eid| self.wilds.iter().position(|w| w.id == eid));
                match matched_idx {
                    None => {
                        self.pending_trigger = None;
                        self.trigger_is_prearm = false;
                        self.engaged_id = None;
                    }
                    Some(idx) => {
                        let d = dist_xz(self.wilds[idx].world_pos, p_pos);
                        if self.trigger_is_prearm {
                            if d <= CONTACT_TRIGGER_DIST {
                                self.trigger_is_prearm = false;
                                if let Some(anim) = self.wilds[idx].animator.as_mut() {
                                    anim.trigger_cheer();
                                }
                            } else if !approaching_wild(self.wilds[idx].world_pos) {
                                self.pending_trigger = None;
                                self.trigger_is_prearm = false;
                                self.engaged_id = None;
                            }
                        } else if d > ENGAGE_CANCEL_DIST {
                            self.pending_trigger = None;
                            self.trigger_is_prearm = false;
                            self.engaged_id = None;
                        }
                    }
                }
                if let Some((trig, ttl)) = self.pending_trigger.as_mut() {
                    if *ttl > 0 {
                        *ttl -= 1;
                        cmd = *trig;
                    } else {
                        self.pending_trigger = None;
                        self.trigger_is_prearm = false;
                        self.engaged_id = None;
                    }
                }
            }
            if self.pending_trigger.is_none() {
                let mut best_idx: Option<usize> = None;
                let mut best_dist = f32::INFINITY;
                for (idx, w) in self.wilds.iter().enumerate() {
                    let d = dist_xz(w.world_pos, p_pos);
                    if d <= CONTACT_TRIGGER_DIST && d < best_dist {
                        best_dist = d;
                        best_idx = Some(idx);
                    }
                }
                let mut is_prearm = false;
                if best_idx.is_none() {
                    for (idx, w) in self.wilds.iter().enumerate() {
                        let d = dist_xz(w.world_pos, p_pos);
                        if approaching_wild(w.world_pos) && d < best_dist {
                            best_dist = d;
                            best_idx = Some(idx);
                            is_prearm = true;
                        }
                    }
                }
                if let Some(idx) = best_idx {
                    let w = &mut self.wilds[idx];
                    if !is_prearm {
                        if let Some(anim) = w.animator.as_mut() {
                            anim.trigger_cheer();
                        }
                    }
                    let trig = WildEncounterCommand::Trigger {
                        species: w.species,
                        form: w.form,
                        level: w.level,
                        is_shiny: w.is_shiny,
                    };
                    self.engaged_id = Some(w.id);
                    self.pending_trigger = Some((trig, TRIGGER_TTL_FRAMES));
                    self.trigger_is_prearm = is_prearm;
                    cmd = trig;
                }
            }
        } else {
            self.pending_trigger = None;
            self.trigger_is_prearm = false;
            self.engaged_id = None;
        }

        if self.pending_trigger.is_some() && !self.trigger_is_prearm {
            self.contact_frames = self.contact_frames.saturating_add(1);
        } else {
            self.contact_frames = 0;
        }
        let contact_nudge = if self.pending_trigger.is_some()
            && !self.trigger_is_prearm
            && player_input_xz.is_none()
            && (CONTACT_NUDGE_DELAY_FRAMES..=CONTACT_NUDGE_MAX_FRAMES).contains(&self.contact_frames)
        {
            self.engaged_id
                .and_then(|eid| self.wilds.iter().find(|w| w.id == eid))
                .map(|w| {
                    let dx = w.world_pos[0] - p_pos[0];
                    let dz = w.world_pos[2] - p_pos[2];
                    let d = (dx * dx + dz * dz).sqrt();
                    if d > 3.5 {
                        [(dx / d) * 0.85, (-dz / d) * 0.85]
                    } else {
                        let phase = ((self.contact_frames / 14) as usize) % 4;
                        let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1)];
                        let mut picked = None;
                        for step in 0..4 {
                            let (ox, oz) = dirs[(phase + step) % 4];
                            if compatible_habitat(w.habitat_tile, provider.tile_at(ptx + ox, pty + oz)) {
                                picked = Some((ox, oz));
                                break;
                            }
                        }
                        let (ox, oz) = picked.unwrap_or_else(|| dirs[phase % 2]);
                        [ox as f32 * 0.85, -(oz as f32) * 0.85]
                    }
                })
        } else {
            None
        };

        self.prev_player_pos = Some(p_pos);

        // 4. Emit Scene3DInstance descriptors (hidden static tile + parted 4-quadrant native grass + wilds)
        let (clock_h, clock_m) = crate::pokexy_live::live_kalos_clock_hm();
        let time_tint = kalos_outdoor_time_tint(clock_h, clock_m);
        // Keep grass matched to static Route foliage brightness rather than darkening at night.
        let grass_tint = [1.0, 1.0, 1.0];
        let wild_actor_tint = [
            0.55 + 0.45 * time_tint[0],
            0.55 + 0.45 * time_tint[1],
            0.55 + 0.45 * time_tint[2],
        ];
        let in_player_kusa_zone =
            |tx: i32, tz: i32| (tx - ptx).abs() <= 1 && (tz - pty).abs() <= 1;

        let mut instances = Vec::with_capacity(
            self.wilds.len()
                + if self.native_kusa_active {
                    0
                } else {
                    self.disturbed_grass.len()
                },
        );
        if !self.native_kusa_active && !self.disturbed_grass.is_empty() {
            let (grass_tex, flower_tex) = pokexy_map::live_grass_textures();
            for d in &self.disturbed_grass {
                // Player's own 3x3 grass neighborhood is already animated natively by EffectEncKusa.
                if in_player_kusa_zone(d.tx, d.tz) {
                    continue;
                }
                let wpos = [d.tile_wx, d.tile_wy, d.tile_wz];
                if !self.hidden_grass_tiles.contains_key(&(d.tx, d.tz)) {
                    self.hidden_grass_tiles.insert((d.tx, d.tz), wpos);
                    self.kusa_ops.push_back((true, wpos));
                }
                let scale = self
                    .grass_lib
                    .as_ref()
                    .map_or(NATIVE_GRASS_MODEL_SCALE, |lib| lib.tile_scale_for_tile(d.tile_class));
                let seasonal = if matches!(d.tile_class, 5..=7) {
                    flower_tex.as_ref().or(grass_tex.as_ref())
                } else {
                    grass_tex.as_ref()
                };
                if let Some(model) = self.grass_lib.as_mut().and_then(|lib| {
                    lib.eval_kusa_for_tile(d.tile_class, d.quad_state, d.quad_frame, seasonal)
                }) {
                    instances.push(Scene3DInstance {
                        model,
                        world_pos: [d.tile_wx, d.tile_wy, d.tile_wz],
                        yaw_rad: 0.0,
                        scale,
                        bob_y: 0.0,
                        tilt_rad: 0.0,
                        shadow_radius: 0.0,
                        tint: grass_tint,
                        depth_bias: 0.0,
                        water_clip_y: None,
                    });
                } else {
                    instances.push(build_fallback_disturbed_grass_instance(
                        d,
                        grass_tex.as_ref(),
                        flower_tex.as_ref(),
                        grass_tint,
                    ));
                }
            }
        }
        // Restore any previously hidden static grass tile once its swing settles (or release
        // ownership cleanly if the player stepped within 1 tile so native EffectEncKusa handles it).
        let to_restore: Vec<(i32, i32)> = self
            .hidden_grass_tiles
            .keys()
            .copied()
            .filter(|&(tx, tz)| {
                in_player_kusa_zone(tx, tz)
                    || !self
                        .disturbed_grass
                        .iter()
                        .any(|d| d.tx == tx && d.tz == tz)
            })
            .collect();
        for key in to_restore {
            if let Some(wpos) = self.hidden_grass_tiles.remove(&key) {
                if !in_player_kusa_zone(key.0, key.1) {
                    self.kusa_ops.push_back((false, wpos));
                }
            }
        }
        for w in &self.wilds {
            let model = Arc::clone(&w.model);
            let (scale, base_shadow) =
                crate::pokexy_models::overworld_pokemon_scale(&model, w.dex_height_cm);
            let (airborne_blend, anim_extra_lift) = w.animator.as_ref().map_or_else(
                || {
                    let b = if is_airborne_flyer(w.is_flying, w.species) {
                        1.0
                    } else {
                        0.0
                    };
                    (b, 0.0)
                },
                |a| a.airborne_hover_state(w.is_flying, w.species, scale),
            );
            let (hover_y, shadow_scale) = crate::pokexy_models::flying_hover_offset_blended(
                airborne_blend,
                anim_extra_lift,
                w.is_water,
                w.hop_phase,
            );
            let swimming_water = w.is_water && airborne_blend <= 0.05;
            let (shadow_radius, water_clip_y) = if swimming_water {
                ((base_shadow * 1.15).clamp(4.5, 26.0), Some(w.water_surface_y))
            } else {
                (base_shadow * shadow_scale, None)
            };

            let mut bob_y = hover_y;
            if swimming_water {
                bob_y += (w.hop_phase * 0.65).sin() * 0.55;
            }
            if w.is_shiny {
                bob_y += (w.hop_phase * 1.3).sin().abs() * 0.65;
            }
            if self.engaged_id == Some(w.id) && self.pending_trigger.is_some() && !self.trigger_is_prearm {
                bob_y += (self.frame_tick as f32 * 0.35).sin().abs() * 3.5;
            }

            let mut pos = w.world_pos;
            pos[1] = w.base_y;

            instances.push(Scene3DInstance {
                model,
                world_pos: pos,
                yaw_rad: w.yaw_rad,
                scale,
                bob_y,
                tilt_rad: 0.0,
                shadow_radius,
                tint: wild_actor_tint,
                depth_bias: 0.0,
                water_clip_y,
            });
        }

        if update_diag {
            let shiny_cnt = self.wilds.iter().filter(|w| w.is_shiny).count();
            let trig_tag = match cmd {
                WildEncounterCommand::Trigger { species, level, .. } => {
                    format!(" · ENGAGE #{species:03} Lv.{level}")
                }
                _ => String::new(),
            };
            let sh_tag = if shiny_cnt > 0 {
                format!(" ★{shiny_cnt}")
            } else {
                String::new()
            };
            set_status(format!(
                "{}/{effective_cap} active (max {density}, {nearby_habitat_tiles}t){sh_tag} · {} pool · {}{trig_tag}",
                self.wilds.len(),
                slots.len(),
                self.hook_label,
            ));
        }

        self.publish_live_wilds();
        (instances, cmd, toast, contact_nudge)
    }

    #[allow(clippy::too_many_arguments)]
    fn try_spawn_wild<P: WildDataProvider>(
        &mut self,
        provider: &mut P,
        p_pos: [f32; 3],
        ptx: i32,
        pty: i32,
        slots: &[DexZoneSlot],
        max_density: usize,
        shiny_odds_mode: u8,
        allow_cave_fallback: bool,
    ) -> Option<(ActiveWild, Option<String>)> {
        let mut chosen: Option<(i32, i32, u8, Vec<&DexZoneSlot>, f32)> = None;

        for _ in 0..36 {
            let dx = (next_u32(&mut self.rng_state) % 19) as i32 - 9;
            let dz = (next_u32(&mut self.rng_state) % 19) as i32 - 9;
            let dist_sq_tiles = dx * dx + dz * dz;
            if !(10..=85).contains(&dist_sq_tiles) {
                continue;
            }
            let tx = ptx + dx;
            let ty = pty + dz;
            let tile = provider.tile_at_elevation(tx, ty, self.ground_ref_y);
            let methods: &[&str] = if !tile_to_methods(tile).is_empty() {
                tile_to_methods(tile)
            } else if allow_cave_fallback && tile == 1 {
                &["Rough Terrain", "Grass"]
            } else {
                continue;
            };

            // Prefer the primary habitat method (e.g. "Rough Terrain" for extra tall grass,
            // "Yellow Flowers" for yellow flowers), falling back to secondary ("Grass") if empty.
            let matching: Vec<&DexZoneSlot> = methods
                .iter()
                .find_map(|&m| {
                    let v: Vec<&DexZoneSlot> = slots.iter().filter(|s| s.method == m).collect();
                    (!v.is_empty()).then_some(v)
                })
                .unwrap_or_default();
            if matching.is_empty() {
                continue;
            }

            let (wx, wz) = tile_to_world_xz(tx, ty);
            if provider
                .ground_y_at_world_near(p_pos[0], p_pos[2], self.ground_ref_y)
                .is_some()
                && provider
                    .ground_y_at_world_near(wx, wz, self.ground_ref_y)
                    .is_none()
            {
                continue;
            }
            let ground_y = resolve_ground_y(provider, wx, wz, p_pos, self.ground_ref_y);
            if (ground_y - p_pos[1]).abs() > 42.0 {
                continue;
            }
            let cand_pos = [wx, ground_y, wz];
            if dist_xz(cand_pos, p_pos) < MIN_PLAYER_SPAWN_DIST {
                continue;
            }
            if self.wilds.iter().any(|other| {
                let min_world_sep = MIN_WILD_SEPARATION.max(other.body_radius() + 26.0);
                dist_xz(other.world_pos, cand_pos) < min_world_sep
                    || dist_xz(other.target_pos, cand_pos) < other.body_radius() + 18.0
            }) {
                continue;
            }
            let (patch_tiles, wilds_in_patch) = count_connected_patch_tiles(
                provider,
                tx,
                ty,
                tile,
                self.ground_ref_y,
                &self.wilds,
            );
            if wilds_in_patch >= space_scaled_spawn_limit(patch_tiles, max_density) {
                continue;
            }
            chosen = Some((tx, ty, tile, matching, ground_y));
            break;
        }

        let (tx, ty, tile, matching, ground_y) = chosen?;
        let slot = matching[(next_u32(&mut self.rng_state) as usize) % matching.len()];
        let min_lv = slot.min.max(1);
        let max_lv = slot.max.max(min_lv);
        let level = min_lv + (next_u32(&mut self.rng_state) % ((max_lv - min_lv) as u32 + 1)) as u8;
        let is_shiny = roll_shiny(&mut self.rng_state, shiny_odds_mode);

        let visual = provider.load_visual(slot.sp, 0, is_shiny)?;
        let (model, animator) = match visual {
            LoadedWildVisual::Animated(anim) => {
                let m = anim.rest_snapshot();
                (m, Some(anim))
            }
            LoadedWildVisual::Static(m) => (m, None),
        };

        let is_water = tile == 8;
        let is_flying = provider.species_is_flying(slot.sp);
        let dex_height_cm = provider.species_height_cm(slot.sp);
        let (scale, _) = crate::pokexy_models::overworld_pokemon_scale(&model, dex_height_cm);
        let cand_radius = (model.max_radius * scale).clamp(8.0, 48.0);
        let (wx, wz) = tile_to_world_xz(tx, ty);
        let cand_pos = [wx, ground_y, wz];
        if self.wilds.iter().any(|other| {
            dist_xz(other.world_pos, cand_pos) < pair_min_sep(cand_radius, other.body_radius())
        }) {
            return None;
        }
        let is_airborne = wild_is_airborne(animator.as_ref(), is_flying, slot.sp);
        let base_y = ground_y
            + if is_water && !is_airborne {
                -wild_water_submersion_depth(model.height * scale)
            } else {
                wild_water_offset(is_water, is_airborne)
            };
        let yaw = ((next_u32(&mut self.rng_state) % 360) as f32).to_radians();
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);

        let toast = if is_shiny {
            Some(format!(
                "★ Shiny {} (Lv.{}) appeared!",
                provider.species_name(slot.sp),
                level
            ))
        } else {
            None
        };

        let lifetime_frames = if is_shiny {
            SHINY_TTL_FRAMES
        } else {
            WILD_TTL_MIN_FRAMES + (next_u32(&mut self.rng_state) % (WILD_TTL_SPAN_FRAMES + 1))
        };

        Some((
            ActiveWild {
                id,
                species: slot.sp,
                dex_height_cm,
                form: 0,
                level,
                is_shiny,
                habitat_tile: tile,
                is_water,
                is_flying,
                world_pos: [wx, base_y, wz],
                base_y,
                water_surface_y: ground_y,
                yaw_rad: yaw,
                target_pos: [wx, base_y, wz],
                state_timer: 30 + (next_u32(&mut self.rng_state) % 60),
                is_walking: false,
                offscreen_frames: 0,
                lifetime_frames,
                hop_phase: (id as f32) * 0.9,
                last_grass_tile: None,
                model,
                animator,
            },
            toast,
        ))
    }
}

#[inline]
fn is_airborne_flyer(is_flying: bool, species: u16) -> bool {
    is_flying && !crate::pokexy_models::is_grounded_flying_species(species)
}

#[inline]
fn wild_is_airborne(animator: Option<&PokemonAnimator>, is_flying: bool, species: u16) -> bool {
    animator.map_or_else(
        || is_airborne_flyer(is_flying, species),
        |a| {
            is_flying
                && !crate::pokexy_models::is_flightless_flying_species(species)
                && (a.is_idle_airborne() || a.is_walk_airborne() || a.is_run_airborne())
        },
    )
}

#[inline]
fn wild_water_submersion_depth(vis_h: f32) -> f32 {
    (vis_h * 0.40).clamp(3.0, 20.0)
}

#[inline]
fn wild_water_offset(is_water: bool, is_flying: bool) -> f32 {
    if is_water {
        if is_flying {
            2.5
        } else {
            -2.5
        }
    } else {
        0.0
    }
}

fn resolve_ground_y<P: WildDataProvider>(
    provider: &mut P,
    wx: f32,
    wz: f32,
    p_pos: [f32; 3],
    ground_ref_y: f32,
) -> f32 {
    if let Some(wy) = provider.ground_y_at_world_near(wx, wz, ground_ref_y) {
        if let Some(py) = provider.ground_y_at_world_near(p_pos[0], p_pos[2], ground_ref_y) {
            if (py - ground_ref_y).abs() <= 16.0 {
                return wy + (ground_ref_y - py).clamp(-4.0, 4.0);
            }
            return ground_ref_y + (wy - py);
        }
        return wy;
    }
    ground_ref_y
}

#[cfg(test)]
mod tests {
    use super::*;
    use zakuro_gpu::scene3d::Scene3DSubMesh;

    struct FakeWildProvider {
        encounters: Vec<(u16, Vec<DexZoneSlot>)>,
        grass_rects: Vec<(i32, i32, i32, i32)>,
        grass_tile_id: u8,
        water_rect: Option<(i32, i32, i32, i32)>,
        flying_species: Vec<u16>,
        has_map: bool,
        allows_cave_floor: bool,
        ground_y_fn: Option<fn(f32, f32) -> Option<f32>>,
        species_heights: Vec<(u16, u16)>,
        model_dims: (f32, f32),
    }

    impl Default for FakeWildProvider {
        fn default() -> Self {
            Self {
                encounters: vec![(
                    260,
                    vec![
                        DexZoneSlot {
                            method: "Grass".to_owned(),
                            sp: 653,
                            min: 4,
                            max: 6,
                        },
                        DexZoneSlot {
                            method: "Surf".to_owned(),
                            sp: 16,
                            min: 10,
                            max: 12,
                        },
                    ],
                )],
                grass_rects: vec![(0, 0, 35, 35)],
                grass_tile_id: 3,
                water_rect: None,
                flying_species: vec![17],
                has_map: true,
                allows_cave_floor: false,
                ground_y_fn: None,
                species_heights: Vec::new(),
                model_dims: (16.0, 8.0),
            }
        }
    }

    impl WildDataProvider for FakeWildProvider {
        fn zone_encounters(&mut self, zone_id: u16) -> Vec<DexZoneSlot> {
            self.encounters
                .iter()
                .find(|(z, _)| *z == zone_id)
                .map(|(_, s)| s.clone())
                .unwrap_or_default()
        }

        fn tile_at(&mut self, tx: i32, ty: i32) -> u8 {
            if let Some((x0, y0, x1, y1)) = self.water_rect {
                if (x0..=x1).contains(&tx) && (y0..=y1).contains(&ty) {
                    return 8;
                }
            }
            for &(gx0, gy0, gx1, gy1) in &self.grass_rects {
                if (gx0..=gx1).contains(&tx) && (gy0..=gy1).contains(&ty) {
                    return self.grass_tile_id;
                }
            }
            1
        }

        fn has_map_data(&self) -> bool {
            self.has_map
        }

        fn allows_cave_floor_spawns(&self) -> bool {
            self.allows_cave_floor
        }

        fn species_is_flying(&self, species: u16) -> bool {
            self.flying_species.contains(&species)
        }

        fn species_name(&self, species: u16) -> String {
            format!("Species#{species}")
        }

        fn load_visual(&mut self, _species: u16, _form: u8, _shiny: bool) -> Option<LoadedWildVisual> {
            let (height, max_radius) = self.model_dims;
            Some(LoadedWildVisual::Static(Arc::new(Scene3DModel {
                submeshes: vec![Scene3DSubMesh {
                    positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                    normals: vec![[0.0, 1.0, 0.0]; 3],
                    uvs: vec![[0.0, 0.0]; 3],
                    colors: Vec::new(),
                    indices: vec![0, 1, 2],
                    texture: None,
                    alpha_blend: false,
                    wrap_s: 2,
                    wrap_t: 2,
                    alpha_mask_texture: None,
                    alpha_mask_uvs: Vec::new(),
                    alpha_mask_wrap_s: 2,
                    alpha_mask_wrap_t: 2,
                }],
                min_y: 0.0,
                height,
                max_radius,
            })))
        }

        fn ground_y_at_world(&mut self, wx: f32, wz: f32) -> Option<f32> {
            self.ground_y_fn.and_then(|f| f(wx, wz))
        }

        fn species_height_cm(&self, species: u16) -> u16 {
            self.species_heights
                .iter()
                .find(|(sp, _)| *sp == species)
                .map(|(_, h)| *h)
                .unwrap_or(0)
        }
    }

    fn pose_at_tile(zone_id: u16, tx: f32, ty: f32, y: f32) -> SituationPose {
        SituationPose {
            zone_id,
            tile_x: tx,
            tile_y: ty,
            world_x: tx * TILE_SIZE + TILE_HALF,
            world_y: y,
            world_z: ty * TILE_SIZE + TILE_HALF,
            rot: 0,
        }
    }

    #[test]
    fn spawns_bounded_by_density_habitat_and_shiny_toast() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider::default();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 3;
        cfg.shiny_odds_mode = 6; // Always Shiny

        let pose = pose_at_tile(260, 18.0, 18.0, 0.0);
        let mut seen_toast = false;
        let mut last_insts = Vec::new();
        for _ in 0..90 {
            let (insts, cmd, toast, _) =
                ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
            assert_eq!(cmd, WildEncounterCommand::Suppress);
            if let Some(t) = toast {
                assert!(t.contains("★ Shiny Species#653"));
                seen_toast = true;
            }
            last_insts = insts;
        }
        assert!(seen_toast);
        assert_eq!(ctrl.wilds.len(), 3);
        assert!(last_insts.iter().filter(|i| i.shadow_radius > 0.0).count() == 3);
        for w in &ctrl.wilds {
            assert_eq!(w.species, 653);
            assert!(w.is_shiny);
            assert!((4..=6).contains(&w.level));
            assert_eq!(w.habitat_tile, 3);
        }
    }

    #[test]
    fn contact_and_post_battle_remove_only_engaged_wild_with_cooldown() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider::default();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 2;
        cfg.shiny_odds_mode = 6;

        let pose = pose_at_tile(260, 18.0, 18.0, 0.0);
        for _ in 0..70 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 2);

        // Teleport player right onto wild[0] to trigger contact battle
        let w0_pos = ctrl.wilds[0].world_pos;
        let w0_id = ctrl.wilds[0].id;
        let w1_id = ctrl.wilds[1].id;
        let contact_pose = SituationPose {
            zone_id: 260,
            tile_x: (w0_pos[0] - TILE_HALF) / TILE_SIZE,
            tile_y: (w0_pos[2] - TILE_HALF) / TILE_SIZE,
            world_x: w0_pos[0] + 4.0,
            world_y: 0.0,
            world_z: w0_pos[2],
            rot: 0,
        };
        let (_insts, cmd, _, _) =
            ctrl.step_with_provider(&mut prov, Some(contact_pose), &cfg, false, None, "CRO+RAM");
        assert!(matches!(cmd, WildEncounterCommand::Trigger { species: 653, is_shiny: true, .. }));
        assert_eq!(ctrl.engaged_id, Some(w0_id));

        // Battle begins -> engaged wild despawns, second wild stays queued for return
        ctrl.step_with_provider(&mut prov, Some(contact_pose), &cfg, true, None, "CRO+RAM");
        assert_eq!(ctrl.wilds.len(), 1);
        assert_eq!(ctrl.wilds[0].id, w1_id);

        // Exit battle onto wild[1]: post_battle_cooldown blocks immediate re-trigger!
        let w1_pos = ctrl.wilds[0].world_pos;
        let overlap_w1 = SituationPose {
            zone_id: 260,
            tile_x: (w1_pos[0] - TILE_HALF) / TILE_SIZE,
            tile_y: (w1_pos[2] - TILE_HALF) / TILE_SIZE,
            world_x: w1_pos[0],
            world_y: 0.0,
            world_z: w1_pos[2],
            rot: 0,
        };
        let (insts_after, cmd_after, _, _) =
            ctrl.step_with_provider(&mut prov, Some(overlap_w1), &cfg, false, None, "CRO+RAM");
        assert!(!insts_after.is_empty());
        assert_eq!(cmd_after, WildEncounterCommand::Suppress);
    }

    #[test]
    fn water_flying_hovers_while_swimmer_submerges_and_zone_change_clears() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            encounters: vec![(
                300,
                vec![DexZoneSlot {
                    method: "Surf".to_owned(),
                    sp: 17,
                    min: 5,
                    max: 5,
                }],
            )],
            grass_rects: vec![(0, 0, 1, 1)],
            water_rect: Some((0, 0, 35, 35)),
            flying_species: vec![17],
            has_map: true,
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;
        let pose = pose_at_tile(300, 18.0, 18.0, 10.0);
        for _ in 0..35 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        let (insts_fly, _, _, _) =
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        assert_eq!(ctrl.wilds.len(), 1);
        assert!(ctrl.wilds[0].is_water && ctrl.wilds[0].is_flying);
        assert!((ctrl.wilds[0].base_y - 12.5).abs() < 1e-4);
        assert_eq!(insts_fly[0].water_clip_y, None);

        // Non-flying swimmer spawns partially submerged by ~40% of its visual height with
        // water_clip_y at surface (10.0) and a waterline ripple ring (shadow_radius > 0).
        prov.flying_species.clear();
        let pose_new_zone = pose_at_tile(301, 18.0, 18.0, 10.0);
        prov.encounters = vec![(
            301,
            vec![DexZoneSlot {
                method: "Surf".to_owned(),
                sp: 129,
                min: 5,
                max: 5,
            }],
        )];
        let mut last_insts = Vec::new();
        for _ in 0..35 {
            let (insts, _, _, _) = ctrl.step_with_provider(
                &mut prov,
                Some(pose_new_zone),
                &cfg,
                false,
                None,
                "CRO+RAM",
            );
            last_insts = insts;
        }
        assert_eq!(ctrl.wilds.len(), 1);
        assert_eq!(ctrl.wilds[0].species, 129);
        assert!(
            ctrl.wilds[0].base_y <= 7.0 && ctrl.wilds[0].base_y >= -1.0,
            "swimmer should be submerged 3..10.5 units below y=10.0, got {}",
            ctrl.wilds[0].base_y
        );
        assert_eq!(last_insts[0].water_clip_y, Some(10.0));
        assert!(last_insts[0].shadow_radius > 0.0);

        // Extreme vertical cliff with global Y offset (`py = 0, ground_ref_y = 50, water wy = -237.5`)
        // must reject water spawns completely rather than hoisting them to cliff elevation `50.0`.
        fn cliff_ocean_offset_y(wx: f32, wz: f32) -> Option<f32> {
            let tx = ((wx - TILE_HALF) / TILE_SIZE).round() as i32;
            let ty = ((wz - TILE_HALF) / TILE_SIZE).round() as i32;
            Some(if (tx - 18).abs() <= 2 && (ty - 18).abs() <= 2 {
                0.0
            } else {
                -237.5
            })
        }
        let mut ctrl_r8 = WildOverworldController::new();
        let mut prov_r8 = FakeWildProvider {
            encounters: vec![(
                302,
                vec![DexZoneSlot {
                    method: "Surf".to_owned(),
                    sp: 320,
                    min: 25,
                    max: 25,
                }],
            )],
            grass_rects: Vec::new(),
            water_rect: Some((0, 0, 35, 35)),
            flying_species: Vec::new(),
            ground_y_fn: Some(cliff_ocean_offset_y),
            ..FakeWildProvider::default()
        };
        let r8_pose = pose_at_tile(302, 18.0, 18.0, 50.0);
        for _ in 0..80 {
            ctrl_r8.step_with_provider(&mut prov_r8, Some(r8_pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(
            ctrl_r8.wilds.is_empty(),
            "water spawns far below cliff overhang must be rejected, not floated up to y=50"
        );
    }

    #[test]
    fn small_patch_caps_spawn_limit_below_configured_density() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            // 6x3 = 18 tiles (similar to Route 2 entrance patch)
            grass_rects: vec![(7, 14, 12, 16)],
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 6;

        let pose = pose_at_tile(260, 10.0, 10.0, 0.0);
        for _ in 0..250 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
    }

    #[test]
    fn two_patches_enforce_per_patch_area_cap_independently() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            // Small patch: 6x3 = 18 tiles (cap 1); Medium patch: 8x5 = 40 tiles (cap 2)
            grass_rects: vec![(12, 19, 17, 21), (11, 6, 18, 10)],
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 6;

        let pose = pose_at_tile(260, 15.0, 15.0, 0.0);
        for _ in 0..500 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        let in_small = ctrl
            .wilds
            .iter()
            .filter(|w| {
                let (tx, ty) = world_to_tile(w.world_pos[0], w.world_pos[2]);
                (12..=17).contains(&tx) && (19..=21).contains(&ty)
            })
            .count();
        let in_medium = ctrl
            .wilds
            .iter()
            .filter(|w| {
                let (tx, ty) = world_to_tile(w.world_pos[0], w.world_pos[2]);
                (11..=18).contains(&tx) && (6..=10).contains(&ty)
            })
            .count();
        assert_eq!(in_small, 1);
        assert_eq!(in_medium, 2);
        assert_eq!(ctrl.wilds.len(), 3);
    }

    #[test]
    fn battle_triggers_only_on_contact_not_mid_range() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider::default();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;

        let pose = pose_at_tile(260, 18.0, 18.0, 0.0);
        for _ in 0..40 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        let w_pos = ctrl.wilds[0].world_pos;

        // Stationary at 22.0u (beyond CONTACT_TRIGGER_DIST = 19.0u): reset prev_player_pos first so
        // velocity is zero, then confirm mid-range stationary stays Suppress.
        let mid_pose = SituationPose {
            zone_id: 260,
            tile_x: (w_pos[0] + 22.0 - TILE_HALF) / TILE_SIZE,
            tile_y: (w_pos[2] - TILE_HALF) / TILE_SIZE,
            world_x: w_pos[0] + 22.0,
            world_y: 0.0,
            world_z: w_pos[2],
            rot: 0,
        };
        ctrl.prev_player_pos = None;
        let (_insts, cmd_mid, _, _) =
            ctrl.step_with_provider(&mut prov, Some(mid_pose), &cfg, false, None, "CRO+RAM");
        assert_eq!(cmd_mid, WildEncounterCommand::Suppress);
        assert!(ctrl.pending_trigger.is_none());

        // 16.0u away: running into the wild triggers encounter immediately
        let near_pose = SituationPose {
            world_x: w_pos[0] + 16.0,
            ..mid_pose
        };
        let (_insts, cmd_near, _, _) =
            ctrl.step_with_provider(&mut prov, Some(near_pose), &cfg, false, None, "CRO+RAM");
        assert!(matches!(cmd_near, WildEncounterCommand::Trigger { .. }));
        assert!(ctrl.pending_trigger.is_some());
        assert!(!ctrl.trigger_is_prearm);

        // Walking past ENGAGE_CANCEL_DIST (26.0u) cancels the armed trigger instead of firing late
        let far_pose = SituationPose {
            world_x: w_pos[0] + 30.0,
            ..mid_pose
        };
        let (_insts, cmd_far, _, _) =
            ctrl.step_with_provider(&mut prov, Some(far_pose), &cfg, false, None, "CRO+RAM");
        assert_eq!(cmd_far, WildEncounterCommand::Suppress);
        assert!(ctrl.pending_trigger.is_none());
        assert!(ctrl.engaged_id.is_none());
    }

    #[test]
    fn predictive_prearm_triggers_on_direct_approach_and_cancels_on_turn_away() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider::default();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;

        let pose = pose_at_tile(260, 18.0, 18.0, 0.0);
        for _ in 0..40 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        let w_pos = ctrl.wilds[0].world_pos;
        let wid = ctrl.wilds[0].id;

        // 1. Tangential movement at 24.0u does not pre-arm
        ctrl.prev_player_pos = None;
        let tan_start = SituationPose {
            world_x: w_pos[0] + 24.0,
            world_z: w_pos[2] - 2.0,
            ..pose
        };
        ctrl.step_with_provider(&mut prov, Some(tan_start), &cfg, false, None, "CRO+RAM");
        let tan_next = SituationPose {
            world_x: w_pos[0] + 24.0,
            world_z: w_pos[2],
            ..pose
        };
        let (_insts, cmd_tan, _, _) =
            ctrl.step_with_provider(&mut prov, Some(tan_next), &cfg, false, None, "CRO+RAM");
        assert_eq!(cmd_tan, WildEncounterCommand::Suppress);
        assert!(!ctrl.trigger_is_prearm);

        // 2. Direct approach (26.5u -> 24.0u) pre-arms Trigger before physical contact
        ctrl.prev_player_pos = None;
        let app_start = SituationPose {
            world_x: w_pos[0] + 26.5,
            world_z: w_pos[2],
            ..pose
        };
        ctrl.step_with_provider(&mut prov, Some(app_start), &cfg, false, None, "CRO+RAM");
        let app_step = SituationPose {
            world_x: w_pos[0] + 24.0,
            world_z: w_pos[2],
            ..pose
        };
        let (_insts, cmd_app, _, _) =
            ctrl.step_with_provider(&mut prov, Some(app_step), &cfg, false, None, "CRO+RAM");
        assert!(matches!(cmd_app, WildEncounterCommand::Trigger { .. }));
        assert!(ctrl.trigger_is_prearm);
        assert_eq!(ctrl.engaged_id, Some(wid));

        // 3. Stepping away before contact cancels the pre-armed trigger immediately
        let back_step = SituationPose {
            world_x: w_pos[0] + 26.5,
            world_z: w_pos[2],
            ..pose
        };
        let (_insts, cmd_back, _, _) =
            ctrl.step_with_provider(&mut prov, Some(back_step), &cfg, false, None, "CRO+RAM");
        assert_eq!(cmd_back, WildEncounterCommand::Suppress);
        assert!(ctrl.pending_trigger.is_none());
        assert!(!ctrl.trigger_is_prearm);
        assert!(ctrl.engaged_id.is_none());
    }

    #[test]
    fn frame0_input_direction_prearms_before_player_moves() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider::default();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;

        let pose = pose_at_tile(260, 18.0, 18.0, 0.0);
        for _ in 0..40 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        let w_pos = ctrl.wilds[0].world_pos;

        // Player stationary at +25.0u on X axis: pressing perpendicular (+Z) stays Suppress,
        // while pressing straight toward the wild (-X) immediately pre-arms on Frame 0!
        ctrl.prev_player_pos = None;
        let wait_pose = SituationPose {
            world_x: w_pos[0] + 25.0,
            world_z: w_pos[2],
            ..pose
        };
        let (_insts, cmd_perp, _, _) = ctrl.step_with_provider(
            &mut prov,
            Some(wait_pose),
            &cfg,
            false,
            Some([0.0, 1.0]),
            "CRO+RAM",
        );
        assert_eq!(cmd_perp, WildEncounterCommand::Suppress);
        assert!(!ctrl.trigger_is_prearm);

        let (_insts, cmd_dir, _, nudge) = ctrl.step_with_provider(
            &mut prov,
            Some(wait_pose),
            &cfg,
            false,
            Some([-1.0, 0.0]),
            "CRO+RAM",
        );
        assert!(matches!(cmd_dir, WildEncounterCommand::Trigger { .. }));
        assert!(ctrl.trigger_is_prearm);
        assert!(nudge.is_none());
    }

    #[test]
    fn contact_auto_nudge_fires_when_stationary_on_wild_and_respects_user_input() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider::default();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;

        let pose = pose_at_tile(260, 18.0, 18.0, 0.0);
        for _ in 0..40 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        let w_pos = ctrl.wilds[0].world_pos;
        ctrl.wilds[0].is_walking = false;
        ctrl.wilds[0].state_timer = 999;

        // Overlap at +10.0u on X axis (direction toward wild = -X => negative circle_x)
        let overlap_pose = SituationPose {
            world_x: w_pos[0] + 10.0,
            world_z: w_pos[2],
            ..pose
        };
        // Frame 1 of contact: no nudge yet while still within CONTACT_NUDGE_DELAY_FRAMES (2)
        let (_i1, cmd1, _, n1) =
            ctrl.step_with_provider(&mut prov, Some(overlap_pose), &cfg, false, None, "CRO+RAM");
        assert!(matches!(cmd1, WildEncounterCommand::Trigger { .. }));
        assert!(n1.is_none());

        // User holding input suppresses auto-nudge
        let (_i_in, _cmd_in, _, n_in) = ctrl.step_with_provider(
            &mut prov,
            Some(overlap_pose),
            &cfg,
            false,
            Some([1.0, 0.0]),
            "CRO+RAM",
        );
        assert!(n_in.is_none());

        // Frame 3 with no user input emits synthetic nudge pointing toward the wild (-X)
        let (_i3, cmd3, _, n3) =
            ctrl.step_with_provider(&mut prov, Some(overlap_pose), &cfg, false, None, "CRO+RAM");
        assert!(matches!(cmd3, WildEncounterCommand::Trigger { .. }));
        let n3 = n3.expect("stationary overlap must emit micro-step nudge");
        assert!(n3[0] < -0.7 && n3[1].abs() < 0.05);

        // Entering battle clears contact_frames and emits no nudge
        let (_ib, _cmdb, _, nb) =
            ctrl.step_with_provider(&mut prov, Some(overlap_pose), &cfg, true, None, "CRO+RAM");
        assert!(nb.is_none());
        assert_eq!(ctrl.contact_frames, 0);
    }

    #[test]
    fn grayscale_despawn_rules_ttl_offscreen_grace_hard_distance_and_shiny_protection() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider::default();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;

        let pose = pose_at_tile(260, 18.0, 18.0, 0.0);
        for _ in 0..40 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);

        // Place wild right at player distance = 100.0u (inside 175.0u) with short TTL = 2 frames
        ctrl.wilds[0].world_pos = [pose.world_x + 100.0, 0.0, pose.world_z];
        ctrl.wilds[0].target_pos = ctrl.wilds[0].world_pos;
        ctrl.wilds[0].is_walking = false;
        ctrl.wilds[0].state_timer = 999;
        ctrl.wilds[0].is_shiny = false;
        ctrl.wilds[0].lifetime_frames = 2;

        // While in battle, TTL is paused completely
        for _ in 0..10 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, true, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        assert_eq!(ctrl.wilds[0].lifetime_frames, 2);

        // Two overworld frames deplete TTL and despawn the normal wild
        ctrl.spawn_cooldown = 999;
        ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        assert_eq!(ctrl.wilds.len(), 1);
        ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        assert!(ctrl.wilds.is_empty());

        // Spawn again and test Shiny protection at TTL = 0 while on-screen (< 175.0u)
        ctrl.spawn_cooldown = 0;
        for _ in 0..35 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        ctrl.wilds[0].world_pos = [pose.world_x + 100.0, 0.0, pose.world_z];
        ctrl.wilds[0].is_walking = false;
        ctrl.wilds[0].state_timer = 999;
        ctrl.wilds[0].is_shiny = true;
        ctrl.wilds[0].lifetime_frames = 1;
        ctrl.spawn_cooldown = 999;

        for _ in 0..5 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1, "shiny must not despawn while visible on screen");

        // Moving shiny past OFFSCREEN_DESPAWN_DIST (200.0u > 175.0u) with TTL = 0 despawns it
        ctrl.wilds[0].world_pos = [pose.world_x + 200.0, 0.0, pose.world_z];
        ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        assert!(ctrl.wilds.is_empty());

        // Test 7-second offscreen grace + reset when back in range + hard distance cutoff (> 340u)
        ctrl.spawn_cooldown = 0;
        for _ in 0..35 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        ctrl.wilds[0].world_pos = [pose.world_x + 200.0, 0.0, pose.world_z];
        ctrl.wilds[0].is_walking = false;
        ctrl.wilds[0].state_timer = 999;
        ctrl.wilds[0].lifetime_frames = 5000;
        ctrl.spawn_cooldown = 999;

        for _ in 0..400 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        assert_eq!(ctrl.wilds[0].offscreen_frames, 400);

        // Bringing wild back inside 175.0u resets offscreen_frames to 0
        ctrl.wilds[0].world_pos = [pose.world_x + 100.0, 0.0, pose.world_z];
        ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        assert_eq!(ctrl.wilds.len(), 1);
        assert_eq!(ctrl.wilds[0].offscreen_frames, 0);

        // Moving to 200.0u for 421 frames triggers the 7s offscreen despawn
        ctrl.wilds[0].world_pos = [pose.world_x + 200.0, 0.0, pose.world_z];
        for _ in 0..=OFFSCREEN_GRACE_FRAMES {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(ctrl.wilds.is_empty());

        // Hard far-distance cutoff (> 340.0u) despawns in a single frame
        ctrl.spawn_cooldown = 0;
        for _ in 0..35 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        ctrl.wilds[0].world_pos = [pose.world_x + 350.0, 0.0, pose.world_z];
        ctrl.wilds[0].lifetime_frames = 5000;
        ctrl.spawn_cooldown = 999;
        ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        assert!(ctrl.wilds.is_empty());
    }

    #[test]
    fn walking_wilds_in_tall_grass_emit_grounded_disturbed_grass_and_water_never_does() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            grass_rects: vec![(0, 0, 24, 35)],
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;

        let pose = pose_at_tile(260, 18.0, 18.0, 12.0);
        for _ in 0..40 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);

        // Moving inside tall grass emits a grounded disturbed-grass clump (shadow_radius == 0, y <= 11.5)
        ctrl.wilds[0].is_walking = true;
        ctrl.wilds[0].target_pos = [
            ctrl.wilds[0].world_pos[0] + 36.0,
            ctrl.wilds[0].base_y,
            ctrl.wilds[0].world_pos[2],
        ];
        ctrl.wilds[0].state_timer = 120;

        let mut saw_grass = false;
        let mut saw_quad_push = false;
        let mut queued_hide = false;
        for _ in 0..10 {
            let (insts, _, _, _) =
                ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
            while let Some((hide, _)) = ctrl.pop_kusa_op() {
                if hide {
                    queued_hide = true;
                }
            }
            if ctrl
                .disturbed_grass
                .iter()
                .any(|d| d.quad_state.iter().any(|&s| matches!(s, 0 | 2)))
            {
                saw_quad_push = true;
            }
            let grass_insts: Vec<_> = insts.iter().filter(|i| i.shadow_radius == 0.0).collect();
            if !grass_insts.is_empty() {
                saw_grass = true;
                for g in &grass_insts {
                    assert!(
                        (g.world_pos[1] - 12.0).abs() < 1.0,
                        "grass must sit flush on ground Y=12.0, got {}",
                        g.world_pos[1]
                    );
                    assert!(g.model.height <= 11.5);
                }
            }
        }
        assert!(saw_grass, "moving wild in tall grass must emit grounded grass animation");
        assert!(saw_quad_push, "moving wild in tall grass must push nearby grass quadrants outward");
        assert!(queued_hide, "moving wild outside player's 3x3 zone must queue HideStaticGrass");

        // Moving the wild onto a non-grass path tile outside the patch causes the grass to settle & queue ShowStaticGrass
        ctrl.wilds[0].is_walking = false;
        ctrl.wilds[0].state_timer = 200;
        let (off_wx, off_wz) = tile_to_world_xz(27, 18);
        ctrl.wilds[0].world_pos[0] = off_wx;
        ctrl.wilds[0].world_pos[2] = off_wz;
        let mut queued_show = false;
        for _ in 0..45 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
            while let Some((hide, _)) = ctrl.pop_kusa_op() {
                if !hide {
                    queued_show = true;
                }
            }
        }
        assert!(queued_show, "settling grass must queue ShowStaticGrass to restore static tuft");
        assert!(ctrl.hidden_grass_tiles.is_empty());
        let (after_settle, _, _, _) =
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        assert!(
            after_settle.iter().all(|i| i.shadow_radius > 0.0),
            "disturbed grass must expire after 0.65s idle settle"
        );

        // Moving on non-grass tiles (path tile = 1) or as a Water wild NEVER emits grass
        let mut path_prov = FakeWildProvider {
            grass_rects: Vec::new(),
            encounters: vec![(
                260,
                vec![DexZoneSlot {
                    method: "Surf".to_owned(),
                    sp: 72,
                    min: 10,
                    max: 10,
                }],
            )],
            ..FakeWildProvider::default()
        };
        ctrl.wilds[0].is_water = true;
        ctrl.wilds[0].is_walking = true;
        ctrl.wilds[0].target_pos[0] += 36.0;
        for _ in 0..10 {
            let (insts, _, _, _) =
                ctrl.step_with_provider(&mut path_prov, Some(pose), &cfg, false, None, "CRO+RAM");
            assert!(
                insts.iter().all(|i| i.shadow_radius == 0.0) == false
                    || insts.iter().all(|i| i.model.height != 10.5),
                "water/non-grass must never emit disturbed grass"
            );
            assert!(ctrl.disturbed_grass.is_empty());
        }
    }

    #[test]
    fn santalune_stale_prewarp_y_recovers_and_never_floats() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            encounters: vec![
                (
                    260,
                    vec![DexZoneSlot {
                        method: "Grass".to_owned(),
                        sp: 653,
                        min: 4,
                        max: 4,
                    }],
                ),
                (
                    285,
                    vec![DexZoneSlot {
                        method: "Grass".to_owned(),
                        sp: 511,
                        min: 4,
                        max: 4,
                    }],
                ),
            ],
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;

        // Route 2 ground at +54.0.
        let r2_pose = pose_at_tile(260, 18.0, 18.0, 54.0);
        for _ in 0..40 {
            ctrl.step_with_provider(&mut prov, Some(r2_pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        assert!((ctrl.wilds[0].base_y - 54.0).abs() < 0.5);

        // Warp into Santalune Forest while player RAM world_y still reports stale pre-warp +54.0 for 10 frames!
        let stale_forest_pose = pose_at_tile(285, 18.0, 18.0, 54.0);
        for _ in 0..10 {
            ctrl.step_with_provider(&mut prov, Some(stale_forest_pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(
            ctrl.wilds.is_empty(),
            "wilds must not spawn during post-warp Y settle frames"
        );

        // Player settles onto Santalune Forest ground at Y = -2.0.
        let settled_forest_pose = pose_at_tile(285, 18.0, 18.0, -2.0);
        for _ in 0..50 {
            ctrl.step_with_provider(&mut prov, Some(settled_forest_pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        assert!(
            (ctrl.wilds[0].base_y - (-2.0)).abs() < 0.5,
            "Santalune wild base_y={} should be grounded near -2.0, never sky-floating at +54",
            ctrl.wilds[0].base_y
        );
    }

    #[test]
    fn coll_heightmap_grounds_wild_on_sloped_valley_and_handles_global_offset() {
        fn aligned_valley_y(wx: f32, _wz: f32) -> Option<f32> {
            // Player tile (18) is at y=54.0; surrounding valley grass tiles are at y=24.0.
            let tx = (wx / TILE_SIZE).floor() as i32;
            Some(if tx == 18 { 54.0 } else { 24.0 })
        }

        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            grass_rects: vec![(0, 0, 16, 35), (20, 0, 35, 35)],
            ground_y_fn: Some(aligned_valley_y),
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;

        let ridge_pose = pose_at_tile(260, 18.0, 18.0, 54.0);
        for _ in 0..60 {
            ctrl.step_with_provider(&mut prov, Some(ridge_pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl.wilds.len(), 1);
        assert!(
            (ctrl.wilds[0].base_y - 24.0).abs() < 0.5,
            "valley wild should rest at coll floor 24.0, got {}",
            ctrl.wilds[0].base_y
        );

        // Now verify constant global Y offset (coll py=0, grass wy=-12 while pose.world_y=50 -> 50 - 12 = 38).
        fn offset_slope_y(wx: f32, _wz: f32) -> Option<f32> {
            let tx = (wx / TILE_SIZE).floor() as i32;
            Some(if tx == 18 { 0.0 } else { -12.0 })
        }
        let mut ctrl_off = WildOverworldController::new();
        let mut prov_off = FakeWildProvider {
            grass_rects: vec![(0, 0, 16, 35), (20, 0, 35, 35)],
            ground_y_fn: Some(offset_slope_y),
            ..FakeWildProvider::default()
        };
        let off_pose = pose_at_tile(261, 18.0, 18.0, 50.0);
        prov_off.encounters = vec![(
            261,
            vec![DexZoneSlot {
                method: "Grass".to_owned(),
                sp: 653,
                min: 4,
                max: 4,
            }],
        )];
        for _ in 0..60 {
            ctrl_off.step_with_provider(&mut prov_off, Some(off_pose), &cfg, false, None, "CRO+RAM");
        }
        assert_eq!(ctrl_off.wilds.len(), 1);
        assert!(
            (ctrl_off.wilds[0].base_y - 38.0).abs() < 0.5,
            "offset slope wild should be at 38.0, got {}",
            ctrl_off.wilds[0].base_y
        );

        // Cliffs steeper than 42 units must reject spawn completely.
        fn extreme_cliff_y(wx: f32, _wz: f32) -> Option<f32> {
            let tx = (wx / TILE_SIZE).floor() as i32;
            Some(if tx == 18 { 60.0 } else { 0.0 })
        }
        let mut ctrl_cliff = WildOverworldController::new();
        let mut prov_cliff = FakeWildProvider {
            grass_rects: vec![(0, 0, 16, 35), (20, 0, 35, 35)],
            ground_y_fn: Some(extreme_cliff_y),
            ..FakeWildProvider::default()
        };
        let cliff_pose = pose_at_tile(260, 18.0, 18.0, 60.0);
        for _ in 0..80 {
            ctrl_cliff.step_with_provider(&mut prov_cliff, Some(cliff_pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(
            ctrl_cliff.wilds.is_empty(),
            "extreme >42 unit vertical cliff must reject spawns, got {:?}",
            ctrl_cliff.wilds.len()
        );
    }

    #[test]
    fn dunsparce_and_stunfisk_scale_bounded_horizontally() {
        for (species, height, max_radius, dex_cm) in [
            (206u16, 49.1f32, 71.8f32, 150u16), // Dunsparce: length 143.6 cm
            (618u16, 8.2f32, 37.35f32, 70u16),  // Stunfisk: pancake width 74.7 cm
        ] {
            let mut ctrl = WildOverworldController::new();
            let mut prov = FakeWildProvider {
                encounters: vec![(
                    260,
                    vec![DexZoneSlot {
                        method: "Grass".to_owned(),
                        sp: species,
                        min: 5,
                        max: 5,
                    }],
                )],
                species_heights: vec![(species, dex_cm)],
                model_dims: (height, max_radius),
                ..FakeWildProvider::default()
            };
            let mut cfg = PokeZConfig::default();
            cfg.overworld_wild_density = 1;

            let pose = pose_at_tile(260, 18.0, 18.0, 0.0);
            let mut insts = Vec::new();
            for _ in 0..60 {
                let (frame_insts, _, _, _) =
                    ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
                insts = frame_insts;
            }
            assert_eq!(ctrl.wilds.len(), 1);
            let diam = max_radius * 2.0;
            let body_inst = insts
                .iter()
                .find(|i| i.shadow_radius > 0.0)
                .expect("expected active wild body instance");
            let rendered_xz = body_inst.scale * diam;
            assert!(
                rendered_xz <= 21.0,
                "species #{species} rendered XZ span {rendered_xz:.2} exceeded 21.0 world units"
            );
        }
    }

    #[test]
    fn no_random_encounters_keeps_overworld_wild_contact_triggers_active() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider::default();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;
        cfg.no_random_encounters = true;

        let pose = pose_at_tile(260, 18.0, 18.0, 0.0);
        for _ in 0..45 {
            let (_insts, cmd, _, _) =
                ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
            assert_eq!(cmd, WildEncounterCommand::Suppress);
        }
        assert_eq!(ctrl.wilds.len(), 1);

        let w_pos = ctrl.wilds[0].world_pos;
        let contact_pose = SituationPose {
            world_x: w_pos[0] + 8.0,
            world_z: w_pos[2],
            ..pose
        };
        let (_insts, cmd_hit, _, _) =
            ctrl.step_with_provider(&mut prov, Some(contact_pose), &cfg, false, None, "CRO+RAM");
        assert!(matches!(cmd_hit, WildEncounterCommand::Trigger { species: 653, .. }));
    }

    #[test]
    fn real_rom_loads_all_five_native_grass_swing_models_and_animates_vertices() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = Title::load(rom_path).expect("load Pokemon X");
        let mut lib = NativeGrassLibrary::load_from_title(&title).expect("a/2/3/0 native grass");
        for tile_class in 3u8..=7u8 {
            let max_f = lib
                .max_frames_for_tile(tile_class)
                .unwrap_or_else(|| panic!("missing max_frames for tile {tile_class}"));
            assert!(
                (8.0..=60.0).contains(&max_f),
                "tile {tile_class} expected gentle sswing clip in 8..=60f, got {max_f}"
            );
            let m0 = lib
                .eval_parted_for_tile(tile_class, 0.0, [0.0; 4], 1.0)
                .unwrap_or_else(|| panic!("missing frame 0 for tile {tile_class}"));
            let m3 = lib
                .eval_parted_for_tile(tile_class, (max_f * 0.25).max(2.0), [0.0; 4], 1.0)
                .unwrap_or_else(|| panic!("missing mid-frame for tile {tile_class}"));
            let m_parted = lib
                .eval_parted_for_tile(tile_class, 0.0, [1.0; 4], 0.0)
                .unwrap_or_else(|| panic!("missing parted pose for tile {tile_class}"));
            assert!(!m0.submeshes.is_empty());
            let (max_h, max_r) = if tile_class == 4 {
                (65.0f32, 25.0f32)
            } else {
                (38.0f32, 20.0f32)
            };
            assert!(
                m0.min_y >= -2.0 && m0.height <= max_h && m0.max_radius <= max_r,
                "tile {tile_class} unexpected bounds min_y={} h={} r={}",
                m0.min_y,
                m0.height,
                m0.max_radius
            );
            assert!(
                m0.submeshes.iter().any(|sm| sm.texture.is_some()),
                "tile {tile_class} missing embedded texture"
            );
            for sm in &m0.submeshes {
                assert_eq!(sm.wrap_s, 0, "tile {tile_class} wrap_s must be ClampToEdge");
                assert_eq!(sm.wrap_t, 0, "tile {tile_class} wrap_t must be ClampToEdge");
                assert!(
                    sm.normals.is_empty(),
                    "tile {tile_class} normals must be cleared on grass snapshot"
                );
                assert_eq!(
                    sm.colors.len(),
                    sm.positions.len(),
                    "tile {tile_class} must bake concave bowl AO vertex colors"
                );
                assert!(
                    sm.uvs
                        .iter()
                        .all(|uv| uv[0] > 0.0 && uv[0] < 1.0 && uv[1] > 0.0 && uv[1] < 1.0),
                    "tile {tile_class} UVs must be clamped strictly inside (0, 1) to prevent atlas wrap"
                );
            }
            // Verify native world scale fits cleanly within 1-tile (<= 19u) Kalos footprint
            let scale = lib.tile_scale_for_tile(tile_class);
            let world_diam = m0.max_radius * 2.0 * scale;
            if tile_class != 4 {
                assert!(
                    (15.0..=19.0).contains(&world_diam),
                    "tile {tile_class} scaled footprint {world_diam} should match ~1-tile Kalos tuft"
                );
            }
            if tile_class == 3 {
                // Verify EffectEncKusa 12-clip per-quadrant playback isolates quadrant 0 when only quadrant 0 is stepped on.
                let k_idle = lib.eval_kusa_for_tile(3, [3; 4], [0.0; 4], None).unwrap();
                let k_q0 = lib.eval_kusa_for_tile(3, [0, 3, 3, 3], [1.5, 0.0, 0.0, 0.0], None).unwrap();
                let mut q0_delta = 0.0f32;
                for (sa, sb) in k_idle.submeshes.iter().zip(k_q0.submeshes.iter()) {
                    for (pa, pb) in sa.positions.iter().zip(sb.positions.iter()) {
                        let d = ((pb[0] - pa[0]).powi(2) + (pb[1] - pa[1]).powi(2) + (pb[2] - pa[2]).powi(2)).sqrt();
                        q0_delta = q0_delta.max(d);
                    }
                }
                assert!(
                    q0_delta > 0.1,
                    "EffectEncKusa quadrant 0 step-in clip must visibly deform quadrant 0 (delta={q0_delta})"
                );
            }
            let mut max_delta = 0.0f32;
            for (s0, s3) in m0.submeshes.iter().zip(m3.submeshes.iter()) {
                for (p0, p3) in s0.positions.iter().zip(s3.positions.iter()) {
                    let dx = p3[0] - p0[0];
                    let dy = p3[1] - p0[1];
                    let dz = p3[2] - p0[2];
                    max_delta = max_delta.max((dx * dx + dy * dy + dz * dz).sqrt());
                }
            }
            assert!(
                max_delta > 0.05,
                "tile {tile_class} sswing vertices did not move cleanly (delta={max_delta})"
            );

            // Verify 4-quadrant parting (`quad_push = [1.0; 4]`) strictly pushes the same upper-tip vertices outward!
            let tip_thresh = m0.height * 0.4;
            let mut r_rest_sum = 0.0f32;
            let mut r_parted_sum = 0.0f32;
            let mut cnt = 0u32;
            for (s0, sp) in m0.submeshes.iter().zip(m_parted.submeshes.iter()) {
                for (p0, pp) in s0.positions.iter().zip(sp.positions.iter()) {
                    if p0[1] > tip_thresh {
                        r_rest_sum += (p0[0] * p0[0] + p0[2] * p0[2]).sqrt();
                        r_parted_sum += (pp[0] * pp[0] + pp[2] * pp[2]).sqrt();
                        cnt += 1;
                    }
                }
            }
            assert!(cnt > 0, "tile {tile_class} had no upper-tip vertices");
            let r_rest = r_rest_sum / (cnt as f32);
            let r_parted = r_parted_sum / (cnt as f32);
            assert!(
                r_parted > r_rest + 0.3,
                "tile {tile_class} quad_push=[1;4] must bend tips outward (rest={r_rest:.2}, parted={r_parted:.2})"
            );
        }
    }

    #[test]
    fn kalos_time_tint_and_actor_shadows_match_overworld_expectations() {
        assert_eq!(kalos_outdoor_time_tint(12, 0), [1.0, 1.0, 1.0]);
        assert_eq!(kalos_outdoor_time_tint(19, 26), [1.0, 1.0, 1.0]);
        let night = kalos_outdoor_time_tint(20, 19);
        assert!(
            (night[0] - 0.49).abs() < 0.02
                && (night[1] - 0.43).abs() < 0.02
                && (night[2] - 0.58).abs() < 0.02,
            "unexpected night tint {night:?}"
        );
        let dusk = kalos_outdoor_time_tint(19, 45);
        assert!(dusk[1] > night[1] && dusk[1] < 1.0);

        // Verify small starter/wild models receive a clearly visible >= 6.4-unit shadow ring
        let small_model = Scene3DModel {
            submeshes: Vec::new(),
            min_y: 0.0,
            height: 36.0,
            max_radius: 15.0,
        };
        let (scale, shadow_r) = crate::pokexy_models::overworld_pokemon_scale(&small_model, 40);
        let body_r = small_model.max_radius * scale;
        assert!(
            shadow_r >= 6.4 && shadow_r > body_r,
            "small Pokemon shadow_r={shadow_r} must extend past body_r={body_r}"
        );
    }

    #[test]
    fn land_flying_wild_hovers_above_ground_while_keeping_grounded_shadow() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            encounters: vec![(
                260,
                vec![DexZoneSlot {
                    method: "Grass".to_owned(),
                    sp: 17, // Pidgeotto (Airborne Flying)
                    min: 4,
                    max: 4,
                }],
            )],
            flying_species: vec![17, 83],
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 1;

        let pose = pose_at_tile(260, 18.0, 18.0, 10.0);
        let mut insts = Vec::new();
        for _ in 0..45 {
            let (fi, _, _, _) =
                ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
            insts = fi;
        }
        assert_eq!(ctrl.wilds.len(), 1);
        let fly_inst = insts
            .iter()
            .find(|i| i.shadow_radius > 0.0)
            .expect("flying wild instance");
        assert!(
            (fly_inst.world_pos[1] - 10.0).abs() < 0.1,
            "shadow ground Y must stay planted at 10.0, got {}",
            fly_inst.world_pos[1]
        );
        assert!(
            fly_inst.bob_y >= 15.0,
            "airborne flying wild must hover at head level off ground, got bob_y={}",
            fly_inst.bob_y
        );

        // Farfetch'd (#083) is Flying-type with a grounded 3D model -> must stay on ground
        ctrl.wilds.clear();
        prov.encounters = vec![(
            261,
            vec![DexZoneSlot {
                method: "Grass".to_owned(),
                sp: 83,
                min: 4,
                max: 4,
            }],
        )];
        let pose2 = pose_at_tile(261, 18.0, 18.0, 10.0);
        for _ in 0..45 {
            let (fi, _, _, _) =
                ctrl.step_with_provider(&mut prov, Some(pose2), &cfg, false, None, "CRO+RAM");
            insts = fi;
        }
        assert_eq!(ctrl.wilds.len(), 1);
        let farfetchd = insts
            .iter()
            .find(|i| i.shadow_radius > 0.0)
            .expect("farfetchd instance");
        assert!(
            farfetchd.bob_y.abs() < 1e-4,
            "Farfetch'd must stay grounded at bob_y=0, got {}",
            farfetchd.bob_y
        );
    }

    #[test]
    fn outdoor_route_without_nearby_grass_never_spawns_on_dirt_path() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            grass_rects: Vec::new(),
            allows_cave_floor: false,
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 4;

        let pose = pose_at_tile(260, 15.0, 15.0, 0.0);
        for _ in 0..120 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(
            ctrl.wilds.is_empty(),
            "outdoor route corner without grass must never fall back to spawning on dirt path tiles"
        );
        assert_eq!(tile_to_methods(15), &["Rough Terrain"]);
    }

    #[test]
    fn cave_without_explicit_grass_spawns_on_cave_floor() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            grass_rects: Vec::new(),
            allows_cave_floor: true,
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 2;

        let pose = pose_at_tile(260, 15.0, 15.0, 0.0);
        for _ in 0..120 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(
            !ctrl.wilds.is_empty(),
            "cave zone without explicit grass tiles should spawn on walkable cave floor (tile == 1)"
        );
    }

    #[test]
    fn publishes_live_wild_poses_enforces_zone_and_clears() {
        clear_live_wilds();
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            grass_rects: vec![(10, 10, 22, 22)],
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 3;

        let pose = pose_at_tile(260, 15.0, 15.0, 0.0);
        for _ in 0..120 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(!ctrl.wilds.is_empty());

        let mut out = [0.0f32; 16 * 5];
        assert_eq!(live_wild_poses_fast(999, &mut out), 0);
        let cnt = live_wild_poses_fast(260, &mut out);
        assert_eq!(cnt, ctrl.wilds.len());
        for (i, w) in ctrl.wilds.iter().enumerate() {
            let base = i * 5;
            assert_eq!(out[base] as u32, w.id);
            assert_eq!(out[base + 1] as u16, w.species);
            assert!((out[base + 2] - (w.world_pos[0] - TILE_HALF) / TILE_SIZE).abs() < 1e-4);
            assert!((out[base + 3] - (w.world_pos[2] - TILE_HALF) / TILE_SIZE).abs() < 1e-4);
            assert_eq!(out[base + 4], if w.is_shiny { 1.0 } else { 0.0 });
        }

        ctrl.clear();
        assert_eq!(live_wild_poses_fast(260, &mut out), 0);
    }

    #[test]
    fn extra_tall_grass_spawns_rough_terrain_wilds_queues_kusa_and_triggers_battle() {
        assert_eq!(tile_to_methods(4), &["Rough Terrain", "Grass"]);
        assert!(!compatible_habitat(3, 4));

        // 1. Zone with Rough Terrain ONLY (like Route 6) must spawn on tile == 4, walk,
        // publish for native EffectEncKusa, and trigger battle on player contact.
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            grass_rects: vec![(10, 10, 22, 22)],
            grass_tile_id: 4,
            encounters: vec![(
                263,
                vec![DexZoneSlot {
                    method: "Rough Terrain".to_owned(),
                    sp: 679, // Honedge
                    min: 11,
                    max: 12,
                }],
            )],
            ..FakeWildProvider::default()
        };
        prov.allows_cave_floor = false;
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 4;

        let pose = pose_at_tile(263, 16.0, 16.0, 0.0);
        for _ in 0..120 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(
            !ctrl.wilds.is_empty(),
            "extra tall grass (tile 4) must spawn wilds from Rough Terrain pool"
        );
        assert!(ctrl.wilds.iter().all(|w| w.species == 679 && w.habitat_tile == 4));
        let mut kusa_actors = Vec::new();
        ctrl.collect_ground_grass_actors([pose.world_x, pose.world_y, pose.world_z], &mut kusa_actors);
        assert_eq!(kusa_actors.len(), ctrl.wilds.len());

        // Trigger battle by moving player onto the first wild
        let target = ctrl.wilds[0].world_pos;
        let hit_pose = SituationPose {
            zone_id: 263,
            tile_x: (target[0] - TILE_HALF) / TILE_SIZE,
            tile_y: (target[2] - TILE_HALF) / TILE_SIZE,
            world_x: target[0],
            world_y: target[1],
            world_z: target[2],
            rot: 0,
        };
        let mut triggered = WildEncounterCommand::Vanilla;
        for _ in 0..12 {
            let (_, cmd, _, _) =
                ctrl.step_with_provider(&mut prov, Some(hit_pose), &cfg, false, None, "CRO+RAM");
            if !matches!(cmd, WildEncounterCommand::Vanilla) {
                triggered = cmd;
                break;
            }
        }
        assert!(matches!(
            triggered,
            WildEncounterCommand::Trigger {
                species: 679,
                level: 11 | 12,
                ..
            }
        ));

        // 2. Zone with BOTH Rough Terrain and Grass must prefer Rough Terrain on tile == 4 (never mix in Grass)
        let mut ctrl2 = WildOverworldController::new();
        prov.encounters = vec![(
            263,
            vec![
                DexZoneSlot {
                    method: "Grass".to_owned(),
                    sp: 13,
                    min: 3,
                    max: 3,
                },
                DexZoneSlot {
                    method: "Rough Terrain".to_owned(),
                    sp: 677, // Espurr
                    min: 11,
                    max: 11,
                },
            ],
        )];
        for _ in 0..120 {
            ctrl2.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(!ctrl2.wilds.is_empty());
        assert!(
            ctrl2.wilds.iter().all(|w| w.species == 677),
            "tile == 4 should prefer Rough Terrain over Grass when both exist"
        );
    }

    #[test]
    fn real_rom_route6_extra_tall_grass_matches_encounter_pool() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let snap = crate::pokexy_map::extract_zone_map_from_garcs_centered(
            263,
            enc,
            mm,
            gr,
            &[],
            Some((58.0, 67.0)),
        )
        .expect("extract Route 6");

        let mut nearby_tile4 = 0usize;
        for dy in -10..=10 {
            for dx in -10..=10 {
                if snap.tile_at(58 + dx, 67 + dy) == 4 {
                    nearby_tile4 += 1;
                }
            }
        }
        assert!(
            nearby_tile4 > 20,
            "expected >20 extra tall grass tiles (tile == 4) around Route 6 (58, 67), got {nearby_tile4}"
        );
        assert!(tile_to_methods(4).contains(&"Rough Terrain"));
    }

    #[test]
    fn real_rom_route8_high_cliff_does_not_spawn_floating_ocean_wilds() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let snap = crate::pokexy_map::extract_zone_map_from_garcs_centered(
            266,
            enc,
            mm,
            gr,
            &[],
            Some((536.0, 705.0)),
        )
        .expect("extract Route 8 centered on cliff overhang");

        struct MapOnlyProvider {
            snap: crate::pokexy_map::ZoneMapSnapshot,
        }
        impl WildDataProvider for MapOnlyProvider {
            fn zone_encounters(&mut self, _: u16) -> Vec<DexZoneSlot> {
                vec![DexZoneSlot {
                    method: "Surf".to_owned(),
                    sp: 320,
                    min: 25,
                    max: 25,
                }]
            }
            fn tile_at(&mut self, tx: i32, ty: i32) -> u8 {
                self.snap.tile_at(tx, ty)
            }
            fn tile_at_elevation(&mut self, tx: i32, ty: i32, ref_y: f32) -> u8 {
                self.snap.tile_at_elevation(tx, ty, ref_y)
            }
            fn ground_y_at_world(&mut self, wx: f32, wz: f32) -> Option<f32> {
                self.snap.ground_y_at_world(wx, wz)
            }
            fn ground_y_at_world_near(&mut self, wx: f32, wz: f32, ref_y: f32) -> Option<f32> {
                self.snap.ground_y_at_world_near(wx, wz, ref_y)
            }
            fn has_map_data(&self) -> bool {
                true
            }
            fn species_is_flying(&self, _: u16) -> bool {
                false
            }
            fn species_height_cm(&self, _: u16) -> u16 {
                200
            }
            fn species_name(&self, _: u16) -> String {
                "Wailmer".to_owned()
            }
            fn load_visual(&mut self, _: u16, _: u8, _: bool) -> Option<LoadedWildVisual> {
                Some(LoadedWildVisual::Static(Arc::new(Scene3DModel {
                    submeshes: Vec::new(),
                    min_y: 0.0,
                    height: 16.0,
                    max_radius: 8.0,
                })))
            }
        }

        let mut prov = MapOnlyProvider { snap };
        let mut ctrl = WildOverworldController::new();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 4;
        let pose = pose_at_tile(266, 536.0, 705.0, 15.0);
        for _ in 0..120 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(
            ctrl.wilds.is_empty(),
            "ocean wilds must not spawn when standing on high cliff overhang: {:?}",
            ctrl.wilds
                .iter()
                .map(|w| (
                    world_to_tile(w.world_pos[0], w.world_pos[2]),
                    w.habitat_tile,
                    w.water_surface_y,
                    w.base_y
                ))
                .collect::<Vec<_>>()
        );

        let beach_snap = crate::pokexy_map::extract_zone_map_from_garcs_centered(
            266,
            enc,
            mm,
            gr,
            &[],
            Some((515.0, 741.0)),
        )
        .expect("extract Route 8 centered on beach");
        let mut beach_prov = MapOnlyProvider { snap: beach_snap };
        let mut beach_ctrl = WildOverworldController::new();
        let beach_y = beach_prov.snap.ground_y_at(515, 741).unwrap_or(-235.0);
        let beach_pose = pose_at_tile(266, 515.0, 741.0, beach_y);
        let mut last_insts = Vec::new();
        for _ in 0..160 {
            let (insts, _, _, _) = beach_ctrl.step_with_provider(
                &mut beach_prov,
                Some(beach_pose),
                &cfg,
                false,
                None,
                "CRO+RAM",
            );
            last_insts = insts;
        }
        assert!(
            !beach_ctrl.wilds.is_empty(),
            "expected at least 1 Wailmer to spawn from Route 8 beach (515, 741)"
        );
        for w in &beach_ctrl.wilds {
            assert!(
                (w.water_surface_y - (-237.6)).abs() <= 4.0,
                "expected water_surface_y near -237.6, got {}",
                w.water_surface_y
            );
            assert!(
                w.base_y < w.water_surface_y - 2.5,
                "expected submerged base_y < water_surface_y - 2.5, got base_y={} surf={}",
                w.base_y,
                w.water_surface_y
            );
            let matching_inst = last_insts
                .iter()
                .find(|inst| (inst.world_pos[0] - w.world_pos[0]).abs() < 1e-3 && (inst.world_pos[2] - w.world_pos[2]).abs() < 1e-3)
                .expect("emitted Scene3DInstance for spawned Wailmer");
            assert_eq!(matching_inst.water_clip_y, Some(w.water_surface_y));
        }
    }

    #[test]
    fn real_rom_route9_spawns_only_on_jagged_rocks_and_glittering_cave_stays_empty() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();

        struct RouteTestProvider {
            snap: crate::pokexy_map::ZoneMapSnapshot,
            slots: Vec<DexZoneSlot>,
        }
        impl WildDataProvider for RouteTestProvider {
            fn zone_encounters(&mut self, _: u16) -> Vec<DexZoneSlot> {
                self.slots.clone()
            }
            fn tile_at(&mut self, tx: i32, ty: i32) -> u8 {
                self.snap.tile_at(tx, ty)
            }
            fn tile_at_elevation(&mut self, tx: i32, ty: i32, ref_y: f32) -> u8 {
                self.snap.tile_at_elevation(tx, ty, ref_y)
            }
            fn ground_y_at_world(&mut self, wx: f32, wz: f32) -> Option<f32> {
                self.snap.ground_y_at_world(wx, wz)
            }
            fn ground_y_at_world_near(&mut self, wx: f32, wz: f32, ref_y: f32) -> Option<f32> {
                self.snap.ground_y_at_world_near(wx, wz, ref_y)
            }
            fn has_map_data(&self) -> bool {
                true
            }
            fn allows_cave_floor_spawns(&self) -> bool {
                self.snap.allows_cave_floor_wilds()
            }
            fn species_is_flying(&self, _: u16) -> bool {
                false
            }
            fn species_height_cm(&self, _: u16) -> u16 {
                80
            }
            fn species_name(&self, sp: u16) -> String {
                format!("#{sp:03}")
            }
            fn load_visual(&mut self, _: u16, _: u8, _: bool) -> Option<LoadedWildVisual> {
                Some(LoadedWildVisual::Static(Arc::new(Scene3DModel {
                    submeshes: Vec::new(),
                    min_y: 0.0,
                    height: 16.0,
                    max_radius: 8.0,
                })))
            }
        }

        // 1. Route 9 (zone 267): player near jagged rocks & path/landing pad at (21, 60)
        let r9_snap = crate::pokexy_map::extract_zone_map_from_garcs_centered(
            267,
            enc,
            mm,
            gr,
            &[],
            Some((21.0, 60.0)),
        )
        .expect("extract Route 9");
        let mut r9_prov = RouteTestProvider {
            snap: r9_snap,
            slots: vec![
                DexZoneSlot { method: "Rough Terrain".to_owned(), sp: 449, min: 15, max: 16 },
                DexZoneSlot { method: "Rough Terrain".to_owned(), sp: 551, min: 15, max: 16 },
                DexZoneSlot { method: "Rough Terrain".to_owned(), sp: 694, min: 15, max: 16 },
            ],
        };
        let mut r9_ctrl = WildOverworldController::new();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 4;
        let r9_y = r9_prov.snap.ground_y_at(21, 60).unwrap_or(0.0);
        let r9_pose = pose_at_tile(267, 21.0, 60.0, r9_y);
        for _ in 0..160 {
            r9_ctrl.step_with_provider(&mut r9_prov, Some(r9_pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(
            !r9_ctrl.wilds.is_empty(),
            "Route 9 jagged rocks should spawn Rough Terrain overworld wilds"
        );
        for w in &r9_ctrl.wilds {
            assert_eq!(w.habitat_tile, 15, "Route 9 wilds must only spawn on jagged rock tile 15");
            assert!([449, 551, 694].contains(&w.species));
        }

        // 2. Glittering Cave (zone 303): shadow/Rock-Smash-only cave stays empty & Vanilla
        let gc_snap = crate::pokexy_map::extract_zone_map_from_garcs_centered(
            303,
            enc,
            mm,
            gr,
            &[],
            Some((15.0, 15.0)),
        )
        .expect("extract Glittering Cave");
        let mut gc_prov = RouteTestProvider {
            snap: gc_snap,
            slots: vec![
                DexZoneSlot { method: "Grass".to_owned(), sp: 95, min: 15, max: 17 },
                DexZoneSlot { method: "Grass".to_owned(), sp: 111, min: 15, max: 17 },
            ],
        };
        let mut gc_ctrl = WildOverworldController::new();
        let gc_y = gc_prov.snap.ground_y_at(15, 15).unwrap_or(0.0);
        let gc_pose = pose_at_tile(303, 15.0, 15.0, gc_y);
        let mut last_cmd = WildEncounterCommand::Suppress;
        for _ in 0..120 {
            let (_, cmd, _, _) =
                gc_ctrl.step_with_provider(&mut gc_prov, Some(gc_pose), &cfg, false, None, "CRO+RAM");
            last_cmd = cmd;
        }
        assert!(
            gc_ctrl.wilds.is_empty(),
            "Glittering Cave must not spawn walking overworld wilds"
        );
        assert_eq!(
            last_cmd,
            WildEncounterCommand::Vanilla,
            "Glittering Cave must return Vanilla so ceiling shadows and Rock Smash still trigger"
        );
    }

    #[test]
    fn large_swimming_wilds_maintain_pairwise_separation_and_avoid_merging() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            encounters: vec![(
                266,
                vec![DexZoneSlot {
                    method: "Surf".to_owned(),
                    sp: 320, // Wailmer
                    min: 25,
                    max: 25,
                }],
            )],
            water_rect: Some((0, 0, 40, 40)),
            species_heights: vec![(320, 200)],
            model_dims: (203.4, 178.9), // Real Wailmer bounds
            ..FakeWildProvider::default()
        };
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 4;

        let pose = pose_at_tile(266, 20.0, 20.0, 0.0);
        for _ in 0..260 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
            for a in 0..ctrl.wilds.len() {
                for b in (a + 1)..ctrl.wilds.len() {
                    let min_sep =
                        pair_min_sep(ctrl.wilds[a].body_radius(), ctrl.wilds[b].body_radius());
                    let d = dist_xz(ctrl.wilds[a].world_pos, ctrl.wilds[b].world_pos);
                    assert!(
                        d >= min_sep * 0.90,
                        "large wilds merged too closely: dist={d:.1} < 0.90*min_sep={:.1}",
                        min_sep * 0.90
                    );
                }
            }
        }
        assert!(ctrl.wilds.len() >= 2, "expected multiple Wailmers in ocean");
    }

    #[test]
    fn converging_wilds_steer_clear_or_depenetrate_without_leaving_habitat() {
        let mut ctrl = WildOverworldController::new();
        let mut prov = FakeWildProvider {
            encounters: vec![(
                266,
                vec![DexZoneSlot {
                    method: "Surf".to_owned(),
                    sp: 320,
                    min: 25,
                    max: 25,
                }],
            )],
            water_rect: Some((10, 10, 30, 30)),
            species_heights: vec![(320, 200)],
            model_dims: (203.4, 178.9),
            ..FakeWildProvider::default()
        };
        let model = match prov.load_visual(320, 0, false).unwrap() {
            LoadedWildVisual::Static(m) => m,
            _ => unreachable!(),
        };
        let mk_wild = |id: u32, wx: f32, wz: f32, tx: f32, tz: f32| ActiveWild {
            id,
            species: 320,
            dex_height_cm: 200,
            form: 0,
            level: 25,
            is_shiny: false,
            habitat_tile: 8,
            is_water: true,
            is_flying: false,
            world_pos: [wx, -5.0, wz],
            base_y: -5.0,
            water_surface_y: 0.0,
            yaw_rad: 0.0,
            target_pos: [tx, -5.0, tz],
            state_timer: 90,
            is_walking: true,
            offscreen_frames: 0,
            lifetime_frames: 900,
            hop_phase: 0.0,
            last_grass_tile: None,
            model: Arc::clone(&model),
            animator: None,
        };
        let (x_a, z_mid) = tile_to_world_xz(18, 20);
        let (x_b, _) = tile_to_world_xz(22, 20);
        // Aim two large Wailmers straight toward each other across the same center tile
        ctrl.active_zone = 266;
        ctrl.has_ground_ref = true;
        ctrl.wilds = vec![
            mk_wild(1, x_a, z_mid, x_b, z_mid),
            mk_wild(2, x_b, z_mid, x_a, z_mid),
        ];
        let min_sep = pair_min_sep(ctrl.wilds[0].body_radius(), ctrl.wilds[1].body_radius());
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 2;
        let pose = pose_at_tile(266, 12.0, 12.0, 0.0);
        for _ in 0..80 {
            ctrl.step_with_provider(&mut prov, Some(pose), &cfg, false, None, "CRO+RAM");
            let d = dist_xz(ctrl.wilds[0].world_pos, ctrl.wilds[1].world_pos);
            assert!(
                d >= min_sep * 0.90,
                "converging wilds collided: dist={d:.1} < {:.1}",
                min_sep * 0.90
            );
            for w in &ctrl.wilds {
                let (wt_x, wt_y) = world_to_tile(w.world_pos[0], w.world_pos[2]);
                assert_eq!(prov.tile_at(wt_x, wt_y), 8, "sidestep stayed in water");
            }
        }
    }

    #[test]
    fn real_rom_route10_spawns_visible_yellow_flower_wilds_from_road() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let enc = title.romfs_file_slice("a/0/1/2").unwrap();
        let mm = title.romfs_file_slice("a/0/4/2").unwrap();
        let gr = title.romfs_file_slice("a/0/4/1").unwrap();
        let r10 = crate::pokexy_map::extract_zone_map_from_garcs_centered(
            268,
            enc,
            mm,
            gr,
            &[],
            Some((500.0, 543.0)),
        )
        .expect("extract Route 10");

        struct Route10Provider {
            snap: crate::pokexy_map::ZoneMapSnapshot,
        }
        impl WildDataProvider for Route10Provider {
            fn zone_encounters(&mut self, _: u16) -> Vec<DexZoneSlot> {
                vec![DexZoneSlot {
                    method: "Yellow Flowers".to_owned(),
                    sp: 133, // Eevee
                    min: 19,
                    max: 20,
                }]
            }
            fn tile_at(&mut self, tx: i32, ty: i32) -> u8 {
                self.snap.tile_at(tx, ty)
            }
            fn tile_at_elevation(&mut self, tx: i32, ty: i32, ref_y: f32) -> u8 {
                self.snap.tile_at_elevation(tx, ty, ref_y)
            }
            fn ground_y_at_world(&mut self, wx: f32, wz: f32) -> Option<f32> {
                self.snap.ground_y_at_world(wx, wz)
            }
            fn ground_y_at_world_near(&mut self, wx: f32, wz: f32, ref_y: f32) -> Option<f32> {
                self.snap.ground_y_at_world_near(wx, wz, ref_y)
            }
            fn has_map_data(&self) -> bool {
                true
            }
            fn species_is_flying(&self, _: u16) -> bool {
                false
            }
            fn species_height_cm(&self, _: u16) -> u16 {
                30
            }
            fn species_name(&self, sp: u16) -> String {
                format!("#{sp:03}")
            }
            fn load_visual(&mut self, _: u16, _: u8, _: bool) -> Option<LoadedWildVisual> {
                Some(LoadedWildVisual::Static(Arc::new(Scene3DModel {
                    submeshes: Vec::new(),
                    min_y: 0.0,
                    height: 16.0,
                    max_radius: 8.0,
                })))
            }
        }

        let mut prov = Route10Provider { snap: r10 };
        let mut ctrl = WildOverworldController::new();
        let mut cfg = PokeZConfig::default();
        cfg.overworld_wild_density = 4;
        let road_y = prov.snap.ground_y_at(500, 543).unwrap_or(-219.0);
        let road_pose = pose_at_tile(268, 500.0, 543.0, road_y);
        for _ in 0..160 {
            ctrl.step_with_provider(&mut prov, Some(road_pose), &cfg, false, None, "CRO+RAM");
        }
        assert!(
            !ctrl.wilds.is_empty(),
            "Route 10 yellow flowers should spawn visible wilds while player stands on road"
        );
        for w in &ctrl.wilds {
            assert_eq!(w.habitat_tile, 5, "expected Yellow Flowers (tile 5) spawn");
            assert!(
                (w.base_y - road_y).abs() <= 4.0,
                "Route 10 flower wild must stand above ground near {road_y}, got base_y={}",
                w.base_y
            );
        }
    }
}
