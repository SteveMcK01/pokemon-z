//! Live Pokémon X/Y RAM reader for Location Radar, Battle Type Dock, Party & Day Care HUD.
//! Uses checksum-validated PK6 parsing (`pokexy_save::parse_pk6_summary`) and verified
//! `PokeReader` / `Multi-PokemonFramework` X/Y memory addresses so mismatched memory never renders garbage.

use crate::pokexy_config::PokeZConfig;
use crate::pokexy_dex::{
    kalos_level_cap_for_badges, FIELD_BIT_CUT, FIELD_BIT_DIG, FIELD_BIT_FLASH, FIELD_BIT_FLY,
    FIELD_BIT_ROCK_SMASH, FIELD_BIT_STRENGTH, FIELD_BIT_SURF, FIELD_BIT_WATERFALL,
};
use crate::pokexy_field::{self, ActiveFieldBorrowSummary};
use crate::pokexy_save::{self, DaycareSlotSummary, PartyMonSummary};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI8, AtomicU16, AtomicU32, AtomicU8, Ordering};
use std::sync::{Mutex, RwLock};

static LIVE_ZONE_ID: AtomicI32 = AtomicI32::new(-1);
static LIVE_3DS_DAY_SECS: AtomicI32 = AtomicI32::new(-1);
static LIVE_ZONE_SOURCE: AtomicU8 = AtomicU8::new(0);
static LIVE_RAM_DELTA: AtomicI32 = AtomicI32::new(0);
static LIVE_IN_BATTLE: AtomicBool = AtomicBool::new(false);
static PENDING_PC_ZUKAN_REFRESH: AtomicBool = AtomicBool::new(true);
static LIVE_PC_CAUGHT: RwLock<[bool; 722]> = RwLock::new([false; 722]);
static PENDING_REPEL_ITEM: AtomicU16 = AtomicU16::new(0);
static PENDING_GRANT_SKATEBOARD: AtomicBool = AtomicBool::new(false);
static PENDING_GRANT_MEGA_STONES: AtomicU8 = AtomicU8::new(0);
static DISMISS_REPEL_FLAG: AtomicBool = AtomicBool::new(false);
static LIVE_SELECT_ITEMS_ADDR: AtomicU32 = AtomicU32::new(0);
static LIVE_SELECT_ITEMS_DELTA: AtomicI32 = AtomicI32::new(i32::MIN);
static LIVE_CONFIG_SAVE_ADDR: AtomicU32 = AtomicU32::new(0);
static LIVE_CONFIG_SAVE_DELTA: AtomicI32 = AtomicI32::new(i32::MIN);
static LIVE_AUDIO_MUTE_OVERRIDE: AtomicI8 = AtomicI8::new(-1);
static LIVE_HUD: RwLock<Option<LiveHudSnapshot>> = RwLock::new(None);
static LIVE_HUD_JSON: RwLock<String> = RwLock::new(String::new());
static LIVE_POSE: RwLock<Option<SituationPose>> = RwLock::new(None);
static LIVE_POS_SRC: AtomicU8 = AtomicU8::new(0);
static LIVE_PLAYER_MM_ROT_ACTIVE: AtomicBool = AtomicBool::new(false);
static LIVE_FOLLOWER_MON: RwLock<Option<(u16, u8, bool, bool)>> = RwLock::new(None);
static LIVE_NPCS: RwLock<(i32, Vec<LiveFieldNpc>)> = RwLock::new((-1, Vec::new()));
static LIVE_POKE_PARTY_ADDR: AtomicU32 = AtomicU32::new(0);
static POKE_PARTY_MISS_SKIP: AtomicU32 = AtomicU32::new(0);

pub const EVENT_FLAGS_LEN: usize = 416;
pub const TRAINER_DEFEATED_FLAG_BASE: u16 = 1740;
pub const MAX_TRAINER_FLAG_ID: u16 = 613;
static LIVE_EVENT_FLAGS: RwLock<Option<[u8; EVENT_FLAGS_LEN]>> = RwLock::new(None);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveFieldNpc {
    pub entity_id: u16,
    pub model_id: u16,
    pub tile_x: f32,
    pub tile_y: f32,
    pub facing_deg: f32,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LivePokePartySlotPtrs {
    pub wrapper_addr: u32,
    pub core_addr: u32,
    pub calc_addr: u32,
    pub acc_addr: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LivePokePartyLayout {
    pub party_addr: u32,
    pub member_count: u8,
    pub lead_idx: u8,
    pub slots: [LivePokePartySlotPtrs; 6],
}

const FIELD_ROOT_ADDR: u32 = 0x08C5_4044;

const KNOWN_SITUATION_ADDRS: [u32; 2] = [0x08C6_7190, 0x08C6_E884];
/// Live `Situation6` struct in XY v1.5 RAM (`+0x02` current `zone_id`, `+0x06` rot, `+0x10/+0x14/+0x18` X/Y/Z).
/// On XY v1.0 (`delta = -0x10`), this resolves to `0x08C6_709C` (`+0x02 = 0x08C6_709E`).
pub const LIVE_SITUATION_V15: u32 = 0x08C6_70AC;
const SITUATION_SCAN_START: u32 = 0x08C6_4000;
const SITUATION_SCAN_END: u32 = 0x08C6_E000;
const WARP_MAGIC_ADDR: u32 = 0x0880_3C20;
const WARP_ZONE_ADDR: u32 = 0x0880_3BCA;
const WARP_MAGIC: u16 = 0x5544;
const MAX_XY_ZONE_ID: u16 = 650;

// Verified X/Y RAM addresses from Multi-PokemonFramework & PokeReader:
const BATTLE_FLAG_ADDR: u32 = 0x081F_B170;
pub(crate) const BATTLE_PLAYER_PTR_ADDR: u32 = 0x081F_B284;
const BATTLE_ENEMY_BASE_ADDR: u32 = 0x081F_F744;
pub(crate) const PARTY_BASE_ADDR: u32 = 0x08CE_1CF8;
const DAYCARE_1_FLAG_ADDR: u32 = 0x08C7_FF44;
const DAYCARE_1_PK6_ADDR: u32 = 0x08C7_FF4C;
const DAYCARE_2_FLAG_ADDR: u32 = 0x08C8_0034;
const DAYCARE_2_PK6_ADDR: u32 = 0x08C8_003C;
const DAYCARE_EGG_READY_ADDR: u32 = 0x08C8_0124;

const MISC_BADGES_ADDR: u32 = 0x08C6_A6B0;
const MISC_MONEY_ADDR: u32 = MISC_BADGES_ADDR - 4; // 0x08C6_A6AC
pub(crate) const ITEMS_POUCH_ADDR: u32 = 0x08C6_7564;
const ITEMS_POUCH_SLOTS: usize = 400;
const ITEMS_POUCH_LEN: usize = ITEMS_POUCH_SLOTS * 4;
pub const KEY_ITEMS_POUCH_ADDR: u32 = ITEMS_POUCH_ADDR + 0x640; // 0x08C6_7BA4
pub const KEY_ITEMS_POUCH_SLOTS: usize = 96;
const KEY_ITEMS_POUCH_LEN: usize = KEY_ITEMS_POUCH_SLOTS * 4;
pub const TMHM_POUCH_ADDR: u32 = ITEMS_POUCH_ADDR + 0x7C0; // 0x08C6_7D24
const TMHM_POUCH_SLOTS: usize = 106;
const TMHM_POUCH_LEN: usize = TMHM_POUCH_SLOTS * 4;
const MEDICINE_POUCH_ADDR: u32 = ITEMS_POUCH_ADDR + 0x968;
const MEDICINE_POUCH_SLOTS: usize = 64;
const MEDICINE_POUCH_LEN: usize = MEDICINE_POUCH_SLOTS * 4;
const BERRIES_POUCH_ADDR: u32 = ITEMS_POUCH_ADDR + 0xA68;
const BERRIES_POUCH_SLOTS: usize = 72;
const BERRIES_POUCH_LEN: usize = BERRIES_POUCH_SLOTS * 4;
const ENCOUNT_REPEL_ITEM_ADDR: u32 = 0x08C7_D238;
const ENCOUNT_REPEL_STEPS_ADDR: u32 = 0x08C7_D23A;
const ZUKAN_PTR_ADDR: u32 = 0x08CC_8D4C;
const CONFIG_SAVE_ADDR_V15: u32 = 0x08C7_B6D4;
const PLAY_TIME_ADDR_V15: u32 = 0x08CE_2814;
const CONFIG_SAVE_EDIT_MASK: u32 = 0x0000_FF0F;

pub const ITEM_REPEL: u16 = 79;
pub const ITEM_SUPER_REPEL: u16 = 76;
pub const ITEM_MAX_REPEL: u16 = 77;
pub const ITEM_BICYCLE_GREEN: u16 = 450;
pub const ITEM_BICYCLE_YELLOW: u16 = 713;

pub const STRIDE_PARTY_RAM: u32 = 0x1E4;
const SIZE_6PARTY: usize = 0x104;
const SIZE_6STORED: usize = 0xE8;
const BTL_POKE_SIZE: usize = 0x160;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LiveBagItem {
    pub id: u16,
    pub qty: u16,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LiveBattleMove {
    pub id: u16,
    pub pp: u8,
    pub pp_max: u8,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LivePlayerBattler {
    pub species: u16,
    pub hp: u16,
    pub hp_max: u16,
    #[serde(default)]
    pub ability: u16,
    pub moves: Vec<LiveBattleMove>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LiveEnemyBattler {
    pub species: u16,
    pub form: u8,
    pub level: u8,
    pub hp: u16,
    pub hp_max: u16,
    pub ability: u16,
    pub is_shiny: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type1: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type2: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type3: Option<u8>,
}

impl From<PartyMonSummary> for LiveEnemyBattler {
    fn from(m: PartyMonSummary) -> Self {
        Self {
            species: m.species,
            form: m.form,
            level: m.level,
            hp: m.hp,
            hp_max: m.hp_max,
            ability: m.ability as u16,
            is_shiny: m.is_shiny,
            type1: None,
            type2: None,
            type3: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LiveBagSnapshot {
    pub valid: bool,
    pub in_battle: bool,
    pub select_items: [u16; 4],
    pub items: Vec<LiveBagItem>,
    pub medicine: Vec<LiveBagItem>,
    pub tmhm: Vec<LiveBagItem>,
    pub berries: Vec<LiveBagItem>,
    pub key_items: Vec<LiveBagItem>,
}

static LIVE_BAG_JSON: RwLock<String> = RwLock::new(String::new());
static PENDING_MENU_CMD: Mutex<Option<MenuRamCommand>> = Mutex::new(None);

#[derive(Debug, Clone, Copy)]
enum MenuRamCommand {
    RefreshBag,
    SwapParty { slot_a: usize, slot_b: usize },
    QuickHealParty { party_slot: usize },
    UseBagItem { pouch: u8, item_id: u16, party_slot: usize },
    SetPartyHeldItem { party_slot: usize, item_id: u16 },
    PinBagItem { pouch: u8, item_id: u16 },
    SetRegisteredKeyItem { item_id: u16, register: bool },
    SortBagPouch { pouch: u8 },
    TeachTmHm { party_slot: usize, item_id: u16, replace_slot: i8 },
    SetGameConfig { raw: u32 },
    SyncPcToPokedex,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LiveBattleFieldSlot {
    pub pos: u8,
    pub is_enemy: bool,
    pub is_self: bool,
    pub species: u16,
    pub form: u8,
    pub level: u8,
    pub hp: u16,
    pub hp_max: u16,
    pub ability: u16,
    pub is_shiny: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type1: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type2: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type3: Option<u8>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveHudSnapshot {
    pub zone_id: i32,
    pub zone_source: u8,
    pub ram_delta: i32,
    pub player_tx: f32,
    pub player_ty: f32,
    pub player_rot: u16,
    pub pos_src: String,
    pub in_battle: bool,
    pub battle_rule: u8,
    pub active_battle_pos: u8,
    pub active_battle_slot_idx: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub battle_field: Vec<LiveBattleFieldSlot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_party_slot: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_party_mask: Option<u8>,
    pub player_battler: Option<LivePlayerBattler>,
    pub enemy_battler: Option<LiveEnemyBattler>,
    pub party: Vec<PartyMonSummary>,
    pub daycare: [DaycareSlotSummary; 2],
    pub egg_available: bool,
    pub badges: u8,
    pub badge_mask: u8,
    pub money: u32,
    pub trainer_name: String,
    pub trainer_tid: u16,
    pub owned_field_items: u16,
    pub active_field_borrow: Option<ActiveFieldBorrowSummary>,
    pub level_cap: u8,
    pub hard_level_cap: bool,
    pub repel_steps: u8,
    pub repel_item: u16,
    pub repel_prompt: bool,
    pub repel_counts: [u16; 3],
    pub pokeballs: Vec<LiveBagItem>,
    pub enemy_caught: Option<bool>,
    pub config_valid: bool,
    pub config_raw: u32,
    pub play_hours: Option<u16>,
    pub play_minutes: Option<u8>,
    pub pending_learn_move_id: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_learn_slot: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_learn_mon: Option<crate::pokexy_battle_hook::LiveLearnMon>,
    pub caught_ids: Vec<u16>,
    pub seen_ids: Vec<u16>,
}

/// Queues a live RAM sync of all Party & PC Box Pokémon into native `ZukanData` (Owned/Foreign/Seen/Displayed).
pub fn request_sync_pokedex_from_pc() {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(MenuRamCommand::SyncPcToPokedex);
}

pub fn mark_pc_boxes_dirty() {
    PENDING_PC_ZUKAN_REFRESH.store(true, Ordering::Release);
}

pub fn request_grant_skateboard() {
    PENDING_GRANT_SKATEBOARD.store(true, Ordering::Release);
}

/// Queues a live Items-pouch Mega Stone grant (`1` = opposite-version + Blazikenite, `2` = all 28).
pub fn request_grant_mega_stones(mode: u8) {
    PENDING_GRANT_MEGA_STONES.store(mode.clamp(1, 2), Ordering::Release);
}

/// Inserts `item_id` (qty 1) into the Key Items pouch if neither `item_id` nor `alt_id` is already owned.
pub fn grant_key_item_in_pouch(raw: &mut [u8], item_id: u16, alt_id: u16) -> Result<bool, String> {
    if raw.len() < KEY_ITEMS_POUCH_LEN {
        return Err("Key Items pouch buffer truncated".to_owned());
    }
    let mut first_empty: Option<usize> = None;
    for i in 0..KEY_ITEMS_POUCH_SLOTS {
        let off = i * 4;
        let id = u16::from_le_bytes([raw[off], raw[off + 1]]);
        let qty = u16::from_le_bytes([raw[off + 2], raw[off + 3]]);
        if id > 750 || qty > 999 {
            return Err("Key Items pouch RAM not initialized yet".to_owned());
        }
        if (id == item_id || id == alt_id) && qty > 0 {
            return Ok(false);
        }
        if id == 0 && qty == 0 && first_empty.is_none() {
            first_empty = Some(off);
        }
    }
    let off = first_empty.ok_or_else(|| "Key Items pouch is full".to_owned())?;
    raw[off..off + 2].copy_from_slice(&item_id.to_le_bytes());
    raw[off + 2..off + 4].copy_from_slice(&1u16.to_le_bytes());
    Ok(true)
}

fn grant_skateboard_in_ram(mem: &mut zakuro_core::memory::Memory, delta: i32) -> Result<bool, String> {
    let addr = addr_with_delta(KEY_ITEMS_POUCH_ADDR, delta);
    if !mem.is_readable(addr, KEY_ITEMS_POUCH_LEN as u32)
        || !mem.is_writable(addr, KEY_ITEMS_POUCH_LEN as u32)
    {
        return Err("Key Items RAM unavailable right now".to_owned());
    }
    let mut buf = vec![0u8; KEY_ITEMS_POUCH_LEN];
    mem.read_bytes(addr, &mut buf);
    let added = grant_key_item_in_pouch(&mut buf, ITEM_BICYCLE_GREEN, ITEM_BICYCLE_YELLOW)?;
    if added {
        mem.write_bytes(addr, &buf);
    }
    let owned_bike_id = if added || key_items_has_item(mem, delta, ITEM_BICYCLE_GREEN) == Some(true) {
        ITEM_BICYCLE_GREEN
    } else {
        ITEM_BICYCLE_YELLOW
    };
    let _ = write_live_select_item(mem, delta, owned_bike_id, true);
    refresh_bag_snapshot(mem, false);
    Ok(added)
}

fn grant_mega_stones_in_ram(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    include_all: bool,
) -> Result<usize, String> {
    let addr = addr_with_delta(ITEMS_POUCH_ADDR, delta);
    if !mem.is_readable(addr, ITEMS_POUCH_LEN as u32)
        || !mem.is_writable(addr, ITEMS_POUCH_LEN as u32)
    {
        return Err("Items pouch RAM unavailable right now".to_owned());
    }
    let mut buf = vec![0u8; ITEMS_POUCH_LEN];
    mem.read_bytes(addr, &mut buf);
    let ms_addr = addr_with_delta(crate::pokexy_fashion::MY_STATUS_RAM_V15, delta);
    let is_y = read_u8(mem, ms_addr.wrapping_add(4)).and_then(|v| match v {
        24 => Some(false),
        25 => Some(true),
        _ => None,
    });
    let added = pokexy_save::grant_mega_stones_in_pouch(&mut buf, ITEMS_POUCH_SLOTS, is_y, include_all)?;
    if added > 0 {
        mem.write_bytes(addr, &buf);
    }
    Ok(added)
}

pub fn live_zone_id() -> i32 {
    LIVE_ZONE_ID.load(Ordering::Acquire)
}

pub fn live_zone_source() -> u8 {
    LIVE_ZONE_SOURCE.load(Ordering::Acquire)
}

pub fn live_ram_delta() -> i32 {
    LIVE_RAM_DELTA.load(Ordering::Acquire)
}

const SAVE_ITEM_SCAN_START_V15: u32 = 0x08C6_7F00;
const SAVE_ITEM_SCAN_END_V15: u32 = 0x08C6_A6A4;
const MY_ITEM_END_V15: u32 = ITEMS_POUCH_ADDR + 0xB88; // 0x08C6_80EC
const ITEM_INFO_BLOCK_LEN: usize = 0x2C;
const GAME_TIME_BLOCK_LEN: usize = 0x38;
const MAX_XY_ITEM_ID: u16 = 721;

fn looks_like_3ds_vtable(val: u32) -> bool {
    (val & 3) == 0 && (0x0010_0000..0x0090_0000).contains(&val)
}

fn looks_like_gametime6(buf: &[u8]) -> bool {
    if buf.len() < GAME_TIME_BLOCK_LEN {
        return false;
    }
    let year = u32::from_le_bytes([buf[0x04], buf[0x05], buf[0x06], buf[0x07]]);
    let month = buf[0x08];
    let day = buf[0x09];
    let dow = buf[0x0A];
    let hour = buf[0x0B];
    let min = buf[0x0C];
    let sec = buf[0x0D];
    let secs_to_start = u32::from_le_bytes([buf[0x18], buf[0x19], buf[0x1A], buf[0x1B]]);
    (2000..=2100).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && dow <= 6
        && hour <= 23
        && min <= 59
        && sec <= 59
        && (1..0xF000_0000).contains(&secs_to_start)
}

fn looks_like_item_info6(buf: &[u8]) -> bool {
    if buf.len() < ITEM_INFO_BLOCK_LEN {
        return false;
    }
    for i in 0..4usize {
        let off = 10 + i * 2;
        let id = u16::from_le_bytes([buf[off], buf[off + 1]]);
        if id > MAX_XY_ITEM_ID {
            return false;
        }
    }
    let pad = u16::from_le_bytes([buf[18], buf[19]]);
    if pad > 1 {
        return false;
    }
    for i in 0..12usize {
        let off = 20 + i * 2;
        let id = u16::from_le_bytes([buf[off], buf[off + 1]]);
        if id > MAX_XY_ITEM_ID {
            return false;
        }
    }
    true
}

/// Scans a slice of XY `SaveData` live RAM (`SAVE_ITEM_SCAN_START..SAVE_ITEM_SCAN_END`) to locate
/// `GameTime6` (`0x38` bytes) and the immediately preceding `ItemInfo6` (`0x2C` bytes), returning
/// `(select_items_addr, gametime_addr)` where `select_items_addr = item_info_addr + 10`.
pub fn locate_item_info_select_in_slice(base_addr: u32, buf: &[u8]) -> Option<(u32, u32)> {
    if buf.len() < ITEM_INFO_BLOCK_LEN + GAME_TIME_BLOCK_LEN {
        return None;
    }
    let max_gt = buf.len() - GAME_TIME_BLOCK_LEN;
    for gt_off in (0..=max_gt).step_by(4) {
        if !looks_like_gametime6(&buf[gt_off..gt_off + GAME_TIME_BLOCK_LEN]) {
            continue;
        }
        // Prefer matching a symmetric C++ vtable/header gap `gap` (4, 8, 12, 16) before both blocks.
        for gap in [4usize, 8, 12, 16, 0] {
            let back = ITEM_INFO_BLOCK_LEN + gap;
            if gt_off < back {
                continue;
            }
            let ii_off = gt_off - back;
            if gap >= 4 {
                if ii_off < 4 {
                    continue;
                }
                let gt_vt = u32::from_le_bytes([
                    buf[gt_off - 4],
                    buf[gt_off - 3],
                    buf[gt_off - 2],
                    buf[gt_off - 1],
                ]);
                let ii_vt = u32::from_le_bytes([
                    buf[ii_off - 4],
                    buf[ii_off - 3],
                    buf[ii_off - 2],
                    buf[ii_off - 1],
                ]);
                if !(looks_like_3ds_vtable(gt_vt) && looks_like_3ds_vtable(ii_vt)) {
                    continue;
                }
            }
            if looks_like_item_info6(&buf[ii_off..ii_off + ITEM_INFO_BLOCK_LEN]) {
                return Some((
                    base_addr.wrapping_add(ii_off as u32 + 10),
                    base_addr.wrapping_add(gt_off as u32),
                ));
            }
        }
        // Fallback: accept packed block or aligned gap anchored after `MyItem` end.
        for back in [ITEM_INFO_BLOCK_LEN, ITEM_INFO_BLOCK_LEN + 4, ITEM_INFO_BLOCK_LEN + 8] {
            if gt_off >= back {
                let ii_off = gt_off - back;
                if looks_like_item_info6(&buf[ii_off..ii_off + ITEM_INFO_BLOCK_LEN]) {
                    return Some((
                        base_addr.wrapping_add(ii_off as u32 + 10),
                        base_addr.wrapping_add(gt_off as u32),
                    ));
                }
            }
        }
    }
    None
}

/// Returns the live RAM address of `ItemInfo6.SelectItems` (`[u16; 4]`, 8 bytes) in XY RAM.
pub fn find_live_item_info_select_addr(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
) -> Option<u32> {
    let cached_delta = LIVE_SELECT_ITEMS_DELTA.load(Ordering::Acquire);
    let cached = LIVE_SELECT_ITEMS_ADDR.load(Ordering::Acquire);
    if cached != 0 && cached_delta == delta && cached >= 10 {
        let ii_addr = cached - 10;
        if mem.is_readable(ii_addr, ITEM_INFO_BLOCK_LEN as u32)
            && mem.is_writable(cached, 8)
        {
            let mut ii_buf = [0u8; ITEM_INFO_BLOCK_LEN];
            mem.read_bytes(ii_addr, &mut ii_buf);
            if looks_like_item_info6(&ii_buf) {
                return Some(cached);
            }
        }
        LIVE_SELECT_ITEMS_ADDR.store(0, Ordering::Release);
    }

    let scan_start = addr_with_delta(SAVE_ITEM_SCAN_START_V15, delta);
    let scan_len = (SAVE_ITEM_SCAN_END_V15 - SAVE_ITEM_SCAN_START_V15) as usize;
    if !mem.is_readable(scan_start, scan_len as u32) {
        return None;
    }
    let mut buf = vec![0u8; scan_len];
    mem.read_bytes(scan_start, &mut buf);
    if let Some((select_addr, gt_addr)) = locate_item_info_select_in_slice(scan_start, &buf) {
        if mem.is_writable(select_addr, 8) {
            LIVE_SELECT_ITEMS_DELTA.store(delta, Ordering::Release);
            LIVE_SELECT_ITEMS_ADDR.store(select_addr, Ordering::Release);
            log::info!(
                "Located XY ItemInfo6.SelectItems at 0x{select_addr:08X} (GameTime6=0x{gt_addr:08X}, MyItemEnd=0x{:08X})",
                addr_with_delta(MY_ITEM_END_V15, delta)
            );
            return Some(select_addr);
        }
    }
    None
}

/// Checks whether `item_id` is currently owned (`qty > 0`) in XY Key Items pouch RAM.
pub fn key_items_has_item(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    item_id: u16,
) -> Option<bool> {
    let addr = addr_with_delta(KEY_ITEMS_POUCH_ADDR, delta);
    if !mem.is_readable(addr, KEY_ITEMS_POUCH_LEN as u32) {
        return None;
    }
    let mut raw = vec![0u8; KEY_ITEMS_POUCH_LEN];
    mem.read_bytes(addr, &mut raw);
    for slot in 0..KEY_ITEMS_POUCH_SLOTS {
        let off = slot * 4;
        let id = u16::from_le_bytes([raw[off], raw[off + 1]]);
        let qty = u16::from_le_bytes([raw[off + 2], raw[off + 3]]);
        if id == item_id && qty > 0 {
            return Some(true);
        }
    }
    Some(false)
}

/// Pure helper updating XY's 4-slot `ItemInfo6.SelectItems` (`Y`-button) registration table.
pub fn set_select_item_slot(slots: &mut [u16; 4], item_id: u16, register: bool) -> bool {
    if item_id == 0 {
        return false;
    }
    if register {
        if slots.contains(&item_id) {
            return true;
        }
        if let Some(empty) = slots.iter_mut().find(|s| **s == 0) {
            *empty = item_id;
            return true;
        }
        *slots = [item_id, slots[0], slots[1], slots[2]];
        return true;
    }
    let mut kept = [0u16; 4];
    let mut out_idx = 0usize;
    let mut removed = false;
    for &id in slots.iter() {
        if id == item_id {
            removed = true;
        } else if id != 0 && out_idx < 4 {
            kept[out_idx] = id;
            out_idx += 1;
        }
    }
    if removed {
        *slots = kept;
    }
    removed
}

pub fn read_live_select_items(mem: &mut zakuro_core::memory::Memory, delta: i32) -> [u16; 4] {
    let Some(select_addr) = find_live_item_info_select_addr(mem, delta) else {
        return [0u16; 4];
    };
    let mut raw = [0u8; 8];
    mem.read_bytes(select_addr, &mut raw);
    [
        u16::from_le_bytes([raw[0], raw[1]]),
        u16::from_le_bytes([raw[2], raw[3]]),
        u16::from_le_bytes([raw[4], raw[5]]),
        u16::from_le_bytes([raw[6], raw[7]]),
    ]
}

fn write_live_select_item(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    item_id: u16,
    register: bool,
) -> Option<[u16; 4]> {
    let select_addr = find_live_item_info_select_addr(mem, delta)?;
    let mut raw = [0u8; 8];
    mem.read_bytes(select_addr, &mut raw);
    let mut slots = [
        u16::from_le_bytes([raw[0], raw[1]]),
        u16::from_le_bytes([raw[2], raw[3]]),
        u16::from_le_bytes([raw[4], raw[5]]),
        u16::from_le_bytes([raw[6], raw[7]]),
    ];
    let changed = set_select_item_slot(&mut slots, item_id, register);
    if !changed {
        return Some(slots);
    }
    let mut out = [0u8; 8];
    for (i, id) in slots.iter().enumerate() {
        out[i * 2..i * 2 + 2].copy_from_slice(&id.to_le_bytes());
    }
    mem.write_bytes(select_addr, &out);
    crate::pokexy_field::cancel_y_item_borrow();
    Some(slots)
}

fn encode_pos_src(src: &str) -> u8 {
    match src {
        "Sit6" => 1,
        "Cam" => 2,
        "Field" => 3,
        _ => 0,
    }
}

pub fn live_player_pose() -> Option<SituationPose> {
    *LIVE_POSE.read().unwrap_or_else(|e| e.into_inner())
}

/// Zero-allocation fast path for 60/120 Hz Android minimap frame updates:
/// returns `[tile_x, tile_y, rot as f32, zone_id as f32, src_code as f32]`.
pub fn live_player_pose_fast() -> Option<[f32; 5]> {
    let pose = (*LIVE_POSE.read().unwrap_or_else(|e| e.into_inner()))?;
    let src = LIVE_POS_SRC.load(Ordering::Acquire) as f32;
    Some([
        pose.tile_x,
        pose.tile_y,
        pose.rot as f32,
        pose.zone_id as f32,
        src,
    ])
}

pub fn live_lead_follower_mon() -> Option<(u16, u8, bool, bool)> {
    *LIVE_FOLLOWER_MON.read().unwrap_or_else(|e| e.into_inner())
}

/// Packs up to `out.len() / 6` live NPCs for `expected_zone_id` into `out` as 6 floats each:
/// `[entity_id, model_id, tile_x, tile_y, facing_deg, visible (1.0 or 0.0)]`.
pub fn live_field_npcs_fast(expected_zone_id: i32, out: &mut [f32]) -> usize {
    let max_actors = out.len() / 6;
    if expected_zone_id < 0 || max_actors == 0 {
        return 0;
    }
    let guard = LIVE_NPCS.read().unwrap_or_else(|e| e.into_inner());
    if guard.0 != expected_zone_id {
        return 0;
    }
    let count = guard.1.len().min(max_actors);
    for (i, npc) in guard.1.iter().take(count).enumerate() {
        let base = i * 6;
        out[base] = npc.entity_id as f32;
        out[base + 1] = npc.model_id as f32;
        out[base + 2] = npc.tile_x;
        out[base + 3] = npc.tile_y;
        out[base + 4] = npc.facing_deg;
        out[base + 5] = if npc.visible { 1.0 } else { 0.0 };
    }
    count
}

/// Returns the minimum horizontal XZ world distance from `(world_x, world_z)` to any
/// currently visible NPC in `zone_id` (excluding the player).
pub fn min_live_npc_dist(zone_id: i32, world_x: f32, world_z: f32) -> Option<f32> {
    if zone_id < 0 {
        return None;
    }
    let guard = LIVE_NPCS.read().unwrap_or_else(|e| e.into_inner());
    if guard.0 != zone_id {
        return None;
    }
    let mut min_d2 = f32::INFINITY;
    for npc in &guard.1 {
        if !npc.visible {
            continue;
        }
        let nx = npc.tile_x * 18.0 + 9.0;
        let nz = npc.tile_y * 18.0 + 9.0;
        let dx = nx - world_x;
        let dz = nz - world_z;
        let d2 = dx * dx + dz * dz;
        if d2 < min_d2 {
            min_d2 = d2;
        }
    }
    min_d2.is_finite().then(|| min_d2.sqrt())
}

/// Returns `true` if any visible NPC in `zone_id` is within `radius` world units of `(world_x, world_z)`.
pub fn any_live_npc_within(zone_id: i32, world_x: f32, world_z: f32, radius: f32) -> bool {
    min_live_npc_dist(zone_id, world_x, world_z).is_some_and(|d| d < radius)
}

#[cfg(test)]
pub(crate) fn set_live_npcs_for_test(zone_id: i32, npcs: Vec<LiveFieldNpc>) {
    *LIVE_NPCS.write().unwrap_or_else(|e| e.into_inner()) = (zone_id, npcs);
}

/// Immediately updates the cached `LIVE_HUD` party vector from live RAM (used after paused PC swaps).
pub fn refresh_party_only(mem: &mut zakuro_core::memory::Memory) {
    let party = read_live_overworld_party(mem, live_ram_delta());
    if let Ok(mut guard) = LIVE_HUD.write() {
        if let Some(snap) = guard.as_mut() {
            snap.party = party;
            publish_live_hud_json(snap);
        }
    }
}

fn publish_live_hud_json(snap: &LiveHudSnapshot) {
    if let Ok(json) = serde_json::to_string(snap) {
        *LIVE_HUD_JSON.write().unwrap_or_else(|e| e.into_inner()) = json;
    }
}

pub fn addr_with_delta(base: u32, delta: i32) -> u32 {
    base.wrapping_add(delta as u32)
}

pub fn live_in_battle() -> bool {
    LIVE_IN_BATTLE.load(Ordering::Acquire)
}

pub fn request_apply_repel(item_id: u16) {
    PENDING_REPEL_ITEM.store(item_id, Ordering::Release);
}

pub fn dismiss_repel_prompt() {
    DISMISS_REPEL_FLAG.store(true, Ordering::Release);
}

pub fn repel_steps_for_item(item_id: u16) -> Option<u8> {
    match item_id {
        ITEM_REPEL => Some(100),
        ITEM_SUPER_REPEL => Some(200),
        ITEM_MAX_REPEL => Some(250),
        _ => None,
    }
}

pub fn repel_item_name(item_id: u16) -> &'static str {
    match item_id {
        ITEM_REPEL => "Repel",
        ITEM_SUPER_REPEL => "Super Repel",
        ITEM_MAX_REPEL => "Max Repel",
        _ => "Repel",
    }
}

pub fn is_pokeball_item(item_id: u16) -> bool {
    (1..=16).contains(&item_id) || (492..=500).contains(&item_id) || item_id == 576
}

fn pokeball_priority(item_id: u16) -> u8 {
    match item_id {
        15 => 0, // Quick Ball
        13 => 1, // Dusk Ball
        2 => 2,  // Ultra Ball
        3 => 3,  // Great Ball
        4 => 4,  // Poke Ball
        10 => 5, // Timer Ball
        9 => 6,  // Repeat Ball
        6 => 7,  // Net Ball
        7 => 8,  // Dive Ball
        8 => 9,  // Nest Ball
        1 => 10, // Master Ball
        _ => 20,
    }
}

pub fn parse_pouch_slice(raw: &[u8], slots: usize) -> Option<Vec<LiveBagItem>> {
    let need = slots * 4;
    if raw.len() < need {
        return None;
    }
    let mut out = Vec::new();
    for chunk in raw[..need].chunks_exact(4) {
        let id = u16::from_le_bytes([chunk[0], chunk[1]]);
        let qty = u16::from_le_bytes([chunk[2], chunk[3]]);
        if id > 750 || qty > 999 {
            return None;
        }
        if id != 0 && qty != 0 {
            out.push(LiveBagItem { id, qty });
        }
    }
    Some(out)
}

pub fn consume_item_from_pouch_slots(raw: &mut [u8], slots: usize, item_id: u16) -> Option<u16> {
    let need = slots * 4;
    if raw.len() < need || item_id == 0 {
        return None;
    }
    for i in 0..slots {
        let off = i * 4;
        let id = u16::from_le_bytes([raw[off], raw[off + 1]]);
        let qty = u16::from_le_bytes([raw[off + 2], raw[off + 3]]);
        if id == item_id && qty > 0 {
            let rem = qty - 1;
            if rem > 0 {
                raw[off + 2..off + 4].copy_from_slice(&rem.to_le_bytes());
            } else {
                raw.copy_within((off + 4)..need, off);
                raw[need - 4..need].fill(0);
            }
            return Some(rem);
        }
    }
    None
}

pub fn add_item_to_pouch_slots(raw: &mut [u8], slots: usize, item_id: u16, count: u16) -> bool {
    let need = slots * 4;
    if raw.len() < need || item_id == 0 || count == 0 {
        return false;
    }
    let mut first_empty: Option<usize> = None;
    for i in 0..slots {
        let off = i * 4;
        let id = u16::from_le_bytes([raw[off], raw[off + 1]]);
        let qty = u16::from_le_bytes([raw[off + 2], raw[off + 3]]);
        if id == item_id && qty > 0 {
            let next = qty.saturating_add(count).min(999);
            raw[off + 2..off + 4].copy_from_slice(&next.to_le_bytes());
            return true;
        }
        if id == 0 && qty == 0 && first_empty.is_none() {
            first_empty = Some(off);
        }
    }
    if let Some(off) = first_empty {
        raw[off..off + 2].copy_from_slice(&item_id.to_le_bytes());
        raw[off + 2..off + 4].copy_from_slice(&count.min(999).to_le_bytes());
        return true;
    }
    false
}

pub fn parse_items_pouch(raw: &[u8]) -> Option<Vec<(u16, u16)>> {
    parse_pouch_slice(raw, ITEMS_POUCH_SLOTS)
        .map(|items| items.into_iter().map(|i| (i.id, i.qty)).collect())
}

pub fn consume_item_from_pouch(raw: &mut [u8], item_id: u16) -> Option<u16> {
    consume_item_from_pouch_slots(raw, ITEMS_POUCH_SLOTS, item_id)
}

/// Moves `ball_id` into the first Poké Ball slot of the live `Items` pouch so Battle -> Bag -> Poké Balls
/// opens directly onto `ball_id` at slot #1. Returns the owned quantity if found.
pub fn pin_pokeball_first_in_pouch(raw: &mut [u8], ball_id: u16) -> Option<u16> {
    if !is_pokeball_item(ball_id) {
        return None;
    }
    parse_items_pouch(raw)?;
    let mut first_ball_idx: Option<usize> = None;
    let mut target: Option<(usize, u16)> = None;
    for i in 0..ITEMS_POUCH_SLOTS {
        let off = i * 4;
        let id = u16::from_le_bytes([raw[off], raw[off + 1]]);
        let qty = u16::from_le_bytes([raw[off + 2], raw[off + 3]]);
        if id == 0 || qty == 0 || !is_pokeball_item(id) {
            continue;
        }
        if first_ball_idx.is_none() {
            first_ball_idx = Some(i);
        }
        if id == ball_id {
            target = Some((i, qty));
            break;
        }
    }
    let (first_idx, (target_idx, qty)) = (first_ball_idx?, target?);
    if target_idx > first_idx {
        let a = first_idx * 4;
        let b = target_idx * 4;
        for k in 0..4usize {
            raw.swap(a + k, b + k);
        }
    }
    Some(qty)
}

/// Moves `item_id` (if `qty > 0`) to slot 0 of the given pouch buffer by rotating preceding slots right.
pub fn pin_item_first_in_pouch_slots(raw: &mut [u8], slots: usize, item_id: u16) -> Option<u16> {
    if raw.len() < slots * 4 || item_id == 0 {
        return None;
    }
    parse_pouch_slice(raw, slots)?;
    for i in 0..slots {
        let off = i * 4;
        let id = u16::from_le_bytes([raw[off], raw[off + 1]]);
        let qty = u16::from_le_bytes([raw[off + 2], raw[off + 3]]);
        if id == item_id && qty > 0 {
            if i > 0 {
                raw[0..(i + 1) * 4].rotate_right(4);
            }
            return Some(qty);
        }
    }
    None
}

/// Compacts and sorts all valid `(id > 0, qty > 0)` entries in the pouch buffer by `id` ascending.
pub fn sort_pouch_slots(raw: &mut [u8], slots: usize) -> usize {
    if raw.len() < slots * 4 {
        return 0;
    }
    let Some(mut entries) = parse_pouch_slice(raw, slots) else {
        return 0;
    };
    entries.sort_by_key(|e| e.id);
    raw[..slots * 4].fill(0);
    for (idx, item) in entries.iter().enumerate() {
        let off = idx * 4;
        raw[off..off + 2].copy_from_slice(&item.id.to_le_bytes());
        raw[off + 2..off + 4].copy_from_slice(&item.qty.to_le_bytes());
    }
    entries.len()
}

/// Live RAM wrapper for `pin_pokeball_first_in_pouch`.
pub fn pin_pokeball_in_live_ram(
    mem: &mut zakuro_core::memory::Memory,
    ball_id: u16,
) -> Option<u16> {
    let pouch_addr = addr_with_delta(ITEMS_POUCH_ADDR, live_ram_delta());
    if !mem.is_readable(pouch_addr, ITEMS_POUCH_LEN as u32)
        || !mem.is_writable(pouch_addr, ITEMS_POUCH_LEN as u32)
    {
        return None;
    }
    let mut raw = vec![0u8; ITEMS_POUCH_LEN];
    mem.read_bytes(pouch_addr, &mut raw);
    let qty = pin_pokeball_first_in_pouch(&mut raw, ball_id)?;
    mem.write_bytes(pouch_addr, &raw);
    Some(qty)
}

/// Read-only lookup returning owned quantity of `item_id` in the live `Items` pouch without modifying RAM.
pub fn count_item_in_items_pouch(
    mem: &mut zakuro_core::memory::Memory,
    item_id: u16,
) -> u16 {
    if item_id == 0 {
        return 0;
    }
    let pouch_addr = addr_with_delta(ITEMS_POUCH_ADDR, live_ram_delta());
    if !mem.is_readable(pouch_addr, ITEMS_POUCH_LEN as u32) {
        return 0;
    }
    let mut raw = vec![0u8; ITEMS_POUCH_LEN];
    mem.read_bytes(pouch_addr, &mut raw);
    let Some(items) = parse_items_pouch(&raw) else {
        return 0;
    };
    items
        .into_iter()
        .find(|e| e.0 == item_id)
        .map(|e| e.1)
        .unwrap_or(0)
}

pub fn live_hud_json() -> String {
    let cached = LIVE_HUD_JSON.read().unwrap_or_else(|e| e.into_inner());
    if !cached.is_empty() {
        return cached.clone();
    }
    serde_json::json!({
        "zone_id": live_zone_id(),
        "zone_source": live_zone_source(),
        "ram_delta": live_ram_delta(),
        "player_tx": 0.0,
        "player_ty": 0.0,
        "player_rot": 0,
        "pos_src": "None",
        "in_battle": false,
        "player_battler": null,
        "enemy_battler": null,
        "party": [],
        "daycare": [],
        "egg_available": false,
        "badges": 0,
        "badge_mask": 0,
        "money": 0,
        "trainer_name": "",
        "trainer_tid": 0,
        "owned_field_items": 0,
        "active_field_borrow": null,
        "level_cap": 12,
        "hard_level_cap": false,
        "repel_steps": 0,
        "repel_item": 0,
        "repel_prompt": false,
        "repel_counts": [0, 0, 0],
        "pokeballs": [],
        "enemy_caught": null,
        "config_valid": false,
        "config_raw": 2,
        "play_hours": null,
        "play_minutes": null,
        "pending_learn_move_id": 0,
        "battle_rule": 0,
        "active_battle_pos": 0,
        "active_battle_slot_idx": 0,
    })
    .to_string()
}

pub fn live_bag_json() -> String {
    let cached = LIVE_BAG_JSON.read().unwrap_or_else(|e| e.into_inner());
    if !cached.is_empty() {
        return cached.clone();
    }
    serde_json::json!({
        "valid": false,
        "in_battle": false,
        "select_items": [0, 0, 0, 0],
        "items": [],
        "medicine": [],
        "tmhm": [],
        "berries": [],
        "key_items": [],
    })
    .to_string()
}

pub fn request_live_bag() {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) = Some(MenuRamCommand::RefreshBag);
}

pub fn request_swap_party(slot_a: usize, slot_b: usize) {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(MenuRamCommand::SwapParty { slot_a, slot_b });
}

pub fn request_quick_heal(party_slot: usize) {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(MenuRamCommand::QuickHealParty { party_slot });
}

pub fn request_use_bag_item(pouch: u8, item_id: u16, party_slot: usize) {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) = Some(MenuRamCommand::UseBagItem {
        pouch,
        item_id,
        party_slot,
    });
}

pub fn request_set_held_item(party_slot: usize, item_id: u16) {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(MenuRamCommand::SetPartyHeldItem { party_slot, item_id });
}

pub fn request_pin_bag_item(pouch: u8, item_id: u16) {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(MenuRamCommand::PinBagItem { pouch, item_id });
}

pub fn request_set_registered_key_item(item_id: u16, register: bool) {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(MenuRamCommand::SetRegisteredKeyItem { item_id, register });
}

pub fn request_sort_bag_pouch(pouch: u8) {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(MenuRamCommand::SortBagPouch { pouch });
}

pub fn request_teach_tmhm(party_slot: usize, item_id: u16, replace_slot: i8) {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) = Some(MenuRamCommand::TeachTmHm {
        party_slot,
        item_id,
        replace_slot,
    });
}

pub fn request_set_game_config(raw: u32) {
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(MenuRamCommand::SetGameConfig { raw });
}

pub fn set_live_audio_mute(muted: bool) {
    LIVE_AUDIO_MUTE_OVERRIDE.store(if muted { 1 } else { 0 }, Ordering::Release);
}

pub fn live_audio_muted(default_muted: bool) -> bool {
    match LIVE_AUDIO_MUTE_OVERRIDE.load(Ordering::Acquire) {
        0 => false,
        1 => true,
        _ => default_muted,
    }
}

pub fn has_pending_menu_command() -> bool {
    PENDING_MENU_CMD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some()
}

pub fn clear_live_zone() {
    crate::pokexy_field_hook::clear_live_field_map_addr();
    LIVE_ZONE_ID.store(-1, Ordering::Release);
    LIVE_3DS_DAY_SECS.store(-1, Ordering::Release);
    LIVE_ZONE_SOURCE.store(0, Ordering::Release);
    LIVE_RAM_DELTA.store(0, Ordering::Release);
    LIVE_IN_BATTLE.store(false, Ordering::Release);
    PENDING_REPEL_ITEM.store(0, Ordering::Release);
    DISMISS_REPEL_FLAG.store(false, Ordering::Release);
    LIVE_SELECT_ITEMS_ADDR.store(0, Ordering::Release);
    LIVE_SELECT_ITEMS_DELTA.store(i32::MIN, Ordering::Release);
    LIVE_CONFIG_SAVE_ADDR.store(0, Ordering::Release);
    LIVE_CONFIG_SAVE_DELTA.store(i32::MIN, Ordering::Release);
    LIVE_AUDIO_MUTE_OVERRIDE.store(-1, Ordering::Release);
    *LIVE_HUD.write().unwrap_or_else(|e| e.into_inner()) = None;
    LIVE_HUD_JSON.write().unwrap_or_else(|e| e.into_inner()).clear();
    LIVE_BAG_JSON.write().unwrap_or_else(|e| e.into_inner()).clear();
    *PENDING_MENU_CMD.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LIVE_POSE.write().unwrap_or_else(|e| e.into_inner()) = None;
    LIVE_POS_SRC.store(0, Ordering::Release);
    LIVE_PLAYER_MM_ROT_ACTIVE.store(false, Ordering::Release);
    *LIVE_FOLLOWER_MON.write().unwrap_or_else(|e| e.into_inner()) = None;
    *LIVE_NPCS.write().unwrap_or_else(|e| e.into_inner()) = (-1, Vec::new());
    *LIVE_EVENT_FLAGS.write().unwrap_or_else(|e| e.into_inner()) = None;
    LIVE_POKE_PARTY_ADDR.store(0, Ordering::Release);
    POKE_PARTY_MISS_SKIP.store(0, Ordering::Release);
}

/// Live in-game 3DS clock `(hour, minute)` (`0..=23, 0..=59`) read directly from the emulated
/// 3DS shared config page (`0x1FF8_1020`, advancing with Fast Forward ticks), falling back to
/// `zakuro_core::memory::config::host_clock()` when no frame has synced yet.
pub fn live_kalos_clock_hm() -> (u32, u32) {
    let day_secs = match LIVE_3DS_DAY_SECS.load(Ordering::Acquire) {
        s if (0..86_400).contains(&s) => s as u32,
        _ => ((zakuro_core::memory::config::host_clock() / 1_000) % 86_400) as u32,
    };
    (day_secs / 3600, (day_secs % 3600) / 60)
}

fn read_u8(mem: &mut zakuro_core::memory::Memory, addr: u32) -> Option<u8> {
    if !mem.is_readable(addr, 1) {
        return None;
    }
    let mut b = [0u8; 1];
    mem.read_bytes(addr, &mut b);
    Some(b[0])
}

fn read_u16(mem: &mut zakuro_core::memory::Memory, addr: u32) -> Option<u16> {
    if !mem.is_readable(addr, 2) {
        return None;
    }
    let mut b = [0u8; 2];
    mem.read_bytes(addr, &mut b);
    Some(u16::from_le_bytes(b))
}

fn read_u32(mem: &mut zakuro_core::memory::Memory, addr: u32) -> Option<u32> {
    if !mem.is_readable(addr, 4) {
        return None;
    }
    let mut b = [0u8; 4];
    mem.read_bytes(addr, &mut b);
    Some(u32::from_le_bytes(b))
}

#[inline]
pub(crate) fn looks_like_config_save6(val: u32) -> bool {
    let talk = val & 0x3;
    let bg = (val >> 8) & 0x1F;
    let btn = (val >> 13) & 0x3;
    talk <= 2 && bg <= 14 && btn <= 2 && (val >> 19) == 0
}

#[inline]
pub(crate) fn merge_config_save6(current: u32, requested: u32) -> u32 {
    let talk = (requested & 0x3).min(2);
    let anim = requested & (1 << 2);
    let style = requested & (1 << 3);
    let bg = ((requested >> 8) & 0x1F).min(14) << 8;
    let btn = ((requested >> 13) & 0x3).min(2) << 13;
    let forced = requested & (1 << 15);
    let sanitized = talk | anim | style | bg | btn | forced;
    (current & !CONFIG_SAVE_EDIT_MASK) | sanitized
}

fn verify_config_save_at(mem: &mut zakuro_core::memory::Memory, addr: u32) -> bool {
    if addr < 0x108
        || !mem.is_readable(addr - 0x108, 4)
        || !mem.is_readable(addr - 4, 12)
        || !mem.is_readable(addr + 0x428, 4)
        || !mem.is_writable(addr, 4)
    {
        return false;
    }
    let vt_union = read_u32(mem, addr - 0x108).unwrap_or(0);
    let vt_cfg = read_u32(mem, addr - 4).unwrap_or(0);
    let vt_amie = read_u32(mem, addr + 4).unwrap_or(0);
    let vt_opw = read_u32(mem, addr + 0x428).unwrap_or(0);
    if !looks_like_3ds_vtable(vt_union)
        || !looks_like_3ds_vtable(vt_cfg)
        || !looks_like_3ds_vtable(vt_amie)
        || !looks_like_3ds_vtable(vt_opw)
    {
        return false;
    }
    read_u32(mem, addr).is_some_and(looks_like_config_save6)
}

fn locate_live_config_save_addr(mem: &mut zakuro_core::memory::Memory, delta: i32) -> Option<u32> {
    let cached_delta = LIVE_CONFIG_SAVE_DELTA.load(Ordering::Acquire);
    let cached = LIVE_CONFIG_SAVE_ADDR.load(Ordering::Acquire);
    if cached != 0 && cached_delta == delta && verify_config_save_at(mem, cached) {
        return Some(cached);
    }
    let base = addr_with_delta(CONFIG_SAVE_ADDR_V15, delta);
    if verify_config_save_at(mem, base) {
        LIVE_CONFIG_SAVE_DELTA.store(delta, Ordering::Release);
        LIVE_CONFIG_SAVE_ADDR.store(base, Ordering::Release);
        log::info!("Located XY ConfigSave6 at 0x{base:08X} (delta=0x{delta:X})");
        return Some(base);
    }
    let scan_start = base.saturating_sub(0x200);
    let scan_end = base.saturating_add(0x200);
    let mut addr = scan_start;
    while addr <= scan_end {
        if verify_config_save_at(mem, addr) {
            LIVE_CONFIG_SAVE_DELTA.store(delta, Ordering::Release);
            LIVE_CONFIG_SAVE_ADDR.store(addr, Ordering::Release);
            log::info!("Located XY ConfigSave6 via scan at 0x{addr:08X} (delta=0x{delta:X})");
            return Some(addr);
        }
        addr = addr.saturating_add(4);
    }
    None
}

fn read_live_play_time(mem: &mut zakuro_core::memory::Memory, delta: i32) -> Option<(u16, u8)> {
    let addr = addr_with_delta(PLAY_TIME_ADDR_V15, delta);
    let raw = read_u32(mem, addr)?;
    let bytes = raw.to_le_bytes();
    let hours = u16::from_le_bytes([bytes[0], bytes[1]]);
    let minutes = bytes[2];
    let seconds = bytes[3];
    if hours <= 999 && minutes < 60 && seconds < 60 && (hours > 0 || minutes > 0 || seconds > 0) {
        Some((hours, minutes))
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SituationPose {
    pub zone_id: u16,
    pub tile_x: f32,
    pub tile_y: f32,
    pub world_x: f32,
    pub world_y: f32,
    pub world_z: f32,
    pub rot: u16,
}

/// Parses the live head (`0x20` bytes) of `Situation6` (`0x08C6_70AC` v1.5 / `0x08C6_709C` v1.0)
/// WITHOUT requiring `+0xF4` backup equality so indoor/outdoor zone transitions & live XYZ always track.
pub fn parse_live_situation_head(buf: &[u8]) -> Option<SituationPose> {
    if buf.len() < 0x1C {
        return None;
    }
    let m1 = u16::from_le_bytes([buf[0x02], buf[0x03]]);
    if m1 > MAX_XY_ZONE_ID {
        return None;
    }
    let rot = u16::from_le_bytes([buf[0x06], buf[0x07]]);
    let x = f32::from_le_bytes([buf[0x10], buf[0x11], buf[0x12], buf[0x13]]);
    let y = f32::from_le_bytes([buf[0x14], buf[0x15], buf[0x16], buf[0x17]]);
    let z = f32::from_le_bytes([buf[0x18], buf[0x19], buf[0x1A], buf[0x1B]]);
    if !x.is_finite()
        || !y.is_finite()
        || !z.is_finite()
        || x.abs() > 20_000.0
        || y.abs() > 5_000.0
        || z.abs() > 20_000.0
    {
        return None;
    }
    if m1 == 0 && x.abs() < 1.0 && z.abs() < 1.0 {
        return None;
    }
    Some(SituationPose {
        zone_id: m1,
        tile_x: (x - 9.0) / 18.0,
        tile_y: (z - 9.0) / 18.0,
        world_x: x,
        world_y: y,
        world_z: z,
        rot,
    })
}

/// Validates a 0x100-byte `Situation6` slice and extracts `(zone_id, world_x/y/z, tile_x/y, rot)`.
pub fn parse_situation_slice(buf: &[u8]) -> Option<SituationPose> {
    if buf.len() < 0xF8 {
        return None;
    }
    let pose = parse_live_situation_head(buf)?;
    if pose.zone_id == 0
        && (pose.world_x < 9.0 || pose.world_z < 9.0 || pose.world_y.abs() > 2_000.0)
    {
        return None;
    }
    let m2 = u16::from_le_bytes([buf[0xF4], buf[0xF5]]);
    let r2 = u16::from_le_bytes([buf[0xF6], buf[0xF7]]);
    if pose.zone_id != m2 || pose.rot != r2 {
        return None;
    }
    Some(pose)
}

/// Validates a 0x100-byte `Situation6` slice where offsets match `PKHeX/Situation6.cs`.
pub fn match_situation_slice(buf: &[u8]) -> Option<u16> {
    parse_situation_slice(buf).map(|p| p.zone_id)
}

pub fn synthesize_player_battler_from_party(party: &[PartyMonSummary]) -> Option<LivePlayerBattler> {
    let lead = party
        .iter()
        .find(|m| !m.is_egg && m.hp > 0)
        .or_else(|| party.iter().find(|m| !m.is_egg))?;
    let moves = lead
        .moves
        .iter()
        .copied()
        .filter(|&id| id != 0 && id <= 621)
        .map(|id| LiveBattleMove {
            id,
            pp: 0,
            pp_max: 0,
        })
        .collect();
    Some(LivePlayerBattler {
        species: lead.species,
        hp: lead.hp,
        hp_max: lead.hp_max.max(1),
        ability: lead.ability as u16,
        moves,
    })
}

/// Parses an active Gen 6 battle entity (`BtlPoke`) verifying species `1..=721` and sane HP/PP.
pub fn parse_btlpoke_slice(buf: &[u8]) -> Option<LivePlayerBattler> {
    if buf.len() < BTL_POKE_SIZE {
        return None;
    }
    let species = u16::from_le_bytes([buf[0x0C], buf[0x0D]]);
    // Verified in DllBattle.cro (0x7670, 0x1DFD0, 0x1F6F0): +0x0E = max_hp, +0x10 = current hp.
    let hp_max = u16::from_le_bytes([buf[0x0E], buf[0x0F]]);
    let hp = u16::from_le_bytes([buf[0x10], buf[0x11]]);
    if species == 0 || species > 721 || hp_max == 0 || hp_max > 999 || hp > hp_max {
        return None;
    }
    let live_abl = u16::from_le_bytes([buf[0x14E], buf[0x14F]]);
    let base_abl = u16::from_le_bytes([buf[0x16], buf[0x17]]);
    let ability = if (1..=191).contains(&live_abl) {
        live_abl
    } else if (1..=191).contains(&base_abl) {
        base_abl
    } else {
        0
    };
    let move_count = buf[0x152];
    let max_slots = if (1..=4).contains(&move_count) {
        move_count as usize
    } else {
        4
    };
    let mut moves = Vec::with_capacity(4);
    for slot in 0..max_slots {
        let off = 0x11C + slot * 0x0E;
        let id = u16::from_le_bytes([buf[off], buf[off + 1]]);
        let pp = buf[off + 2];
        let pp_max = buf[off + 3];
        if id != 0 && id <= 621 && pp_max <= 80 && pp <= pp_max {
            moves.push(LiveBattleMove { id, pp, pp_max });
        }
    }
    if moves.is_empty() {
        return None;
    }
    Some(LivePlayerBattler {
        species,
        hp,
        hp_max,
        ability,
        moves,
    })
}

/// Parses an active Gen 6 enemy `BtlPoke` slice (`0x160` bytes), including live in-battle
/// types (`+0x100/+0x101/+0x102`), live ability (`+0x14E` / `+0x16`), level (`+0x18`),
/// and form (`+0x153 & 0x1F`), with optional PK6 fallback for shiny/level/ability.
pub fn parse_enemy_btlpoke_slice(
    buf: &[u8],
    pk6_fallback: Option<&PartyMonSummary>,
) -> Option<LiveEnemyBattler> {
    if buf.len() < BTL_POKE_SIZE {
        return None;
    }
    let species = u16::from_le_bytes([buf[0x0C], buf[0x0D]]);
    let hp_max = u16::from_le_bytes([buf[0x0E], buf[0x0F]]);
    let hp = u16::from_le_bytes([buf[0x10], buf[0x11]]);
    if species == 0 || species > 721 || hp_max == 0 || hp_max > 999 || hp > hp_max {
        return None;
    }
    let form = buf[0x153] & 0x1F;
    let raw_lv = buf[0x18];
    let level = if (1..=100).contains(&raw_lv) {
        raw_lv
    } else {
        pk6_fallback.map(|m| m.level).unwrap_or(1)
    };
    let live_abl = u16::from_le_bytes([buf[0x14E], buf[0x14F]]);
    let base_abl = u16::from_le_bytes([buf[0x16], buf[0x17]]);
    let ability = if (1..=191).contains(&live_abl) {
        live_abl
    } else if (1..=191).contains(&base_abl) {
        base_abl
    } else {
        pk6_fallback.map(|m| m.ability as u16).unwrap_or(0)
    };
    let is_shiny = pk6_fallback.map(|m| m.is_shiny).unwrap_or(false);
    let type1 = (buf[0x100] < 18).then_some(buf[0x100]);
    let type2 = (buf[0x101] < 18 && Some(buf[0x101]) != type1).then_some(buf[0x101]);
    let type3 =
        (buf[0x102] < 18 && Some(buf[0x102]) != type1 && Some(buf[0x102]) != type2)
            .then_some(buf[0x102]);
    Some(LiveEnemyBattler {
        species,
        form,
        level,
        hp,
        hp_max,
        ability,
        is_shiny,
        type1,
        type2,
        type3,
    })
}

fn matches_party_mon(pb: &LivePlayerBattler, mon: &PartyMonSummary) -> bool {
    if mon.is_egg {
        return false;
    }
    if mon.hp_max > 0
        && (pb.hp_max < mon.hp_max || pb.hp_max > mon.hp_max.saturating_add(12))
    {
        return false;
    }
    let can_replace_moves = mon.species == 132
        || mon
            .moves
            .iter()
            .any(|&m| matches!(m, 102 | 118 | 144 | 166));
    if mon.species == pb.species {
        can_replace_moves || pb.moves.iter().any(|bm| mon.moves.contains(&bm.id))
    } else {
        can_replace_moves
    }
}

/// Verifies that an authoritative `BtlPoke` `(battler, btl_poke_id)` genuinely belongs to
/// Player 1 (`btl_poke_id <= 5` -> `client_id = 0` per `DllBattle.cro:0x740DC`) and matches the
/// player's party at `btl_poke_id` or any member of `party` (supporting subset/reordered parties
/// such as Sky Battles while preserving mid-battle level-up HP growth, Mega Evolution,
/// Ditto/Mew `Transform`, `Mimic`, `Sketch`, and `Metronome`, and unconditionally rejecting any
/// enemy/wild `BtlPoke` such as `btl_poke_id = 12..=17` Wild Scatterbug / Wild Zigzagoon).
pub fn is_valid_direct_player_battler(
    pb: &LivePlayerBattler,
    orig_slot: u8,
    party: &[PartyMonSummary],
) -> bool {
    if crate::pokexy_battle_hook::BattleHook::btl_poke_id_to_client(orig_slot) != Some(0) {
        return false;
    }
    if party.is_empty() {
        return true;
    }
    party
        .get(orig_slot as usize)
        .is_some_and(|mon| matches_party_mon(pb, mon))
        || party.iter().any(|mon| matches_party_mon(pb, mon))
}

/// Selects the active player battler from an authoritative `BtlClient` hook pointer `(battler, btl_poke_id)`
/// when validated against `party`, otherwise scoring fallback RAM `BtlPoke` candidates
/// `(battler, btl_poke_id, is_primary_ptr)` strictly against `btl_poke_id <= 5` and the player's
/// own party so wild/enemy `BtlPoke` structs can never masquerade as the player's Pokémon.
pub fn select_best_player_battler(
    direct_hook_btl: Option<(LivePlayerBattler, u8)>,
    candidates: &[(LivePlayerBattler, u8, bool)],
    party: &[PartyMonSummary],
) -> Option<LivePlayerBattler> {
    if let Some((pb, orig_slot)) = direct_hook_btl {
        if is_valid_direct_player_battler(&pb, orig_slot, party) {
            return Some(pb);
        }
    }
    if !party.is_empty() {
        let Some(lead_slot) = party
            .iter()
            .position(|m| !m.is_egg && m.hp > 0)
            .or_else(|| party.iter().position(|m| !m.is_egg))
        else {
            return synthesize_player_battler_from_party(party);
        };
        let lead_fainted_in_btl = candidates.iter().any(|(pb, orig_slot, _)| {
            (*orig_slot as usize) == lead_slot
                && pb.species == party[lead_slot].species
                && pb.hp == 0
        });
        let mut best: Option<(u32, &LivePlayerBattler)> = None;
        for (pb, orig_slot, is_primary_ptr) in candidates {
            if crate::pokexy_battle_hook::BattleHook::btl_poke_id_to_client(*orig_slot) != Some(0) {
                continue;
            }
            if !lead_fainted_in_btl && (*orig_slot as usize) != lead_slot {
                continue;
            }
            let Some(mon) = party.get(*orig_slot as usize) else {
                continue;
            };
            if mon.is_egg
                || mon.species != pb.species
                || (mon.hp_max > 0
                    && (pb.hp_max < mon.hp_max || pb.hp_max > mon.hp_max.saturating_add(12)))
            {
                continue;
            }
            let matching_moves = pb
                .moves
                .iter()
                .filter(|bm| mon.moves.contains(&bm.id))
                .count();
            if matching_moves == 0 {
                continue;
            }
            let mut score = 1000 + (matching_moves as u32) * 50;
            if matching_moves == pb.moves.len() {
                score += 200;
            }
            if pb.hp > 0 {
                score += 400;
            }
            if (*orig_slot as usize) == lead_slot {
                score += 80;
            }
            if pb.hp == mon.hp {
                score += 100;
            }
            if *is_primary_ptr {
                score += 10;
            }
            if best.is_none_or(|(best_score, _)| score > best_score) {
                best = Some((score, pb));
            }
        }
        if let Some((_, pb)) = best {
            return Some(pb.clone());
        }
    }
    synthesize_player_battler_from_party(party)
}

fn check_situation_addr(mem: &mut zakuro_core::memory::Memory, base: u32) -> Option<SituationPose> {
    if !mem.is_readable(base, 0xF8) {
        return None;
    }
    let mut buf = [0u8; 0xF8];
    mem.read_bytes(base, &mut buf);
    parse_situation_slice(&buf)
}

fn read_live_situation_direct(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
) -> Option<(u32, SituationPose)> {
    for addr in [
        addr_with_delta(LIVE_SITUATION_V15, delta),
        LIVE_SITUATION_V15,
        LIVE_SITUATION_V15.wrapping_sub(0x10),
    ] {
        if !mem.is_readable(addr, 0x20) {
            continue;
        }
        let mut buf = [0u8; 0x20];
        mem.read_bytes(addr, &mut buf);
        if let Some(pose) = parse_live_situation_head(&buf) {
            return Some((addr, pose));
        }
    }
    None
}

fn probe_party_slot0_valid(mem: &mut zakuro_core::memory::Memory, base: u32) -> bool {
    if !mem.is_readable(base, pokexy_save::LIVE_PARTY_SLOT_LEN as u32) {
        return false;
    }
    let mut buf = [0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
    mem.read_bytes(base, &mut buf);
    pokexy_save::parse_live_ram_party_slot(1, &buf).is_some()
}

fn detect_ram_delta(mem: &mut zakuro_core::memory::Memory) -> i32 {
    if probe_party_slot0_valid(mem, PARTY_BASE_ADDR) {
        0
    } else if probe_party_slot0_valid(mem, addr_with_delta(PARTY_BASE_ADDR, -0x10)) {
        -0x10
    } else {
        live_ram_delta()
    }
}

pub(crate) fn read_live_overworld_party(mem: &mut zakuro_core::memory::Memory, delta: i32) -> Vec<PartyMonSummary> {
    if let Some(layout) = locate_live_poke_party_in_mem(mem, delta, false) {
        let mut out = Vec::with_capacity(6);
        let mut combined = [0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
        let mut core_buf = [0u8; pokexy_save::SIZE_6STORED];
        let mut calc_buf = [0u8; pokexy_save::LIVE_STATS_LEN];
        for (i, slot_ptrs) in layout.slots.iter().enumerate() {
            if !mem.read_bytes_checked(slot_ptrs.core_addr, &mut core_buf)
                || !mem.read_bytes_checked(slot_ptrs.calc_addr, &mut calc_buf)
            {
                out.clear();
                break;
            }
            combined[..pokexy_save::SIZE_6STORED].copy_from_slice(&core_buf);
            combined[pokexy_save::SIZE_6STORED..pokexy_save::LIVE_STATS_OFFSET].fill(0);
            combined[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN]
                .copy_from_slice(&calc_buf);
            if let Some(mon) = pokexy_save::parse_live_ram_party_slot(i + 1, &combined) {
                out.push(mon);
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    let base = addr_with_delta(PARTY_BASE_ADDR, delta);
    let mut out = Vec::with_capacity(6);
    let mut buf = [0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
    for i in 0..6u32 {
        let addr = base.wrapping_add(i * STRIDE_PARTY_RAM);
        if !mem.is_readable(addr, pokexy_save::LIVE_PARTY_SLOT_LEN as u32) {
            break;
        }
        mem.read_bytes(addr, &mut buf);
        if let Some(mon) = pokexy_save::parse_live_ram_party_slot((i + 1) as usize, &buf) {
            out.push(mon);
        }
    }
    out
}

fn read_party_array(mem: &mut zakuro_core::memory::Memory, base: u32) -> Vec<PartyMonSummary> {
    let mut out = Vec::with_capacity(6);
    let mut buf = [0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
    for i in 0..6u32 {
        let addr = base.wrapping_add(i * STRIDE_PARTY_RAM);
        if !mem.is_readable(addr, pokexy_save::LIVE_PARTY_SLOT_LEN as u32) {
            if !mem.is_readable(addr, SIZE_6PARTY as u32) {
                break;
            }
            let mut small = [0u8; SIZE_6PARTY];
            mem.read_bytes(addr, &mut small);
            if let Some(mon) = pokexy_save::parse_pk6_summary((i + 1) as usize, &small, true) {
                out.push(mon);
            }
            continue;
        }
        mem.read_bytes(addr, &mut buf);
        if let Some(mon) = pokexy_save::parse_live_ram_party_slot((i + 1) as usize, &buf) {
            out.push(mon);
        }
    }
    out
}

fn read_daycare_slot(
    mem: &mut zakuro_core::memory::Memory,
    slot: usize,
    flag_addr: u32,
    pk6_addr: u32,
) -> DaycareSlotSummary {
    let occupied = read_u8(mem, flag_addr) == Some(1);
    if occupied && mem.is_readable(pk6_addr, SIZE_6STORED as u32) {
        let mut buf = [0u8; SIZE_6STORED];
        mem.read_bytes(pk6_addr, &mut buf);
        if let Some(m) = pokexy_save::parse_pk6_summary(slot, &buf, false) {
            return DaycareSlotSummary {
                slot,
                occupied: true,
                exp_gained: 0,
                species: m.species,
                nickname: m.nickname,
                is_shiny: m.is_shiny,
            };
        }
    }
    DaycareSlotSummary {
        slot,
        occupied,
        exp_gained: 0,
        species: 0,
        nickname: String::new(),
        is_shiny: false,
    }
}

#[derive(Clone, Copy)]
struct PosCandidate {
    addr: u32,
    init: [f32; 3],
    is_camera: bool,
    exact_dist: f32,
    y_err: f32,
    y_bias: f32,
}

#[derive(Default)]
struct FieldPosTracker {
    last_zone_id: i32,
    last_discover_frame: u32,
    last_heap_cam_frame: Option<u32>,
    did_heap_cam_scan: bool,
    locked_addr: Option<u32>,
    locked_is_camera: bool,
    locked_y_bias: f32,
    locked_init_y: f32,
    cam_probe_addr: Option<u32>,
    cam_probe_init_y: f32,
    cam_probe_y_bias: f32,
    alt_grounded: Vec<PosCandidate>,
    candidates: Vec<PosCandidate>,
    prev_pos: Option<[f32; 3]>,
    last_sit_pos: Option<[f32; 3]>,
    last_rot: u16,
    last_src: &'static str,
}

trait RamRead {
    fn read_bytes_checked(&mut self, addr: u32, out: &mut [u8]) -> bool;
    fn read_u8_checked(&mut self, addr: u32) -> Option<u8> {
        let mut b = [0u8; 1];
        if self.read_bytes_checked(addr, &mut b) {
            Some(b[0])
        } else {
            None
        }
    }
    fn read_u16_checked(&mut self, addr: u32) -> Option<u16> {
        let mut b = [0u8; 2];
        if self.read_bytes_checked(addr, &mut b) {
            Some(u16::from_le_bytes(b))
        } else {
            None
        }
    }
    fn read_u32_checked(&mut self, addr: u32) -> Option<u32> {
        let mut b = [0u8; 4];
        if self.read_bytes_checked(addr, &mut b) {
            Some(u32::from_le_bytes(b))
        } else {
            None
        }
    }
    fn read_vec3_checked(&mut self, addr: u32) -> Option<[f32; 3]> {
        let mut b = [0u8; 12];
        if !self.read_bytes_checked(addr, &mut b) {
            return None;
        }
        Some([
            f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            f32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            f32::from_le_bytes([b[8], b[9], b[10], b[11]]),
        ])
    }
}

impl RamRead for zakuro_core::memory::Memory {
    fn read_bytes_checked(&mut self, addr: u32, out: &mut [u8]) -> bool {
        if !self.is_readable(addr, out.len() as u32) {
            return false;
        }
        self.read_bytes(addr, out);
        true
    }
}

fn is_3ds_ram_ptr(addr: u32) -> bool {
    (addr & 3) == 0 && (0x0800_0000..0x3800_0000).contains(&addr)
}

fn resolve_fmap_from_root<R: RamRead>(ram: &mut R, root: u32) -> Option<u32> {
    if !is_3ds_ram_ptr(root) {
        return None;
    }
    let is_valid_mm_fmap = |ram: &mut R, cand: u32| -> bool {
        is_3ds_ram_ptr(cand)
            && ram
                .read_u32_checked(cand.wrapping_add(0x1490))
                .is_some_and(is_3ds_ram_ptr)
            && ram
                .read_u16_checked(cand.wrapping_add(0x1494))
                .is_some_and(|c| (1..=256).contains(&c))
    };
    let fsys_candidates = [
        ram.read_u32_checked(root.wrapping_add(0xD8)).filter(|&p| is_3ds_ram_ptr(p)),
        Some(root),
    ];
    for fsys in fsys_candidates.into_iter().flatten() {
        // 1. Direct FieldSystem + 0x1C -> map_ctrl + 0x20 -> fmap_B (DllField.cro:0x086450)
        if let Some(fmap_b) = ram
            .read_u32_checked(fsys.wrapping_add(0x1C))
            .filter(|&p| is_3ds_ram_ptr(p))
            .and_then(|p| ram.read_u32_checked(p.wrapping_add(0x20)))
            .filter(|&cand| is_valid_mm_fmap(ram, cand))
        {
            return Some(fmap_b);
        }
        // 2. fmap_A + 0x50 -> FieldSystem + 0x1C -> +0x20 -> fmap_B (DllField.cro:0x08644C)
        if let Some(fmap_b) = ram
            .read_u32_checked(fsys.wrapping_add(0x50))
            .filter(|&p| is_3ds_ram_ptr(p))
            .and_then(|p| ram.read_u32_checked(p.wrapping_add(0x1C)))
            .filter(|&p| is_3ds_ram_ptr(p))
            .and_then(|p| ram.read_u32_checked(p.wrapping_add(0x20)))
            .filter(|&cand| is_valid_mm_fmap(ram, cand))
        {
            return Some(fmap_b);
        }
        // 3. +0x8AC or +0x48 fallbacks validated to carry MoveModel array
        for cand in [
            ram.read_u32_checked(fsys.wrapping_add(0x8AC)),
            ram.read_u32_checked(fsys.wrapping_add(0x48)),
        ]
        .into_iter()
        .flatten()
        {
            if is_valid_mm_fmap(ram, cand) {
                return Some(cand);
            }
        }
    }
    None
}

fn resolve_live_field_map<R: RamRead>(
    ram: &mut R,
    delta: i32,
    hook_field_map: u32,
) -> Option<u32> {
    if is_3ds_ram_ptr(hook_field_map)
        && ram
            .read_u32_checked(hook_field_map.wrapping_add(0x1490))
            .is_some_and(is_3ds_ram_ptr)
        && ram
            .read_u16_checked(hook_field_map.wrapping_add(0x1494))
            .is_some_and(|c| (1..=256).contains(&c))
    {
        Some(hook_field_map)
    } else {
        ram.read_u32_checked(FIELD_ROOT_ADDR)
            .and_then(|r| resolve_fmap_from_root(ram, r))
            .or_else(|| {
                ram.read_u32_checked(addr_with_delta(FIELD_ROOT_ADDR, delta))
                    .and_then(|r| resolve_fmap_from_root(ram, r))
            })
    }
}

pub fn is_trainer_defeated_in_flags(flags: &[u8], trainer_id: u16) -> bool {
    if trainer_id == 0 || trainer_id > MAX_TRAINER_FLAG_ID {
        return false;
    }
    let flag = (TRAINER_DEFEATED_FLAG_BASE + trainer_id) as usize;
    let byte_i = flag >> 3;
    let bit = 1u8 << (flag & 7);
    flags.get(byte_i).is_some_and(|&b| (b & bit) != 0)
}

pub fn live_event_flags_fast(out: &mut [u8]) -> bool {
    if out.len() < EVENT_FLAGS_LEN {
        return false;
    }
    let guard = LIVE_EVENT_FLAGS.read().unwrap_or_else(|e| e.into_inner());
    let Some(flags) = guard.as_ref() else {
        return false;
    };
    out[..EVENT_FLAGS_LEN].copy_from_slice(flags);
    true
}

fn read_live_event_flags<R: RamRead>(
    ram: &mut R,
    delta: i32,
    hook_field_map: u32,
) -> Option<[u8; EVENT_FLAGS_LEN]> {
    let field_map = resolve_live_field_map(ram, delta, hook_field_map)?;
    let p1 = ram
        .read_u32_checked(field_map.wrapping_add(0x04))
        .filter(|&p| is_3ds_ram_ptr(p))?;
    let game_data = ram.read_u32_checked(p1).filter(|&p| is_3ds_ram_ptr(p))?;
    let flags_addr = game_data.wrapping_add(0x13148 + 0x2F4);
    let mut buf = [0u8; EVENT_FLAGS_LEN];
    if !ram.read_bytes_checked(flags_addr, &mut buf) {
        return None;
    }
    Some(buf)
}

pub fn has_live_player_facing_rot() -> bool {
    LIVE_PLAYER_MM_ROT_ACTIVE.load(Ordering::Acquire)
}

fn read_player_move_model_rot<R: RamRead>(
    ram: &mut R,
    delta: i32,
    hook_field_map: u32,
    cached_mm: &mut Option<u32>,
) -> Option<u16> {
    read_player_move_model_state(ram, delta, hook_field_map, cached_mm).and_then(|(_, rot)| rot)
}

const RAIL_DIR_XZ: [[f32; 2]; 8] = [
    [0.0, -1.0],
    [0.0, 1.0],
    [-1.0, 0.0],
    [1.0, 0.0],
    [-std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2],
    [std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2],
    [-std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2],
    [std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2],
];

fn lumiose_matrix_group(zone_id: u16) -> Option<u8> {
    match zone_id {
        63 | 64 => Some(0), // South Blvd (MM[128])
        65 | 66 => Some(1), // North Blvd (MM[129])
        67 | 68 => Some(2), // Avenues & Plazas (MM[130])
        69 => Some(3),      // Centrico Plaza (MM[131])
        _ => None,
    }
}

/// Reads a `FieldMoveModel`'s world-space facing vector: uses visual display dir (`+0x1C`)
/// when `(flags0 & 8) == 0` so standing/camera turns update live, or `+0x28` when locked,
/// and applies `GetRailBasisMatrix` (`+0xF0` rail_dir_code, `+0xFC` rail_fwd) on `pos_mode == 1`.
fn read_move_model_world_dir<R: RamRead>(
    ram: &mut R,
    mm: u32,
    flags0: u32,
    pos_mode: u16,
) -> Option<[f32; 3]> {
    let is_valid_dir = |v: [f32; 3]| -> bool {
        v[0].is_finite() && v[2].is_finite() && (v[0] * v[0] + v[2] * v[2]) >= 1e-4
    };
    let (primary_off, secondary_off) = if (flags0 & 8) == 0 {
        (0x1Cu32, 0x28u32)
    } else {
        (0x28u32, 0x1Cu32)
    };
    let local = ram
        .read_vec3_checked(mm.wrapping_add(primary_off))
        .filter(|&v| is_valid_dir(v))
        .or_else(|| {
            ram.read_vec3_checked(mm.wrapping_add(secondary_off))
                .filter(|&v| is_valid_dir(v))
        })?;
    if pos_mode == 1 {
        let rail_dir_code = ram.read_u32_checked(mm.wrapping_add(0xF0)).unwrap_or(9);
        if rail_dir_code != 9 {
            if let Some(fwd) = ram.read_vec3_checked(mm.wrapping_add(0xFC)) {
                let len = (fwd[0] * fwd[0] + fwd[2] * fwd[2]).sqrt();
                if fwd[0].is_finite() && fwd[2].is_finite() && len >= 1e-4 {
                    let a = RAIL_DIR_XZ
                        .get((rail_dir_code & 0xFF) as usize)
                        .copied()
                        .unwrap_or(RAIL_DIR_XZ[1]);
                    let b = [fwd[0] / len, fwd[2] / len];
                    let cos_t = a[0] * b[0] + a[1] * b[1];
                    let sin_t = a[1] * b[0] - a[0] * b[1];
                    return Some([
                        cos_t * local[0] + sin_t * local[2],
                        0.0,
                        -sin_t * local[0] + cos_t * local[2],
                    ]);
                }
            }
        }
    }
    Some(local)
}

fn read_player_move_model_state<R: RamRead>(
    ram: &mut R,
    delta: i32,
    hook_field_map: u32,
    cached_mm: &mut Option<u32>,
) -> Option<(Option<[f32; 3]>, Option<u16>)> {
    let field_map = resolve_live_field_map(ram, delta, hook_field_map)?;
    let try_read_player_mm = |ram: &mut R, mm: u32| -> Option<(Option<[f32; 3]>, Option<u16>)> {
        if ram.read_u32_checked(mm.wrapping_add(0x8AC)) != Some(field_map) {
            return None;
        }
        let flags0 = ram.read_u32_checked(mm.wrapping_add(0x04)).unwrap_or(0);
        if (flags0 & 1) == 0 {
            return None;
        }
        if ram.read_u16_checked(mm.wrapping_add(0x0C)) != Some(0xFF) {
            return None;
        }
        let pos_mode = ram.read_u16_checked(mm.wrapping_add(0xE8)).unwrap_or(0xFFFF);
        let rot = read_move_model_world_dir(ram, mm, flags0, pos_mode).map(|dir_vec| {
            let rad = dir_vec[0].atan2(dir_vec[2]).rem_euclid(std::f32::consts::TAU);
            (rad * 65536.0 / std::f32::consts::TAU).round() as u16
        });
        let pos_e8 = if pos_mode == 0 {
            ram.read_vec3_checked(mm.wrapping_add(0xEC))
                .filter(|&p| is_valid_world_pos(p))
        } else {
            None
        };
        let pos_114 = ram
            .read_vec3_checked(mm.wrapping_add(0x114))
            .filter(|&p| is_valid_world_pos(p));
        let pos = match (pos_e8, pos_114) {
            (Some(pe), Some(p1)) => {
                let xz = ((pe[0] - p1[0]).powi(2) + (pe[2] - p1[2]).powi(2)).sqrt();
                if xz <= 36.0 && pe[1].abs() < 0.01 && p1[1].abs() >= 0.5 {
                    Some([pe[0], p1[1], pe[2]])
                } else {
                    Some(pe)
                }
            }
            (Some(pe), None) => Some(pe),
            (None, Some(p1)) => Some(p1),
            (None, None) => None,
        };
        if pos.is_none() && rot.is_none() {
            return None;
        }
        Some((pos, rot))
    };
    if let Some(mm) = *cached_mm {
        if let Some(state) = try_read_player_mm(ram, mm) {
            return Some(state);
        }
        *cached_mm = None;
    }
    let mm_arr = ram
        .read_u32_checked(field_map.wrapping_add(0x1490))
        .filter(|&p| is_3ds_ram_ptr(p))?;
    let mm_cnt = ram.read_u16_checked(field_map.wrapping_add(0x1494))?;
    let count = (mm_cnt as u32).min(128);
    for idx in 0..count {
        let mm = mm_arr.wrapping_add(idx * 0xAA8);
        if let Some(state) = try_read_player_mm(ram, mm) {
            *cached_mm = Some(mm);
            return Some(state);
        }
    }
    None
}

fn read_live_field_npcs<R: RamRead>(
    ram: &mut R,
    delta: i32,
    hook_field_map: u32,
    expected_zone_id: Option<u16>,
) -> Vec<LiveFieldNpc> {
    let Some(field_map) = resolve_live_field_map(ram, delta, hook_field_map) else {
        return Vec::new();
    };
    let Some(mm_arr) = ram
        .read_u32_checked(field_map.wrapping_add(0x1490))
        .filter(|&p| is_3ds_ram_ptr(p))
    else {
        return Vec::new();
    };
    let Some(mm_cnt) = ram.read_u16_checked(field_map.wrapping_add(0x1494)) else {
        return Vec::new();
    };
    let count = (mm_cnt as u32).min(128);
    let mut out = Vec::new();
    let is_valid_world_pos = |p: [f32; 3]| -> bool {
        p[0].is_finite()
            && p[2].is_finite()
            && p[0].abs() <= 100_000.0
            && p[2].abs() <= 100_000.0
            && (p[0].abs() > 0.01 || p[2].abs() > 0.01)
    };
    for idx in 0..count {
        let mm = mm_arr.wrapping_add(idx * 0xAA8);
        if ram.read_u32_checked(mm.wrapping_add(0x8AC)) != Some(field_map) {
            continue;
        }
        let flags0 = ram.read_u32_checked(mm.wrapping_add(0x04)).unwrap_or(0);
        if (flags0 & 1) == 0 {
            continue;
        }
        let Some(entity_id) = ram.read_u16_checked(mm.wrapping_add(0x0C)) else {
            continue;
        };
        let Some(model_id) = ram.read_u16_checked(mm.wrapping_add(0x10)) else {
            continue;
        };
        if entity_id == 0xFF || entity_id == 0xFFFF || model_id == 0 {
            continue;
        }
        if let Some(want_zone) = expected_zone_id {
            let npc_zone = ram.read_u16_checked(mm.wrapping_add(0x0E)).unwrap_or(0xFFFF);
            let zone_ok = if let Some(want_grp) = lumiose_matrix_group(want_zone) {
                npc_zone == want_zone
                    || npc_zone == 0xFFFF
                    || npc_zone == 0
                    || lumiose_matrix_group(npc_zone) == Some(want_grp)
            } else {
                npc_zone == want_zone
            };
            if !zone_ok {
                continue;
            }
        }
        let flags1 = ram.read_u32_checked(mm.wrapping_add(0x08)).unwrap_or(0);
        let visible = (flags1 & 0x10) == 0;
        let pos_mode = ram.read_u16_checked(mm.wrapping_add(0xE8)).unwrap_or(0xFFFF);
        let pos_e8 = if pos_mode == 0 {
            ram.read_vec3_checked(mm.wrapping_add(0xEC))
                .filter(|&p| is_valid_world_pos(p))
        } else {
            None
        };
        let pos_114 = ram
            .read_vec3_checked(mm.wrapping_add(0x114))
            .filter(|&p| is_valid_world_pos(p));
        let Some(pos) = pos_e8.or(pos_114) else {
            continue;
        };
        let facing_deg = match read_move_model_world_dir(ram, mm, flags0, pos_mode) {
            Some(v) => v[0].atan2(-v[2]).to_degrees().rem_euclid(360.0),
            None => 180.0,
        };
        out.push(LiveFieldNpc {
            entity_id,
            model_id,
            tile_x: (pos[0] - 9.0) / 18.0,
            tile_y: (pos[2] - 9.0) / 18.0,
            facing_deg,
            visible,
        });
    }
    out
}

fn is_aligned_3ds_heap_ptr(addr: u32) -> bool {
    is_3ds_ram_ptr(addr)
}

fn validate_poke_party_at<R: RamRead>(
    ram: &mut R,
    addr: u32,
    party_base: u32,
) -> Option<LivePokePartyLayout> {
    let mut header = [0u8; 0x1C];
    if !ram.read_bytes_checked(addr, &mut header) {
        return None;
    }
    let member_count = header[0x18];
    let lead_idx = header[0x19];
    if !(1..=6).contains(&member_count) || lead_idx >= 6 {
        return None;
    }
    let mut wrappers = [0u32; 6];
    for i in 0..6usize {
        let w = u32::from_le_bytes([
            header[i * 4],
            header[i * 4 + 1],
            header[i * 4 + 2],
            header[i * 4 + 3],
        ]);
        if !is_aligned_3ds_heap_ptr(w) || wrappers[..i].contains(&w) {
            return None;
        }
        wrappers[i] = w;
    }
    let mut vtable = 0u32;
    let mut seen_core_mask = 0u8;
    let mut slots = [LivePokePartySlotPtrs {
        wrapper_addr: 0,
        core_addr: 0,
        calc_addr: 0,
        acc_addr: 0,
    }; 6];
    for (i, &w) in wrappers.iter().enumerate() {
        let mut wbuf = [0u8; 0x10];
        if !ram.read_bytes_checked(w, &mut wbuf) {
            return None;
        }
        let vt = u32::from_le_bytes([wbuf[0], wbuf[1], wbuf[2], wbuf[3]]);
        let core = u32::from_le_bytes([wbuf[4], wbuf[5], wbuf[6], wbuf[7]]);
        let calc = u32::from_le_bytes([wbuf[8], wbuf[9], wbuf[10], wbuf[11]]);
        let acc = u32::from_le_bytes([wbuf[12], wbuf[13], wbuf[14], wbuf[15]]);
        if !looks_like_3ds_vtable(vt) {
            return None;
        }
        if i == 0 {
            vtable = vt;
        } else if vt != vtable {
            return None;
        }
        if !is_aligned_3ds_heap_ptr(calc) || !is_aligned_3ds_heap_ptr(acc) {
            return None;
        }
        let diff = core.wrapping_sub(party_base);
        if diff % STRIDE_PARTY_RAM != 0 {
            return None;
        }
        let k = diff / STRIDE_PARTY_RAM;
        if k >= 6 {
            return None;
        }
        seen_core_mask |= 1u8 << (k as u8);
        let mut acc_buf = [0u8; 0x10];
        if !ram.read_bytes_checked(acc, &mut acc_buf) {
            return None;
        }
        let acc_calc = u32::from_le_bytes([acc_buf[4], acc_buf[5], acc_buf[6], acc_buf[7]]);
        let acc_core = u32::from_le_bytes([acc_buf[8], acc_buf[9], acc_buf[10], acc_buf[11]]);
        if acc_calc != calc || acc_core != core || acc_buf[0x0C] > 1 || acc_buf[0x0D] > 1 {
            return None;
        }
        slots[i] = LivePokePartySlotPtrs {
            wrapper_addr: w,
            core_addr: core,
            calc_addr: calc,
            acc_addr: acc,
        };
    }
    if seen_core_mask != 0x3F {
        return None;
    }
    Some(LivePokePartyLayout {
        party_addr: addr,
        member_count,
        lead_idx,
        slots,
    })
}

fn scan_range_for_poke_party<R: RamRead>(
    ram: &mut R,
    start: u32,
    end: u32,
    party_base: u32,
) -> Option<LivePokePartyLayout> {
    let mut chunk = vec![0u8; 0x1000];
    let mut cur = start & !3;
    while cur < end {
        let rem = (end - cur) as usize;
        let len = if rem >= 0x1000 && ram.read_bytes_checked(cur, &mut chunk[..0x1000]) {
            0x1000
        } else if rem >= 0x100 && ram.read_bytes_checked(cur, &mut chunk[..0x100]) {
            0x100
        } else if rem >= 0x1C && ram.read_bytes_checked(cur, &mut chunk[..0x1C]) {
            0x1C
        } else {
            cur = cur.saturating_add(0x40);
            continue;
        };
        let max_off = len - 0x1C;
        for off in (0..=max_off).step_by(4) {
            let w0 = u32::from_le_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
            if !is_aligned_3ds_heap_ptr(w0) {
                continue;
            }
            let member_count = chunk[off + 0x18];
            let lead_idx = chunk[off + 0x19];
            if !(1..=6).contains(&member_count) || lead_idx >= 6 {
                continue;
            }
            let w1 = u32::from_le_bytes([
                chunk[off + 4],
                chunk[off + 5],
                chunk[off + 6],
                chunk[off + 7],
            ]);
            if w1 == w0 || !is_aligned_3ds_heap_ptr(w1) {
                continue;
            }
            if let Some(layout) =
                validate_poke_party_at(ram, cur.wrapping_add(off as u32), party_base)
            {
                return Some(layout);
            }
        }
        let step = if len > 0x1C { len - 0x18 } else { 4 };
        cur = cur.saturating_add(step as u32);
    }
    None
}

fn locate_live_poke_party<R: RamRead>(
    ram: &mut R,
    delta: i32,
    allow_full_heap_scan: bool,
) -> Option<LivePokePartyLayout> {
    let party_base = addr_with_delta(PARTY_BASE_ADDR, delta);
    let cached = LIVE_POKE_PARTY_ADDR.load(Ordering::Acquire);
    if cached != 0 {
        if let Some(layout) = validate_poke_party_at(ram, cached, party_base) {
            POKE_PARTY_MISS_SKIP.store(0, Ordering::Release);
            return Some(layout);
        }
        LIVE_POKE_PARTY_ADDR.store(0, Ordering::Release);
    }
    // 1. Tight window around PARTY_BASE_ADDR
    if let Some(layout) = scan_range_for_poke_party(
        ram,
        party_base.saturating_sub(0x4000),
        party_base.wrapping_add(6 * STRIDE_PARTY_RAM + 0x4000),
        party_base,
    ) {
        LIVE_POKE_PARTY_ADDR.store(layout.party_addr, Ordering::Release);
        POKE_PARTY_MISS_SKIP.store(0, Ordering::Release);
        return Some(layout);
    }
    if !allow_full_heap_scan {
        let miss = POKE_PARTY_MISS_SKIP.load(Ordering::Acquire);
        if miss > 0 {
            POKE_PARTY_MISS_SKIP.store(miss - 1, Ordering::Release);
            return None;
        }
    }
    // 2. GameData / SaveData region (`0x08C0_0000..0x08D4_0000`)
    if let Some(layout) = scan_range_for_poke_party(ram, 0x08C0_0000, 0x08D4_0000, party_base) {
        LIVE_POKE_PARTY_ADDR.store(layout.party_addr, Ordering::Release);
        POKE_PARTY_MISS_SKIP.store(0, Ordering::Release);
        return Some(layout);
    }
    // 3. Optional full 3DS heap scan (`0x0800_0000..0x08C0_0000`) when requested by PC actions
    if allow_full_heap_scan {
        if let Some(layout) = scan_range_for_poke_party(ram, 0x0800_0000, 0x08C0_0000, party_base) {
            LIVE_POKE_PARTY_ADDR.store(layout.party_addr, Ordering::Release);
            POKE_PARTY_MISS_SKIP.store(0, Ordering::Release);
            return Some(layout);
        }
    } else {
        POKE_PARTY_MISS_SKIP.store(8, Ordering::Release);
    }
    None
}

pub(crate) fn locate_live_poke_party_in_mem(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    allow_full_heap_scan: bool,
) -> Option<LivePokePartyLayout> {
    locate_live_poke_party(mem, delta, allow_full_heap_scan)
}

fn is_field_heap_ptr(addr: u32) -> bool {
    (0x0800_0000..0x0E00_0000).contains(&addr)
        && (addr & 3) == 0
        && !(0x08C6_0000..0x08D0_0000).contains(&addr)
}

fn is_valid_world_pos(p: [f32; 3]) -> bool {
    p[0].is_finite()
        && p[1].is_finite()
        && p[2].is_finite()
        && p[0].abs() < 20_000.0
        && p[1].abs() < 5_000.0
        && p[2].abs() < 20_000.0
        && (p[0].abs() > 0.1 || p[2].abs() > 0.1)
}

fn read_buf_f32(buf: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_buf_vec3(buf: &[u8], off: usize) -> [f32; 3] {
    [
        read_buf_f32(buf, off),
        read_buf_f32(buf, off + 4),
        read_buf_f32(buf, off + 8),
    ]
}

fn ground_adjusted_y_bias(
    raw_y: f32,
    sref_y: f32,
    map_ground_y: Option<f32>,
    is_camera: bool,
) -> (f32, f32) {
    if !is_camera {
        if let Some(gy) = map_ground_y {
            let gy_err = (raw_y - gy).abs();
            if gy_err <= 4.0 {
                // Candidate already stands on the map's true 3D ground (e.g. elevated doorways/stairs)
                return (gy_err, 0.0);
            }
        }
    }
    let y_err = (raw_y - sref_y).abs();
    let y_bias = if raw_y > sref_y + 3.0 {
        (raw_y - sref_y).clamp(0.0, 28.0)
    } else {
        0.0
    };
    (y_err, y_bias)
}

/// Scans an in-memory object buffer for XY's live `DrawnCamera` structure (matching vanilla `5/3`
/// or the Fold/phone patched `expected_aspect`, `fov` in `15..=60`, `distance` at `+0x30` matching
/// `|pos - target|`) and returns the live target `vec3` VA.
pub fn scan_drawn_camera_in_buf(base: u32, buf: &[u8], expected_aspect: f32) -> Option<u32> {
    if buf.len() < 0x60 {
        return None;
    }
    let limit = buf.len() - 0x60;
    for off in (0..=limit).step_by(4) {
        let fov = read_buf_f32(buf, off + 0x58);
        let aspect = read_buf_f32(buf, off + 0x5C);
        let dist = read_buf_f32(buf, off + 0x30);
        let aspect_ok = aspect.is_finite()
            && ((aspect - expected_aspect).abs() <= 0.06 || (aspect - 5.0 / 3.0).abs() <= 0.03);
        if !fov.is_finite()
            || !aspect_ok
            || !dist.is_finite()
            || !(15.0..=60.0).contains(&fov)
            || !(30.0..=2000.0).contains(&dist)
        {
            continue;
        }
        for (p_off, t_off) in [
            (0x00usize, 0x0Cusize),
            (0x00, 0x10),
            (0x04, 0x10),
            (0x0C, 0x00),
            (0x10, 0x00),
        ] {
            let p = read_buf_vec3(buf, off + p_off);
            let t = read_buf_vec3(buf, off + t_off);
            if !is_valid_world_pos(p) || !is_valid_world_pos(t) {
                continue;
            }
            let d = ((p[0] - t[0]).powi(2) + (p[1] - t[1]).powi(2) + (p[2] - t[2]).powi(2)).sqrt();
            if (d - dist).abs() <= (dist * 0.15).max(15.0) {
                // DrawnCamera floats above the player target on +Y
                let target_off = if t[1] <= p[1] { t_off } else { p_off };
                return Some(base.wrapping_add((off + target_off) as u32));
            }
        }
    }
    None
}

impl FieldPosTracker {
    fn reset_zone(&mut self, zone_id: i32) {
        self.last_zone_id = zone_id;
        self.last_discover_frame = 0;
        self.last_heap_cam_frame = None;
        self.did_heap_cam_scan = false;
        self.locked_addr = None;
        self.locked_is_camera = false;
        self.locked_y_bias = 0.0;
        self.locked_init_y = 0.0;
        self.cam_probe_addr = None;
        self.cam_probe_init_y = 0.0;
        self.cam_probe_y_bias = 0.0;
        self.alt_grounded.clear();
        self.candidates.clear();
        self.prev_pos = None;
        self.last_src = "Sit6";
    }

    fn discover_candidates<R: RamRead>(
        &mut self,
        mem: &mut R,
        delta: i32,
        sit_ref: Option<[f32; 3]>,
        frame: u32,
        expected_aspect: f32,
    ) {
        self.last_discover_frame = frame;
        self.candidates.clear();
        let is_rail_zone = matches!(self.last_zone_id, 63..=69);

        let field = mem
            .read_u32_checked(FIELD_ROOT_ADDR)
            .filter(|&p| is_field_heap_ptr(p))
            .or_else(|| {
                mem.read_u32_checked(addr_with_delta(FIELD_ROOT_ADDR, delta))
                    .filter(|&p| is_field_heap_ptr(p))
            });
        if let Some(field_root) = field {
            let mut cam_ptrs = std::collections::HashSet::new();
            let mut cam_ranges: Vec<(u32, u32)> = Vec::new();
            let mut cam_scan_addrs: Vec<(u32, usize)> = Vec::new();
            let mut queue = std::collections::VecDeque::new();
            let mut visited = std::collections::HashSet::new();
            queue.push_back((field_root, 0u8, 0x200usize));

            // Quarantined CameraSystem (`[fsys + 0x21C]`) + CameraController (`[csys + 0xB0C]`):
            // scanned ONLY for DrawnCamera targets, NEVER indexed as `Field` player actors.
            if let Some(fsys) = mem.read_u32_checked(field_root.wrapping_add(0xD8)).filter(|&p| is_field_heap_ptr(p)) {
                queue.push_back((fsys, 1, 0x300));
                if let Some(csys) = mem.read_u32_checked(fsys.wrapping_add(0x21C)).filter(|&p| is_field_heap_ptr(p)) {
                    cam_ptrs.insert(csys);
                    cam_ranges.push((csys, csys.saturating_add(0xC00)));
                    cam_scan_addrs.push((csys, 0xC00));
                    if let Some(cctrl) = mem.read_u32_checked(csys.wrapping_add(0xB0C)).filter(|&p| is_field_heap_ptr(p)) {
                        cam_ptrs.insert(cctrl);
                        cam_ranges.push((cctrl, cctrl.saturating_add(0x200)));
                        cam_scan_addrs.push((cctrl, 0x200));
                    }
                }
            }

            let mut cam_buf = Vec::new();
            for (caddr, clen) in cam_scan_addrs {
                cam_buf.resize(clen, 0);
                if !mem.read_bytes_checked(caddr, &mut cam_buf) {
                    cam_buf.resize(0x100, 0);
                    if !mem.read_bytes_checked(caddr, &mut cam_buf) {
                        continue;
                    }
                }
                for off in (0..=cam_buf.len().saturating_sub(4)).step_by(4) {
                    let ptr = u32::from_le_bytes([
                        cam_buf[off],
                        cam_buf[off + 1],
                        cam_buf[off + 2],
                        cam_buf[off + 3],
                    ]);
                    if is_field_heap_ptr(ptr) {
                        cam_ptrs.insert(ptr);
                    }
                }
                if let Some(cam_target_va) = scan_drawn_camera_in_buf(caddr, &cam_buf, expected_aspect) {
                    if let Some(init) = mem.read_vec3_checked(cam_target_va).filter(|&p| is_valid_world_pos(p)) {
                        let far_stale = !is_rail_zone
                            && sit_ref.filter(|&p| is_valid_world_pos(p)).is_some_and(|sref| {
                                ((init[0] - sref[0]).powi(2) + (init[2] - sref[2]).powi(2)).sqrt() > 250.0
                            });
                        if !far_stale && !self.candidates.iter().any(|c| c.addr == cam_target_va) {
                            let (y_err, y_bias) = match sit_ref.filter(|&p| is_valid_world_pos(p)) {
                                Some(sref) => {
                                    let xz = ((init[0] - sref[0]).powi(2) + (init[2] - sref[2]).powi(2)).sqrt();
                                    let ye = (init[1] - sref[1]).abs();
                                    let yb = if xz <= 40.0 && init[1] > sref[1] + 3.0 {
                                        (init[1] - sref[1]).clamp(0.0, 28.0)
                                    } else {
                                        0.0
                                    };
                                    (ye, yb)
                                }
                                None => (0.0, 0.0),
                            };
                            self.candidates.push(PosCandidate {
                                addr: cam_target_va,
                                init,
                                is_camera: true,
                                exact_dist: y_err * 4.0,
                                y_err,
                                y_bias,
                            });
                        }
                    }
                }
            }

            let in_cam_region = |va: u32| -> bool {
                cam_ptrs.contains(&va) || cam_ranges.iter().any(|&(s, e)| va >= s && va < e)
            };

            let mut buf = Vec::new();
            while let Some((obj, depth, scan_len)) = queue.pop_front() {
                if visited.len() >= 220 {
                    break;
                }
                if cam_ptrs.contains(&obj) || !visited.insert(obj) {
                    continue;
                }
                buf.resize(scan_len, 0);
                if !mem.read_bytes_checked(obj, &mut buf) {
                    buf.resize(0x100, 0);
                    if !mem.read_bytes_checked(obj, &mut buf) {
                        continue;
                    }
                }
                if !is_rail_zone || self.locked_is_camera {
                    if let Some(sref) = sit_ref.filter(|&p| is_valid_world_pos(p)) {
                        if buf.len() >= 12 {
                            for off in (0..=buf.len() - 12).step_by(4) {
                                let va = obj.wrapping_add(off as u32);
                                if in_cam_region(va) {
                                    continue;
                                }
                                let p = read_buf_vec3(&buf, off);
                                if !is_valid_world_pos(p) {
                                    continue;
                                }
                                if (p[0] - sref[0]).abs() <= 20.0
                                    && (p[1] - sref[1]).abs() <= 30.0
                                    && (p[2] - sref[2]).abs() <= 20.0
                                {
                                    let xz = ((p[0] - sref[0]).powi(2) + (p[2] - sref[2]).powi(2)).sqrt();
                                    let map_gy = crate::pokexy_map::with_live_zone_map(|m| {
                                        m.ground_y_at_world(p[0], p[2])
                                    })
                                    .flatten();
                                    let (y_err, y_bias) =
                                        ground_adjusted_y_bias(p[1], sref[1], map_gy, false);
                                    let d = xz + y_err * 4.0;
                                    if !self.candidates.iter().any(|c| c.addr == va) {
                                        self.candidates.push(PosCandidate {
                                            addr: va,
                                            init: p,
                                            is_camera: false,
                                            exact_dist: d,
                                            y_err,
                                            y_bias,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                if depth < 4 {
                    for off in (0..=buf.len().saturating_sub(4)).step_by(4) {
                        let ptr = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
                        if is_field_heap_ptr(ptr) && !visited.contains(&ptr) && !in_cam_region(ptr) {
                            queue.push_back((ptr, depth + 1, 0x200));
                        }
                    }
                }
            }
        }
        // Fallback: per-zone throttled scan across XY field heap if pointer BFS didn't hit DrawnCamera
        if !self.candidates.iter().any(|c| c.is_camera)
            && !self.did_heap_cam_scan
            && self
                .last_heap_cam_frame
                .is_none_or(|f| frame.saturating_sub(f) >= 30)
        {
            self.last_heap_cam_frame = Some(frame);
            let mut chunk = vec![0u8; 0x4000];
            let mut base = 0x0840_0000u32;
            while base < 0x0868_0000 {
                if mem.read_bytes_checked(base, &mut chunk) {
                    if let Some(cam_target_va) = scan_drawn_camera_in_buf(base, &chunk, expected_aspect) {
                        if let Some(init) = mem.read_vec3_checked(cam_target_va).filter(|&p| is_valid_world_pos(p)) {
                            let far_stale = !is_rail_zone
                                && sit_ref.filter(|&p| is_valid_world_pos(p)).is_some_and(|sref| {
                                ((init[0] - sref[0]).powi(2) + (init[2] - sref[2]).powi(2)).sqrt() > 250.0
                            });
                            if !far_stale {
                                self.did_heap_cam_scan = true;
                                let (y_err, y_bias) = match sit_ref.filter(|&p| is_valid_world_pos(p)) {
                                    Some(sref) => {
                                        let xz = ((init[0] - sref[0]).powi(2) + (init[2] - sref[2]).powi(2)).sqrt();
                                        let ye = (init[1] - sref[1]).abs();
                                        let yb = if xz <= 40.0 && init[1] > sref[1] + 3.0 {
                                            (init[1] - sref[1]).clamp(0.0, 28.0)
                                        } else {
                                            0.0
                                        };
                                        (ye, yb)
                                    }
                                    None => (0.0, 0.0),
                                };
                                self.candidates.push(PosCandidate {
                                    addr: cam_target_va,
                                    init,
                                    is_camera: true,
                                    exact_dist: y_err * 4.0,
                                    y_err,
                                    y_bias,
                                });
                                break;
                            }
                        }
                    }
                    base = base.wrapping_add(0x3F80);
                } else {
                    base = base.wrapping_add(0x1000);
                }
            }
        }
        // Rank direct grounded feet `Field` actors above elevated `Field` targets and `Cam`
        self.candidates.sort_by(|a, b| {
            a.is_camera
                .cmp(&b.is_camera)
                .then_with(|| (a.y_err > 3.0).cmp(&(b.y_err > 3.0)))
                .then_with(|| a.exact_dist.total_cmp(&b.exact_dist))
        });
        if self.candidates.len() > 48 {
            // Preserve at least one camera candidate if present
            let cam = self.candidates.iter().find(|c| c.is_camera).copied();
            self.candidates.truncate(47);
            if let Some(c) = cam {
                if !self.candidates.iter().any(|x| x.addr == c.addr) {
                    self.candidates.push(c);
                }
            }
        }
    }

    fn update_rot(&mut self, pos: [f32; 3], fallback_rot: u16) -> u16 {
        if let Some(prev) = self.prev_pos {
            let dx = pos[0] - prev[0];
            let dz = pos[2] - prev[2];
            if dx * dx + dz * dz >= 0.0625 {
                let rad = dx.atan2(dz).rem_euclid(std::f32::consts::TAU);
                self.last_rot = (rad * 65536.0 / std::f32::consts::TAU).round() as u16;
                self.prev_pos = Some(pos);
                return self.last_rot;
            }
        } else {
            self.prev_pos = Some(pos);
            self.last_rot = fallback_rot;
        }
        if self.last_rot != 0 {
            self.last_rot
        } else {
            fallback_rot
        }
    }

    fn poll_live_pos<R: RamRead>(
        &mut self,
        mem: &mut R,
        delta: i32,
        sit_pose: SituationPose,
        frame: u32,
        expected_aspect: f32,
    ) -> Option<([f32; 3], u16, &'static str)> {
        let sit_xyz = [sit_pose.world_x, sit_pose.world_y, sit_pose.world_z];
        let sit_teleported = self.last_sit_pos.is_some_and(|prev| {
            ((sit_xyz[0] - prev[0]).powi(2) + (sit_xyz[2] - prev[2]).powi(2)).sqrt() > 120.0
        });
        if self.last_zone_id != sit_pose.zone_id as i32 || sit_teleported {
            let seamless = !sit_teleported
                && self
                    .locked_addr
                    .and_then(|addr| mem.read_vec3_checked(addr).filter(|&v| is_valid_world_pos(v)))
                    .zip(self.prev_pos)
                    .is_some_and(|(cur, prev)| {
                        let dx = cur[0] - prev[0];
                        let dz = cur[2] - prev[2];
                        let sd_x = cur[0] - sit_xyz[0];
                        let sd_z = cur[2] - sit_xyz[2];
                        (dx * dx + dz * dz).sqrt() <= 60.0
                            && (sd_x * sd_x + sd_z * sd_z).sqrt() <= 160.0
                    });
            if seamless {
                self.last_zone_id = sit_pose.zone_id as i32;
            } else {
                self.reset_zone(sit_pose.zone_id as i32);
            }
        }
        self.last_sit_pos = Some(sit_xyz);
        if let Some(addr) = self.locked_addr {
            if let Some(mut p) = mem.read_vec3_checked(addr).filter(|&v| is_valid_world_pos(v)) {
                let mut drifted_from_cam = false;
                if !self.locked_is_camera {
                    if let Some(cam_addr) = self.cam_probe_addr {
                        if let Some(cam) = mem.read_vec3_checked(cam_addr).filter(|&v| is_valid_world_pos(v)) {
                            let cam_xz_dist = ((cam[0] - p[0]).powi(2) + (cam[2] - p[2]).powi(2)).sqrt();
                            if cam_xz_dist > 220.0 {
                                drifted_from_cam = true;
                            } else {
                                let cam_dy = cam[1] - self.cam_probe_init_y;
                                let field_dy = p[1] - self.locked_init_y;
                                if cam_dy.abs() >= 1.25 && field_dy.abs() < 0.25 {
                                    let mut best_upgrade: Option<(f32, u32, f32, f32, f32)> = None;
                                    for alt in &self.alt_grounded {
                                        let Some(ap) = mem.read_vec3_checked(alt.addr).filter(|&v| is_valid_world_pos(v)) else {
                                            continue;
                                        };
                                        let xz_match = ((ap[0] - p[0]).powi(2) + (ap[2] - p[2]).powi(2)).sqrt() <= 2.5;
                                        let ady = ap[1] - alt.init[1];
                                        let abs_ady = ady.abs();
                                        if xz_match && (0.5..=64.0).contains(&abs_ady) && ady * cam_dy > 0.0 {
                                            let replace = match best_upgrade {
                                                None => true,
                                                Some((b_ady, _, _, _, _)) => abs_ady < b_ady,
                                            };
                                            if replace {
                                                best_upgrade = Some((abs_ady, alt.addr, alt.init[1], alt.y_bias, ap[1]));
                                            }
                                        }
                                    }
                                    if let Some((_, new_addr, new_init_y, new_y_bias, new_y)) = best_upgrade {
                                        self.locked_addr = Some(new_addr);
                                        self.locked_init_y = new_init_y;
                                        self.locked_y_bias = new_y_bias;
                                        p[1] = new_y;
                                    }
                                }
                            }
                        }
                    }
                } else {
                    if frame.saturating_sub(self.last_discover_frame) >= 30 {
                        self.discover_candidates(
                            mem,
                            delta,
                            Some([p[0], p[1] - self.locked_y_bias, p[2]]),
                            frame,
                            expected_aspect,
                        );
                    }
                    let mut upgrade_field: Option<(PosCandidate, [f32; 3])> = None;
                    for &cand in &self.candidates {
                        if cand.is_camera || cand.y_err > 3.0 {
                            continue;
                        }
                        let Some(cur) = mem.read_vec3_checked(cand.addr).filter(|&v| is_valid_world_pos(v)) else {
                            continue;
                        };
                        let moved = ((cur[0] - cand.init[0]).powi(2) + (cur[2] - cand.init[2]).powi(2)).sqrt();
                        if (0.25..=120.0).contains(&moved) {
                            upgrade_field = Some((cand, cur));
                            break;
                        }
                    }
                    if let Some((cand, cur)) = upgrade_field {
                        self.locked_addr = Some(cand.addr);
                        self.locked_is_camera = false;
                        self.locked_y_bias = cand.y_bias;
                        self.locked_init_y = cand.init[1];
                        self.alt_grounded = self
                            .candidates
                            .iter()
                            .copied()
                            .filter(|c| !c.is_camera && c.addr != cand.addr && c.y_err <= 3.0)
                            .take(24)
                            .collect();
                        p = cur;
                    }
                }
                if !drifted_from_cam {
                    if !self.locked_is_camera && self.locked_y_bias > 0.0 {
                        if let Some(gy) = crate::pokexy_map::with_live_zone_map(|m| {
                            m.ground_y_at_world(p[0], p[2])
                        })
                        .flatten()
                        {
                            if (p[1] - gy).abs() <= 3.5
                                && ((p[1] - self.locked_y_bias) - gy).abs() > 3.5
                            {
                                self.locked_y_bias = 0.0;
                            }
                        }
                    }
                    p[1] -= self.locked_y_bias;
                    let src = if self.locked_is_camera { "Cam" } else { "Field" };
                    let rot = self.update_rot(p, sit_pose.rot);
                    self.last_src = src;
                    return Some((p, rot, src));
                }
            }
            self.locked_addr = None;
            self.locked_y_bias = 0.0;
            self.candidates.clear();
        }
        let need_rediscover = self.candidates.is_empty()
            || (self.candidates.iter().all(|c| c.is_camera)
                && frame.saturating_sub(self.last_discover_frame) >= 10)
            || frame.saturating_sub(self.last_discover_frame) >= 60;
        if need_rediscover {
            self.discover_candidates(
                mem,
                delta,
                Some([sit_pose.world_x, sit_pose.world_y, sit_pose.world_z]),
                frame,
                expected_aspect,
            );
        }
        let mut fallback_cam: Option<[f32; 3]> = None;
        let mut locked_choice: Option<PosCandidate> = None;
        let mut locked_cur: Option<[f32; 3]> = None;
        for &cand in &self.candidates {
            let Some(mut cur) = mem.read_vec3_checked(cand.addr).filter(|&v| is_valid_world_pos(v)) else {
                continue;
            };
            let moved = ((cur[0] - cand.init[0]).powi(2) + (cur[2] - cand.init[2]).powi(2)).sqrt();
            if (0.25..=120.0).contains(&moved) {
                cur[1] -= cand.y_bias;
                locked_choice = Some(cand);
                locked_cur = Some(cur);
                break;
            }
            if cand.is_camera && fallback_cam.is_none() {
                cur[1] -= cand.y_bias;
                fallback_cam = Some(cur);
            }
        }
        if let (Some(cand), Some(cur)) = (locked_choice, locked_cur) {
            self.locked_addr = Some(cand.addr);
            self.locked_is_camera = cand.is_camera;
            self.locked_y_bias = cand.y_bias;
            self.locked_init_y = cand.init[1];
            if let Some(cam) = self.candidates.iter().find(|c| c.is_camera) {
                self.cam_probe_addr = Some(cam.addr);
                self.cam_probe_init_y = cam.init[1];
                self.cam_probe_y_bias = cam.y_bias;
            }
            self.alt_grounded = self
                .candidates
                .iter()
                .copied()
                .filter(|c| !c.is_camera && c.addr != cand.addr && c.y_err <= 3.0)
                .take(24)
                .collect();
            let src = if cand.is_camera { "Cam" } else { "Field" };
            let rot = self.update_rot(cur, sit_pose.rot);
            self.last_src = src;
            return Some((cur, rot, src));
        }
        if let Some(cam) = fallback_cam {
            let rot = self.update_rot(cam, sit_pose.rot);
            self.last_src = "Cam";
            return Some((cam, rot, "Cam"));
        }
        None
    }
}

#[derive(Default)]
struct RepelPromptState {
    cycle_armed: bool,
    dismissed_cycle: bool,
    prompt_visible: bool,
    prev_steps: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RepelUpdate {
    None,
    AutoRenewPreferred,
}

fn step_repel_prompt_state(
    st: &mut RepelPromptState,
    repel_mode: u8,
    no_random_encounters: bool,
    in_battle: bool,
    zone_id: i32,
    bag_valid: bool,
    repel_total: u32,
    repel_item: u16,
    repel_steps: u8,
) -> (bool, RepelUpdate) {
    let has_active_repel = repel_item != 0 && repel_steps > 0 && !no_random_encounters;
    if zone_id < 0 || no_random_encounters {
        st.prompt_visible = false;
        st.cycle_armed = false;
        st.prev_steps = 0;
        return (false, RepelUpdate::None);
    }
    if has_active_repel {
        st.cycle_armed = true;
        if repel_steps > 5 {
            st.dismissed_cycle = false;
            st.prompt_visible = false;
        }
    }
    let mut action = RepelUpdate::None;
    if repel_mode == 0 || in_battle || !bag_valid || repel_total == 0 {
        st.prompt_visible = false;
    } else if repel_mode == 2 {
        st.prompt_visible = false;
        if st.cycle_armed && st.prev_steps > 1 && repel_steps <= 1 {
            action = RepelUpdate::AutoRenewPreferred;
        }
    } else if repel_mode == 1 && !st.dismissed_cycle && st.cycle_armed {
        if (repel_item != 0 && (1..=5).contains(&repel_steps))
            || (st.prev_steps > 0 && repel_steps == 0)
        {
            st.prompt_visible = true;
        }
    }
    st.prev_steps = if has_active_repel { repel_steps } else { 0 };
    (has_active_repel, action)
}

#[derive(Default)]
pub struct LiveZoneTracker {
    situation_base: Option<u32>,
    field_pos: FieldPosTracker,
    player_mm_addr: Option<u32>,
    was_in_battle: bool,
    last_in_battle_scene: bool,
    frame_counter: u32,
    scan_cooldown: u32,
    pc_scan_cooldown: u16,
    pc_scanned_once: bool,
    pc_rescan_after_battle: bool,
    zukan_refresh_cooldown: u16,
    last_party_species_sig: [u16; 6],
    cached_zukan_sets: Option<(Vec<u16>, Vec<u16>)>,
    cached_daycare: Option<([DaycareSlotSummary; 2], bool)>,
    cached_owned_field_items: u16,
    cached_field_items_valid: bool,
    last_pose_json_tile: (i32, i32, i32),
    last_logged_zone: i32,
    last_logged_delta: i32,
    last_pose: Option<SituationPose>,
    last_valid_party: Vec<PartyMonSummary>,
    last_repel_item: u16,
    repel_state: RepelPromptState,
    last_pending_learn_move: u16,
    last_pending_learn_slot: Option<u8>,
    last_pending_learn_species: u16,
    last_active_player_bpp: Option<u32>,
    last_enemy_caught: Option<bool>,
}

const ZUKAN_LIVE_OWNED_OFF: usize = 0x0C;
const ZUKAN_LIVE_SEEN_OFF: usize = 0x6C;
const ZUKAN_LIVE_DISPLAYED_OFF: usize = 0x1EC;
const ZUKAN_LIVE_FOREIGN_OFF: usize = 0x36C;
const ZUKAN_LIVE_FULL_LEN: usize = 0x3CC;
const ZUKAN_LIVE_MIN_LEN: usize = 0x1EC;

fn parse_zukan_sets_slice(buf: &[u8]) -> (Vec<u16>, Vec<u16>) {
    if buf.len() < ZUKAN_LIVE_MIN_LEN {
        return (Vec::new(), Vec::new());
    }
    let has_foreign = buf.len() >= ZUKAN_LIVE_FULL_LEN;
    let mut caught_ids = Vec::new();
    let mut seen_ids = Vec::new();
    for sp in 1..=721usize {
        let idx = sp - 1;
        let byte_i = idx >> 3;
        let mask = 1u8 << (idx & 7);
        let owned = (buf[ZUKAN_LIVE_OWNED_OFF + byte_i] & mask) != 0;
        let foreign = has_foreign && (buf[ZUKAN_LIVE_FOREIGN_OFF + byte_i] & mask) != 0;
        let caught = owned || foreign;
        if caught {
            caught_ids.push(sp as u16);
        }
        let mut seen = caught;
        if !seen {
            for region in 0..4usize {
                if (buf[ZUKAN_LIVE_SEEN_OFF + region * 0x60 + byte_i] & mask) != 0 {
                    seen = true;
                    break;
                }
            }
        }
        if seen {
            seen_ids.push(sp as u16);
        }
    }
    (caught_ids, seen_ids)
}

fn scan_live_pc_caught_mask(mem: &mut zakuro_core::memory::Memory, delta: i32) -> [bool; 722] {
    let mut mask = [false; 722];
    let pc_base = addr_with_delta(crate::pokexy_pc::PC_BOXES_BASE_V15, delta);
    let mut box_buf = vec![0u8; crate::pokexy_pc::BOX_STRIDE];
    for box_idx in 0..crate::pokexy_pc::BOX_COUNT {
        let box_addr = pc_base.wrapping_add((box_idx * crate::pokexy_pc::BOX_STRIDE) as u32);
        if !mem.is_readable(box_addr, crate::pokexy_pc::BOX_STRIDE as u32) {
            break;
        }
        mem.read_bytes(box_addr, &mut box_buf);
        for slot in 0..crate::pokexy_pc::BOX_SLOTS {
            let start = slot * SIZE_6STORED;
            let s = &box_buf[start..start + SIZE_6STORED];
            if s[..8].iter().all(|&b| b == 0) {
                continue;
            }
            if let Some((sp, _, _, _)) = pokexy_save::inspect_pk6_for_zukan(s) {
                mask[sp as usize] = true;
            }
        }
    }
    mask
}

fn read_zukan_sets_live(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    party: &[PartyMonSummary],
) -> (Vec<u16>, Vec<u16>) {
    let mut caught = [false; 722];
    let mut seen = [false; 722];

    if let Some(ptr) = read_u32(mem, addr_with_delta(ZUKAN_PTR_ADDR, delta))
        .filter(|&p| (0x0800_0000..0x08DF_0000).contains(&p))
        .or_else(|| {
            read_u32(mem, ZUKAN_PTR_ADDR).filter(|&p| (0x0800_0000..0x08DF_0000).contains(&p))
        })
    {
        let read_len = if mem.is_readable(ptr, ZUKAN_LIVE_FULL_LEN as u32) {
            ZUKAN_LIVE_FULL_LEN
        } else if mem.is_readable(ptr, ZUKAN_LIVE_MIN_LEN as u32) {
            ZUKAN_LIVE_MIN_LEN
        } else {
            0
        };
        if read_len > 0 {
            let mut buf = vec![0u8; read_len];
            mem.read_bytes(ptr, &mut buf);
            let (c_list, s_list) = parse_zukan_sets_slice(&buf);
            for sp in c_list {
                caught[sp as usize] = true;
                seen[sp as usize] = true;
            }
            for sp in s_list {
                seen[sp as usize] = true;
            }
        }
    }

    for mon in party {
        if !mon.is_egg && (1..=721).contains(&mon.species) {
            caught[mon.species as usize] = true;
            seen[mon.species as usize] = true;
        }
    }
    if let Ok(pc_guard) = LIVE_PC_CAUGHT.read() {
        for sp in 1..=721usize {
            if pc_guard[sp] {
                caught[sp] = true;
                seen[sp] = true;
            }
        }
    }

    let caught_ids = (1..=721u16).filter(|&sp| caught[sp as usize]).collect();
    let seen_ids = (1..=721u16).filter(|&sp| seen[sp as usize]).collect();
    (caught_ids, seen_ids)
}

fn read_zukan_caught_live(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    species: u16,
) -> Option<bool> {
    if species == 0 || species > 721 {
        return None;
    }
    let ptr = read_u32(mem, addr_with_delta(ZUKAN_PTR_ADDR, delta))
        .filter(|&p| (0x0800_0000..0x08DF_0000).contains(&p))
        .or_else(|| {
            read_u32(mem, ZUKAN_PTR_ADDR)
                .filter(|&p| (0x0800_0000..0x08DF_0000).contains(&p))
        })?;
    let idx = (species - 1) as u32;
    let byte_i = idx >> 3;
    let mask = 1u8 << (idx & 7);
    let owned_b = read_u8(mem, ptr.wrapping_add(ZUKAN_LIVE_OWNED_OFF as u32 + byte_i))?;
    if (owned_b & mask) != 0 {
        return Some(true);
    }
    if let Some(foreign_b) = read_u8(mem, ptr.wrapping_add(ZUKAN_LIVE_FOREIGN_OFF as u32 + byte_i))
    {
        if (foreign_b & mask) != 0 {
            return Some(true);
        }
    }
    if let Ok(pc_guard) = LIVE_PC_CAUGHT.read() {
        if pc_guard[species as usize] {
            return Some(true);
        }
    }
    Some(false)
}

fn apply_repel_from_ram(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    item_id: u16,
) -> Option<u16> {
    let steps = repel_steps_for_item(item_id)?;
    let pouch_addr = addr_with_delta(ITEMS_POUCH_ADDR, delta);
    let repel_addr = addr_with_delta(ENCOUNT_REPEL_ITEM_ADDR, delta);
    if !mem.is_readable(pouch_addr, ITEMS_POUCH_LEN as u32)
        || !mem.is_writable(pouch_addr, ITEMS_POUCH_LEN as u32)
        || !mem.is_writable(repel_addr, 3)
    {
        return None;
    }
    let mut raw = vec![0u8; ITEMS_POUCH_LEN];
    mem.read_bytes(pouch_addr, &mut raw);
    parse_items_pouch(&raw)?;
    let rem = consume_item_from_pouch(&mut raw, item_id)?;
    mem.write_bytes(pouch_addr, &raw);
    let mut header = [0u8; 3];
    header[0..2].copy_from_slice(&item_id.to_le_bytes());
    header[2] = steps;
    mem.write_bytes(repel_addr, &header);
    Some(rem)
}

fn read_items_pouch_summary(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
) -> ([u16; 3], Vec<LiveBagItem>, bool) {
    let pouch_addr = addr_with_delta(ITEMS_POUCH_ADDR, delta);
    if !mem.is_readable(pouch_addr, ITEMS_POUCH_LEN as u32) {
        return ([0, 0, 0], Vec::new(), false);
    }
    let mut raw = vec![0u8; ITEMS_POUCH_LEN];
    mem.read_bytes(pouch_addr, &mut raw);
    let Some(items) = parse_items_pouch(&raw) else {
        return ([0, 0, 0], Vec::new(), false);
    };
    let mut repel_counts = [0u16; 3];
    let mut balls = Vec::new();
    for (id, qty) in items {
        match id {
            ITEM_REPEL => repel_counts[0] = repel_counts[0].saturating_add(qty),
            ITEM_SUPER_REPEL => repel_counts[1] = repel_counts[1].saturating_add(qty),
            ITEM_MAX_REPEL => repel_counts[2] = repel_counts[2].saturating_add(qty),
            _ => {}
        }
        if is_pokeball_item(id) {
            balls.push(LiveBagItem { id, qty });
        }
    }
    balls.sort_by_key(|b| (pokeball_priority(b.id), b.id));
    (repel_counts, balls, true)
}

fn read_owned_field_items_mask(mem: &mut zakuro_core::memory::Memory, delta: i32) -> u16 {
    let tmhm_addr = addr_with_delta(TMHM_POUCH_ADDR, delta);
    if !mem.is_readable(tmhm_addr, TMHM_POUCH_LEN as u32) {
        return 0;
    }
    let mut raw = vec![0u8; TMHM_POUCH_LEN];
    mem.read_bytes(tmhm_addr, &mut raw);
    let mut mask = 0u16;
    for chunk in raw.chunks_exact(4) {
        let id = u16::from_le_bytes([chunk[0], chunk[1]]);
        let qty = u16::from_le_bytes([chunk[2], chunk[3]]);
        if qty == 0 || id > 750 {
            continue;
        }
        mask |= match id {
            420 => FIELD_BIT_CUT,
            421 => FIELD_BIT_FLY,
            422 => FIELD_BIT_SURF,
            423 => FIELD_BIT_STRENGTH,
            424 => FIELD_BIT_WATERFALL,
            619 => FIELD_BIT_ROCK_SMASH,
            356 => FIELD_BIT_DIG,
            398 => FIELD_BIT_FLASH,
            _ => 0,
        };
    }
    mask
}

impl LiveZoneTracker {
    pub fn reset(&mut self) {
        *self = Self::default();
        LIVE_IN_BATTLE.store(false, Ordering::Release);
        PENDING_PC_ZUKAN_REFRESH.store(true, Ordering::Release);
        if let Ok(mut guard) = LIVE_PC_CAUGHT.write() {
            guard.fill(false);
        }
        clear_live_zone();
    }

    fn sync_overworld_pose<R: RamRead>(
        &mut self,
        mem: &mut R,
        delta: i32,
        in_battle_now: bool,
        pose: &mut SituationPose,
        expected_aspect: f32,
    ) -> &'static str {
        let mut pos_src = "Sit6";
        if !in_battle_now {
            if let Some((xyz, rot, src)) =
                self.field_pos
                    .poll_live_pos(mem, delta, *pose, self.frame_counter, expected_aspect)
            {
                pose.world_x = xyz[0];
                pose.world_y = xyz[1];
                pose.world_z = xyz[2];
                pose.tile_x = (xyz[0] - 9.0) / 18.0;
                pose.tile_y = (xyz[2] - 9.0) / 18.0;
                pose.rot = rot;
                pos_src = src;
            }
            let hook_fm = crate::pokexy_field_hook::live_field_map_addr();
            if let Some((mm_pos_opt, mm_rot_opt)) =
                read_player_move_model_state(mem, delta, hook_fm, &mut self.player_mm_addr)
            {
                if let Some(mm_rot) = mm_rot_opt {
                    pose.rot = mm_rot;
                    self.field_pos.last_rot = mm_rot;
                    LIVE_PLAYER_MM_ROT_ACTIVE.store(true, Ordering::Release);
                } else {
                    LIVE_PLAYER_MM_ROT_ACTIVE.store(false, Ordering::Release);
                }
                if let Some(mm_pos) = mm_pos_opt {
                    pose.world_x = mm_pos[0];
                    pose.world_y = mm_pos[1];
                    pose.world_z = mm_pos[2];
                    pose.tile_x = (mm_pos[0] - 9.0) / 18.0;
                    pose.tile_y = (mm_pos[2] - 9.0) / 18.0;
                    pos_src = "Field";
                    self.field_pos.last_src = "Field";
                }
            } else {
                LIVE_PLAYER_MM_ROT_ACTIVE.store(false, Ordering::Release);
            }
            if self.frame_counter.is_multiple_of(2) {
                let npcs = read_live_field_npcs(mem, delta, hook_fm, Some(pose.zone_id));
                let mut guard = LIVE_NPCS.write().unwrap_or_else(|e| e.into_inner());
                if guard.0 != pose.zone_id as i32 || (guard.1.is_empty() && !npcs.is_empty()) {
                    log::info!(
                        "LiveNPCs: zone={} hook_fm=0x{:08X} active={}",
                        pose.zone_id,
                        hook_fm,
                        npcs.len()
                    );
                }
                *guard = (pose.zone_id as i32, npcs);
            }
            if self.frame_counter.is_multiple_of(4) {
                if let Some(flags) = read_live_event_flags(mem, delta, hook_fm) {
                    *LIVE_EVENT_FLAGS.write().unwrap_or_else(|e| e.into_inner()) = Some(flags);
                }
            }
        } else {
            *LIVE_NPCS.write().unwrap_or_else(|e| e.into_inner()) = (-1, Vec::new());
        }
        pos_src
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        mem: &mut zakuro_core::memory::Memory,
        in_battle_scene: bool,
        allow_battle_flag: bool,
        active_player_bpp: Option<u32>,
        active_enemy_bpp: Option<u32>,
        read_battle_party_overlay: impl FnOnce(
            &mut zakuro_core::memory::Memory,
        ) -> Option<([Option<(u16, u16, u16)>; 6], Option<u8>, u8)>,
        read_battle_field_raw: impl FnOnce(
            &mut zakuro_core::memory::Memory,
        ) -> Option<(u8, u8, u8, Vec<(u8, bool, bool, u32)>)>,
        is_rental_party: impl FnOnce(&mut zakuro_core::memory::Memory, &[PartyMonSummary]) -> bool,
        cfg: &PokeZConfig,
        expected_aspect: f32,
    ) -> Option<String> {
        let mut toast: Option<String> = None;
        let pending_item = PENDING_REPEL_ITEM.swap(0, Ordering::AcqRel);
        let dismissed_now = DISMISS_REPEL_FLAG.swap(false, Ordering::AcqRel);
        let mut force_refresh = false;

        let delta = detect_ram_delta(mem);
        LIVE_RAM_DELTA.store(delta, Ordering::Release);
        if delta != self.last_logged_delta {
            self.last_logged_delta = delta;
            log::info!("LiveRAM: calibrated XY save delta={delta}");
        }

        if pending_item != 0 {
            if let Some(rem) = apply_repel_from_ram(mem, delta, pending_item) {
                self.last_repel_item = pending_item;
                self.repel_state.cycle_armed = true;
                self.repel_state.prompt_visible = false;
                self.repel_state.dismissed_cycle = false;
                toast = Some(format!(
                    "Used {} (×{rem} left)",
                    repel_item_name(pending_item)
                ));
                force_refresh = true;
            }
        }
        if dismissed_now {
            self.repel_state.cycle_armed = false;
            self.repel_state.prompt_visible = false;
            self.repel_state.dismissed_cycle = true;
            force_refresh = true;
        }
        if PENDING_GRANT_SKATEBOARD.swap(false, Ordering::AcqRel) {
            toast = Some(match grant_skateboard_in_ram(mem, delta) {
                Ok(true) => "Added & registered Skateboard to Y! Press Y outdoors or check Bag -> Key Items.".to_owned(),
                Ok(false) => "Skateboard ready & registered to Y button! Press Y outdoors.".to_owned(),
                Err(e) => format!("Skateboard cheat skipped: {e}"),
            });
            force_refresh = true;
        }
        let mega_mode = PENDING_GRANT_MEGA_STONES.swap(0, Ordering::AcqRel);
        if mega_mode != 0 {
            let include_all = mega_mode == 2;
            toast = Some(match grant_mega_stones_in_ram(mem, delta, include_all) {
                Ok(n) if n > 0 => format!("Added {n} Mega Stone(s) to Bag -> Items!"),
                Ok(_) => "All requested Mega Stones are already in your Bag!".to_owned(),
                Err(e) => format!("Mega Stone claim skipped: {e}"),
            });
            force_refresh = true;
        }

        let in_battle_now = in_battle_scene
            || (allow_battle_flag && read_u32(mem, BATTLE_FLAG_ADDR) == Some(0x0004_0001));
        if in_battle_now {
            self.was_in_battle = true;
            self.player_mm_addr = None;
            LIVE_PLAYER_MM_ROT_ACTIVE.store(false, Ordering::Release);
        } else if self.was_in_battle {
            self.was_in_battle = false;
            self.pc_rescan_after_battle = true;
            self.last_enemy_caught = None;
            force_refresh = true;
            self.field_pos.reset_zone(-1);
            self.player_mm_addr = None;
        }

        if let Some((addr, mut pose)) = read_live_situation_direct(mem, delta) {
            if self.situation_base != Some(addr) {
                log::info!("Radar: locked live Situation6 at 0x{addr:08X} (zone {})", pose.zone_id);
                self.situation_base = Some(addr);
            }
            let pos_src = self.sync_overworld_pose(
                mem,
                delta,
                in_battle_now,
                &mut pose,
                expected_aspect,
            );
            LIVE_POS_SRC.store(encode_pos_src(pos_src), Ordering::Release);
            self.last_pose = Some(pose);
            *LIVE_POSE.write().unwrap_or_else(|e| e.into_inner()) = Some(pose);
            if pose.zone_id as i32 != live_zone_id() {
                self.publish_zone(pose.zone_id as i32, 1);
            }
        } else if let Some(base) = self.situation_base {
            if let Some(mut pose) = check_situation_addr(mem, base) {
                let pos_src = self.sync_overworld_pose(
                    mem,
                    delta,
                    in_battle_now,
                    &mut pose,
                    expected_aspect,
                );
                LIVE_POS_SRC.store(encode_pos_src(pos_src), Ordering::Release);
                self.last_pose = Some(pose);
                *LIVE_POSE.write().unwrap_or_else(|e| e.into_inner()) = Some(pose);
                if pose.zone_id as i32 != live_zone_id() {
                    self.publish_zone(pose.zone_id as i32, 1);
                }
            } else {
                self.situation_base = None;
            }
        }

        self.frame_counter = self.frame_counter.wrapping_add(1);
        // Push integer-tile coordinate updates into cached LIVE_HUD in overworld
        // (smooth sub-tile minimap dot already uses zero-allocation `nativeLivePlayerPose`).
        if !in_battle_now && self.frame_counter.is_multiple_of(12) {
            if let Some(pose) = self.last_pose {
                let tile_sig = (
                    pose.zone_id as i32,
                    pose.tile_x.floor() as i32,
                    pose.tile_y.floor() as i32,
                );
                if tile_sig != self.last_pose_json_tile {
                    self.last_pose_json_tile = tile_sig;
                    let src = if self.field_pos.last_src.is_empty() {
                        "Sit6"
                    } else {
                        self.field_pos.last_src
                    };
                    if let Ok(mut guard) = LIVE_HUD.write() {
                        if let Some(snap) = guard.as_mut() {
                            if snap.zone_id != pose.zone_id as i32
                                || (snap.player_tx - pose.tile_x).abs() >= 0.5
                                || (snap.player_ty - pose.tile_y).abs() >= 0.5
                                || snap.player_rot != pose.rot
                                || snap.pos_src != src
                            {
                                snap.zone_id = pose.zone_id as i32;
                                snap.player_tx = pose.tile_x;
                                snap.player_ty = pose.tile_y;
                                snap.player_rot = pose.rot;
                                snap.pos_src = src.to_owned();
                                publish_live_hud_json(snap);
                            }
                        }
                    }
                }
            }
        }

        let cur_learn_move = crate::pokexy_battle_hook::pending_learn_move_id();
        let cur_learn_slot = crate::pokexy_battle_hook::pending_learn_slot();
        let cur_learn_mon = crate::pokexy_battle_hook::pending_learn_mon();
        let cur_learn_species = cur_learn_mon.as_ref().map(|m| m.species).unwrap_or(0);
        if cur_learn_move != self.last_pending_learn_move
            || cur_learn_slot != self.last_pending_learn_slot
            || cur_learn_species != self.last_pending_learn_species
        {
            self.last_pending_learn_move = cur_learn_move;
            self.last_pending_learn_slot = cur_learn_slot;
            self.last_pending_learn_species = cur_learn_species;
            force_refresh = true;
        }

        if in_battle_scene != self.last_in_battle_scene {
            self.last_in_battle_scene = in_battle_scene;
            force_refresh = true;
        }
        if active_player_bpp != self.last_active_player_bpp {
            self.last_active_player_bpp = active_player_bpp;
            force_refresh = true;
        }

        let interval = if in_battle_scene { 15 } else { 20 };
        if !force_refresh && !self.frame_counter.is_multiple_of(interval) {
            return toast;
        }

        let battle_party_overlay = read_battle_party_overlay(mem);
        let battle_field_raw = read_battle_field_raw(mem);

        // 1) Active Kalos zone update
        if self.situation_base.is_none() {
            if let Some((addr, pose)) = read_live_situation_direct(mem, delta) {
                self.situation_base = Some(addr);
                self.last_pose = Some(pose);
                log::info!("Radar: locked live Situation6 at 0x{addr:08X} (zone {})", pose.zone_id);
                self.publish_zone(pose.zone_id as i32, 1);
            }
        }
        if self.situation_base.is_none() {
            let mut found = false;
            for addr in KNOWN_SITUATION_ADDRS {
                if let Some(pose) = check_situation_addr(mem, addr) {
                    self.situation_base = Some(addr);
                    self.last_pose = Some(pose);
                    log::info!("Radar: locked Situation6 zone tracker at 0x{addr:08X}");
                    self.publish_zone(pose.zone_id as i32, 1);
                    found = true;
                    break;
                }
            }
            if !found && read_u16(mem, WARP_MAGIC_ADDR) == Some(WARP_MAGIC) {
                if let Some(zone) = read_u16(mem, WARP_ZONE_ADDR) {
                    if zone <= MAX_XY_ZONE_ID {
                        self.publish_zone(zone as i32, 2);
                        found = true;
                    }
                }
            }
            if !found {
                if self.scan_cooldown == 0 {
                    let mut addr = SITUATION_SCAN_START;
                    while addr < SITUATION_SCAN_END {
                        if let Some(pose) = check_situation_addr(mem, addr) {
                            self.situation_base = Some(addr);
                            self.last_pose = Some(pose);
                            log::info!(
                                "Radar: scanned Situation6 zone tracker -> 0x{addr:08X} (zone {})",
                                pose.zone_id
                            );
                            self.publish_zone(pose.zone_id as i32, 1);
                            break;
                        }
                        addr = addr.wrapping_add(4);
                    }
                    self.scan_cooldown = 12;
                } else {
                    self.scan_cooldown -= 1;
                }
            }
        }

        // 2) Live Battle, Party, Bag, Badges, Repel & Day Care snapshot
        let flag_in_battle =
            allow_battle_flag && read_u32(mem, BATTLE_FLAG_ADDR) == Some(0x0004_0001);
        let in_battle = in_battle_scene || flag_in_battle;
        LIVE_IN_BATTLE.store(in_battle, Ordering::Release);

        if !in_battle && live_zone_id() >= 0 {
            let _ = compact_live_poke_party_holes(mem, delta, false);
        }
        let mut party = read_live_overworld_party(mem, delta);
        if !party.is_empty() {
            self.last_valid_party = party.clone();
        } else if in_battle && !self.last_valid_party.is_empty() {
            party = self.last_valid_party.clone();
        }
        let rental_battle = in_battle && is_rental_party(mem, &party);
        let mut active_party_mask: Option<u8> = None;
        let mut active_party_slot = if in_battle && !rental_battle {
            battle_party_overlay.and_then(|(hp_map, btl_active_slot, btl_mask)| {
                let mut ow_matched = [false; 6];
                let mut btl_to_ow: [Option<usize>; 6] = [None; 6];
                for (btl_idx, slot_opt) in hp_map.iter().enumerate() {
                    if let Some((btl_sp, live_hp, live_hp_max)) = *slot_opt {
                        if let Some(mon) = party.get_mut(btl_idx) {
                            if !mon.is_egg && (mon.species == btl_sp || btl_sp == 0) {
                                mon.hp = live_hp;
                                mon.hp_max = live_hp_max;
                                ow_matched[btl_idx] = true;
                                btl_to_ow[btl_idx] = Some(btl_idx);
                            }
                        }
                    }
                }
                for (btl_idx, slot_opt) in hp_map.iter().enumerate() {
                    if btl_to_ow[btl_idx].is_some() {
                        continue;
                    }
                    if let Some((btl_sp, live_hp, live_hp_max)) = *slot_opt {
                        if btl_sp != 0 {
                            if let Some((ow_idx, mon)) = party
                                .iter_mut()
                                .enumerate()
                                .find(|(idx, m)| !ow_matched[*idx] && !m.is_egg && m.species == btl_sp)
                            {
                                mon.hp = live_hp;
                                mon.hp_max = live_hp_max;
                                ow_matched[ow_idx] = true;
                                btl_to_ow[btl_idx] = Some(ow_idx);
                            }
                        }
                    }
                }
                let mut ow_mask = 0u8;
                for (btl_idx, ow_opt) in btl_to_ow.iter().enumerate() {
                    if (btl_mask & (1u8 << btl_idx)) != 0 {
                        if let Some(ow_idx) = *ow_opt {
                            ow_mask |= 1u8 << ow_idx;
                        }
                    }
                }
                active_party_mask = Some(ow_mask);
                btl_active_slot
                    .and_then(|s| btl_to_ow.get(s as usize).and_then(|o| *o))
                    .map(|o| o as u8)
            })
        } else {
            None
        };
        let battle_party: &[PartyMonSummary] = if party.is_empty() && in_battle {
            &self.last_valid_party
        } else {
            &party
        };
        let check_party: &[PartyMonSummary] = if rental_battle { &[] } else { battle_party };
        let mut pc_scanned_now = false;
        if !in_battle {
            let pending_pc = PENDING_PC_ZUKAN_REFRESH.swap(false, Ordering::AcqRel);
            let need_initial_pc = !self.pc_scanned_once && !party.is_empty();
            if pending_pc
                || self.pc_rescan_after_battle
                || need_initial_pc
                || self.pc_scan_cooldown == 0
            {
                let pc_mask = scan_live_pc_caught_mask(mem, delta);
                if let Ok(mut guard) = LIVE_PC_CAUGHT.write() {
                    *guard = pc_mask;
                }
                self.pc_scanned_once = true;
                self.pc_rescan_after_battle = false;
                self.pc_scan_cooldown = 180;
                pc_scanned_now = true;
            } else {
                self.pc_scan_cooldown = self.pc_scan_cooldown.saturating_sub(1);
            }
        }
        {
            let sp = mem.phys.shared_page_mut();
            if sp.len() >= 0x28 {
                let dt_ms = u64::from_le_bytes(sp[0x20..0x28].try_into().unwrap());
                if dt_ms > 0 {
                    let day_secs = ((dt_ms / 1_000) % 86_400) as i32;
                    LIVE_3DS_DAY_SECS.store(day_secs, Ordering::Release);
                }
            }
        }
        let read_btlpoke_summary =
            |m: &mut zakuro_core::memory::Memory, bpp: u32| -> Option<LiveEnemyBattler> {
                if !(0x0010_0000..0x4000_0000).contains(&bpp)
                    || !m.is_readable(bpp, BTL_POKE_SIZE as u32)
                {
                    return None;
                }
                let mut buf = [0u8; BTL_POKE_SIZE];
                m.read_bytes(bpp, &mut buf);
                let pk_ptr = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
                let pk6 = if (0x0010_0000..0x4000_0000).contains(&pk_ptr)
                    && m.is_readable(pk_ptr, SIZE_6STORED as u32)
                {
                    let mut pk_buf = [0u8; SIZE_6STORED];
                    m.read_bytes(pk_ptr, &mut pk_buf);
                    pokexy_save::parse_pk6_summary(1, &pk_buf, false)
                } else {
                    None
                };
                parse_enemy_btlpoke_slice(&buf, pk6.as_ref())
            };

        let mut player_battler = None;
        let mut enemy_battler = None;
        if in_battle {
            let direct_hook_btl = active_player_bpp.and_then(|bpp| {
                if (0x0010_0000..0x4000_0000).contains(&bpp)
                    && mem.is_readable(bpp, BTL_POKE_SIZE as u32)
                {
                    let mut buf = [0u8; BTL_POKE_SIZE];
                    mem.read_bytes(bpp, &mut buf);
                    let orig_slot = buf[0x19];
                    parse_btlpoke_slice(&buf)
                        .filter(|pb| is_valid_direct_player_battler(pb, orig_slot, check_party))
                        .map(|pb| {
                            if !rental_battle
                                && active_party_slot.is_none()
                                && active_party_mask.is_none()
                                && pb.hp > 0
                            {
                                let matched_idx = party
                                    .get(orig_slot as usize)
                                    .filter(|m| matches_party_mon(&pb, m))
                                    .map(|_| orig_slot as usize)
                                    .or_else(|| party.iter().position(|m| matches_party_mon(&pb, m)));
                                if let Some(idx) = matched_idx.filter(|&i| i < 6) {
                                    active_party_slot = Some(idx as u8);
                                }
                            }
                            (pb, orig_slot)
                        })
                } else {
                    None
                }
            });
            let mut candidates: Vec<(LivePlayerBattler, u8, bool)> = Vec::new();
            if direct_hook_btl.is_none() {
                let mut seen_ptrs: Vec<u32> = Vec::with_capacity(16);
                for ptr_addr in [
                    BATTLE_PLAYER_PTR_ADDR,
                    addr_with_delta(BATTLE_PLAYER_PTR_ADDR, delta),
                ] {
                    if let Some(ptr) = read_u32(mem, ptr_addr) {
                        if (0x0010_0000..0x4000_0000).contains(&ptr)
                            && !seen_ptrs.contains(&ptr)
                            && mem.is_readable(ptr, BTL_POKE_SIZE as u32)
                        {
                            seen_ptrs.push(ptr);
                            let mut buf = [0u8; BTL_POKE_SIZE];
                            mem.read_bytes(ptr, &mut buf);
                            if buf[0x19] <= 5 {
                                if let Some(pb) = parse_btlpoke_slice(&buf) {
                                    candidates.push((pb, buf[0x19], true));
                                }
                            }
                        }
                    }
                }
                let mut scan_addr = 0x081F_B180u32;
                while scan_addr <= 0x081F_B480 {
                    if let Some(ptr) = read_u32(mem, scan_addr) {
                        if (0x0010_0000..0x4000_0000).contains(&ptr)
                            && !seen_ptrs.contains(&ptr)
                            && mem.is_readable(ptr, BTL_POKE_SIZE as u32)
                        {
                            seen_ptrs.push(ptr);
                            let mut buf = [0u8; BTL_POKE_SIZE];
                            mem.read_bytes(ptr, &mut buf);
                            if buf[0x19] <= 5 {
                                if let Some(pb) = parse_btlpoke_slice(&buf) {
                                    candidates.push((pb, buf[0x19], false));
                                }
                            }
                        }
                    }
                    scan_addr = scan_addr.wrapping_add(4);
                }
            }
            player_battler =
                select_best_player_battler(direct_hook_btl, &candidates, check_party);

            enemy_battler = active_enemy_bpp.and_then(|bpp| read_btlpoke_summary(mem, bpp));
            if enemy_battler.is_none() {
                for enemy_addr in [
                    BATTLE_ENEMY_BASE_ADDR,
                    addr_with_delta(BATTLE_ENEMY_BASE_ADDR, delta),
                    0x081F_F734,
                    0x081F_F754,
                ] {
                    let enemies = read_party_array(mem, enemy_addr);
                    if !enemies.is_empty() {
                        enemy_battler = enemies
                            .iter()
                            .find(|m| m.hp > 0)
                            .cloned()
                            .or_else(|| enemies.into_iter().next())
                            .map(LiveEnemyBattler::from);
                        break;
                    }
                }
            }
        }
        let (battle_rule, active_battle_pos, active_battle_slot_idx, battle_field) = if in_battle {
            if let Some((b_rule, act_pos, act_slot_idx, raw_slots)) = battle_field_raw {
                let mut field = Vec::with_capacity(raw_slots.len());
                for (pos, is_enemy, is_self, bpp) in raw_slots {
                    if let Some(summary) = read_btlpoke_summary(mem, bpp) {
                        field.push(LiveBattleFieldSlot {
                            pos,
                            is_enemy,
                            is_self,
                            species: summary.species,
                            form: summary.form,
                            level: summary.level,
                            hp: summary.hp,
                            hp_max: summary.hp_max,
                            ability: summary.ability,
                            is_shiny: summary.is_shiny,
                            type1: summary.type1,
                            type2: summary.type2,
                            type3: summary.type3,
                        });
                    }
                }
                (b_rule, act_pos, act_slot_idx, field)
            } else {
                (0, 0, 0, Vec::new())
            }
        } else {
            (0, 0, 0, Vec::new())
        };
        let enemy_caught = enemy_battler
            .as_ref()
            .and_then(|e| read_zukan_caught_live(mem, delta, e.species));
        let enemy_just_caught =
            in_battle && enemy_caught == Some(true) && self.last_enemy_caught != Some(true);
        self.last_enemy_caught = if in_battle { enemy_caught } else { None };

        let mut party_sig = [0u16; 6];
        for (idx, mon) in party.iter().take(6).enumerate() {
            party_sig[idx] = mon.species;
        }
        let need_zukan_refresh = self.cached_zukan_sets.is_none()
            || pc_scanned_now
            || enemy_just_caught
            || party_sig != self.last_party_species_sig
            || (!in_battle && self.zukan_refresh_cooldown == 0);
        let (caught_ids, seen_ids) = if need_zukan_refresh {
            let sets = read_zukan_sets_live(mem, delta, &party);
            self.last_party_species_sig = party_sig;
            self.zukan_refresh_cooldown = 10;
            self.cached_zukan_sets = Some(sets.clone());
            sets
        } else {
            if !in_battle {
                self.zukan_refresh_cooldown = self.zukan_refresh_cooldown.saturating_sub(1);
            }
            self.cached_zukan_sets.clone().unwrap_or_default()
        };

        let follower_mon = party
            .iter()
            .find(|m| !m.is_egg && m.hp > 0 && (1..=721).contains(&m.species))
            .map(|m| (m.species, m.form, m.gender == 1, m.is_shiny));
        *LIVE_FOLLOWER_MON.write().unwrap_or_else(|e| e.into_inner()) = follower_mon;
        let ([dc0, dc1], egg_available) = match self.cached_daycare.as_ref() {
            Some(cached) if in_battle => cached.clone(),
            _ => {
                let dc0 = read_daycare_slot(
                    mem,
                    1,
                    addr_with_delta(DAYCARE_1_FLAG_ADDR, delta),
                    addr_with_delta(DAYCARE_1_PK6_ADDR, delta),
                );
                let dc1 = read_daycare_slot(
                    mem,
                    2,
                    addr_with_delta(DAYCARE_2_FLAG_ADDR, delta),
                    addr_with_delta(DAYCARE_2_PK6_ADDR, delta),
                );
                let egg = read_u8(mem, addr_with_delta(DAYCARE_EGG_READY_ADDR, delta)) == Some(1);
                let res = ([dc0, dc1], egg);
                self.cached_daycare = Some(res.clone());
                res
            }
        };

        let badge_mask = read_u8(mem, addr_with_delta(MISC_BADGES_ADDR, delta)).unwrap_or(0);
        let badges = badge_mask.count_ones() as u8;
        let money = read_u32(mem, addr_with_delta(MISC_MONEY_ADDR, delta))
            .filter(|&m| m <= 9_999_999)
            .unwrap_or(0);
        let (trainer_name, trainer_tid) = read_live_trainer_identity(mem, delta);
        let config_raw_opt = locate_live_config_save_addr(mem, delta).and_then(|a| read_u32(mem, a));
        let (play_hours, play_minutes) = match read_live_play_time(mem, delta) {
            Some((h, m)) => (Some(h), Some(m)),
            None => (None, None),
        };
        let owned_field_items = if !in_battle || !self.cached_field_items_valid {
            let mask = read_owned_field_items_mask(mem, delta);
            self.cached_owned_field_items = mask;
            self.cached_field_items_valid = true;
            mask
        } else {
            self.cached_owned_field_items
        };
        let active_field_borrow = pokexy_field::active_borrow_summary();
        let level_cap = kalos_level_cap_for_badges(badges);

        let (mut repel_counts, pokeballs, bag_valid) = read_items_pouch_summary(mem, delta);
        let mut repel_item = read_u16(mem, addr_with_delta(ENCOUNT_REPEL_ITEM_ADDR, delta))
            .filter(|&id| repel_steps_for_item(id).is_some())
            .unwrap_or(0);
        let mut repel_steps = read_u8(mem, addr_with_delta(ENCOUNT_REPEL_STEPS_ADDR, delta)).unwrap_or(0);
        if repel_item != 0 {
            self.last_repel_item = repel_item;
        }

        let zone_id = live_zone_id();
        let repel_total: u32 =
            repel_counts[0] as u32 + repel_counts[1] as u32 + repel_counts[2] as u32;
        let (mut has_active_repel, repel_action) = step_repel_prompt_state(
            &mut self.repel_state,
            cfg.repel_mode,
            cfg.no_random_encounters,
            in_battle,
            zone_id,
            bag_valid,
            repel_total,
            repel_item,
            repel_steps,
        );
        if repel_action == RepelUpdate::AutoRenewPreferred {
            let preferred = [
                self.last_repel_item,
                ITEM_MAX_REPEL,
                ITEM_SUPER_REPEL,
                ITEM_REPEL,
            ]
            .into_iter()
            .find(|&id| match id {
                ITEM_REPEL => repel_counts[0] > 0,
                ITEM_SUPER_REPEL => repel_counts[1] > 0,
                ITEM_MAX_REPEL => repel_counts[2] > 0,
                _ => false,
            });
            if let Some(chosen) = preferred {
                if let Some(rem) = apply_repel_from_ram(mem, delta, chosen) {
                    repel_item = chosen;
                    repel_steps = repel_steps_for_item(chosen).unwrap_or(100);
                    self.repel_state.prev_steps = repel_steps;
                    self.repel_state.cycle_armed = true;
                    has_active_repel = true;
                    match chosen {
                        ITEM_REPEL => repel_counts[0] = rem,
                        ITEM_SUPER_REPEL => repel_counts[1] = rem,
                        ITEM_MAX_REPEL => repel_counts[2] = rem,
                        _ => {}
                    }
                    self.last_repel_item = chosen;
                    toast = Some(format!(
                        "Auto-renewed {} (×{rem} left)",
                        repel_item_name(chosen)
                    ));
                }
            }
        }
        let published_repel_steps = if has_active_repel { repel_steps } else { 0 };
        let published_repel_item = if has_active_repel {
            repel_item
        } else {
            self.last_repel_item
        };
        let pose = self.last_pose.unwrap_or(SituationPose {
            zone_id: 0,
            tile_x: 0.0,
            tile_y: 0.0,
            world_x: 0.0,
            world_y: 0.0,
            world_z: 0.0,
            rot: 0,
        });

        let pos_src = if self.field_pos.last_src.is_empty() {
            "Sit6".to_owned()
        } else {
            self.field_pos.last_src.to_owned()
        };
        let snapshot = LiveHudSnapshot {
            zone_id,
            zone_source: live_zone_source(),
            ram_delta: delta,
            player_tx: pose.tile_x,
            player_ty: pose.tile_y,
            player_rot: pose.rot,
            pos_src,
            in_battle,
            battle_rule,
            active_battle_pos,
            active_battle_slot_idx,
            battle_field,
            active_party_slot,
            active_party_mask,
            player_battler,
            enemy_battler,
            party,
            daycare: [dc0, dc1],
            egg_available,
            badges,
            badge_mask,
            money,
            trainer_name,
            trainer_tid,
            owned_field_items,
            active_field_borrow,
            level_cap,
            hard_level_cap: cfg.hard_level_cap,
            repel_steps: published_repel_steps,
            repel_item: published_repel_item,
            repel_prompt: self.repel_state.prompt_visible,
            repel_counts,
            pokeballs,
            enemy_caught,
            config_valid: config_raw_opt.is_some(),
            config_raw: config_raw_opt.unwrap_or(2),
            play_hours,
            play_minutes,
            pending_learn_move_id: cur_learn_move,
            pending_learn_slot: cur_learn_slot,
            pending_learn_mon: cur_learn_mon,
            caught_ids,
            seen_ids,
        };
        publish_live_hud_json(&snapshot);
        *LIVE_HUD.write().unwrap_or_else(|e| e.into_inner()) = Some(snapshot);
        toast
    }

    fn publish_zone(&mut self, zone: i32, src: u8) {
        LIVE_ZONE_ID.store(zone, Ordering::Release);
        LIVE_ZONE_SOURCE.store(src, Ordering::Release);
        if zone != self.last_logged_zone {
            self.last_logged_zone = zone;
            log::info!("Radar: active zone updated -> {zone} (src={src})");
        }
    }
}

fn read_live_trainer_identity(mem: &mut zakuro_core::memory::Memory, delta: i32) -> (String, u16) {
    let base = addr_with_delta(crate::pokexy_fashion::MY_STATUS_RAM_V15, delta);
    if !mem.is_readable(base, 0x62) {
        return (String::new(), 0);
    }
    let mut buf = [0u8; 0x62];
    mem.read_bytes(base, &mut buf);
    let tid = u16::from_le_bytes([buf[0], buf[1]]);
    let name = pokexy_save::read_utf16_string(&buf[0x48..0x62]);
    (name, tid)
}

fn read_pouch_from_ram(
    mem: &mut zakuro_core::memory::Memory,
    base_addr: u32,
    delta: i32,
    slots: usize,
) -> Option<Vec<LiveBagItem>> {
    let addr = addr_with_delta(base_addr, delta);
    let len = slots * 4;
    if !mem.is_readable(addr, len as u32) {
        return None;
    }
    let mut raw = vec![0u8; len];
    mem.read_bytes(addr, &mut raw);
    parse_pouch_slice(&raw, slots)
}

fn refresh_bag_snapshot(mem: &mut zakuro_core::memory::Memory, in_battle: bool) {
    let delta = live_ram_delta();
    let items = read_pouch_from_ram(mem, ITEMS_POUCH_ADDR, delta, ITEMS_POUCH_SLOTS);
    let valid = items.is_some();
    let snap = LiveBagSnapshot {
        valid,
        in_battle,
        select_items: read_live_select_items(mem, delta),
        items: items.unwrap_or_default(),
        medicine: read_pouch_from_ram(mem, MEDICINE_POUCH_ADDR, delta, MEDICINE_POUCH_SLOTS)
            .unwrap_or_default(),
        tmhm: read_pouch_from_ram(mem, TMHM_POUCH_ADDR, delta, TMHM_POUCH_SLOTS)
            .unwrap_or_default(),
        berries: read_pouch_from_ram(mem, BERRIES_POUCH_ADDR, delta, BERRIES_POUCH_SLOTS)
            .unwrap_or_default(),
        key_items: read_pouch_from_ram(mem, KEY_ITEMS_POUCH_ADDR, delta, KEY_ITEMS_POUCH_SLOTS)
            .unwrap_or_default(),
    };
    if let Ok(json) = serde_json::to_string(&snap) {
        *LIVE_BAG_JSON.write().unwrap_or_else(|e| e.into_inner()) = json;
    }
}

pub fn live_bag_has_item(mem: &mut zakuro_core::memory::Memory, item_id: u16) -> bool {
    if item_id == 0 {
        return false;
    }
    let delta = live_ram_delta();
    for pouch in [0u8, 1u8, 3u8] {
        let Some((base, slots)) = pouch_meta(pouch) else {
            continue;
        };
        let addr = addr_with_delta(base, delta);
        let len = slots * 4;
        if !mem.is_readable(addr, len as u32) {
            continue;
        }
        let mut raw = vec![0u8; len];
        mem.read_bytes(addr, &mut raw);
        let Some(items) = parse_pouch_slice(&raw, slots) else {
            continue;
        };
        if items.iter().any(|it| it.id == item_id && it.qty > 0) {
            return true;
        }
    }
    false
}

fn pouch_meta(pouch: u8) -> Option<(u32, usize)> {
    match pouch {
        0 => Some((ITEMS_POUCH_ADDR, ITEMS_POUCH_SLOTS)),
        1 => Some((MEDICINE_POUCH_ADDR, MEDICINE_POUCH_SLOTS)),
        2 => Some((TMHM_POUCH_ADDR, TMHM_POUCH_SLOTS)),
        3 => Some((BERRIES_POUCH_ADDR, BERRIES_POUCH_SLOTS)),
        4 => Some((KEY_ITEMS_POUCH_ADDR, KEY_ITEMS_POUCH_SLOTS)),
        _ => None,
    }
}

fn consume_live_pouch_item(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    pouch: u8,
    item_id: u16,
) -> Option<u16> {
    let (base, slots) = pouch_meta(pouch)?;
    let addr = addr_with_delta(base, delta);
    let len = slots * 4;
    if !mem.is_readable(addr, len as u32) || !mem.is_writable(addr, len as u32) {
        return None;
    }
    let mut raw = vec![0u8; len];
    mem.read_bytes(addr, &mut raw);
    parse_pouch_slice(&raw, slots)?;
    let rem = consume_item_from_pouch_slots(&mut raw, slots, item_id)?;
    mem.write_bytes(addr, &raw);
    Some(rem)
}

fn add_live_pouch_item(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    item_id: u16,
) -> bool {
    if item_id == 0 {
        return true;
    }
    let preferred_pouch = if (17..=52).contains(&item_id) || item_id == 504 {
        1
    } else if (149..=212).contains(&item_id) || (686..=688).contains(&item_id) {
        3
    } else {
        0
    };
    for pouch in [preferred_pouch, 0u8] {
        let Some((base, slots)) = pouch_meta(pouch) else {
            continue;
        };
        let addr = addr_with_delta(base, delta);
        let len = slots * 4;
        if !mem.is_readable(addr, len as u32) || !mem.is_writable(addr, len as u32) {
            continue;
        }
        let mut raw = vec![0u8; len];
        mem.read_bytes(addr, &mut raw);
        if parse_pouch_slice(&raw, slots).is_none() {
            continue;
        }
        if add_item_to_pouch_slots(&mut raw, slots, item_id, 1) {
            mem.write_bytes(addr, &raw);
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MedicineEffect {
    Heal {
        hp_delta: u16,
        hp_pct_den: u8,
        full_hp: bool,
        cure_status: bool,
        revive: bool,
        label: &'static str,
    },
    ReviveAll {
        label: &'static str,
    },
    RestorePp {
        pp_delta: u8,
        full_pp: bool,
        all_moves: bool,
        label: &'static str,
    },
}

/// Returns usable healing/status/berry/PP effect matching Pokémon X/Y's real `TEXT_ITEMS` IDs.
fn medicine_effect(item_id: u16) -> Option<MedicineEffect> {
    use MedicineEffect::{Heal, RestorePp, ReviveAll};
    let heal = |hp_delta, hp_pct_den, full_hp, cure_status, revive, label| {
        Some(Heal {
            hp_delta,
            hp_pct_den,
            full_hp,
            cure_status,
            revive,
            label,
        })
    };
    let pp = |pp_delta, full_pp, all_moves, label| {
        Some(RestorePp {
            pp_delta,
            full_pp,
            all_moves,
            label,
        })
    };
    match item_id {
        17 => heal(20, 0, false, false, false, "Potion"),
        18 => heal(0, 0, false, true, false, "Antidote"),
        19 => heal(0, 0, false, true, false, "Burn Heal"),
        20 => heal(0, 0, false, true, false, "Ice Heal"),
        21 => heal(0, 0, false, true, false, "Awakening"),
        22 => heal(0, 0, false, true, false, "Paralyze Heal"),
        23 => heal(0, 0, true, true, false, "Full Restore"),
        24 => heal(0, 0, true, false, false, "Max Potion"),
        25 => heal(200, 0, false, false, false, "Hyper Potion"),
        26 => heal(50, 0, false, false, false, "Super Potion"),
        27 => heal(0, 0, false, true, false, "Full Heal"),
        28 => heal(0, 0, false, true, true, "Revive"),
        29 => heal(0, 0, true, true, true, "Max Revive"),
        30 => heal(50, 0, false, false, false, "Fresh Water"),
        31 => heal(60, 0, false, false, false, "Soda Pop"),
        32 => heal(80, 0, false, false, false, "Lemonade"),
        33 => heal(100, 0, false, false, false, "Moomoo Milk"),
        34 => heal(50, 0, false, false, false, "Energy Powder"),
        35 => heal(200, 0, false, false, false, "Energy Root"),
        36 => heal(0, 0, false, true, false, "Heal Powder"),
        37 => heal(0, 0, true, true, true, "Revival Herb"),
        38 => pp(10, false, false, "Ether"),
        39 => pp(0, true, false, "Max Ether"),
        40 => pp(10, false, true, "Elixir"),
        41 => pp(0, true, true, "Max Elixir"),
        42 => heal(0, 0, false, true, false, "Lava Cookie"),
        43 => heal(20, 0, false, false, false, "Berry Juice"),
        44 => Some(ReviveAll {
            label: "Sacred Ash",
        }),
        54 => heal(0, 0, false, true, false, "Old Gateau"),
        134 => heal(20, 0, false, false, false, "Sweet Heart"),
        149 => heal(0, 0, false, true, false, "Cheri Berry"),
        150 => heal(0, 0, false, true, false, "Chesto Berry"),
        151 => heal(0, 0, false, true, false, "Pecha Berry"),
        152 => heal(0, 0, false, true, false, "Rawst Berry"),
        153 => heal(0, 0, false, true, false, "Aspear Berry"),
        154 => pp(10, false, false, "Leppa Berry"),
        155 => heal(10, 0, false, false, false, "Oran Berry"),
        156 => heal(0, 0, false, true, false, "Persim Berry"),
        157 => heal(0, 0, false, true, false, "Lum Berry"),
        158 => heal(0, 4, false, false, false, "Sitrus Berry"),
        159 => heal(0, 8, false, false, false, "Figy Berry"),
        160 => heal(0, 8, false, false, false, "Wiki Berry"),
        161 => heal(0, 8, false, false, false, "Mago Berry"),
        162 => heal(0, 8, false, false, false, "Aguav Berry"),
        163 => heal(0, 8, false, false, false, "Iapapa Berry"),
        504 => heal(0, 0, false, true, false, "Rage Candy Bar"),
        591 => heal(0, 0, false, true, false, "Casteliacone"),
        708 => heal(0, 0, false, true, false, "Lumiose Galette"),
        709 => heal(0, 0, false, true, false, "Shalour Sable"),
        _ => None,
    }
}

pub(crate) fn compact_live_poke_party_holes(
    mem: &mut zakuro_core::memory::Memory,
    delta: i32,
    allow_full_heap_scan: bool,
) -> bool {
    let Some(layout) = locate_live_poke_party_in_mem(mem, delta, allow_full_heap_scan) else {
        return false;
    };
    if !mem.is_writable(layout.party_addr.wrapping_add(0x18), 2) {
        return false;
    }

    let mut occupied: Vec<([u8; pokexy_save::SIZE_6STORED], [u8; pokexy_save::LIVE_STATS_LEN], bool)> =
        Vec::with_capacity(6);
    let mut saw_empty = false;
    let mut has_hole = false;
    let mut combined = [0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];

    for (i, sp) in layout.slots.iter().enumerate() {
        if !mem.is_readable(sp.core_addr, pokexy_save::SIZE_6STORED as u32)
            || !mem.is_writable(sp.core_addr, pokexy_save::SIZE_6STORED as u32)
            || !mem.is_readable(sp.calc_addr, pokexy_save::LIVE_STATS_LEN as u32)
            || !mem.is_writable(sp.calc_addr, pokexy_save::LIVE_STATS_LEN as u32)
            || !mem.is_readable(sp.acc_addr.wrapping_add(0x0C), 2)
            || !mem.is_writable(sp.acc_addr.wrapping_add(0x0C), 2)
        {
            return false;
        }
        let mut acc_flags = [0u8; 2];
        mem.read_bytes(sp.acc_addr.wrapping_add(0x0C), &mut acc_flags);
        if acc_flags[1] != 0 {
            return false;
        }
        let mut core = [0u8; pokexy_save::SIZE_6STORED];
        let mut calc = [0u8; pokexy_save::LIVE_STATS_LEN];
        mem.read_bytes(sp.core_addr, &mut core);
        mem.read_bytes(sp.calc_addr, &mut calc);
        combined[..pokexy_save::SIZE_6STORED].copy_from_slice(&core);
        combined[pokexy_save::SIZE_6STORED..pokexy_save::LIVE_STATS_OFFSET].fill(0);
        combined[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN]
            .copy_from_slice(&calc);
        if let Some(mon) = pokexy_save::parse_live_ram_party_slot(i + 1, &combined) {
            if saw_empty {
                has_hole = true;
            }
            occupied.push((core, calc, mon.is_egg));
        } else {
            saw_empty = true;
        }
    }

    if occupied.is_empty() {
        return false;
    }
    let count_mismatch = occupied.len() != layout.member_count as usize;
    if !has_hole && !count_mismatch {
        return false;
    }

    let (empty_core, empty_calc) = pokexy_save::build_empty_live_party_buffers();
    for (i, sp) in layout.slots.iter().enumerate() {
        if let Some((core, calc, _)) = occupied.get(i) {
            mem.write_bytes(sp.core_addr, core);
            mem.write_bytes(sp.calc_addr, calc);
        } else {
            mem.write_bytes(sp.core_addr, &empty_core);
            mem.write_bytes(sp.calc_addr, &empty_calc);
        }
        mem.write_bytes(sp.acc_addr.wrapping_add(0x0C), &[1, 0]);
    }
    let lead = occupied.iter().position(|e| !e.2).unwrap_or(0) as u8;
    mem.write_bytes(
        layout.party_addr.wrapping_add(0x18),
        &[occupied.len() as u8, lead],
    );
    log::info!(
        "PokeZ: compacted live PokeParty holes (members={}, lead={lead}, prev_count={})",
        occupied.len(),
        layout.member_count
    );
    true
}

fn read_party_slot_combined_for_edit(
    mem: &mut zakuro_core::memory::Memory,
    party_base: u32,
    live_layout: Option<&LivePokePartyLayout>,
    party_slot: usize,
) -> Option<(Vec<u8>, pokexy_save::PartyMonSummary, Option<LivePokePartySlotPtrs>, u32)> {
    let static_addr = party_base.wrapping_add((party_slot as u32) * STRIDE_PARTY_RAM);
    let live_ptrs = live_layout
        .filter(|l| party_slot < (l.member_count as usize).min(6))
        .map(|l| l.slots[party_slot]);
    if let Some(lp) = live_ptrs {
        if !mem.is_readable(lp.acc_addr.wrapping_add(0x0C), 2) {
            return None;
        }
        let mut acc_flags = [0u8; 2];
        mem.read_bytes(lp.acc_addr.wrapping_add(0x0C), &mut acc_flags);
        // Refuse editing while the game holds a decrypted fast-mode lock (`is_fast_mode != 0`).
        if acc_flags[1] != 0 {
            return None;
        }
        if mem.is_readable(lp.core_addr, pokexy_save::SIZE_6STORED as u32)
            && mem.is_writable(lp.core_addr, pokexy_save::SIZE_6STORED as u32)
            && mem.is_readable(lp.calc_addr, pokexy_save::LIVE_STATS_LEN as u32)
            && mem.is_writable(lp.calc_addr, pokexy_save::LIVE_STATS_LEN as u32)
        {
            let mut full = vec![0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
            mem.read_bytes(lp.core_addr, &mut full[..pokexy_save::SIZE_6STORED]);
            mem.read_bytes(
                lp.calc_addr,
                &mut full[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN],
            );
            if let Some(mon) = pokexy_save::parse_live_ram_party_slot(party_slot + 1, &full) {
                return Some((full, mon, Some(lp), static_addr));
            }
        }
        return None;
    }
    if mem.is_readable(static_addr, pokexy_save::LIVE_PARTY_SLOT_LEN as u32)
        && mem.is_writable(static_addr, pokexy_save::SIZE_6STORED as u32)
        && mem.is_writable(
            static_addr.wrapping_add(pokexy_save::LIVE_STATS_OFFSET as u32),
            pokexy_save::LIVE_STATS_LEN as u32,
        )
    {
        let mut full = vec![0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
        mem.read_bytes(static_addr, &mut full);
        if let Some(mon) = pokexy_save::parse_live_ram_party_slot(party_slot + 1, &full) {
            return Some((full, mon, None, static_addr));
        }
    }
    None
}

fn write_party_slot_combined_after_edit(
    mem: &mut zakuro_core::memory::Memory,
    slot_buf: &[u8],
    live_ptrs: Option<LivePokePartySlotPtrs>,
    static_addr: u32,
) {
    // NEVER write bytes `SIZE_6STORED..LIVE_STATS_OFFSET` (`0xE8..0x158`) into live RAM:
    // that gap holds Game Freak's heap chunk headers and `PokemonAccessor` structs.
    if let Some(lp) = live_ptrs {
        mem.write_bytes(lp.core_addr, &slot_buf[..pokexy_save::SIZE_6STORED]);
        mem.write_bytes(
            lp.calc_addr,
            &slot_buf[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN],
        );
    } else {
        mem.write_bytes(static_addr, &slot_buf[..pokexy_save::SIZE_6STORED]);
        mem.write_bytes(
            static_addr.wrapping_add(pokexy_save::LIVE_STATS_OFFSET as u32),
            &slot_buf[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN],
        );
    }
}

/// Processes queued native Menu Hub commands (Bag refresh, Party swap, Quick Heal, Use Item, Give/Take Held Item).
/// Runs cleanly from `runtime.rs` even while the Android native dialog has paused emulation.
pub fn process_menu_commands(
    mem: &mut zakuro_core::memory::Memory,
    in_battle: bool,
) -> Option<String> {
    let cmd = PENDING_MENU_CMD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()?;
    let delta = live_ram_delta();
    let party_base = addr_with_delta(PARTY_BASE_ADDR, delta);
    if !in_battle
        && matches!(
            cmd,
            MenuRamCommand::SwapParty { .. }
                | MenuRamCommand::QuickHealParty { .. }
                | MenuRamCommand::UseBagItem { .. }
                | MenuRamCommand::SetPartyHeldItem { .. }
                | MenuRamCommand::TeachTmHm { .. }
        )
    {
        let _ = compact_live_poke_party_holes(mem, delta, true);
    }

    match cmd {
        MenuRamCommand::RefreshBag => {
            refresh_bag_snapshot(mem, in_battle);
            None
        }
        MenuRamCommand::SwapParty { slot_a, slot_b } => {
            if in_battle {
                return Some("Cannot reorder party during battle".to_owned());
            }
            if slot_a == slot_b || slot_a >= 6 || slot_b >= 6 {
                return None;
            }
            if let Some(layout) = locate_live_poke_party_in_mem(mem, delta, true) {
                let sa = layout.slots[slot_a];
                let sb = layout.slots[slot_b];
                if !mem.is_readable(sa.core_addr, pokexy_save::SIZE_6STORED as u32)
                    || !mem.is_writable(sa.core_addr, pokexy_save::SIZE_6STORED as u32)
                    || !mem.is_readable(sa.calc_addr, pokexy_save::LIVE_STATS_LEN as u32)
                    || !mem.is_writable(sa.calc_addr, pokexy_save::LIVE_STATS_LEN as u32)
                    || !mem.is_readable(sb.core_addr, pokexy_save::SIZE_6STORED as u32)
                    || !mem.is_writable(sb.core_addr, pokexy_save::SIZE_6STORED as u32)
                    || !mem.is_readable(sb.calc_addr, pokexy_save::LIVE_STATS_LEN as u32)
                    || !mem.is_writable(sb.calc_addr, pokexy_save::LIVE_STATS_LEN as u32)
                {
                    return Some("Party RAM not ready yet".to_owned());
                }
                let read_combined = |m: &mut zakuro_core::memory::Memory,
                                     ptrs: LivePokePartySlotPtrs|
                 -> ([u8; pokexy_save::SIZE_6STORED], [u8; pokexy_save::LIVE_STATS_LEN], Vec<u8>) {
                    let mut core = [0u8; pokexy_save::SIZE_6STORED];
                    let mut calc = [0u8; pokexy_save::LIVE_STATS_LEN];
                    m.read_bytes(ptrs.core_addr, &mut core);
                    m.read_bytes(ptrs.calc_addr, &mut calc);
                    let mut full = vec![0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
                    full[..pokexy_save::SIZE_6STORED].copy_from_slice(&core);
                    full[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN]
                        .copy_from_slice(&calc);
                    (core, calc, full)
                };
                let (core_a, calc_a, full_a) = read_combined(mem, sa);
                let (core_b, calc_b, full_b) = read_combined(mem, sb);
                let Some(mon_a) = pokexy_save::parse_live_ram_party_slot(slot_a + 1, &full_a)
                else {
                    return Some("First slot is empty".to_owned());
                };
                let Some(mon_b) = pokexy_save::parse_live_ram_party_slot(slot_b + 1, &full_b)
                else {
                    return Some("Target slot is empty".to_owned());
                };
                if (slot_a == 0 && (mon_b.is_egg || mon_b.hp == 0))
                    || (slot_b == 0 && (mon_a.is_egg || mon_a.hp == 0))
                {
                    let others_conscious = (0..6).any(|idx| {
                        if idx == slot_a || idx == slot_b {
                            return false;
                        }
                        let (_, _, tmp) = read_combined(mem, layout.slots[idx]);
                        pokexy_save::parse_live_ram_party_slot(idx + 1, &tmp)
                            .is_some_and(|m| !m.is_egg && m.hp > 0)
                    });
                    if !others_conscious {
                        return Some("Keep at least one conscious Pokémon healthy".to_owned());
                    }
                }
                mem.write_bytes(sa.core_addr, &core_b);
                mem.write_bytes(sa.calc_addr, &calc_b);
                if mem.is_writable(sa.acc_addr.wrapping_add(0x0C), 2) {
                    mem.write_bytes(sa.acc_addr.wrapping_add(0x0C), &[1, 0]);
                }
                mem.write_bytes(sb.core_addr, &core_a);
                mem.write_bytes(sb.calc_addr, &calc_a);
                if mem.is_writable(sb.acc_addr.wrapping_add(0x0C), 2) {
                    mem.write_bytes(sb.acc_addr.wrapping_add(0x0C), &[1, 0]);
                }
                let count = (layout.member_count as usize).min(6);
                let mut lead = 0u8;
                for idx in 0..count {
                    let s = if idx == slot_a {
                        slot_b
                    } else if idx == slot_b {
                        slot_a
                    } else {
                        idx
                    };
                    let (_, _, tmp) = if s == slot_a {
                        read_combined(mem, sb)
                    } else if s == slot_b {
                        read_combined(mem, sa)
                    } else {
                        read_combined(mem, layout.slots[idx])
                    };
                    if pokexy_save::parse_live_ram_party_slot(idx + 1, &tmp)
                        .is_some_and(|m| !m.is_egg)
                    {
                        lead = idx as u8;
                        break;
                    }
                }
                if mem.is_writable(layout.party_addr.wrapping_add(0x19), 1) {
                    mem.write_bytes(layout.party_addr.wrapping_add(0x19), &[lead]);
                }
                refresh_party_only(mem);
                return Some(format!("Swapped {} ↔ {}", mon_a.nickname, mon_b.nickname));
            }

            let addr_a = party_base.wrapping_add((slot_a as u32) * STRIDE_PARTY_RAM);
            let addr_b = party_base.wrapping_add((slot_b as u32) * STRIDE_PARTY_RAM);
            if !mem.is_readable(addr_a, pokexy_save::LIVE_PARTY_SLOT_LEN as u32)
                || !mem.is_writable(addr_a, pokexy_save::LIVE_PARTY_SLOT_LEN as u32)
                || !mem.is_readable(addr_b, pokexy_save::LIVE_PARTY_SLOT_LEN as u32)
                || !mem.is_writable(addr_b, pokexy_save::LIVE_PARTY_SLOT_LEN as u32)
            {
                return Some("Party RAM not ready yet".to_owned());
            }
            let mut buf_a = vec![0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
            let mut buf_b = vec![0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
            mem.read_bytes(addr_a, &mut buf_a);
            mem.read_bytes(addr_b, &mut buf_b);
            let Some(mon_a) = pokexy_save::parse_live_ram_party_slot(slot_a + 1, &buf_a) else {
                return Some("First slot is empty".to_owned());
            };
            let Some(mon_b) = pokexy_save::parse_live_ram_party_slot(slot_b + 1, &buf_b) else {
                return Some("Target slot is empty".to_owned());
            };
            if slot_a == 0 && mon_b.is_egg && mon_b.hp == 0 {
                // Keep valid party invariant even with lead swap
            }
            if (slot_a == 0 && (mon_b.is_egg || mon_b.hp == 0))
                || (slot_b == 0 && (mon_a.is_egg || mon_a.hp == 0))
            {
                let others_conscious = (0..6).any(|idx| {
                    if idx == slot_a || idx == slot_b {
                        return false;
                    }
                    let addr = party_base.wrapping_add((idx as u32) * STRIDE_PARTY_RAM);
                    if !mem.is_readable(addr, pokexy_save::LIVE_PARTY_SLOT_LEN as u32) {
                        return false;
                    }
                    let mut tmp = vec![0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
                    mem.read_bytes(addr, &mut tmp);
                    pokexy_save::parse_live_ram_party_slot(idx + 1, &tmp)
                        .is_some_and(|m| !m.is_egg && m.hp > 0)
                });
                if !others_conscious {
                    return Some("Keep at least one conscious Pokémon healthy".to_owned());
                }
            }
            mem.write_bytes(addr_a, &buf_b[..pokexy_save::SIZE_6STORED]);
            mem.write_bytes(
                addr_a.wrapping_add(pokexy_save::LIVE_STATS_OFFSET as u32),
                &buf_b[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN],
            );
            mem.write_bytes(addr_b, &buf_a[..pokexy_save::SIZE_6STORED]);
            mem.write_bytes(
                addr_b.wrapping_add(pokexy_save::LIVE_STATS_OFFSET as u32),
                &buf_a[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN],
            );
            refresh_party_only(mem);
            Some(format!("Swapped {} ↔ {}", mon_a.nickname, mon_b.nickname))
        }
        MenuRamCommand::QuickHealParty { party_slot } => {
            if in_battle {
                return Some("Use Bag items via Battle menu during combat".to_owned());
            }
            if party_slot >= 6 {
                return None;
            }
            let live_layout = locate_live_poke_party_in_mem(mem, delta, true);
            let Some((mut edit_buf, edit_mon, edit_lp, edit_static)) =
                read_party_slot_combined_for_edit(mem, party_base, live_layout.as_ref(), party_slot)
            else {
                return Some("Party RAM not ready yet".to_owned());
            };
            if edit_mon.is_egg {
                return Some("Eggs cannot be healed".to_owned());
            }
            let med = read_pouch_from_ram(mem, MEDICINE_POUCH_ADDR, delta, MEDICINE_POUCH_SLOTS)
                .unwrap_or_default();
            let priority = if edit_mon.hp == 0 {
                &[29u16, 28, 37][..]
            } else {
                &[17u16, 43, 134, 155, 30, 26, 31, 32, 33, 25, 24, 23, 34, 35][..]
            };
            let Some(&chosen_id) = priority
                .iter()
                .find(|&&id| med.iter().any(|i| i.id == id && i.qty > 0))
            else {
                return Some(if edit_mon.hp == 0 {
                    "No Revive items in Medicine pouch".to_owned()
                } else {
                    "No HP Potions in Medicine pouch".to_owned()
                });
            };
            let Some(MedicineEffect::Heal {
                hp_delta,
                hp_pct_den,
                full_hp,
                cure_status,
                revive,
                label,
            }) = medicine_effect(chosen_id)
            else {
                return None;
            };
            let eff_hp_delta = if hp_pct_den > 0 {
                (edit_mon.hp_max / hp_pct_den as u16).max(1)
            } else {
                hp_delta
            };
            match pokexy_save::heal_live_party_slot(
                &mut edit_buf,
                eff_hp_delta,
                full_hp,
                cure_status,
                revive,
            ) {
                Ok(true) => {
                    if consume_live_pouch_item(mem, delta, 1, chosen_id).is_none() {
                        return Some("Failed to consume medicine item".to_owned());
                    }
                    write_party_slot_combined_after_edit(
                        mem,
                        &edit_buf,
                        edit_lp,
                        edit_static,
                    );
                    refresh_party_only(mem);
                    refresh_bag_snapshot(mem, in_battle);
                    Some(format!("Used {label} on {}", edit_mon.nickname))
                }
                Ok(false) => Some(format!("{} is already at full health", edit_mon.nickname)),
                Err(e) => Some(e),
            }
        }
        MenuRamCommand::UseBagItem {
            pouch,
            item_id,
            party_slot,
        } => {
            if in_battle {
                return Some("Use items from Battle Bag during combat".to_owned());
            }
            if repel_steps_for_item(item_id).is_some() {
                if let Some(rem) = apply_repel_from_ram(mem, delta, item_id) {
                    refresh_bag_snapshot(mem, in_battle);
                    return Some(format!(
                        "Applied {} (×{rem} left)",
                        repel_item_name(item_id)
                    ));
                }
                return Some("Repel could not be applied right now".to_owned());
            }
            let Some(effect) = medicine_effect(item_id) else {
                return Some("Select a usable Medicine, Berry, or Repel to apply directly".to_owned());
            };
            let live_layout = locate_live_poke_party_in_mem(mem, delta, true);
            match effect {
                MedicineEffect::ReviveAll { label } => {
                    let mut revived = 0usize;
                    let mut edits = Vec::new();
                    for slot_i in 0..6usize {
                        let Some((mut slot_buf, mon, lp, static_addr)) =
                            read_party_slot_combined_for_edit(
                                mem,
                                party_base,
                                live_layout.as_ref(),
                                slot_i,
                            )
                        else {
                            continue;
                        };
                        if mon.is_egg || mon.hp > 0 {
                            continue;
                        }
                        if pokexy_save::heal_live_party_slot(&mut slot_buf, 0, true, true, true)
                            .is_ok_and(|c| c)
                        {
                            edits.push((slot_buf, lp, static_addr));
                            revived += 1;
                        }
                    }
                    if revived == 0 {
                        return Some(format!("{label} would have no effect on your party"));
                    }
                    if consume_live_pouch_item(mem, delta, pouch, item_id).is_none() {
                        return Some("Item not found in selected pouch".to_owned());
                    }
                    for (slot_buf, lp, static_addr) in edits {
                        write_party_slot_combined_after_edit(
                            mem,
                            &slot_buf,
                            lp,
                            static_addr,
                        );
                    }
                    refresh_party_only(mem);
                    refresh_bag_snapshot(mem, in_battle);
                    Some(format!("Used {label} (revived {revived})"))
                }
                MedicineEffect::Heal {
                    hp_delta,
                    hp_pct_den,
                    full_hp,
                    cure_status,
                    revive,
                    label,
                } => {
                    if party_slot >= 6 {
                        return Some("Select a party Pokémon first".to_owned());
                    }
                    let Some((mut slot_buf, mon, lp, static_addr)) =
                        read_party_slot_combined_for_edit(
                            mem,
                            party_base,
                            live_layout.as_ref(),
                            party_slot,
                        )
                    else {
                        return Some("Selected party slot is empty or RAM not ready".to_owned());
                    };
                    let eff_hp_delta = if hp_pct_den > 0 {
                        (mon.hp_max / hp_pct_den as u16).max(1)
                    } else {
                        hp_delta
                    };
                    match pokexy_save::heal_live_party_slot(
                        &mut slot_buf,
                        eff_hp_delta,
                        full_hp,
                        cure_status,
                        revive,
                    ) {
                        Ok(true) => {
                            if consume_live_pouch_item(mem, delta, pouch, item_id).is_none() {
                                return Some("Item not found in selected pouch".to_owned());
                            }
                            write_party_slot_combined_after_edit(
                                mem,
                                &slot_buf,
                                lp,
                                static_addr,
                            );
                            refresh_party_only(mem);
                            refresh_bag_snapshot(mem, in_battle);
                            Some(format!("Used {label} on {}", mon.nickname))
                        }
                        Ok(false) => {
                            Some(format!("{label} would have no effect on {}", mon.nickname))
                        }
                        Err(e) => Some(e),
                    }
                }
                MedicineEffect::RestorePp {
                    pp_delta,
                    full_pp,
                    all_moves,
                    label,
                } => {
                    if party_slot >= 6 {
                        return Some("Select a party Pokémon first".to_owned());
                    }
                    let Some((mut slot_buf, mon, lp, static_addr)) =
                        read_party_slot_combined_for_edit(
                            mem,
                            party_base,
                            live_layout.as_ref(),
                            party_slot,
                        )
                    else {
                        return Some("Selected party slot is empty or RAM not ready".to_owned());
                    };
                    match pokexy_save::restore_live_party_slot_pp(
                        &mut slot_buf,
                        pp_delta,
                        full_pp,
                        all_moves,
                        crate::pokexy_dex::move_base_pp,
                    ) {
                        Ok(true) => {
                            if consume_live_pouch_item(mem, delta, pouch, item_id).is_none() {
                                return Some("Item not found in selected pouch".to_owned());
                            }
                            write_party_slot_combined_after_edit(
                                mem,
                                &slot_buf,
                                lp,
                                static_addr,
                            );
                            refresh_party_only(mem);
                            refresh_bag_snapshot(mem, in_battle);
                            Some(format!("Used {label} on {}", mon.nickname))
                        }
                        Ok(false) => {
                            Some(format!("{label} would have no effect on {}", mon.nickname))
                        }
                        Err(e) => Some(e),
                    }
                }
            }
        }
        MenuRamCommand::SetPartyHeldItem {
            party_slot,
            item_id,
        } => {
            if in_battle {
                return Some("Cannot change held items during battle".to_owned());
            }
            if party_slot >= 6 {
                return None;
            }
            let live_slot = locate_live_poke_party_in_mem(mem, delta, true)
                .filter(|layout| party_slot < (layout.member_count as usize).min(6))
                .map(|layout| layout.slots[party_slot]);
            if let Some(lp) = live_slot {
                if !mem.is_readable(lp.acc_addr.wrapping_add(0x0C), 2) {
                    return Some("Party RAM not ready yet".to_owned());
                }
                let mut acc_flags = [0u8; 2];
                mem.read_bytes(lp.acc_addr.wrapping_add(0x0C), &mut acc_flags);
                if acc_flags[1] != 0 {
                    return Some("Party RAM not ready yet".to_owned());
                }
            }
            let static_addr = party_base.wrapping_add((party_slot as u32) * STRIDE_PARTY_RAM);
            let read_addr = live_slot.map_or(static_addr, |lp| lp.core_addr);
            if !mem.is_readable(read_addr, pokexy_save::SIZE_6STORED as u32)
                || !mem.is_writable(read_addr, pokexy_save::SIZE_6STORED as u32)
            {
                return Some("Party RAM not ready yet".to_owned());
            }
            let mut slot_buf = [0u8; pokexy_save::SIZE_6STORED];
            mem.read_bytes(read_addr, &mut slot_buf);
            let Some(mon) = pokexy_save::parse_pk6_summary(party_slot + 1, &slot_buf, false) else {
                return Some("Selected party slot is empty".to_owned());
            };
            if mon.is_egg {
                return Some("Eggs cannot hold items".to_owned());
            }
            if mon.held_item == item_id {
                return None;
            }
            if item_id != 0 {
                let consumed = consume_live_pouch_item(mem, delta, 0, item_id)
                    .or_else(|| consume_live_pouch_item(mem, delta, 1, item_id))
                    .or_else(|| consume_live_pouch_item(mem, delta, 3, item_id));
                if consumed.is_none() {
                    return Some("Selected item not found in Items/Medicine/Berries".to_owned());
                }
            }
            let Some(old_item) = pokexy_save::patch_live_party_slot_held_item(&mut slot_buf, item_id) else {
                if item_id != 0 {
                    add_live_pouch_item(mem, delta, item_id);
                }
                return Some("Could not update held item".to_owned());
            };
            mem.write_bytes(read_addr, &slot_buf);
            if old_item != 0 {
                add_live_pouch_item(mem, delta, old_item);
            }
            refresh_party_only(mem);
            refresh_bag_snapshot(mem, in_battle);
            Some(if item_id == 0 {
                format!("Took held item back from {}", mon.nickname)
            } else {
                format!("Updated {}'s held item", mon.nickname)
            })
        }
        MenuRamCommand::PinBagItem { pouch, item_id } => {
            if in_battle {
                return Some("Cannot register items during battle".to_owned());
            }
            if pouch == 0 && is_pokeball_item(item_id) {
                if let Some(qty) = pin_pokeball_in_live_ram(mem, item_id) {
                    refresh_bag_snapshot(mem, in_battle);
                    return Some(format!("Registered Poké Ball (×{qty}) as battle default"));
                }
                return Some("Poké Ball not found in live pouch".to_owned());
            }
            let Some((base, slots)) = pouch_meta(pouch) else {
                return None;
            };
            let addr = addr_with_delta(base, delta);
            let len = slots * 4;
            if !mem.is_readable(addr, len as u32) || !mem.is_writable(addr, len as u32) {
                return Some("Bag RAM not ready yet".to_owned());
            }
            let mut raw = vec![0u8; len];
            mem.read_bytes(addr, &mut raw);
            if pin_item_first_in_pouch_slots(&mut raw, slots, item_id).is_none() {
                return Some("Item not found in selected pouch".to_owned());
            }
            mem.write_bytes(addr, &raw);
            refresh_bag_snapshot(mem, in_battle);
            Some("Registered item to top of pocket".to_owned())
        }
        MenuRamCommand::SetRegisteredKeyItem { item_id, register } => {
            if in_battle {
                return Some("Cannot register Key Items during battle".to_owned());
            }
            if register && key_items_has_item(mem, delta, item_id) == Some(false) {
                return Some("Key item not found in Bag".to_owned());
            }
            if write_live_select_item(mem, delta, item_id, register).is_some() {
                refresh_bag_snapshot(mem, in_battle);
                Some(
                    if register {
                        "Registered Key Item to Y button"
                    } else {
                        "Unregistered Key Item from Y button"
                    }
                    .to_owned(),
                )
            } else {
                Some("Y-button registration RAM not ready yet".to_owned())
            }
        }
        MenuRamCommand::SortBagPouch { pouch } => {
            if in_battle {
                return Some("Cannot sort Bag during battle".to_owned());
            }
            let Some((base, slots)) = pouch_meta(pouch) else {
                return None;
            };
            let addr = addr_with_delta(base, delta);
            let len = slots * 4;
            if !mem.is_readable(addr, len as u32) || !mem.is_writable(addr, len as u32) {
                return Some("Bag RAM not ready yet".to_owned());
            }
            let mut raw = vec![0u8; len];
            mem.read_bytes(addr, &mut raw);
            let sorted = sort_pouch_slots(&mut raw, slots);
            mem.write_bytes(addr, &raw);
            refresh_bag_snapshot(mem, in_battle);
            Some(format!("Sorted {sorted} items"))
        }
        MenuRamCommand::TeachTmHm {
            party_slot,
            item_id,
            replace_slot,
        } => {
            if in_battle {
                return Some("Cannot teach TMs/HMs during battle".to_owned());
            }
            if party_slot >= 6 {
                return Some("Select a party Pokémon first".to_owned());
            }
            let Some((tm_bit, move_id)) = crate::pokexy_dex::xy_tmhm_info_for_item(item_id) else {
                return Some("Selected item is not a Gen 6 TM or HM".to_owned());
            };
            let owns_tm = read_pouch_from_ram(mem, TMHM_POUCH_ADDR, delta, TMHM_POUCH_SLOTS)
                .is_some_and(|items| items.iter().any(|it| it.id == item_id && it.qty > 0));
            if !owns_tm {
                return Some("That TM/HM is not in your Bag".to_owned());
            }
            let move_name = crate::pokexy_dex::cached_move_name(move_id);
            let base_pp = crate::pokexy_dex::move_base_pp(move_id);

            let live_slot = locate_live_poke_party_in_mem(mem, delta, true)
                .filter(|layout| party_slot < (layout.member_count as usize).min(6))
                .map(|layout| layout.slots[party_slot]);
            if let Some(lp) = live_slot {
                if !mem.is_readable(lp.acc_addr.wrapping_add(0x0C), 2) {
                    return Some("Party RAM not ready yet".to_owned());
                }
                let mut acc_flags = [0u8; 2];
                mem.read_bytes(lp.acc_addr.wrapping_add(0x0C), &mut acc_flags);
                if acc_flags[1] != 0 {
                    return Some("Party RAM not ready yet".to_owned());
                }
            }
            let static_addr = party_base.wrapping_add((party_slot as u32) * STRIDE_PARTY_RAM);
            let read_addr = live_slot.map_or(static_addr, |lp| lp.core_addr);
            if !mem.is_readable(read_addr, pokexy_save::SIZE_6STORED as u32)
                || !mem.is_writable(read_addr, pokexy_save::SIZE_6STORED as u32)
            {
                return Some("Party RAM not ready yet".to_owned());
            }
            let mut slot_buf = [0u8; pokexy_save::SIZE_6STORED];
            mem.read_bytes(read_addr, &mut slot_buf);
            let Some(mon) = pokexy_save::parse_pk6_summary(party_slot + 1, &slot_buf, false)
            else {
                return Some("Selected party slot is empty".to_owned());
            };
            if mon.is_egg {
                return Some("Eggs cannot learn TMs or HMs".to_owned());
            }
            if !crate::pokexy_dex::species_can_learn_tmhm(mon.species, tm_bit) {
                return Some(format!("{} cannot learn {move_name}", mon.nickname));
            }
            if mon.moves.contains(&move_id) {
                return Some(format!("{} already knows {move_name}", mon.nickname));
            }
            let target_slot = if replace_slot < 0 {
                let Some(empty) = mon.moves.iter().position(|&m| m == 0) else {
                    return Some("Choose a move to forget".to_owned());
                };
                empty
            } else if (replace_slot as usize) < 4 {
                replace_slot as usize
            } else {
                return Some("Invalid move slot".to_owned());
            };
            let Some(_) = pokexy_save::patch_live_party_slot_move(
                &mut slot_buf,
                target_slot,
                move_id,
                base_pp,
            ) else {
                return Some(format!("Could not teach {move_name} right now"));
            };
            mem.write_bytes(read_addr, &slot_buf);
            refresh_party_only(mem);
            Some(format!("Taught {move_name} to {}!", mon.nickname))
        }
        MenuRamCommand::SetGameConfig { raw } => {
            let Some(cfg_addr) = locate_live_config_save_addr(mem, delta) else {
                log::warn!("SetGameConfig: live ConfigSave6 RAM not located yet (delta=0x{delta:X})");
                return Some("In-game options RAM not ready yet".to_owned());
            };
            let Some(cur) = read_u32(mem, cfg_addr) else {
                return Some("In-game options RAM unreadable".to_owned());
            };
            let merged = merge_config_save6(cur, raw);
            mem.write_bytes(cfg_addr, &merged.to_le_bytes());
            {
                let mut hud_guard = LIVE_HUD.write().unwrap_or_else(|e| e.into_inner());
                if let Some(snap) = hud_guard.as_mut() {
                    snap.config_valid = true;
                    snap.config_raw = merged;
                    publish_live_hud_json(snap);
                }
            }
            None
        }
        MenuRamCommand::SyncPcToPokedex => {
            if in_battle {
                return Some("Finish the current battle before syncing Pokédex flags".to_owned());
            }
            let Some(ptr) = read_u32(mem, addr_with_delta(ZUKAN_PTR_ADDR, delta))
                .filter(|&p| (0x0800_0000..0x08DF_0000).contains(&p))
                .or_else(|| {
                    read_u32(mem, ZUKAN_PTR_ADDR)
                        .filter(|&p| (0x0800_0000..0x08DF_0000).contains(&p))
                })
            else {
                return Some("Pokédex RAM not initialized yet".to_owned());
            };
            if !mem.is_readable(ptr, ZUKAN_LIVE_FULL_LEN as u32)
                || !mem.is_writable(ptr, ZUKAN_LIVE_FULL_LEN as u32)
            {
                return Some("Pokédex RAM unavailable right now".to_owned());
            }

            let mut mons = Vec::new();
            let mut pbuf = vec![0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
            for i in 0..6u32 {
                let p_addr = party_base.wrapping_add(i * STRIDE_PARTY_RAM);
                if !mem.is_readable(p_addr, pokexy_save::LIVE_PARTY_SLOT_LEN as u32) {
                    break;
                }
                mem.read_bytes(p_addr, &mut pbuf);
                if let Some(info) = pokexy_save::inspect_pk6_for_zukan(&pbuf) {
                    mons.push(info);
                }
            }
            let pc_base = addr_with_delta(crate::pokexy_pc::PC_BOXES_BASE_V15, delta);
            let mut box_buf = vec![0u8; crate::pokexy_pc::BOX_STRIDE];
            let mut pc_mask = [false; 722];
            for box_idx in 0..crate::pokexy_pc::BOX_COUNT {
                let box_addr =
                    pc_base.wrapping_add((box_idx * crate::pokexy_pc::BOX_STRIDE) as u32);
                if !mem.is_readable(box_addr, crate::pokexy_pc::BOX_STRIDE as u32) {
                    break;
                }
                mem.read_bytes(box_addr, &mut box_buf);
                for slot in 0..crate::pokexy_pc::BOX_SLOTS {
                    let start = slot * SIZE_6STORED;
                    let s = &box_buf[start..start + SIZE_6STORED];
                    if let Some(info) = pokexy_save::inspect_pk6_for_zukan(s) {
                        pc_mask[info.0 as usize] = true;
                        mons.push(info);
                    }
                }
            }
            if let Ok(mut guard) = LIVE_PC_CAUGHT.write() {
                *guard = pc_mask;
            }
            PENDING_PC_ZUKAN_REFRESH.store(false, Ordering::Release);

            let mut zbuf = vec![0u8; ZUKAN_LIVE_FULL_LEN];
            mem.read_bytes(ptr, &mut zbuf);
            let mut newly_caught = 0usize;
            let mut changed = false;
            for (species, gender, is_shiny, origin_version) in mons {
                let idx = (species - 1) as usize;
                let byte_i = idx >> 3;
                let mask = 1u8 << (idx & 7);
                if (zbuf[ZUKAN_LIVE_OWNED_OFF + byte_i] & mask) == 0 {
                    zbuf[ZUKAN_LIVE_OWNED_OFF + byte_i] |= mask;
                    newly_caught += 1;
                    changed = true;
                }
                if origin_version > 0 && origin_version < 24
                    && (zbuf[ZUKAN_LIVE_FOREIGN_OFF + byte_i] & mask) == 0
                {
                    zbuf[ZUKAN_LIVE_FOREIGN_OFF + byte_i] |= mask;
                    changed = true;
                }
                let region = (if is_shiny { 2 } else { 0 }) + (if gender == 1 { 1 } else { 0 });
                let seen_any = (0..4usize)
                    .any(|r| (zbuf[ZUKAN_LIVE_SEEN_OFF + r * 0x60 + byte_i] & mask) != 0);
                if !seen_any {
                    zbuf[ZUKAN_LIVE_SEEN_OFF + region * 0x60 + byte_i] |= mask;
                    changed = true;
                }
                let disp_any = (0..4usize)
                    .any(|r| (zbuf[ZUKAN_LIVE_DISPLAYED_OFF + r * 0x60 + byte_i] & mask) != 0);
                if !disp_any {
                    zbuf[ZUKAN_LIVE_DISPLAYED_OFF + region * 0x60 + byte_i] |= mask;
                    changed = true;
                }
            }
            if changed {
                mem.write_bytes(ptr, &zbuf);
            }
            let party_now = read_live_overworld_party(mem, delta);
            let (caught_ids, seen_ids) = read_zukan_sets_live(mem, delta, &party_now);
            if let Ok(mut hud_guard) = LIVE_HUD.write() {
                if let Some(snap) = hud_guard.as_mut() {
                    snap.caught_ids = caught_ids;
                    snap.seen_ids = seen_ids;
                    publish_live_hud_json(snap);
                }
            }
            Some(if newly_caught > 0 {
                format!("Registered {newly_caught} PC/Party Pokémon as Caught in Pokédex!")
            } else {
                "All Party & PC Box Pokémon are already registered as Caught.".to_owned()
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_valid_mirrored_situation6_and_rejects_zeros() {
        let mut buf = [0u8; 0x100];
        assert_eq!(match_situation_slice(&buf), None);

        buf[0x02..0x04].copy_from_slice(&37u16.to_le_bytes());
        buf[0xF4..0xF6].copy_from_slice(&37u16.to_le_bytes());
        buf[0x06..0x08].copy_from_slice(&1u16.to_le_bytes());
        buf[0xF6..0xF8].copy_from_slice(&1u16.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&369.0f32.to_le_bytes());
        buf[0x18..0x1C].copy_from_slice(&495.0f32.to_le_bytes());
        assert_eq!(match_situation_slice(&buf), Some(37));
        let pose = parse_situation_slice(&buf).expect("pose");
        assert!((pose.tile_x - 20.0).abs() < 0.01);
        assert!((pose.tile_y - 27.0).abs() < 0.01);
        assert_eq!(pose.rot, 1);

        buf[0xF4] = 99;
        assert_eq!(match_situation_slice(&buf), None);

        // Live Situation6 head still reads updated indoor zone even when +0xF4 backup differs
        buf[0x02..0x04].copy_from_slice(&359u16.to_le_bytes());
        let live_pose = parse_live_situation_head(&buf).expect("live situation head");
        assert_eq!(live_pose.zone_id, 359);
        assert!((live_pose.tile_x - 20.0).abs() < 0.01);
        assert!((live_pose.tile_y - 27.0).abs() < 0.01);

        // Vaniville Town (zone_id == 0) is accepted when Kalos coords are valid
        let mut vani = [0u8; 0x100];
        vani[0x10..0x14].copy_from_slice(&8307.0f32.to_le_bytes());
        vani[0x18..0x1C].copy_from_slice(&9945.0f32.to_le_bytes());
        let vani_head = parse_live_situation_head(&vani).expect("vaniville head");
        assert_eq!(vani_head.zone_id, 0);
        assert_eq!(match_situation_slice(&vani), Some(0));

        // Zone 0 with sub-1.0 / zeroed coords is still rejected
        vani[0x10..0x14].copy_from_slice(&0.5f32.to_le_bytes());
        vani[0x18..0x1C].copy_from_slice(&0.25f32.to_le_bytes());
        assert_eq!(parse_live_situation_head(&vani), None);
        assert_eq!(match_situation_slice(&vani), None);

        // Non-zero rail zone (e.g. Lumiose City zone 63) at rail 0 / offset 0 still parses
        let mut lum = [0u8; 0x100];
        lum[0x02..0x04].copy_from_slice(&63u16.to_le_bytes());
        let lum_head = parse_live_situation_head(&lum).expect("lumiose rail head at 0,0");
        assert_eq!(lum_head.zone_id, 63);
    }

    #[test]
    fn parses_valid_btlpoke_moves_and_hp() {
        let mut btl = [0u8; BTL_POKE_SIZE];
        btl[0x0C..0x0E].copy_from_slice(&653u16.to_le_bytes()); // Fennekin
        // +0x0E = max_hp (28), +0x10 = current hp (16) per DllBattle.cro
        btl[0x0E..0x10].copy_from_slice(&28u16.to_le_bytes());
        btl[0x10..0x12].copy_from_slice(&16u16.to_le_bytes());
        // Move 1: Scratch (#10) PP 34/35; Move 2: Ember (#52) PP 25/25
        btl[0x11C..0x11E].copy_from_slice(&10u16.to_le_bytes());
        btl[0x11E] = 34;
        btl[0x11F] = 35;
        btl[0x11C + 0x0E..0x11E + 0x0E].copy_from_slice(&52u16.to_le_bytes());
        btl[0x11E + 0x0E] = 25;
        btl[0x11F + 0x0E] = 25;

        let parsed = parse_btlpoke_slice(&btl).expect("valid btlpoke");
        assert_eq!(parsed.species, 653);
        assert_eq!((parsed.hp, parsed.hp_max), (16, 28));
        assert_eq!(parsed.moves.len(), 2);
        assert_eq!(parsed.moves[0], LiveBattleMove { id: 10, pp: 34, pp_max: 35 });
        assert_eq!(parsed.moves[1], LiveBattleMove { id: 52, pp: 25, pp_max: 25 });

        // Regression test: damaged lead Froakie (16/28) is parsed accurately while bench/wild Zigzagoon (20/20) is ignored
        let mut damaged_froakie = [0u8; BTL_POKE_SIZE];
        damaged_froakie[0x0C..0x0E].copy_from_slice(&656u16.to_le_bytes());
        damaged_froakie[0x0E..0x10].copy_from_slice(&28u16.to_le_bytes());
        damaged_froakie[0x10..0x12].copy_from_slice(&16u16.to_le_bytes());
        damaged_froakie[0x19] = 0;
        damaged_froakie[0x152] = 4;
        for (slot, &(id, pp, max)) in [(1u16, 35u8, 35u8), (45, 40, 40), (145, 30, 30), (98, 30, 30)]
            .iter()
            .enumerate()
        {
            let off = 0x11C + slot * 0x0E;
            damaged_froakie[off..off + 2].copy_from_slice(&id.to_le_bytes());
            damaged_froakie[off + 2] = pp;
            damaged_froakie[off + 3] = max;
        }
        let parsed_froakie = parse_btlpoke_slice(&damaged_froakie).expect("damaged Froakie must parse");
        assert_eq!((parsed_froakie.hp, parsed_froakie.hp_max), (16, 28));

        let full_zig = LivePlayerBattler {
            species: 263,
            hp: 20,
            hp_max: 20,
            ability: 53,
            moves: vec![
                LiveBattleMove { id: 33, pp: 35, pp_max: 35 },
                LiveBattleMove { id: 45, pp: 40, pp_max: 40 },
            ],
        };
        let mk_p = |slot: usize, species: u16, hp: u16, hp_max: u16, moves: [u16; 4]| PartyMonSummary {
            slot,
            species,
            form: 0,
            gender: 0,
            friendship: 70,
            affection: 0,
            fullness: 0,
            enjoyment: 0,
            tid: 12345,
            ot_name: "Steve".to_owned(),
            ribbon_count: 0,
            nickname: format!("P{slot}"),
            level: 9,
            exp: 400,
            hp,
            hp_max,
            held_item: 0,
            ability: 67,
            nature: 0,
            moves,
            ivs: [15; 6],
            evs: [0; 6],
            is_shiny: false,
            is_egg: false,
            egg_cycles: 0,
            egg_steps: 0,
            egg_steps_flame: 0,
        };
        let party = vec![
            mk_p(1, 656, 16, 28, [1, 45, 145, 98]),
            mk_p(2, 263, 20, 20, [33, 45, 0, 0]),
        ];
        // Both direct hook AND RAM fallback (when only bench Zigzagoon appears in fallback candidates) select Froakie's moves!
        assert_eq!(
            select_best_player_battler(Some((parsed_froakie.clone(), 0)), &[(full_zig.clone(), 1, false)], &party),
            Some(parsed_froakie.clone())
        );
        let fallback_only_zig = select_best_player_battler(None, &[(full_zig, 1, true)], &party).unwrap();
        assert_eq!(fallback_only_zig.species, 656);
        assert_eq!(
            fallback_only_zig.moves.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![1, 45, 145, 98]
        );
    }

    #[test]
    fn parses_and_consumes_items_pouch_with_compaction() {
        let mut raw = vec![0u8; ITEMS_POUCH_LEN];
        raw[0..2].copy_from_slice(&ITEM_MAX_REPEL.to_le_bytes());
        raw[2..4].copy_from_slice(&1u16.to_le_bytes());
        raw[4..6].copy_from_slice(&15u16.to_le_bytes()); // Quick Ball
        raw[6..8].copy_from_slice(&5u16.to_le_bytes());

        let parsed = parse_items_pouch(&raw).expect("valid pouch");
        assert_eq!(parsed, vec![(ITEM_MAX_REPEL, 1), (15, 5)]);
        assert!(is_pokeball_item(15));
        assert!(!is_pokeball_item(ITEM_MAX_REPEL));
        assert_eq!(repel_steps_for_item(ITEM_REPEL), Some(100));
        assert_eq!(repel_steps_for_item(ITEM_SUPER_REPEL), Some(200));
        assert_eq!(repel_steps_for_item(ITEM_MAX_REPEL), Some(250));

        assert_eq!(consume_item_from_pouch(&mut raw, 15), Some(4));
        assert_eq!(consume_item_from_pouch(&mut raw, ITEM_MAX_REPEL), Some(0));
        let after = parse_items_pouch(&raw).expect("compacted pouch");
        assert_eq!(after, vec![(15, 4)]);

        // Invalid corrupted item id rejects safely
        raw[0..2].copy_from_slice(&999u16.to_le_bytes());
        assert_eq!(parse_items_pouch(&raw), None);
    }

    #[test]
    fn pins_selected_pokeball_first_in_pouch() {
        let mut raw = vec![0u8; ITEMS_POUCH_LEN];
        raw[0..2].copy_from_slice(&ITEM_MAX_REPEL.to_le_bytes());
        raw[2..4].copy_from_slice(&2u16.to_le_bytes());
        raw[4..6].copy_from_slice(&4u16.to_le_bytes()); // Poké Ball in slot 1
        raw[6..8].copy_from_slice(&10u16.to_le_bytes());
        raw[8..10].copy_from_slice(&15u16.to_le_bytes()); // Quick Ball in slot 2
        raw[10..12].copy_from_slice(&7u16.to_le_bytes());

        assert_eq!(pin_pokeball_first_in_pouch(&mut raw, ITEM_MAX_REPEL), None);
        assert_eq!(pin_pokeball_first_in_pouch(&mut raw, 13), None);
        assert_eq!(pin_pokeball_first_in_pouch(&mut raw, 15), Some(7));

        let parsed = parse_items_pouch(&raw).expect("valid pouch");
        assert_eq!(parsed, vec![(ITEM_MAX_REPEL, 2), (15, 7), (4, 10)]);
    }

    #[test]
    fn grants_skateboard_into_key_items_pouch_idempotently() {
        let mut raw = vec![0u8; KEY_ITEMS_POUCH_LEN];
        raw[0..2].copy_from_slice(&644u16.to_le_bytes()); // Roller Skates
        raw[2..4].copy_from_slice(&1u16.to_le_bytes());

        assert_eq!(
            grant_key_item_in_pouch(&mut raw, ITEM_BICYCLE_GREEN, ITEM_BICYCLE_YELLOW),
            Ok(true)
        );
        assert_eq!(u16::from_le_bytes([raw[4], raw[5]]), ITEM_BICYCLE_GREEN);
        assert_eq!(u16::from_le_bytes([raw[6], raw[7]]), 1);

        // Second call sees existing Skateboard cleanly
        assert_eq!(
            grant_key_item_in_pouch(&mut raw, ITEM_BICYCLE_GREEN, ITEM_BICYCLE_YELLOW),
            Ok(false)
        );
    }

    #[test]
    fn repel_prompt_stays_off_until_real_repel_is_active_and_expires() {
        let mut st = RepelPromptState::default();

        // Stray non-zero steps without a valid Repel item ID (e.g. boot fallback or noise) must never arm or prompt
        for steps in [250u8, 5, 3, 1, 0] {
            let (active, act) = step_repel_prompt_state(&mut st, 1, false, false, 53, true, 3, 0, steps);
            assert!(!active);
            assert_eq!(act, RepelUpdate::None);
            assert!(!st.prompt_visible, "spurious prompt when repel_item==0 at steps={steps}");
        }

        // Genuine Repel countdown with no_random_encounters=true must never prompt
        let (active, _) = step_repel_prompt_state(&mut st, 1, true, false, 53, true, 3, ITEM_REPEL, 3);
        assert!(!active);
        assert!(!st.prompt_visible);

        // Genuine Repel active -> 100 -> 5 -> 0 prompts cleanly and stays until dismissed
        let (active, _) = step_repel_prompt_state(&mut st, 1, false, false, 53, true, 3, ITEM_REPEL, 100);
        assert!(active);
        assert!(!st.prompt_visible);
        let (active, _) = step_repel_prompt_state(&mut st, 1, false, false, 53, true, 3, ITEM_REPEL, 5);
        assert!(active);
        assert!(st.prompt_visible);
        let (active, _) = step_repel_prompt_state(&mut st, 1, false, false, 53, true, 3, 0, 0);
        assert!(!active);
        assert!(st.prompt_visible);

        // Dismiss clears prompt and stays off on subsequent 0 steps
        st.cycle_armed = false;
        st.prompt_visible = false;
        st.dismissed_cycle = true;
        let (_, _) = step_repel_prompt_state(&mut st, 1, false, false, 53, true, 3, 0, 0);
        assert!(!st.prompt_visible);
    }

    #[test]
    fn select_item_slot_helper_registers_shifts_and_compacts() {
        let mut slots = [0u16; 4];
        assert!(!set_select_item_slot(&mut slots, 0, true));
        assert!(set_select_item_slot(&mut slots, ITEM_BICYCLE_GREEN, true));
        assert_eq!(slots, [ITEM_BICYCLE_GREEN, 0, 0, 0]);

        // Duplicate registration is idempotent
        assert!(set_select_item_slot(&mut slots, ITEM_BICYCLE_GREEN, true));
        assert_eq!(slots, [ITEM_BICYCLE_GREEN, 0, 0, 0]);

        // Fill remaining slots and verify 5th item shifts oldest down
        assert!(set_select_item_slot(&mut slots, 442, true));
        assert!(set_select_item_slot(&mut slots, 471, true));
        assert!(set_select_item_slot(&mut slots, 445, true));
        assert_eq!(slots, [ITEM_BICYCLE_GREEN, 442, 471, 445]);
        assert!(set_select_item_slot(&mut slots, 714, true));
        assert_eq!(slots, [714, ITEM_BICYCLE_GREEN, 442, 471]);

        // Unregister compacts remaining entries cleanly
        assert!(set_select_item_slot(&mut slots, 442, false));
        assert_eq!(slots, [714, ITEM_BICYCLE_GREEN, 471, 0]);
        assert!(!set_select_item_slot(&mut slots, 442, false));
    }

    struct MockRam(Vec<(u32, Vec<u8>)>);

    impl MockRam {
        fn write_u32(&mut self, addr: u32, v: u32) {
            for (base, buf) in &mut self.0 {
                if addr >= *base && (addr - *base) as usize + 4 <= buf.len() {
                    let off = (addr - *base) as usize;
                    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
                    return;
                }
            }
        }
        fn write_vec3(&mut self, addr: u32, v: [f32; 3]) {
            for (i, &f) in v.iter().enumerate() {
                self.write_u32(addr + (i as u32) * 4, f.to_bits());
            }
        }
    }

    impl RamRead for MockRam {
        fn read_bytes_checked(&mut self, addr: u32, out: &mut [u8]) -> bool {
            for (base, buf) in &self.0 {
                if addr >= *base {
                    let off = (addr - *base) as usize;
                    if off + out.len() <= buf.len() {
                        out.copy_from_slice(&buf[off..off + out.len()]);
                        return true;
                    }
                }
            }
            false
        }
    }

    #[test]
    fn detects_xy_drawn_camera_target_and_locks_onto_moving_field_player() {
        let mut cam_sys = vec![0u8; 0xC00];
        let write_f = |b: &mut [u8], off: usize, f: f32| {
            b[off..off + 4].copy_from_slice(&f.to_le_bytes());
        };
        // Place DrawnCamera at +0x800 inside CameraSystem: pos (369, 120, 615), target (369, 0, 495)
        let dc = 0x800usize;
        write_f(&mut cam_sys, dc, 369.0);
        write_f(&mut cam_sys, dc + 4, 120.0);
        write_f(&mut cam_sys, dc + 8, 615.0);
        write_f(&mut cam_sys, dc + 0x0C, 369.0);
        write_f(&mut cam_sys, dc + 0x10, 0.0);
        write_f(&mut cam_sys, dc + 0x14, 495.0);
        write_f(&mut cam_sys, dc + 0x30, 169.7); // |(0, 120, 120)|
        write_f(&mut cam_sys, dc + 0x58, 30.0);
        write_f(&mut cam_sys, dc + 0x5C, 1.17); // Patched Galaxy Z Fold inner display aspect ratio

        let cam_target_va = scan_drawn_camera_in_buf(0x0850_0000, &cam_sys, 1.17)
            .expect("camera target under Z Fold aspect");
        assert_eq!(cam_target_va, 0x0850_080C);
        // Also accept vanilla 5/3 camera even when expected_aspect differs
        write_f(&mut cam_sys, dc + 0x5C, 5.0 / 3.0);
        assert_eq!(
            scan_drawn_camera_in_buf(0x0850_0000, &cam_sys, 1.17),
            Some(0x0850_080C)
        );
        write_f(&mut cam_sys, dc + 0x5C, 1.17);

        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x20]),
            (0x0848_0000, vec![0u8; 0x200]), // Field root
            (0x0849_0000, vec![0u8; 0x300]), // FieldSys
            (0x084A_0000, vec![0u8; 0x100]), // Player entity (live moving!)
            (0x0850_0000, cam_sys),
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_u32(0x0848_0000 + 0xD8, 0x0849_0000);
        ram.write_u32(0x0849_0000 + 0x21C, 0x0850_0000);
        ram.write_u32(0x0849_0000 + 0x40, 0x084A_0000);
        // Put frozen copy in FieldSys and live player copy in Player entity
        ram.write_vec3(0x0849_0080, [369.0, 0.0, 495.0]);
        ram.write_vec3(0x084A_0020, [369.0, 0.0, 495.0]);

        let sit = SituationPose {
            zone_id: 259,
            tile_x: 20.0,
            tile_y: 27.0,
            world_x: 369.0,
            world_y: 0.0,
            world_z: 495.0,
            rot: 0,
        };
        let mut tracker = FieldPosTracker::default();
        // Before stepping: falls back cleanly to DrawnCamera target
        let (p0, _, src0) = tracker.poll_live_pos(&mut ram, 0, sit, 1, 1.17).expect("cam initial");
        assert_eq!(src0, "Cam");
        assert!((p0[0] - 369.0).abs() < 0.01);

        // Player steps +18 units East (+X); Field entity updates while FieldSys copy stays frozen
        ram.write_vec3(0x084A_0020, [387.0, 0.0, 495.0]);
        let (p1, rot1, src1) = tracker.poll_live_pos(&mut ram, 0, sit, 4, 1.17).expect("field locked");
        assert_eq!(src1, "Field");
        assert!((p1[0] - 387.0).abs() < 0.01);
        assert!(rot1 > 12000 && rot1 < 20000); // Facing East (~16384)
    }

    #[test]
    fn field_pos_tracker_prefers_grounded_feet_y_and_removes_elevated_bias() {
        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x20]),
            (0x0848_0000, vec![0u8; 0x200]), // Field root (elevated cam look-at at +0x40)
            (0x0849_0000, vec![0u8; 0x200]), // Player feet at +0x20
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_u32(0x0848_0000 + 0xD8, 0x0849_0000);
        ram.write_vec3(0x0848_0040, [369.0, 28.0, 495.0]); // Elevated +18 above feet Y=10
        ram.write_vec3(0x0849_0020, [369.0, 10.0, 495.0]); // True grounded feet Y=10

        let sit = SituationPose {
            zone_id: 259,
            tile_x: 20.0,
            tile_y: 27.0,
            world_x: 369.0,
            world_y: 10.0,
            world_z: 495.0,
            rot: 0,
        };
        let mut tracker = FieldPosTracker::default();
        assert!(tracker.poll_live_pos(&mut ram, 0, sit, 1, 1.17).is_none());

        // Both move together +18 East -> must lock onto grounded feet Y=10, NOT Y=28!
        ram.write_vec3(0x0848_0040, [387.0, 28.0, 495.0]);
        ram.write_vec3(0x0849_0020, [387.0, 10.0, 495.0]);
        let (p, _, src) = tracker.poll_live_pos(&mut ram, 0, sit, 2, 1.17).expect("grounded feet");
        assert_eq!(src, "Field");
        assert!((p[1] - 10.0).abs() < 0.01, "expected grounded y=10, got {}", p[1]);

        // Test 2: When ONLY the elevated look-at target exists & moves, y_bias grounds it to Y=10
        let mut ram2 = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x20]),
            (0x0848_0000, vec![0u8; 0x200]),
        ]);
        ram2.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram2.write_vec3(0x0848_0040, [369.0, 28.0, 495.0]);
        let mut tracker2 = FieldPosTracker::default();
        assert!(tracker2.poll_live_pos(&mut ram2, 0, sit, 1, 1.17).is_none());
        ram2.write_vec3(0x0848_0040, [387.0, 29.5, 495.0]); // Stepped up +1.5 on a bridge
        let (p2, _, _) = tracker2.poll_live_pos(&mut ram2, 0, sit, 2, 1.17).expect("de-biased elevated");
        assert!((p2[1] - 11.5).abs() < 0.01, "expected de-biased y=11.5, got {}", p2[1]);
    }

    #[test]
    fn field_pos_tracker_upgrades_flat_y_lock_when_camera_climbs_bridge() {
        let mut cam_sys = vec![0u8; 0xC00];
        let write_f = |b: &mut [u8], off: usize, f: f32| {
            b[off..off + 4].copy_from_slice(&f.to_le_bytes());
        };
        let dc = 0x800usize;
        write_f(&mut cam_sys, dc, 369.0);
        write_f(&mut cam_sys, dc + 4, 120.0);
        write_f(&mut cam_sys, dc + 8, 615.0);
        write_f(&mut cam_sys, dc + 0x0C, 369.0);
        write_f(&mut cam_sys, dc + 0x10, 0.0);
        write_f(&mut cam_sys, dc + 0x14, 495.0);
        write_f(&mut cam_sys, dc + 0x30, 169.7);
        write_f(&mut cam_sys, dc + 0x58, 30.0);
        write_f(&mut cam_sys, dc + 0x5C, 1.17);

        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x20]),
            (0x0848_0000, vec![0u8; 0x200]), // Field root (flat XZ copy +0x20)
            (0x0849_0000, vec![0u8; 0x300]), // FieldSys (true 3D actor feet +0x20)
            (0x0850_0000, cam_sys),
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_u32(0x0848_0000 + 0xD8, 0x0849_0000);
        ram.write_u32(0x0849_0000 + 0x21C, 0x0850_0000);
        ram.write_vec3(0x0848_0020, [369.0, 0.0, 495.0]); // Flat Y=0 struct
        ram.write_vec3(0x0849_0020, [369.0, 0.0, 495.0]); // True 3D feet struct

        let sit = SituationPose {
            zone_id: 259,
            tile_x: 20.0,
            tile_y: 27.0,
            world_x: 369.0,
            world_y: 0.0,
            world_z: 495.0,
            rot: 0,
        };
        let mut tracker = FieldPosTracker::default();
        assert_eq!(tracker.poll_live_pos(&mut ram, 0, sit, 1, 1.17).unwrap().2, "Cam");

        // Flat walk first -> locks onto flat-Y struct (0x0848_0020)
        ram.write_vec3(0x0848_0020, [387.0, 0.0, 495.0]);
        ram.write_vec3(0x0849_0020, [387.0, 0.0, 495.0]);
        ram.write_vec3(0x0850_080C, [387.0, 0.0, 495.0]);
        assert_eq!(tracker.poll_live_pos(&mut ram, 0, sit, 2, 1.17).unwrap().2, "Field");

        // Now climb a +12 bridge: flat struct stays at Y=0 while cam and true actor climb to Y=12
        ram.write_vec3(0x0848_0020, [405.0, 0.0, 495.0]);
        ram.write_vec3(0x0849_0020, [405.0, 12.0, 495.0]);
        ram.write_vec3(0x0850_080C, [405.0, 12.0, 495.0]);
        let (p_bridge, _, _) = tracker.poll_live_pos(&mut ram, 0, sit, 3, 1.17).expect("upgraded bridge Y");
        assert!((p_bridge[1] - 12.0).abs() < 0.01, "expected upgraded y=12, got {}", p_bridge[1]);
    }

    #[test]
    fn field_pos_tracker_quarantines_camera_system_from_field_actors_on_bridges() {
        let mut cam_sys = vec![0u8; 0xC00];
        let mut cam_ctrl = vec![0u8; 0x200];
        let write_f = |b: &mut [u8], off: usize, f: f32| {
            b[off..off + 4].copy_from_slice(&f.to_le_bytes());
        };
        let dc = 0x800usize;
        write_f(&mut cam_sys, dc, 369.0);
        write_f(&mut cam_sys, dc + 4, 120.0);
        write_f(&mut cam_sys, dc + 8, 615.0);
        write_f(&mut cam_sys, dc + 0x0C, 369.0);
        write_f(&mut cam_sys, dc + 0x10, 0.0);
        write_f(&mut cam_sys, dc + 0x14, 495.0);
        write_f(&mut cam_sys, dc + 0x30, 169.7);
        write_f(&mut cam_sys, dc + 0x58, 30.0);
        write_f(&mut cam_sys, dc + 0x5C, 1.17);
        // Poisoned camera look-at targets inside BOTH csys (+0x100) and cctrl (+0x20) matching sit_ref with y_err=0!
        write_f(&mut cam_sys, 0x100, 369.0);
        write_f(&mut cam_sys, 0x104, 0.0);
        write_f(&mut cam_sys, 0x108, 495.0);
        write_f(&mut cam_ctrl, 0x20, 369.0);
        write_f(&mut cam_ctrl, 0x24, 0.0);
        write_f(&mut cam_ctrl, 0x28, 495.0);

        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x20]),
            (0x0848_0000, vec![0u8; 0x200]), // Field root
            (0x0849_0000, vec![0u8; 0x300]), // FieldSys (depth 1 -> points to csys +0x21C and player +0x40)
            (0x084B_0000, vec![0u8; 0x200]), // True Field player entity (depth 2 at +0x40)
            (0x0850_0000, cam_sys),          // CameraSystem (quarantined)
            (0x0851_0000, cam_ctrl),         // CameraController (quarantined)
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_u32(0x0848_0000 + 0xD8, 0x0849_0000);
        ram.write_u32(0x0849_0000 + 0x40, 0x084B_0000);
        ram.write_u32(0x0849_0000 + 0x21C, 0x0850_0000);
        ram.write_u32(0x0850_0000 + 0xB0C, 0x0851_0000);
        ram.write_vec3(0x084B_0040, [369.0, 0.0, 495.0]);

        let mut sit = SituationPose {
            zone_id: 259,
            tile_x: 20.0,
            tile_y: 27.0,
            world_x: 369.0,
            world_y: 0.0,
            world_z: 495.0,
            rot: 0,
        };
        let mut tracker = FieldPosTracker::default();
        assert_eq!(tracker.poll_live_pos(&mut ram, 0, sit, 1, 1.17).unwrap().2, "Cam");
        assert!(
            tracker
                .candidates
                .iter()
                .filter(|c| !c.is_camera)
                .all(|c| c.addr < 0x0850_0000 || c.addr >= 0x0852_0000),
            "csys/cctrl addresses must NEVER enter Field candidates"
        );

        // Flat walk North: poisoned csys/cctrl move identically in XZ while real player 0x084B_0040 moves too
        ram.write_vec3(0x0850_0100, [369.0, 0.0, 477.0]);
        ram.write_vec3(0x0851_0020, [369.0, 0.0, 477.0]);
        ram.write_vec3(0x084B_0040, [369.0, 0.0, 477.0]);
        assert_eq!(tracker.poll_live_pos(&mut ram, 0, sit, 2, 1.17).unwrap().2, "Field");
        assert_eq!(tracker.locked_addr, Some(0x084B_0040));

        // On bridge: cinematic camera targets in csys/cctrl surge +18.0, real player steps to Y=4.5 -> must report Y=4.5!
        ram.write_vec3(0x0850_0100, [369.0, 18.0, 459.0]);
        ram.write_vec3(0x0851_0020, [369.0, 18.0, 459.0]);
        ram.write_vec3(0x0850_080C, [369.0, 18.0, 459.0]);
        ram.write_vec3(0x084B_0040, [369.0, 4.5, 459.0]);
        let (p_bridge, rot_north, _) = tracker.poll_live_pos(&mut ram, 0, sit, 3, 1.17).unwrap();
        assert!((p_bridge[1] - 4.5).abs() < 0.01, "expected bridge y=4.5, got {}", p_bridge[1]);
        assert_eq!(rot_north, 32768);

        // Seamless zone border transition (259 -> 260) preserves locked_addr & rot
        sit.zone_id = 260;
        sit.rot = 0;
        let (p_zone2, rot_zone2, src2) = tracker.poll_live_pos(&mut ram, 0, sit, 4, 1.17).unwrap();
        assert_eq!(src2, "Field");
        assert!((p_zone2[1] - 4.5).abs() < 0.01);
        assert_eq!(rot_zone2, rot_north);
    }

    #[test]
    fn field_pos_tracker_resets_locked_heap_addr_on_zone_warp_even_when_old_addr_stays_static() {
        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x20]),
            (0x0848_0000, vec![0u8; 0x200]),
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_vec3(0x0848_0020, [9000.0, 0.0, 10080.0]);

        let sit_r3 = SituationPose {
            zone_id: 260,
            tile_x: 500.0,
            tile_y: 560.0,
            world_x: 9000.0,
            world_y: 0.0,
            world_z: 10080.0,
            rot: 0,
        };
        let mut tracker = FieldPosTracker::default();
        assert!(tracker.poll_live_pos(&mut ram, 0, sit_r3, 1, 1.17).is_none());

        ram.write_vec3(0x0848_0020, [9018.0, 0.0, 10080.0]);
        let (p_r3, _, src) = tracker.poll_live_pos(&mut ram, 0, sit_r3, 2, 1.17).unwrap();
        assert_eq!(src, "Field");
        assert!((p_r3[0] - 9018.0).abs() < 0.01);
        assert_eq!(tracker.locked_addr, Some(0x0848_0020));

        // Warp to Santalune Forest (zone 286) while stale Route 3 address STILL holds 9018, 10080!
        let sit_forest = SituationPose {
            zone_id: 286,
            tile_x: 20.0,
            tile_y: 40.0,
            world_x: 369.0,
            world_y: 0.0,
            world_z: 729.0,
            rot: 0,
        };
        let res = tracker.poll_live_pos(&mut ram, 0, sit_forest, 3, 1.17);
        assert!(
            res.is_none(),
            "warping across zones must reset stale heap lock instead of returning old Route 3 coords"
        );
        assert!(tracker.locked_addr.is_none());

        // Seamless nearby crossing (zone changes while Situation6 stays adjacent) keeps lock intact
        ram.write_vec3(0x0848_0020, [369.0, 0.0, 729.0]);
        let _ = tracker.poll_live_pos(&mut ram, 0, sit_forest, 4, 1.17);
        ram.write_vec3(0x0848_0020, [387.0, 0.0, 729.0]);
        assert!(tracker.poll_live_pos(&mut ram, 0, sit_forest, 5, 1.17).is_some());
        let sit_adjacent = SituationPose {
            zone_id: 287,
            tile_x: 21.0,
            tile_y: 40.0,
            world_x: 387.0,
            world_y: 0.0,
            world_z: 729.0,
            rot: 0,
        };
        ram.write_vec3(0x0848_0020, [405.0, 0.0, 729.0]);
        let (p_adj, _, _) = tracker
            .poll_live_pos(&mut ram, 0, sit_adjacent, 6, 1.17)
            .expect("adjacent zone keeps lock");
        assert!((p_adj[0] - 405.0).abs() < 0.01);
    }

    #[test]
    fn field_pos_tracker_ignores_stale_prewarp_camera_and_recovers_after_warp() {
        let mut cam_sys = vec![0u8; 0xC00];
        let write_f = |b: &mut [u8], off: usize, f: f32| {
            b[off..off + 4].copy_from_slice(&f.to_le_bytes());
        };
        let dc = 0x800usize;
        // Frame 0 right after warping back to Route 3 (9000, 10080): CameraSystem still holds
        // stale Santalune Forest DrawnCamera at (369, 0, 729)!
        write_f(&mut cam_sys, dc, 369.0);
        write_f(&mut cam_sys, dc + 4, 120.0);
        write_f(&mut cam_sys, dc + 8, 849.0);
        write_f(&mut cam_sys, dc + 0x0C, 369.0);
        write_f(&mut cam_sys, dc + 0x10, 0.0);
        write_f(&mut cam_sys, dc + 0x14, 729.0);
        write_f(&mut cam_sys, dc + 0x30, 169.7);
        write_f(&mut cam_sys, dc + 0x58, 30.0);
        write_f(&mut cam_sys, dc + 0x5C, 1.17);

        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x20]),
            (0x0848_0000, vec![0u8; 0x200]),
            (0x0849_0000, vec![0u8; 0x300]),
            (0x084B_0000, vec![0u8; 0x200]),
            (0x0850_0000, cam_sys),
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_u32(0x0848_0000 + 0xD8, 0x0849_0000);
        ram.write_u32(0x0849_0000 + 0x21C, 0x0850_0000);

        let sit_r3 = SituationPose {
            zone_id: 260,
            tile_x: 500.0,
            tile_y: 560.0,
            world_x: 9000.0,
            world_y: 0.0,
            world_z: 10080.0,
            rot: 0,
        };
        let mut tracker = FieldPosTracker::default();
        // Frame 1: stale camera (369, 729) is >250u away from sit_r3 (9000, 10080) -> must be rejected
        assert!(tracker.poll_live_pos(&mut ram, 0, sit_r3, 1, 1.17).is_none());
        assert!(tracker.candidates.is_empty());

        // Route 3 actors and camera now finish spawning at (9000, 10080) before frame 11
        ram.write_u32(0x0849_0000 + 0x40, 0x084B_0000);
        ram.write_vec3(0x084B_0040, [9000.0, 0.0, 10080.0]);
        ram.write_vec3(0x0850_0800, [9000.0, 120.0, 10200.0]);
        ram.write_vec3(0x0850_080C, [9000.0, 0.0, 10080.0]);

        // Within 10 frames (frame 11), re-discovery picks up Route 3's Cam & Field actor
        let (p_cam, _, src_cam) = tracker.poll_live_pos(&mut ram, 0, sit_r3, 11, 1.17).expect("rediscovered within 10 frames");
        assert_eq!(src_cam, "Cam");
        assert!((p_cam[0] - 9000.0).abs() < 0.01);

        // Player steps West -> locks onto grounded Route 3 Field actor 0x084B_0040
        ram.write_vec3(0x084B_0040, [8982.0, 0.0, 10080.0]);
        let (p_field, _, src_field) = tracker.poll_live_pos(&mut ram, 0, sit_r3, 12, 1.17).expect("field locked");
        assert_eq!(src_field, "Field");
        assert_eq!(tracker.locked_addr, Some(0x084B_0040));
        assert!((p_field[0] - 8982.0).abs() < 0.01);

        // Now simulate locked_addr holding a drifted object while cam_probe moves >220u away
        ram.write_vec3(0x0850_080C, [9500.0, 0.0, 10080.0]);
        assert!(tracker.poll_live_pos(&mut ram, 0, sit_r3, 13, 1.17).is_none());
        assert!(tracker.locked_addr.is_none(), "drifted Field lock (>220u from cam) must self-heal");

        // Re-lock and verify reset_zone(-1) on battle exit drops stale pre-battle heap lock
        let _ = tracker.poll_live_pos(&mut ram, 0, sit_r3, 14, 1.17);
        ram.write_vec3(0x084B_0040, [9018.0, 0.0, 10080.0]);
        let _ = tracker.poll_live_pos(&mut ram, 0, sit_r3, 15, 1.17);
        assert!(tracker.locked_addr.is_some());
        tracker.reset_zone(-1);
        assert!(tracker.locked_addr.is_none());
        assert_eq!(tracker.last_zone_id, -1);
    }

    #[test]
    fn synthesizes_player_battler_from_lead_conscious_party_member() {
        let mk = |slot: usize, species: u16, hp: u16, is_egg: bool, moves: [u16; 4]| PartyMonSummary {
            slot,
            species,
            form: 0,
            gender: 0,
            friendship: 70,
            affection: 0,
            fullness: 0,
            enjoyment: 0,
            tid: 12345,
            ot_name: "Calem".to_owned(),
            ribbon_count: 0,
            nickname: format!("Mon{slot}"),
            level: 6,
            exp: 200,
            hp,
            hp_max: 21,
            held_item: 0,
            ability: 66,
            nature: 10,
            moves,
            ivs: [15; 6],
            evs: [0; 6],
            is_shiny: false,
            is_egg,
            egg_cycles: 0,
            egg_steps: 0,
            egg_steps_flame: 0,
        };
        let party = vec![
            mk(1, 16, 0, false, [16, 28, 0, 0]),    // fainted Pidgey
            mk(2, 133, 21, true, [33, 0, 0, 0]),    // Egg Eevee
            mk(3, 653, 15, false, [52, 10, 39, 336]), // conscious Fennekin
        ];
        let btl = synthesize_player_battler_from_party(&party).unwrap();
        assert_eq!(btl.species, 653);
        assert_eq!(btl.hp, 15);
        assert_eq!(btl.hp_max, 21);
        assert_eq!(btl.moves.len(), 4);
        assert_eq!(btl.moves[0].id, 52);
        assert_eq!(btl.moves[0].pp_max, 0);
    }

    #[test]
    fn select_best_player_battler_rejects_enemy_with_shared_party_species() {
        let mk = |slot: usize, species: u16, hp: u16, hp_max: u16, moves: [u16; 4]| PartyMonSummary {
            slot,
            species,
            form: 0,
            gender: 0,
            friendship: 70,
            affection: 0,
            fullness: 0,
            enjoyment: 0,
            tid: 12345,
            ot_name: "Steve".to_owned(),
            ribbon_count: 0,
            nickname: format!("Mon{slot}"),
            level: 7,
            exp: 300,
            hp,
            hp_max,
            held_item: 0,
            ability: 67,
            nature: 0,
            moves,
            ivs: [15; 6],
            evs: [0; 6],
            is_shiny: false,
            is_egg: false,
            egg_cycles: 0,
            egg_steps: 0,
            egg_steps_flame: 0,
        };
        // Player lead Froakie (#656) + benched Scatterbug (#664) in slot 3 (index 2)
        let party = vec![
            mk(1, 656, 8, 24, [1, 45, 145, 98]),
            mk(2, 661, 20, 20, [33, 45, 64, 0]),
            mk(3, 664, 18, 18, [33, 81, 0, 0]),
        ];
        // Enemy Wild Scatterbug Lv.3 (orig_slot=0) appears first in fallback scan!
        let enemy_scatterbug = LivePlayerBattler {
            species: 664,
            hp: 15,
            hp_max: 15,
            ability: 19,
            moves: vec![
                LiveBattleMove { id: 33, pp: 35, pp_max: 35 },
                LiveBattleMove { id: 81, pp: 40, pp_max: 40 },
            ],
        };
        let bench_scatterbug = LivePlayerBattler {
            species: 664,
            hp: 18,
            hp_max: 18,
            ability: 19,
            moves: vec![
                LiveBattleMove { id: 33, pp: 35, pp_max: 35 },
                LiveBattleMove { id: 81, pp: 40, pp_max: 40 },
            ],
        };
        let lead_froakie = LivePlayerBattler {
            species: 656,
            hp: 8,
            hp_max: 24,
            ability: 67,
            moves: vec![
                LiveBattleMove { id: 1, pp: 35, pp_max: 35 },
                LiveBattleMove { id: 45, pp: 40, pp_max: 40 },
                LiveBattleMove { id: 145, pp: 30, pp_max: 30 },
                LiveBattleMove { id: 98, pp: 30, pp_max: 30 },
            ],
        };
        let candidates = vec![
            (enemy_scatterbug, 0u8, true),
            (bench_scatterbug.clone(), 2u8, false),
            (lead_froakie.clone(), 0u8, false),
        ];
        // Fallback selects lead Froakie (never wild Scatterbug or bench Scatterbug)
        let selected = select_best_player_battler(None, &candidates, &party).unwrap();
        assert_eq!(selected, lead_froakie);

        // When BattleHook provides authoritative active BtlPoke* (e.g. switched to Scatterbug in slot index 2), it wins
        let switched =
            select_best_player_battler(Some((bench_scatterbug.clone(), 2)), &candidates, &party)
                .unwrap();
        assert_eq!(switched, bench_scatterbug);

        // Even if direct_hook_btl were polluted with a wild enemy BtlPoke (e.g. Wild Zigzagoon Lv.3
        // or Wild Scatterbug Lv.3 at orig_slot=0, or even colliding hp_max=24), party cross-check
        // rejects it and selects Froakie's moves!
        let wild_zigzagoon = LivePlayerBattler {
            species: 263,
            hp: 16,
            hp_max: 24, // intentionally collides with Froakie's hp_max=24!
            ability: 53,
            moves: vec![
                LiveBattleMove { id: 33, pp: 35, pp_max: 35 }, // Tackle
                LiveBattleMove { id: 45, pp: 40, pp_max: 40 }, // Growl
            ],
        };
        let rejected_zig =
            select_best_player_battler(Some((wild_zigzagoon.clone(), 0)), &candidates, &party)
                .unwrap();
        assert_eq!(rejected_zig, lead_froakie);

        // Enemy BtlPoke ids (12..=17 = Client 1, 18..=23 = Client 3) & Allies (6..=11) MUST
        // be rejected unconditionally even if party is empty!
        assert!(!is_valid_direct_player_battler(&wild_zigzagoon, 12, &[]));
        assert!(!is_valid_direct_player_battler(&wild_zigzagoon, 6, &[]));
        assert!(is_valid_direct_player_battler(&lead_froakie, 0, &[]));

        // Mid-battle level-up (+2 HP) must still accept the player's own Froakie
        let mut leveled_froakie = lead_froakie.clone();
        leveled_froakie.hp_max = 26;
        leveled_froakie.hp = 10;
        assert!(is_valid_direct_player_battler(&leveled_froakie, 0, &party));
        assert_eq!(
            select_best_player_battler(Some((wild_zigzagoon.clone(), 12)), &candidates, &[]),
            None
        );

        // Ditto (#132) Transformed into Wild Zigzagoon keeps Ditto's orig_slot & hp_max -> accepted!
        let mut ditto_party = party.clone();
        ditto_party[0] = mk(1, 132, 24, 24, [144, 0, 0, 0]);
        let transformed_ditto =
            select_best_player_battler(Some((wild_zigzagoon.clone(), 0)), &[], &ditto_party)
                .unwrap();
        assert_eq!(transformed_ditto, wild_zigzagoon);

        // If Froakie in slot 0 is fainted (hp=0) in live BtlPoke fallback scan while bench_scatterbug
        // in slot 2 is alive (hp>0), fallback prefers alive switched-in bench_scatterbug!
        let fainted_froakie = LivePlayerBattler {
            hp: 0,
            ..lead_froakie.clone()
        };
        let faint_switch_candidates = vec![
            (fainted_froakie, 0u8, false),
            (bench_scatterbug.clone(), 2u8, true),
        ];
        let after_ko =
            select_best_player_battler(None, &faint_switch_candidates, &party).unwrap();
        assert_eq!(after_ko, bench_scatterbug);
    }

    #[test]
    fn add_and_consume_pouch_slots_roundtrips_cleanly() {
        let mut pouch = vec![0u8; ITEMS_POUCH_LEN];
        assert!(add_item_to_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS, 17, 3));
        assert!(add_item_to_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS, 4, 5));
        assert!(add_item_to_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS, 17, 2));
        let parsed = parse_pouch_slice(&pouch, ITEMS_POUCH_SLOTS).unwrap();
        assert_eq!(
            parsed,
            vec![
                LiveBagItem { id: 17, qty: 5 },
                LiveBagItem { id: 4, qty: 5 },
            ]
        );
        assert_eq!(
            consume_item_from_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS, 17),
            Some(4)
        );
        for _ in 0..4 {
            consume_item_from_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS, 17);
        }
        let parsed2 = parse_pouch_slice(&pouch, ITEMS_POUCH_SLOTS).unwrap();
        assert_eq!(parsed2, vec![LiveBagItem { id: 4, qty: 5 }]);
    }

    #[test]
    fn pin_and_sort_pouch_slots_work_cleanly() {
        let mut pouch = vec![0u8; ITEMS_POUCH_LEN];
        assert!(add_item_to_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS, 79, 2)); // Repel
        assert!(add_item_to_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS, 17, 4)); // Potion
        assert!(add_item_to_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS, 4, 8));  // Poke Ball

        assert_eq!(pin_item_first_in_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS, 4), Some(8));
        assert_eq!(
            parse_pouch_slice(&pouch, ITEMS_POUCH_SLOTS).unwrap(),
            vec![
                LiveBagItem { id: 4, qty: 8 },
                LiveBagItem { id: 79, qty: 2 },
                LiveBagItem { id: 17, qty: 4 },
            ]
        );

        let count = sort_pouch_slots(&mut pouch, ITEMS_POUCH_SLOTS);
        assert_eq!(count, 3);
        assert_eq!(
            parse_pouch_slice(&pouch, ITEMS_POUCH_SLOTS).unwrap(),
            vec![
                LiveBagItem { id: 4, qty: 8 },
                LiveBagItem { id: 17, qty: 4 },
                LiveBagItem { id: 79, qty: 2 },
            ]
        );
    }

    #[test]
    fn locate_item_info_select_finds_adjacent_block_and_rejects_corrupt() {
        let base = SAVE_ITEM_SCAN_START_V15;
        let mut ram = vec![0u8; 0x300];
        let ii_off = 0x1F0usize;
        let gt_off = ii_off + ITEM_INFO_BLOCK_LEN + 4; // 4-byte vtable before both
        ram[ii_off - 4..ii_off].copy_from_slice(&0x0045_1200u32.to_le_bytes());
        // SelectItems (slots UP, RIGHT, DOWN, LEFT)
        ram[ii_off + 10..ii_off + 12].copy_from_slice(&450u16.to_le_bytes());
        ram[ii_off + 12..ii_off + 14].copy_from_slice(&442u16.to_le_bytes());
        ram[ii_off + 20..ii_off + 22].copy_from_slice(&17u16.to_le_bytes());
        // GameTime6 vtable + timestamp
        ram[gt_off - 4..gt_off].copy_from_slice(&0x0045_1240u32.to_le_bytes());
        ram[gt_off + 0x04..gt_off + 0x08].copy_from_slice(&2026u32.to_le_bytes());
        ram[gt_off + 0x08] = 12;
        ram[gt_off + 0x09] = 9;
        ram[gt_off + 0x0A] = 3;
        ram[gt_off + 0x0B] = 16;
        ram[gt_off + 0x0C] = 25;
        ram[gt_off + 0x0D] = 40;
        ram[gt_off + 0x18..gt_off + 0x1C].copy_from_slice(&1234u32.to_le_bytes());

        assert_eq!(
            locate_item_info_select_in_slice(base, &ram),
            Some((base + ii_off as u32 + 10, base + gt_off as u32))
        );

        // Corrupt year -> rejected
        ram[gt_off + 0x04..gt_off + 0x08].copy_from_slice(&1995u32.to_le_bytes());
        assert_eq!(locate_item_info_select_in_slice(base, &ram), None);
    }

    #[test]
    fn config_save6_merge_and_validation() {
        assert!(looks_like_config_save6(0x0000_0002));
        assert!(looks_like_config_save6(0x0000_CE0E));
        // talkSpeed=3 invalid
        assert!(!looks_like_config_save6(0x0000_0003));
        // battleBG=15 invalid
        assert!(!looks_like_config_save6(15 << 8));
        // buttonMode=3 invalid
        assert!(!looks_like_config_save6(3 << 13));
        // upper bits >= 19 non-zero invalid
        assert!(!looks_like_config_save6(1 << 19));

        // Preserve unknown bits 4..7 and 16..31 while clamping editable fields
        let current = 0x0005_00B2u32; // talk=2, unk4..7=0xB, unk16..18=5
        let requested = 0xFFFF_FFFFu32; // talk=3->clamped 2, anim=1, style=1, bg=31->14, btn=3->2, forced=1
        let merged = merge_config_save6(current, requested);
        assert_eq!(merged & 0xF, 0b1110);
        assert_eq!((merged >> 4) & 0xF, 0xB);
        assert_eq!((merged >> 8) & 0x1F, 14);
        assert_eq!((merged >> 13) & 0x3, 2);
        assert_eq!((merged >> 15) & 0x1, 1);
        assert_eq!(merged >> 16, 5);
    }

    #[test]
    fn zukan_sets_parse_caught_foreign_and_multiregion_seen() {
        let mut zukan = vec![0u8; ZUKAN_LIVE_FULL_LEN];
        // Caught: #1 (byte 0 bit 0) and #653 Fennekin (idx=652 => byte 81 bit 4)
        zukan[ZUKAN_LIVE_OWNED_OFF] |= 1 << 0;
        zukan[ZUKAN_LIVE_OWNED_OFF + (652 >> 3)] |= 1 << (652 & 7);
        // Foreign-only transferred Gen 5 Pokémon: #497 Serperior (idx=496)
        zukan[ZUKAN_LIVE_FOREIGN_OFF + (496 >> 3)] |= 1 << (496 & 7);
        // Seen only in region 2 (Female / Shiny): #16 Pidgey (idx=15 => byte 1 bit 7)
        let r2 = ZUKAN_LIVE_SEEN_OFF + 2 * 0x60;
        zukan[r2 + (15 >> 3)] |= 1 << (15 & 7);

        let (caught, seen) = parse_zukan_sets_slice(&zukan);
        assert_eq!(caught, vec![1, 497, 653]);
        assert_eq!(seen, vec![1, 16, 497, 653]);
    }

    #[test]
    fn parse_enemy_btlpoke_slice_extracts_live_types_ability_and_form() {
        let mut buf = [0u8; BTL_POKE_SIZE];
        buf[0x0C..0x0E].copy_from_slice(&667u16.to_le_bytes()); // Litleo (#667)
        buf[0x0E..0x10].copy_from_slice(&28u16.to_le_bytes());
        buf[0x10..0x12].copy_from_slice(&14u16.to_le_bytes());
        buf[0x16..0x18].copy_from_slice(&79u16.to_le_bytes()); // Rivalry
        buf[0x18] = 7;
        buf[0x19] = 12;
        buf[0x100] = 9; // Fire
        buf[0x101] = 0; // Normal
        buf[0x102] = 18; // NULL
        buf[0x14E..0x150].copy_from_slice(&153u16.to_le_bytes()); // Moxie (live ability)
        buf[0x153] = 0x42; // form 2 + bits

        let enemy = parse_enemy_btlpoke_slice(&buf, None).expect("valid enemy BtlPoke");
        assert_eq!(enemy.species, 667);
        assert_eq!(enemy.form, 2);
        assert_eq!(enemy.level, 7);
        assert_eq!((enemy.hp, enemy.hp_max), (14, 28));
        assert_eq!(enemy.ability, 153);
        assert_eq!((enemy.type1, enemy.type2, enemy.type3), (Some(9), Some(0), None));
        assert!(!enemy.is_shiny);
        assert_eq!(
            crate::pokexy_types::defensive_multiplier_ex(
                10,
                145,
                67,
                enemy.type1.unwrap(),
                enemy.type2,
                enemy.type3,
                enemy.ability,
                false,
            ),
            2.0
        );

        // Forest's Curse adds Grass (11) as live type3 -> Water Bubble becomes 1.0x
        buf[0x102] = 11;
        let cursed = parse_enemy_btlpoke_slice(&buf, None).expect("enemy with type3");
        assert_eq!(cursed.type3, Some(11));
        assert_eq!(
            crate::pokexy_types::defensive_multiplier_ex(
                10,
                145,
                67,
                cursed.type1.unwrap(),
                cursed.type2,
                cursed.type3,
                cursed.ability,
                false,
            ),
            1.0
        );
    }

    #[test]
    fn live_player_pose_fast_exposes_subtile_pose_and_clears_cleanly() {
        *LIVE_POSE.write().unwrap_or_else(|e| e.into_inner()) = Some(SituationPose {
            zone_id: 210,
            rot: 16384,
            world_x: 9012.5,
            world_y: 74.0,
            world_z: 10091.25,
            tile_x: 500.1944,
            tile_y: 560.125,
        });
        LIVE_POS_SRC.store(encode_pos_src("Field"), Ordering::Release);

        let fast = live_player_pose_fast().expect("fast pose populated");
        assert!((fast[0] - 500.1944).abs() < 1e-4);
        assert!((fast[1] - 560.125).abs() < 1e-4);
        assert_eq!(fast[2] as u16, 16384);
        assert_eq!(fast[3] as u16, 210);
        assert_eq!(fast[4] as u8, 3);

        clear_live_zone();
        assert!(live_player_pose_fast().is_none());
        assert_eq!(LIVE_POS_SRC.load(Ordering::Acquire), 0);
    }

    #[test]
    fn reads_live_field_npcs_with_pos_facing_and_visibility_filtering() {
        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x10]),
            (0x0848_0000, vec![0u8; 0x100]), // field_root
            (0x0849_0000, vec![0u8; 0x900]), // fsys
            (0x084A_0000, vec![0u8; 0x1500]), // field_map
            (0x084B_0000, vec![0u8; 5 * 0xAA8]), // mm_arr (5 slots)
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_u32(0x0848_0000 + 0xD8, 0x0849_0000);
        ram.write_u32(0x0849_0000 + 0x8AC, 0x084A_0000);
        ram.write_u32(0x084A_0000 + 0x1490, 0x084B_0000);
        // mm_cnt = 5 at +0x1494
        ram.write_u32(0x084A_0000 + 0x1494, 5);

        let write_u16 = |r: &mut MockRam, addr: u32, v: u16| {
            for (base, buf) in &mut r.0 {
                if addr >= *base && (addr - *base) as usize + 2 <= buf.len() {
                    let off = (addr - *base) as usize;
                    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
                    return;
                }
            }
        };

        // Slot 0 (player): must always be skipped even with valid flags
        let m0 = 0x084B_0000u32;
        ram.write_u32(m0 + 0x8AC, 0x084A_0000);
        ram.write_u32(m0 + 0x04, 1);
        write_u16(&mut ram, m0 + 0x0C, 0xFFFF);
        write_u16(&mut ram, m0 + 0x10, 1);
        ram.write_vec3(m0 + 0x114, [99.0, 0.0, 189.0]);

        // Slot 1: visible NPC facing East (+X) at tile (12.0, 8.0) -> world (225.0, 0, 153.0)
        let m1 = 0x084B_0000u32 + 0xAA8;
        ram.write_u32(m1 + 0x8AC, 0x084A_0000);
        ram.write_u32(m1 + 0x04, 1);
        ram.write_u32(m1 + 0x08, 0);
        write_u16(&mut ram, m1 + 0x0C, 7);
        write_u16(&mut ram, m1 + 0x0E, 142);
        write_u16(&mut ram, m1 + 0x10, 42);
        ram.write_vec3(m1 + 0x1C, [1.0, 0.0, 0.0]);
        ram.write_vec3(m1 + 0x114, [12.0 * 18.0 + 9.0, 0.0, 8.0 * 18.0 + 9.0]);

        // Slot 2: vanished/hidden Trainer (flags1 bit 4 = 0x10) facing North (-Z) using +0x28
        let m2 = 0x084B_0000u32 + 2 * 0xAA8;
        ram.write_u32(m2 + 0x8AC, 0x084A_0000);
        ram.write_u32(m2 + 0x04, 1);
        ram.write_u32(m2 + 0x08, 0x10);
        write_u16(&mut ram, m2 + 0x0C, 15);
        write_u16(&mut ram, m2 + 0x0E, 142);
        write_u16(&mut ram, m2 + 0x10, 88);
        ram.write_vec3(m2 + 0x1C, [0.0, 0.0, 0.0]);
        ram.write_vec3(m2 + 0x28, [0.0, 0.0, -1.0]);
        ram.write_vec3(m2 + 0x114, [5.5 * 18.0 + 9.0, 0.0, 3.0 * 18.0 + 9.0]);

        // Slot 3: inactive slot (flags0 bit 0 == 0) -> skipped
        let m3 = 0x084B_0000u32 + 3 * 0xAA8;
        ram.write_u32(m3 + 0x8AC, 0x084A_0000);
        ram.write_u32(m3 + 0x04, 0);
        write_u16(&mut ram, m3 + 0x0C, 99);
        write_u16(&mut ram, m3 + 0x0E, 142);
        write_u16(&mut ram, m3 + 0x10, 50);

        // Slot 4: diagonal NE facing vector (1, 0, -1) -> 45 deg
        let m4 = 0x084B_0000u32 + 4 * 0xAA8;
        ram.write_u32(m4 + 0x8AC, 0x084A_0000);
        ram.write_u32(m4 + 0x04, 1);
        write_u16(&mut ram, m4 + 0x0C, 21);
        write_u16(&mut ram, m4 + 0x0E, 142);
        write_u16(&mut ram, m4 + 0x10, 64);
        ram.write_vec3(m4 + 0x1C, [1.0, 0.0, -1.0]);
        ram.write_vec3(m4 + 0x114, [1.0 * 18.0 + 9.0, 0.0, 2.0 * 18.0 + 9.0]);

        let npcs = read_live_field_npcs(&mut ram, 0, 0, Some(142));
        assert_eq!(npcs.len(), 3);
        assert_eq!(npcs[0].entity_id, 7);
        assert_eq!(npcs[0].model_id, 42);
        assert!((npcs[0].tile_x - 12.0).abs() < 1e-4);
        assert!((npcs[0].tile_y - 8.0).abs() < 1e-4);
        assert!((npcs[0].facing_deg - 90.0).abs() < 1e-3);
        assert!(npcs[0].visible);

        assert_eq!(npcs[1].entity_id, 15);
        assert!(!npcs[1].visible);
        assert!(npcs[1].facing_deg < 1e-3 || (npcs[1].facing_deg - 360.0).abs() < 1e-3);

        assert_eq!(npcs[2].entity_id, 21);
        assert!((npcs[2].facing_deg - 45.0).abs() < 1e-3);

        // Verify high 3DS heap addresses (>= 0x0E00_0000) & direct hook_field_map (when FIELD_ROOT_ADDR == 0)
        let mut high_ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x10]),
            (0x1480_0000, vec![0u8; 0x1500]), // high heap FieldMap
            (0x1490_0000, vec![0u8; 2 * 0xAA8]), // high heap mm_arr
        ]);
        high_ram.write_u32(0x1480_0000 + 0x1490, 0x1490_0000);
        high_ram.write_u32(0x1480_0000 + 0x1494, 2);
        let hm1 = 0x1490_0000u32 + 0xAA8;
        high_ram.write_u32(hm1 + 0x8AC, 0x1480_0000);
        high_ram.write_u32(hm1 + 0x04, 1);
        write_u16(&mut high_ram, hm1 + 0x0C, 33);
        write_u16(&mut high_ram, hm1 + 0x0E, 142);
        write_u16(&mut high_ram, hm1 + 0x10, 125);
        high_ram.write_vec3(hm1 + 0x1C, [0.0, 0.0, 1.0]);
        high_ram.write_vec3(hm1 + 0x114, [20.0 * 18.0 + 9.0, 0.0, 14.0 * 18.0 + 9.0]);
        let high_npcs = read_live_field_npcs(&mut high_ram, 0, 0x1480_0000, Some(142));
        assert_eq!(high_npcs.len(), 1);
        assert_eq!(high_npcs[0].entity_id, 33);
        assert!((high_npcs[0].tile_x - 20.0).abs() < 1e-4);
        assert!((high_npcs[0].tile_y - 14.0).abs() < 1e-4);
        assert!((high_npcs[0].facing_deg - 180.0).abs() < 1e-3);

        // Multi-zone seamless collision test (Santalune City 53 vs Route 3 260, both entity_id 0)
        // plus live +0xE8 PosStruct & +0x28 Dir overriding stale +0x114 / +0x1C when flags0 bit 3 is set
        let mut mz_ram = MockRam(vec![
            (0x1480_0000, vec![0u8; 0x1500]),
            (0x1490_0000, vec![0u8; 3 * 0xAA8]),
        ]);
        mz_ram.write_u32(0x1480_0000 + 0x1490, 0x1490_0000);
        mz_ram.write_u32(0x1480_0000 + 0x1494, 3);
        // Slot 0: Santalune City (zone 53), entity_id 0, model 0x0028 at (485, 579)
        let s0 = 0x1490_0000u32;
        mz_ram.write_u32(s0 + 0x8AC, 0x1480_0000);
        mz_ram.write_u32(s0 + 0x04, 1);
        write_u16(&mut mz_ram, s0 + 0x0C, 0);
        write_u16(&mut mz_ram, s0 + 0x0E, 53);
        write_u16(&mut mz_ram, s0 + 0x10, 0x0028);
        mz_ram.write_vec3(s0 + 0x28, [0.0, 0.0, 1.0]);
        mz_ram.write_vec3(s0 + 0xEC, [485.0 * 18.0 + 9.0, 0.0, 579.0 * 18.0 + 9.0]);
        // Slot 1: Route 3 (zone 260), entity_id 0, model 0x0028, flags0 = 1 | 8
        // Stale +0x114 = (487, 607), Stale +0x1C = North (0, 0, -1), Live +0xEC = (486, 607), Live +0x28 = East (1, 0, 0)
        let s1 = 0x1490_0000u32 + 0xAA8;
        mz_ram.write_u32(s1 + 0x8AC, 0x1480_0000);
        mz_ram.write_u32(s1 + 0x04, 1 | 8);
        write_u16(&mut mz_ram, s1 + 0x0C, 0);
        write_u16(&mut mz_ram, s1 + 0x0E, 260);
        write_u16(&mut mz_ram, s1 + 0x10, 0x0028);
        mz_ram.write_vec3(s1 + 0x1C, [0.0, 0.0, -1.0]);
        mz_ram.write_vec3(s1 + 0x28, [1.0, 0.0, 0.0]);
        mz_ram.write_vec3(s1 + 0xEC, [486.0 * 18.0 + 9.0, 0.0, 607.0 * 18.0 + 9.0]);
        mz_ram.write_vec3(s1 + 0x114, [487.0 * 18.0 + 9.0, 0.0, 607.0 * 18.0 + 9.0]);
        // Slot 2: player (entity_id 0xFF) -> skipped
        let s2 = 0x1490_0000u32 + 2 * 0xAA8;
        mz_ram.write_u32(s2 + 0x8AC, 0x1480_0000);
        mz_ram.write_u32(s2 + 0x04, 1);
        write_u16(&mut mz_ram, s2 + 0x0C, 0xFF);
        write_u16(&mut mz_ram, s2 + 0x0E, 260);
        write_u16(&mut mz_ram, s2 + 0x10, 1);

        let r3 = read_live_field_npcs(&mut mz_ram, 0, 0x1480_0000, Some(260));
        assert_eq!(r3.len(), 1);
        assert_eq!(r3[0].entity_id, 0);
        assert!((r3[0].tile_x - 486.0).abs() < 1e-4);
        assert!((r3[0].tile_y - 607.0).abs() < 1e-4);
        assert!((r3[0].facing_deg - 90.0).abs() < 1e-3);

        let sc = read_live_field_npcs(&mut mz_ram, 0, 0x1480_0000, Some(53));
        assert_eq!(sc.len(), 1);
        assert!((sc[0].tile_x - 485.0).abs() < 1e-4);
        assert!((sc[0].tile_y - 579.0).abs() < 1e-4);

        // Verify live_field_npcs_fast packs 6 floats/actor and enforces zone filter
        *LIVE_NPCS.write().unwrap_or_else(|e| e.into_inner()) = (142, npcs);
        let mut out = [0.0f32; 24];
        assert_eq!(live_field_npcs_fast(999, &mut out), 0);
        assert_eq!(live_field_npcs_fast(142, &mut out), 3);
        assert_eq!(out[0] as u16, 7);
        assert_eq!(out[1] as u16, 42);
        assert!((out[2] - 12.0).abs() < 1e-4);
        assert!((out[3] - 8.0).abs() < 1e-4);
        assert!((out[4] - 90.0).abs() < 1e-3);
        assert_eq!(out[5], 1.0);
        assert_eq!(out[11], 0.0); // slot 2 vanished
        assert!(any_live_npc_within(142, 12.0 * 18.0 + 9.0, 8.0 * 18.0 + 9.0, 14.5));
        assert!(!any_live_npc_within(142, 50.0 * 18.0 + 9.0, 50.0 * 18.0 + 9.0, 14.5));
        assert!(!any_live_npc_within(999, 12.0 * 18.0 + 9.0, 8.0 * 18.0 + 9.0, 14.5));
        clear_live_zone();
    }

    #[test]
    fn reads_live_event_flags_and_checks_trainer_defeated_bits() {
        clear_live_zone();
        let mut ram = MockRam(vec![
            (0x1480_0000, vec![0u8; 0x1500]), // field_map
            (0x1482_0000, vec![0u8; 0x10]),   // [field_map + 0x04]
            (0x1484_0000, vec![0u8; 0x14000]), // GameData
            (0x1490_0000, vec![0u8; 0xAA8]),   // dummy mm_arr
        ]);
        ram.write_u32(0x1480_0000 + 0x1490, 0x1490_0000);
        ram.write_u32(0x1480_0000 + 0x1494, 1);
        ram.write_u32(0x1480_0000 + 0x04, 0x1482_0000);
        ram.write_u32(0x1482_0000, 0x1484_0000);

        let flags_addr = 0x1484_0000u32 + 0x13148 + 0x2F4;
        // Mark trainer_id 49 (script 3049) & 404 (script 5404) defeated: flag = 1740 + trainer_id
        for tr_id in [49u16, 404u16] {
            let f = (TRAINER_DEFEATED_FLAG_BASE + tr_id) as usize;
            let byte_addr = flags_addr + (f >> 3) as u32;
            let mut cur_byte = ram.read_u8_checked(byte_addr).unwrap_or(0);
            cur_byte |= 1u8 << (f & 7);
            for (base, buf) in &mut ram.0 {
                if byte_addr >= *base && ((byte_addr - *base) as usize) < buf.len() {
                    buf[(byte_addr - *base) as usize] = cur_byte;
                }
            }
        }

        let flags = read_live_event_flags(&mut ram, 0, 0x1480_0000).expect("read flags");
        assert!(is_trainer_defeated_in_flags(&flags, 49));
        assert!(is_trainer_defeated_in_flags(&flags, 404));
        assert!(!is_trainer_defeated_in_flags(&flags, 48));
        assert!(!is_trainer_defeated_in_flags(&flags, 0));
        assert!(!is_trainer_defeated_in_flags(&flags, MAX_TRAINER_FLAG_ID + 1));

        *LIVE_EVENT_FLAGS.write().unwrap_or_else(|e| e.into_inner()) = Some(flags);
        let mut out = [0u8; EVENT_FLAGS_LEN];
        assert!(live_event_flags_fast(&mut out));
        assert!(is_trainer_defeated_in_flags(&out, 49));
        clear_live_zone();
        assert!(!live_event_flags_fast(&mut out));
    }

    #[test]
    fn locates_permuted_live_poke_party_and_validates_accessors() {
        let party_base = PARTY_BASE_ADDR;
        let mut ram = MockRam(vec![
            (party_base - 0x200, vec![0u8; 0x1000]),
            (0x0850_0000, vec![0u8; 0x1000]), // heap wrappers + accessors
        ]);
        let party_addr = party_base - 0x100;
        let perm = [2u32, 0, 5, 1, 4, 3];
        for (i, &k) in perm.iter().enumerate() {
            let wrapper = 0x0850_0000 + (i as u32) * 0x40;
            let acc = 0x0850_0200 + (i as u32) * 0x40;
            let core = party_base + k * STRIDE_PARTY_RAM;
            let calc = core + 0x158;
            ram.write_u32(party_addr + (i as u32) * 4, wrapper);
            ram.write_u32(wrapper, 0x0059_8A50);
            ram.write_u32(wrapper + 0x04, core);
            ram.write_u32(wrapper + 0x08, calc);
            ram.write_u32(wrapper + 0x0C, acc);
            ram.write_u32(acc + 0x04, calc);
            ram.write_u32(acc + 0x08, core);
            ram.write_u32(acc + 0x0C, 1); // is_encrypted=1, is_fast_mode=0
        }
        // member_count = 3, lead_idx = 0 at +0x18/+0x19
        ram.write_u32(party_addr + 0x18, 0x0000_0003);

        LIVE_POKE_PARTY_ADDR.store(0, Ordering::Release);
        let found = locate_live_poke_party(&mut ram, 0, false).expect("located PokeParty");
        assert_eq!(found.party_addr, party_addr);
        assert_eq!(found.member_count, 3);
        assert_eq!(found.lead_idx, 0);
        for (i, &k) in perm.iter().enumerate() {
            assert_eq!(found.slots[i].core_addr, party_base + k * STRIDE_PARTY_RAM);
            assert_eq!(found.slots[i].calc_addr, found.slots[i].core_addr + 0x158);
        }
        clear_live_zone();
    }

    #[test]
    fn reads_player_move_model_cardinal_facing_and_manages_cache() {
        let mut ram = MockRam(vec![
            (0x1480_0000, vec![0u8; 0x2000]),
            (0x1490_0000, vec![0u8; 4 * 0xAA8]),
        ]);
        let write_u16_local = |r: &mut MockRam, addr: u32, v: u16| {
            let b = v.to_le_bytes();
            r.write_u32(
                addr & !3,
                if (addr & 2) == 0 {
                    u32::from_le_bytes([b[0], b[1], 0, 0])
                } else {
                    u32::from_le_bytes([0, 0, b[0], b[1]])
                },
            );
        };
        ram.write_u32(0x1480_1490, 0x1490_0000);
        write_u16_local(&mut ram, 0x1480_1494, 3);
        // Slot 0: NPC (entity_id 1)
        let s0 = 0x1490_0000u32;
        ram.write_u32(s0 + 0x8AC, 0x1480_0000);
        ram.write_u32(s0 + 0x04, 1);
        write_u16_local(&mut ram, s0 + 0x0C, 1);
        ram.write_vec3(s0 + 0x28, [0.0, 0.0, 1.0]);

        // Slot 1: Player (entity_id 0xFF)
        let s1 = 0x1490_0000u32 + 0xAA8;
        ram.write_u32(s1 + 0x8AC, 0x1480_0000);
        ram.write_u32(s1 + 0x04, 1);
        write_u16_local(&mut ram, s1 + 0x0C, 0xFF);

        let mut cached = None;
        for &(vec, expected_rot) in &[
            ([0.0f32, 0.0, 1.0], 0u16),      // South (+Z)
            ([1.0f32, 0.0, 0.0], 16384u16),  // East (+X)
            ([0.0f32, 0.0, -1.0], 32768u16), // North (-Z)
            ([-1.0f32, 0.0, 0.0], 49152u16), // West (-X)
        ] {
            ram.write_vec3(s1 + 0x28, vec);
            let rot = read_player_move_model_rot(&mut ram, 0, 0x1480_0000, &mut cached)
                .expect("player rot");
            assert_eq!(rot, expected_rot, "vec={vec:?}");
            assert_eq!(cached, Some(s1));
        }

        // +0x1C fallback when +0x28 is zeroed
        ram.write_vec3(s1 + 0x28, [0.0, 0.0, 0.0]);
        ram.write_vec3(s1 + 0x1C, [1.0, 0.0, 0.0]);
        assert_eq!(
            read_player_move_model_rot(&mut ram, 0, 0x1480_0000, &mut cached),
            Some(16384)
        );

        // Cache invalidation & re-discovery when player moves to Slot 2
        ram.write_u32(s1 + 0x04, 0);
        let s2 = 0x1490_0000u32 + 2 * 0xAA8;
        ram.write_u32(s2 + 0x8AC, 0x1480_0000);
        ram.write_u32(s2 + 0x04, 1);
        write_u16_local(&mut ram, s2 + 0x0C, 0xFF);
        ram.write_vec3(s2 + 0x28, [0.0, 0.0, -1.0]);
        assert_eq!(
            read_player_move_model_rot(&mut ram, 0, 0x1480_0000, &mut cached),
            Some(32768)
        );
        assert_eq!(cached, Some(s2));

        // Direct player feet position from +0xEC (pos_mode==0), +0x114 Y override, and +0x114 fallback
        write_u16_local(&mut ram, s2 + 0xE8, 0);
        ram.write_vec3(s2 + 0xEC, [1719.0, 44.0, 2889.0]);
        ram.write_vec3(s2 + 0x114, [1719.0, 44.0, 2889.0]);
        assert_eq!(
            read_player_move_model_state(&mut ram, 0, 0x1480_0000, &mut cached),
            Some((Some([1719.0, 44.0, 2889.0]), Some(32768)))
        );

        // If +0xEC has zero Y while +0x114 carries true step/stair elevation, keep +0x114.y
        ram.write_vec3(s2 + 0xEC, [1719.0, 0.0, 2889.0]);
        assert_eq!(
            read_player_move_model_state(&mut ram, 0, 0x1480_0000, &mut cached),
            Some((Some([1719.0, 44.0, 2889.0]), Some(32768)))
        );

        // If pos_mode != 0, fall back to +0x114 directly
        write_u16_local(&mut ram, s2 + 0xE8, 1);
        assert_eq!(
            read_player_move_model_state(&mut ram, 0, 0x1480_0000, &mut cached),
            Some((Some([1719.0, 44.0, 2889.0]), Some(32768)))
        );
    }

    #[test]
    fn ground_adjusted_y_bias_ignores_stair_offset_and_keeps_head_debias() {
        // Exiting Santalune Gym: player stands on y=44 stairs while Situation6 reports flat street y=36.
        // Map terrain ground height at stairs is ~44 -> zero bogus y_bias!
        let (y_err, y_bias) = ground_adjusted_y_bias(44.0, 36.0, Some(44.0), false);
        assert!(y_err < 0.01);
        assert_eq!(y_bias, 0.0);

        // Elevated head/look-at actor at y=28 while map ground is y=10 -> retains y_bias=18.
        let (y_err2, y_bias2) = ground_adjusted_y_bias(28.0, 10.0, Some(10.0), false);
        assert!((y_err2 - 18.0).abs() < 0.01);
        assert!((y_bias2 - 18.0).abs() < 0.01);
    }

    #[test]
    fn lumiose_rail_map_overrides_bogus_sit6_with_field_move_model_and_distant_camera() {
        clear_live_zone();
        let write_u16 = |r: &mut MockRam, addr: u32, v: u16| {
            let b = v.to_le_bytes();
            r.write_u32(
                addr & !3,
                if (addr & 2) == 0 {
                    u32::from_le_bytes([b[0], b[1], 0, 0])
                } else {
                    u32::from_le_bytes([0, 0, b[0], b[1]])
                },
            );
        };
        let mut cam_sys = vec![0u8; 0xC00];
        let write_f = |b: &mut [u8], off: usize, f: f32| {
            b[off..off + 4].copy_from_slice(&f.to_le_bytes());
        };
        // Lumiose South Blvd real world position far from bogus rail Situation6 (9, 0, 189)
        let real_pos = [2250.0f32, 0.0, 3600.0];
        let dc = 0x800usize;
        write_f(&mut cam_sys, dc, real_pos[0]);
        write_f(&mut cam_sys, dc + 4, 30.0);
        write_f(&mut cam_sys, dc + 8, real_pos[2] + 90.0);
        write_f(&mut cam_sys, dc + 0x0C, real_pos[0]);
        write_f(&mut cam_sys, dc + 0x10, 12.0);
        write_f(&mut cam_sys, dc + 0x14, real_pos[2]);
        write_f(&mut cam_sys, dc + 0x30, 95.0);
        write_f(&mut cam_sys, dc + 0x58, 30.0);
        write_f(&mut cam_sys, dc + 0x5C, 1.17);

        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x20]),
            (0x0848_0000, vec![0u8; 0x200]),   // Field root
            (0x0849_0000, vec![0u8; 0x900]),   // FieldSys
            (0x0850_0000, cam_sys),            // CameraSystem
            (0x1480_0000, vec![0u8; 0x2000]),  // FieldMap
            (0x1490_0000, vec![0u8; 2 * 0xAA8]), // MoveModels
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_u32(0x0848_0000 + 0xD8, 0x0849_0000);
        ram.write_u32(0x0849_0000 + 0x21C, 0x0850_0000);
        ram.write_u32(0x1480_1490, 0x1490_0000);
        write_u16(&mut ram, 0x1480_1494, 1);

        // Player FieldMoveModel (entity_id=0xFF, pos_mode=1 Rail, +0x114 = live world coords)
        let mm = 0x1490_0000u32;
        ram.write_u32(mm + 0x8AC, 0x1480_0000);
        ram.write_u32(mm + 0x04, 1);
        write_u16(&mut ram, mm + 0x0C, 0xFF);
        write_u16(&mut ram, mm + 0xE8, 1);
        ram.write_vec3(mm + 0x28, [0.0, 0.0, -1.0]); // North
        ram.write_vec3(mm + 0x114, real_pos);

        let sit_rail_bogus = SituationPose {
            zone_id: 63,
            tile_x: 0.0,
            tile_y: 10.0,
            world_x: 9.0,
            world_y: 0.0,
            world_z: 189.0,
            rot: 0,
        };

        // 1. FieldPosTracker::discover_candidates retains CameraSystem DrawnCamera even when sit_ref > 250 units away
        let mut fpt = FieldPosTracker::default();
        fpt.last_zone_id = 63;
        fpt.discover_candidates(&mut ram, 0, Some([9.0, 0.0, 189.0]), 1, 1.17);
        assert!(
            fpt.candidates.iter().any(|c| c.is_camera && (c.init[0] - real_pos[0]).abs() < 0.01),
            "expected distant DrawnCamera candidate to survive far_stale on rail map"
        );

        // 2. LiveZoneTracker::sync_overworld_pose accepts CameraSystem fallback even >250 units away
        crate::pokexy_field_hook::clear_live_field_map_addr();
        let mut tracker = LiveZoneTracker::default();
        let mut pose = sit_rail_bogus;
        let src_cam = tracker.sync_overworld_pose(&mut ram, 0, false, &mut pose, 1.17);
        assert_eq!(src_cam, "Cam");
        assert!((pose.world_x - real_pos[0]).abs() < 1.0);
        assert!((pose.world_z - real_pos[2]).abs() < 1.0);

        // 3. With FieldMap linked via FieldSys+0x8AC and no CameraSystem/FieldPosTracker match,
        // sync_overworld_pose must STILL override bogus rail Situation6 (0, 10) with distant FieldMoveModel m_pos!
        ram.write_u32(0x0849_0000 + 0x21C, 0);
        ram.write_u32(0x0849_0000 + 0x8AC, 0x1480_0000);
        let mut pose2 = sit_rail_bogus;
        let mut tracker2 = LiveZoneTracker::default();
        let src_field = tracker2.sync_overworld_pose(&mut ram, 0, false, &mut pose2, 1.17);

        assert_eq!(src_field, "Field");
        assert!((pose2.world_x - real_pos[0]).abs() < 0.01);
        assert!((pose2.world_z - real_pos[2]).abs() < 0.01);
        assert!((pose2.tile_x - (real_pos[0] - 9.0) / 18.0).abs() < 0.01);
        assert!((pose2.tile_y - (real_pos[2] - 9.0) / 18.0).abs() < 0.01);
        assert_eq!(pose2.rot, 32768);
        clear_live_zone();
    }

    #[test]
    fn rail_map_world_dir_and_lumiose_npcs_transform_and_filter_correctly() {
        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x10]),
            (0x0848_0000, vec![0u8; 0x100]),
            (0x0849_0000, vec![0u8; 0x900]),
            (0x084A_0000, vec![0u8; 0x1500]),
            (0x084B_0000, vec![0u8; 4 * 0xAA8]),
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_u32(0x0848_0000 + 0xD8, 0x0849_0000);
        ram.write_u32(0x0849_0000 + 0x8AC, 0x084A_0000);
        ram.write_u32(0x084A_0000 + 0x1490, 0x084B_0000);
        ram.write_u32(0x084A_0000 + 0x1494, 4);

        let write_u16 = |r: &mut MockRam, addr: u32, v: u16| {
            for (base, buf) in &mut r.0 {
                if addr >= *base && (addr - *base) as usize + 2 <= buf.len() {
                    let off = (addr - *base) as usize;
                    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
                    return;
                }
            }
        };

        // Slot 0: Player on rail map (pos_mode=1), standing turn in +0x1C while +0x28 is stale.
        // rail_dir_code=1 (S=[0,0,+1]), rail_fwd=[1,0,0] (East): M rotates +Z to +X (local -Z -> -X West = 49152).
        let p = 0x084B_0000u32;
        ram.write_u32(p + 0x8AC, 0x084A_0000);
        ram.write_u32(p + 0x04, 1); // bit 3 clear -> prefers +0x1C
        write_u16(&mut ram, p + 0x0C, 0xFF);
        write_u16(&mut ram, p + 0xE8, 1);
        ram.write_u32(p + 0xF0, 1);
        ram.write_vec3(p + 0xFC, [1.0, 0.0, 0.0]);
        ram.write_vec3(p + 0x1C, [0.0, 0.0, -1.0]); // rail-local -Z
        ram.write_vec3(p + 0x28, [0.0, 0.0, 1.0]);  // stale +0x28
        ram.write_vec3(p + 0x114, [2250.0, 0.0, 3600.0]);

        let mut cached = None;
        let (pos_opt, rot_opt) =
            read_player_move_model_state(&mut ram, 0, 0x084A_0000, &mut cached).expect("player state");
        assert_eq!(pos_opt, Some([2250.0, 0.0, 3600.0]));
        let rot = rot_opt.expect("rot");
        assert!((rot as i32 - 49152).abs() <= 2, "expected West (49152), got {rot}");

        // rail_dir_code=0 (N=[0,0,-1]), rail_fwd=[1,0,0] (East): local -Z maps directly to world +X (East = 16384)
        ram.write_u32(p + 0xF0, 0);
        let (_, rot_e_opt) =
            read_player_move_model_state(&mut ram, 0, 0x084A_0000, &mut cached).expect("player state 2");
        let rot_e = rot_e_opt.expect("rot_e");
        assert!((rot_e as i32 - 16384).abs() <= 2, "expected East (16384), got {rot_e}");

        // Slot 1: Dynamic Lumiose pedestrian with npc_zone=0xFFFF, pos_mode=1, rail_dir_code=1, fwd=[1,0,0], local=[0,0,-1] -> West (270 deg)
        let n1 = 0x084B_0000u32 + 0xAA8;
        ram.write_u32(n1 + 0x8AC, 0x084A_0000);
        ram.write_u32(n1 + 0x04, 1);
        write_u16(&mut ram, n1 + 0x0C, 50);
        write_u16(&mut ram, n1 + 0x0E, 0xFFFF);
        write_u16(&mut ram, n1 + 0x10, 42);
        write_u16(&mut ram, n1 + 0xE8, 1);
        ram.write_u32(n1 + 0xF0, 1);
        ram.write_vec3(n1 + 0xFC, [1.0, 0.0, 0.0]);
        ram.write_vec3(n1 + 0x1C, [0.0, 0.0, -1.0]);
        ram.write_vec3(n1 + 0x114, [2300.0, 0.0, 3600.0]);

        // Slot 2: Paired South Blvd zone 64 NPC (included when player is in zone 63)
        let n2 = 0x084B_0000u32 + 2 * 0xAA8;
        ram.write_u32(n2 + 0x8AC, 0x084A_0000);
        ram.write_u32(n2 + 0x04, 1);
        write_u16(&mut ram, n2 + 0x0C, 51);
        write_u16(&mut ram, n2 + 0x0E, 64);
        write_u16(&mut ram, n2 + 0x10, 43);
        write_u16(&mut ram, n2 + 0xE8, 0);
        ram.write_vec3(n2 + 0x1C, [1.0, 0.0, 0.0]); // East -> 90 deg
        ram.write_vec3(n2 + 0xEC, [2400.0, 0.0, 3600.0]);

        // Slot 3: Route 3 zone 260 NPC (excluded from Lumiose zone 63)
        let n3 = 0x084B_0000u32 + 3 * 0xAA8;
        ram.write_u32(n3 + 0x8AC, 0x084A_0000);
        ram.write_u32(n3 + 0x04, 1);
        write_u16(&mut ram, n3 + 0x0C, 52);
        write_u16(&mut ram, n3 + 0x0E, 260);
        write_u16(&mut ram, n3 + 0x10, 44);
        ram.write_vec3(n3 + 0x1C, [0.0, 0.0, 1.0]);
        ram.write_vec3(n3 + 0xEC, [9000.0, 0.0, 9000.0]);

        let npcs = read_live_field_npcs(&mut ram, 0, 0x084A_0000, Some(63));
        assert_eq!(npcs.len(), 2);
        assert_eq!(npcs[0].entity_id, 50);
        assert!((npcs[0].facing_deg - 270.0).abs() < 0.5, "got {}", npcs[0].facing_deg);
        assert_eq!(npcs[1].entity_id, 51);
        assert!((npcs[1].facing_deg - 90.0).abs() < 0.5);
    }

    #[test]
    fn select_best_player_battler_accepts_sky_battle_subset_party() {
        let mk = |slot: usize, species: u16, hp: u16, hp_max: u16, moves: [u16; 4]| PartyMonSummary {
            slot,
            species,
            form: 0,
            gender: 0,
            friendship: 70,
            affection: 0,
            fullness: 0,
            enjoyment: 0,
            tid: 12345,
            ot_name: "Steve".to_owned(),
            ribbon_count: 0,
            nickname: format!("Mon{slot}"),
            level: 30,
            exp: 20000,
            hp,
            hp_max,
            held_item: 0,
            ability: 67,
            nature: 0,
            moves,
            ivs: [15; 6],
            evs: [0; 6],
            is_shiny: false,
            is_egg: false,
            egg_cycles: 0,
            egg_steps: 0,
            egg_steps_flame: 0,
        };
        // Party slot 1 = Greninja (#658, grounded); slot 2 = Fletchinder (#662, eligible for Sky Battle)
        let party = vec![
            mk(1, 658, 121, 121, [496, 152, 352, 479]),
            mk(2, 662, 80, 80, [64, 52, 98, 211]),
        ];
        // Sky Battle BtlParty compacts eligible mons so Fletchinder is at BtlParty index 0 (`orig_slot=0`)
        let fletchinder_btl = LivePlayerBattler {
            species: 662,
            hp: 80,
            hp_max: 80,
            ability: 49,
            moves: vec![
                LiveBattleMove { id: 64, pp: 35, pp_max: 35 },
                LiveBattleMove { id: 52, pp: 25, pp_max: 25 },
                LiveBattleMove { id: 98, pp: 30, pp_max: 30 },
                LiveBattleMove { id: 211, pp: 25, pp_max: 25 },
            ],
        };
        let wild_zigzagoon = LivePlayerBattler {
            species: 263,
            hp: 18,
            hp_max: 18,
            ability: 53,
            moves: vec![
                LiveBattleMove { id: 33, pp: 35, pp_max: 35 },
                LiveBattleMove { id: 45, pp: 40, pp_max: 40 },
            ],
        };

        assert!(is_valid_direct_player_battler(&fletchinder_btl, 0, &party));
        assert!(!is_valid_direct_player_battler(&wild_zigzagoon, 0, &party));

        let selected =
            select_best_player_battler(Some((fletchinder_btl.clone(), 0)), &[], &party)
                .expect("must select Sky Battle Fletchinder");
        assert_eq!(selected.species, 662);
        assert_eq!(selected.moves[0].id, 64);
    }

    #[test]
    fn medicine_effect_maps_berry_juice_sweet_heart_rage_candy_bar_and_pp_items() {
        assert_eq!(
            medicine_effect(43),
            Some(MedicineEffect::Heal {
                hp_delta: 20,
                hp_pct_den: 0,
                full_hp: false,
                cure_status: false,
                revive: false,
                label: "Berry Juice",
            })
        );
        assert_eq!(
            medicine_effect(134),
            Some(MedicineEffect::Heal {
                hp_delta: 20,
                hp_pct_den: 0,
                full_hp: false,
                cure_status: false,
                revive: false,
                label: "Sweet Heart",
            })
        );
        assert_eq!(
            medicine_effect(504),
            Some(MedicineEffect::Heal {
                hp_delta: 0,
                hp_pct_den: 0,
                full_hp: false,
                cure_status: true,
                revive: false,
                label: "Rage Candy Bar",
            })
        );
        assert!(matches!(medicine_effect(44), Some(MedicineEffect::ReviveAll { label: "Sacred Ash" })));
        assert!(matches!(
            medicine_effect(38),
            Some(MedicineEffect::RestorePp { pp_delta: 10, full_pp: false, all_moves: false, label: "Ether" })
        ));
        assert!(matches!(
            medicine_effect(41),
            Some(MedicineEffect::RestorePp { pp_delta: 0, full_pp: true, all_moves: true, label: "Max Elixir" })
        ));
        assert!(matches!(
            medicine_effect(154),
            Some(MedicineEffect::RestorePp { pp_delta: 10, full_pp: false, all_moves: false, label: "Leppa Berry" })
        ));
        assert!(matches!(
            medicine_effect(158),
            Some(MedicineEffect::Heal { hp_pct_den: 4, label: "Sitrus Berry", .. })
        ));
        assert!(matches!(
            medicine_effect(159),
            Some(MedicineEffect::Heal { hp_pct_den: 8, label: "Figy Berry", .. })
        ));

        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if std::path::Path::new(rom_path).exists() {
            let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
            let gt = title.romfs_file_slice("a/0/7/4").expect("English GameText");
            let idx = crate::garc::GarcIndex::parse(gt).expect("parse a/0/7/4");
            let raw = idx.entry_slice(gt, crate::pokexy_text::TEXT_ITEMS).expect("TEXT_ITEMS");
            let item_names = crate::pokexy_text::parse_text_file(raw).expect("parse TEXT_ITEMS");
            for iid in 0..800u16 {
                if let Some(eff) = medicine_effect(iid) {
                    let label = match eff {
                        MedicineEffect::Heal { label, .. }
                        | MedicineEffect::ReviveAll { label }
                        | MedicineEffect::RestorePp { label, .. } => label,
                    };
                    let rom_name = item_names
                        .get(iid as usize)
                        .map(|s| s.replace('\u{E08F}', "é"))
                        .unwrap_or_default();
                    assert_eq!(
                        rom_name, label,
                        "item #{iid} label mismatch: ROM={rom_name:?} vs table={label:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn resolve_fmap_via_fsys48_and_rail_zone67_ignores_bogus_near_sit6() {
        let write_u16 = |r: &mut MockRam, addr: u32, v: u16| {
            for (base, buf) in &mut r.0 {
                if addr >= *base && (addr - *base) as usize + 2 <= buf.len() {
                    let off = (addr - *base) as usize;
                    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
                    return;
                }
            }
        };
        let mut cam_sys = vec![0u8; 0xC00];
        let write_f = |b: &mut [u8], off: usize, f: f32| {
            b[off..off + 4].copy_from_slice(&f.to_le_bytes());
        };
        let real_pos = [2250.0f32, 0.0, 3600.0];
        let dc = 0x800usize;
        write_f(&mut cam_sys, dc, real_pos[0]);
        write_f(&mut cam_sys, dc + 4, 30.0);
        write_f(&mut cam_sys, dc + 8, real_pos[2] + 90.0);
        write_f(&mut cam_sys, dc + 0x0C, real_pos[0]);
        write_f(&mut cam_sys, dc + 0x10, 12.0);
        write_f(&mut cam_sys, dc + 0x14, real_pos[2]);
        write_f(&mut cam_sys, dc + 0x30, 95.0);
        write_f(&mut cam_sys, dc + 0x58, 30.0);
        write_f(&mut cam_sys, dc + 0x5C, 1.17);

        let mut ram = MockRam(vec![
            (FIELD_ROOT_ADDR, vec![0u8; 0x20]),
            (0x0848_0000, vec![0u8; 0x200]),  // FieldRoot + bogus rail vec3 near Sit6 (9, 0, 135)
            (0x0849_0000, vec![0u8; 0x900]),  // FieldSystem (+0x48 -> FieldMap)
            (0x0850_0000, cam_sys),           // CameraSystem
            (0x1480_0000, vec![0u8; 0x2000]), // FieldMap
            (0x1490_0000, vec![0u8; 0x100]),  // MoveModels
        ]);
        ram.write_u32(FIELD_ROOT_ADDR, 0x0848_0000);
        ram.write_u32(0x0848_0000 + 0xD8, 0x0849_0000);
        // Bogus rail-local vector near Situation6 (9, 0, 135) inside FieldSystem buffer
        ram.write_vec3(0x0849_0000 + 0x100, [9.0, 0.0, 135.0]);
        // Only fsys + 0x48 points to FieldMap (both +0x50->+0x1C->+0x20 and +0x8AC are 0)
        ram.write_u32(0x0849_0000 + 0x48, 0x1480_0000);
        ram.write_u32(0x0849_0000 + 0x21C, 0x0850_0000);
        ram.write_u32(0x1480_1490, 0x1490_0000);
        write_u16(&mut ram, 0x1480_1494, 1);

        assert_eq!(
            resolve_fmap_from_root(&mut ram, 0x0848_0000),
            Some(0x1480_0000)
        );

        // Also verify real XY [[fsys + 0x1C] + 0x20] -> fmap_B even when +0x48 points to fmap_A (without mm_arr)
        ram.write_u32(0x0849_0000 + 0x48, 0x084A_0000); // fmap_A without +0x1490
        ram.write_u32(0x0849_0000 + 0x1C, 0x084B_0000); // map_ctrl
        ram.0.push((0x084A_0000, vec![0u8; 0x200]));
        ram.0.push((0x084B_0000, vec![0u8; 0x100]));
        ram.write_u32(0x084B_0000 + 0x20, 0x1480_0000); // fmap_B
        assert_eq!(
            resolve_fmap_from_root(&mut ram, 0x0848_0000),
            Some(0x1480_0000)
        );

        let mut fpt = FieldPosTracker::default();
        fpt.last_zone_id = 67;
        fpt.discover_candidates(&mut ram, 0, Some([9.0, 0.0, 135.0]), 1, 1.17);
        assert!(
            fpt.candidates.iter().all(|c| c.is_camera),
            "Lumiose rail zone 67 must NOT lock onto bogus near-Sit6 floats: {:?}",
            fpt.candidates.iter().map(|c| c.init).collect::<Vec<_>>()
        );
        assert!(fpt
            .candidates
            .iter()
            .any(|c| c.is_camera && (c.init[0] - real_pos[0]).abs() < 0.01));
    }

    #[test]
    fn party_slot_edits_never_clobber_heap_headers_or_accessor_at_0xe8_to_0x158() {
        use zakuro_core::memory::{Memory, MemoryRegion, MemoryState, Permission};

        let mut mem = Memory::new(false, 64 * 1024 * 1024);
        let b_party = mem.phys.allocate(MemoryRegion::Application, 0x2000).unwrap();
        let b_heap = mem.phys.allocate(MemoryRegion::Application, 0x1000).unwrap();
        mem.map(
            0x08CE_1000,
            b_party.addr,
            0x2000,
            Permission::RW,
            MemoryState::Private,
        );
        mem.map(
            0x0850_0000,
            b_heap.addr,
            0x1000,
            Permission::RW,
            MemoryState::Private,
        );

        // Build an encrypted Level 50 Talonflame (#663) PK6 with 1 move (Brave Bird = 413, PP = 5)
        let mut stored = [0u8; pokexy_save::SIZE_6STORED];
        let ec: u32 = 0x4242_6630;
        stored[0..4].copy_from_slice(&ec.to_le_bytes());
        stored[0x08..0x0A].copy_from_slice(&663u16.to_le_bytes());
        stored[0x10..0x14].copy_from_slice(&125_000u32.to_le_bytes());
        stored[0x5A..0x5C].copy_from_slice(&413u16.to_le_bytes());
        stored[0x62] = 5;
        let chk = pokexy_save::pk6_checksum(&stored);
        stored[0x06..0x08].copy_from_slice(&chk.to_le_bytes());
        pokexy_save::pk6_encrypt(&mut stored);

        let mut live_slot = vec![0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
        pokexy_save::build_live_party_slot_from_stored(
            &stored,
            [78, 81, 71, 126, 74, 69],
            3,
            &mut live_slot,
        )
        .unwrap();
        // Lower HP to 20 so heal_live_party_slot applies a real edit
        let mut tail = live_slot[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN].to_vec();
        pokexy_save::crypt_array(&mut tail, ec);
        tail[8..10].copy_from_slice(&20u16.to_le_bytes());
        pokexy_save::crypt_array(&mut tail, ec);
        live_slot[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN].copy_from_slice(&tail);

        let core_addr = PARTY_BASE_ADDR;
        let calc_addr = core_addr + pokexy_save::LIVE_STATS_OFFSET as u32;
        let acc_addr = core_addr + 0x100; // PokemonAccessor lives inside 0xE8..0x158 on XY's heap!

        // Populate heap chunk headers + PokemonAccessor across the entire 0xE8..0x158 gap
        let mut gap_sentinel = [0u8; pokexy_save::LIVE_STATS_OFFSET - pokexy_save::SIZE_6STORED];
        for (i, b) in gap_sentinel.iter_mut().enumerate() {
            *b = 0xA0u8.wrapping_add(i as u8);
        }
        let acc_off = 0x100 - pokexy_save::SIZE_6STORED;
        gap_sentinel[acc_off..acc_off + 4].copy_from_slice(&0x0059_8A78u32.to_le_bytes()); // vtable
        gap_sentinel[acc_off + 4..acc_off + 8].copy_from_slice(&calc_addr.to_le_bytes());
        gap_sentinel[acc_off + 8..acc_off + 12].copy_from_slice(&core_addr.to_le_bytes());
        gap_sentinel[acc_off + 12..acc_off + 16].copy_from_slice(&[1, 0, 0, 0]); // encrypted=1, fast_mode=0

        mem.write_bytes(core_addr, &live_slot[..pokexy_save::SIZE_6STORED]);
        mem.write_bytes(
            core_addr + pokexy_save::SIZE_6STORED as u32,
            &gap_sentinel,
        );
        mem.write_bytes(
            calc_addr,
            &live_slot[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN],
        );

        let mut layout = LivePokePartyLayout {
            party_addr: 0x0850_0000,
            member_count: 1,
            lead_idx: 0,
            slots: [LivePokePartySlotPtrs {
                wrapper_addr: 0,
                core_addr,
                calc_addr,
                acc_addr,
            }; 6],
        };
        layout.slots[0] = LivePokePartySlotPtrs {
            wrapper_addr: 0x0850_0100,
            core_addr,
            calc_addr,
            acc_addr,
        };

        // 1. Live-layout edit path (Potion heal + Ether PP restore)
        let (mut edit_buf, _mon, lp, static_addr) =
            read_party_slot_combined_for_edit(&mut mem, PARTY_BASE_ADDR, Some(&layout), 0)
                .expect("read slot 0");
        assert!(pokexy_save::heal_live_party_slot(&mut edit_buf, 50, false, false, false).unwrap());
        assert!(pokexy_save::restore_live_party_slot_pp(&mut edit_buf, 10, false, false, |_| 15).unwrap());
        write_party_slot_combined_after_edit(&mut mem, &edit_buf, lp, static_addr);

        let mut gap_after_live = [0u8; pokexy_save::LIVE_STATS_OFFSET - pokexy_save::SIZE_6STORED];
        mem.read_bytes(
            core_addr + pokexy_save::SIZE_6STORED as u32,
            &mut gap_after_live,
        );
        assert_eq!(
            gap_after_live, gap_sentinel,
            "live edit must never overwrite 0xE8..0x158 heap headers or PokemonAccessor"
        );

        // Verify HP & PP actually updated
        let mut verify_slot = [0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
        mem.read_bytes(core_addr, &mut verify_slot[..pokexy_save::SIZE_6STORED]);
        mem.read_bytes(
            calc_addr,
            &mut verify_slot[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN],
        );
        let parsed = pokexy_save::parse_live_ram_party_slot(1, &verify_slot).unwrap();
        assert_eq!(parsed.species, 663);
        assert_eq!(parsed.hp, 70);

        // 2. Fallback (live_layout = None) edit path also preserves 0xE8..0x158 completely
        let (mut fb_buf, _fb_mon, fb_lp, fb_static) =
            read_party_slot_combined_for_edit(&mut mem, PARTY_BASE_ADDR, None, 0)
                .expect("fallback read slot 0");
        assert!(pokexy_save::heal_live_party_slot(&mut fb_buf, 0, true, false, false).unwrap());
        write_party_slot_combined_after_edit(&mut mem, &fb_buf, fb_lp, fb_static);

        let mut gap_after_fb = [0u8; pokexy_save::LIVE_STATS_OFFSET - pokexy_save::SIZE_6STORED];
        mem.read_bytes(
            core_addr + pokexy_save::SIZE_6STORED as u32,
            &mut gap_after_fb,
        );
        assert_eq!(
            gap_after_fb, gap_sentinel,
            "fallback edit must never overwrite 0xE8..0x158 heap headers or PokemonAccessor"
        );

        // 3. When PokemonAccessor::is_fast_mode (acc+0x0D) == 1, live edit refuses safely
        mem.write_bytes(acc_addr + 0x0C, &[0, 1]);
        assert!(
            read_party_slot_combined_for_edit(&mut mem, PARTY_BASE_ADDR, Some(&layout), 0).is_none()
        );
    }

    #[test]
    fn compacts_party_hole_and_updates_member_count_without_touching_0xe8_gap() {
        use zakuro_core::memory::{Memory, MemoryRegion, MemoryState, Permission};

        let mut mem = Memory::new(false, 64 * 1024 * 1024);
        let b_party = mem.phys.allocate(MemoryRegion::Application, 0x2000).unwrap();
        let b_heap = mem.phys.allocate(MemoryRegion::Application, 0x1000).unwrap();
        mem.map(
            0x08CE_1000,
            b_party.addr,
            0x2000,
            Permission::RW,
            MemoryState::Private,
        );
        mem.map(
            0x0850_0000,
            b_heap.addr,
            0x1000,
            Permission::RW,
            MemoryState::Private,
        );

        let party_addr = 0x08CE_2900u32;
        let species_per_slot = [Some(658u16), Some(673), None, Some(694), Some(696), Some(688)];
        let (empty_core, empty_calc) = pokexy_save::build_empty_live_party_buffers();
        let mut expected_gaps = [[0u8; pokexy_save::LIVE_STATS_OFFSET - pokexy_save::SIZE_6STORED]; 6];

        for (i, sp_opt) in species_per_slot.iter().enumerate() {
            let core_addr = PARTY_BASE_ADDR + (i as u32) * STRIDE_PARTY_RAM;
            let calc_addr = core_addr + pokexy_save::LIVE_STATS_OFFSET as u32;
            let acc_addr = core_addr + 0x100;
            let wrapper_addr = 0x0850_0100 + (i as u32) * 0x20;
            mem.write_bytes(party_addr + (i as u32) * 4, &wrapper_addr.to_le_bytes());
            mem.write_bytes(wrapper_addr, &0x0059_8A50u32.to_le_bytes());
            mem.write_bytes(wrapper_addr + 4, &core_addr.to_le_bytes());
            mem.write_bytes(wrapper_addr + 8, &calc_addr.to_le_bytes());
            mem.write_bytes(wrapper_addr + 12, &acc_addr.to_le_bytes());

            let gap_off = 0x100 - pokexy_save::SIZE_6STORED;
            for (j, b) in expected_gaps[i].iter_mut().enumerate() {
                *b = ((i as u8) << 4) | (j as u8 & 0x0F);
            }
            expected_gaps[i][gap_off..gap_off + 4].copy_from_slice(&0x0059_8A78u32.to_le_bytes());
            expected_gaps[i][gap_off + 4..gap_off + 8].copy_from_slice(&calc_addr.to_le_bytes());
            expected_gaps[i][gap_off + 8..gap_off + 12].copy_from_slice(&core_addr.to_le_bytes());
            expected_gaps[i][gap_off + 12..gap_off + 16].copy_from_slice(&[1, 0, 0, 0]);
            mem.write_bytes(
                core_addr + pokexy_save::SIZE_6STORED as u32,
                &expected_gaps[i],
            );

            if let Some(sp) = sp_opt {
                let mut stored = [0u8; pokexy_save::SIZE_6STORED];
                let ec = 0x1111_0000u32 + (*sp as u32);
                stored[0..4].copy_from_slice(&ec.to_le_bytes());
                stored[0x08..0x0A].copy_from_slice(&sp.to_le_bytes());
                stored[0x10..0x14].copy_from_slice(&50_000u32.to_le_bytes());
                let chk = pokexy_save::pk6_checksum(&stored);
                stored[0x06..0x08].copy_from_slice(&chk.to_le_bytes());
                pokexy_save::pk6_encrypt(&mut stored);
                let mut live = vec![0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
                pokexy_save::build_live_party_slot_from_stored(&stored, [60; 6], 3, &mut live)
                    .unwrap();
                mem.write_bytes(core_addr, &live[..pokexy_save::SIZE_6STORED]);
                mem.write_bytes(
                    calc_addr,
                    &live[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN],
                );
            } else {
                mem.write_bytes(core_addr, &empty_core);
                mem.write_bytes(calc_addr, &empty_calc);
            }
        }
        mem.write_bytes(party_addr + 0x18, &[5, 0]);

        LIVE_POKE_PARTY_ADDR.store(0, Ordering::Release);
        assert!(compact_live_poke_party_holes(&mut mem, 0, false));

        // Verify contiguous slots [658, 673, 694, 696, 688] and empty slot 5
        let mut hdr = [0u8; 2];
        mem.read_bytes(party_addr + 0x18, &mut hdr);
        assert_eq!(hdr, [5, 0]);

        let expected_after = [Some(658u16), Some(673), Some(694), Some(696), Some(688), None];
        for (i, exp_sp) in expected_after.iter().enumerate() {
            let core_addr = PARTY_BASE_ADDR + (i as u32) * STRIDE_PARTY_RAM;
            let calc_addr = core_addr + pokexy_save::LIVE_STATS_OFFSET as u32;
            let mut combined = [0u8; pokexy_save::LIVE_PARTY_SLOT_LEN];
            mem.read_bytes(core_addr, &mut combined[..pokexy_save::SIZE_6STORED]);
            mem.read_bytes(
                calc_addr,
                &mut combined[pokexy_save::LIVE_STATS_OFFSET..pokexy_save::LIVE_PARTY_SLOT_LEN],
            );
            let parsed = pokexy_save::parse_live_ram_party_slot(i + 1, &combined);
            assert_eq!(parsed.map(|m| m.species), *exp_sp);

            let mut gap_now = [0u8; pokexy_save::LIVE_STATS_OFFSET - pokexy_save::SIZE_6STORED];
            mem.read_bytes(core_addr + pokexy_save::SIZE_6STORED as u32, &mut gap_now);
            assert_eq!(gap_now, expected_gaps[i]);
        }

        // Second compaction is a clean no-op
        assert!(!compact_live_poke_party_holes(&mut mem, 0, false));
        clear_live_zone();
    }
}
