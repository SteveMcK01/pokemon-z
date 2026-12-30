//! Direct ARM32 Field Skill launcher & `PokeParty::FindWaza` HM Freedom controller + Poké Ball Quick-Throw.
//!
//! Field Moves work directly through native `code.bin` (`FieldSkill` / `LaunchTownmapHelper` /
//! `EventSorawotobu`) and `DllField.cro` (`PokeParty::FindWaza`) hooks with ZERO party PK6 RAM
//! mutation:
//! - X-Menu field moves validate via `FieldSkill::CheckCanUse` and invoke `FieldSkill::Execute`
//!   (or `LaunchTownmapHelper` in Fly mode directly for Fly).
//! - Overworld obstacles (`Cut`, `Surf`, `Strength`, `Waterfall`, `Rock Smash`) intercept
//!   `PokeParty::FindWaza` when `HM Freedom` is enabled, keeping every party Pokémon's moveset untouched.

use crate::one_screen::{live_cro_flags, CRO_FLAG_TOWN_MAP};
use crate::pokexy_battle_hook::{BattleHook, DirectResult};
use crate::pokexy_field_hook::{FieldHook, OBSTACLE_HM_MOVE_IDS};
use crate::pokexy_config::PokeZConfig;
use crate::pokexy_dex::{
    species_field_hm_mask, FIELD_BIT_CUT, FIELD_BIT_DIG, FIELD_BIT_FLASH, FIELD_BIT_FLY,
    FIELD_BIT_ROCK_SMASH, FIELD_BIT_STRENGTH, FIELD_BIT_SURF, FIELD_BIT_SWEET_SCENT,
    FIELD_BIT_WATERFALL,
};
use crate::pokexy_live::{
    addr_with_delta, find_live_item_info_select_addr, key_items_has_item, live_ram_delta,
    pin_pokeball_in_live_ram, PARTY_BASE_ADDR, STRIDE_PARTY_RAM,
};
use crate::pokexy_save::{parse_live_ram_party_slot, PartyMonSummary, LIVE_PARTY_SLOT_LEN};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::sync::RwLock;
use zakuro_core::memory::Memory;
use zakuro_core::services::hid::{InputState, PadState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldMoveSpec {
    pub move_id: u16,
    pub name: &'static str,
    pub item_id: u16,
    pub mask_bit: u16,
    pub badge_bit: Option<u8>,
    pub is_obstacle: bool,
}

pub const FIELD_MOVES: [FieldMoveSpec; 9] = [
    FieldMoveSpec {
        move_id: 15,
        name: "Cut",
        item_id: 420,
        mask_bit: FIELD_BIT_CUT,
        badge_bit: Some(0), // Bug Badge
        is_obstacle: true,
    },
    FieldMoveSpec {
        move_id: 57,
        name: "Surf",
        item_id: 422,
        mask_bit: FIELD_BIT_SURF,
        badge_bit: Some(2), // Rumble Badge
        is_obstacle: true,
    },
    FieldMoveSpec {
        move_id: 70,
        name: "Strength",
        item_id: 423,
        mask_bit: FIELD_BIT_STRENGTH,
        badge_bit: Some(1), // Cliff Badge
        is_obstacle: true,
    },
    FieldMoveSpec {
        move_id: 127,
        name: "Waterfall",
        item_id: 424,
        mask_bit: FIELD_BIT_WATERFALL,
        badge_bit: Some(7), // Iceberg Badge
        is_obstacle: true,
    },
    FieldMoveSpec {
        move_id: 249,
        name: "Rock Smash",
        item_id: 619,
        mask_bit: FIELD_BIT_ROCK_SMASH,
        badge_bit: None,
        is_obstacle: true,
    },
    FieldMoveSpec {
        move_id: 19,
        name: "Fly",
        item_id: 421,
        mask_bit: FIELD_BIT_FLY,
        badge_bit: Some(3), // Plant Badge
        is_obstacle: false,
    },
    FieldMoveSpec {
        move_id: 91,
        name: "Dig",
        item_id: 356,
        mask_bit: FIELD_BIT_DIG,
        badge_bit: None,
        is_obstacle: false,
    },
    FieldMoveSpec {
        move_id: 148,
        name: "Flash",
        item_id: 398,
        mask_bit: FIELD_BIT_FLASH,
        badge_bit: None,
        is_obstacle: false,
    },
    FieldMoveSpec {
        move_id: 230,
        name: "Sweet Scent",
        item_id: 0,
        mask_bit: FIELD_BIT_SWEET_SCENT,
        badge_bit: None,
        is_obstacle: false,
    },
];

pub fn field_move_spec(move_id: u16) -> Option<&'static FieldMoveSpec> {
    FIELD_MOVES.iter().find(|s| s.move_id == move_id)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ActiveFieldBorrowSummary {
    pub move_id: u16,
    pub move_name: String,
    pub party_slot: usize,
    pub pokemon_species: u16,
    pub pokemon_name: String,
    pub seconds_left: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroStep {
    pub touch: Option<(u16, u16)>,
    pub buttons: PadState,
    pub frames: u8,
}

const ITEM_TOWN_MAP: u16 = 442;

static ACTIVE_BORROW_SUMMARY: RwLock<Option<ActiveFieldBorrowSummary>> = RwLock::new(None);
static PENDING_FIELD_MOVE: AtomicU16 = AtomicU16::new(0);
static PENDING_RESTORE_FIELD: AtomicBool = AtomicBool::new(false);
static PENDING_THROW_BALL: AtomicU16 = AtomicU16::new(0);
static PENDING_BATTLE_ITEM: AtomicU64 = AtomicU64::new(0);
static PENDING_BATTLE_MOVE_TARGET: AtomicU32 = AtomicU32::new(0);
static PENDING_UI_ACTION: AtomicU32 = AtomicU32::new(0);
static PENDING_BOTTOM_TAP_XY: AtomicU32 = AtomicU32::new(0);
static PENDING_USE_KEY_ITEM: AtomicU16 = AtomicU16::new(0);
static CANCEL_Y_BORROW: AtomicBool = AtomicBool::new(false);
static TOWN_MAP_FLY_MODE: AtomicBool = AtomicBool::new(false);

// Eidos Single-Screen UI action codes (mirrored in PokeZHudOverlay.java):
//   1..=4   : Battle Move slot 0..=3 (normal)
//   11..=14 : Battle Move slot 0..=3 + Mega Evolution
//   20      : Battle Bag (opens 3DS screen -> taps Bag)
//   21      : Battle Pokémon/Switch (opens 3DS screen -> taps Pokémon)
//   22      : Battle Run
//   30 / 31 : Tap A / B
//   32      : Tap open 3DS battle wallpaper (16, 16) to advance text without hitting Fight/Bag/Run
//   40..=45 : X-Menu 3DS slot 0..=5 (Pokédex, Pokémon, Bag, Trainer, Save, Options)
//   46      : Close X-Menu (B tap)
//   47      : Open raw 3DS Touch Screen (Amie / Super Training / PSS)
const BATTLE_MOVE_COORDS: [(u16, u16); 4] = [(80, 60), (240, 60), (80, 140), (240, 140)];
const XMENU_SLOT_COORDS: [(u16, u16); 6] = [
    (160, 76),
    (62, 76),
    (258, 76),
    (62, 164),
    (160, 164),
    (258, 164),
];

pub fn request_field_move(move_id: u16) {
    PENDING_FIELD_MOVE.store(move_id, Ordering::Release);
}

pub fn request_restore_field_move() {
    PENDING_RESTORE_FIELD.store(true, Ordering::Release);
}

pub fn request_throw_pokeball(ball_id: u16) {
    PENDING_THROW_BALL.store(ball_id, Ordering::Release);
}

pub fn request_battle_item(item_id: u16, target_slot: u8, move_slot: u8) {
    if item_id != 0 {
        let packed = (1u64 << 63)
            | ((move_slot.min(3) as u64) << 24)
            | ((target_slot.min(5) as u64) << 16)
            | (item_id as u64);
        PENDING_BATTLE_ITEM.store(packed, Ordering::Release);
    }
}

pub fn request_battle_move_target(slot: u8, want_mega: bool, target_pos: u8) {
    if slot < 4 {
        let packed = (1u32 << 31)
            | ((target_pos.min(10) as u32) << 16)
            | ((want_mega as u32) << 8)
            | (slot as u32);
        PENDING_BATTLE_MOVE_TARGET.store(packed, Ordering::Release);
    }
}

pub fn request_ui_action(action_code: u32) {
    PENDING_UI_ACTION.store(action_code, Ordering::Release);
}

pub fn request_ui_action_if_idle(action_code: u32) {
    let _ = PENDING_UI_ACTION.compare_exchange(0, action_code, Ordering::AcqRel, Ordering::Acquire);
}

pub fn request_bottom_touch_tap(x: u16, y: u16) {
    let packed = 0x8000_0000 | ((x as u32) << 16) | (y as u32);
    PENDING_BOTTOM_TAP_XY.store(packed, Ordering::Release);
}

pub fn request_use_key_item(item_id: u16) {
    PENDING_USE_KEY_ITEM.store(item_id, Ordering::Release);
}

pub fn cancel_y_item_borrow() {
    CANCEL_Y_BORROW.store(true, Ordering::Release);
}

pub fn active_borrow_summary() -> Option<ActiveFieldBorrowSummary> {
    ACTIVE_BORROW_SUMMARY
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn publish_borrow_summary(summary: Option<ActiveFieldBorrowSummary>) {
    *ACTIVE_BORROW_SUMMARY
        .write()
        .unwrap_or_else(|e| e.into_inner()) = summary;
}

/// Maps an XY field move ID (`15=Cut`, etc.) to `code.bin` `FieldSkill` ID (`0..=9`).
pub const fn move_id_to_field_skill_id(move_id: u16) -> Option<u8> {
    match move_id {
        15 => Some(0),  // Cut
        57 => Some(1),  // Surf
        127 => Some(2), // Waterfall
        70 => Some(3),  // Strength
        249 => Some(4), // Rock Smash
        19 => Some(5),  // Fly
        148 => Some(6), // Flash
        91 => Some(8),  // Dig
        230 => Some(9), // Sweet Scent
        _ => None,
    }
}

fn field_skill_cant_use_toast(skill_id: u8, move_name: &str) -> String {
    match skill_id {
        0 => "Face a Cut tree to use Cut".to_owned(),
        1 => "Face the water to use Surf".to_owned(),
        2 => "Face a waterfall to use Waterfall".to_owned(),
        3 => "Face a boulder to use Strength".to_owned(),
        4 => "Face a cracked rock to use Rock Smash".to_owned(),
        5 | 6 | 8 | 9 => format!("Can't use {move_name} here"),
        _ => format!("Can't use {move_name} right now"),
    }
}

/// Chooses the best 0-indexed `party` index to execute `spec` via the native `FieldSkill` hook:
/// 1) First non-Egg Pokémon that already knows `spec.move_id`;
/// 2) First non-Egg Pokémon whose TM/HM compatibility mask allows `spec`.
/// Returns `None` if no party Pokémon can use `spec`.
pub fn choose_field_user_slot(party: &[PartyMonSummary], spec: &FieldMoveSpec) -> Option<usize> {
    if let Some(idx) = party
        .iter()
        .position(|m| !m.is_egg && m.moves.contains(&spec.move_id))
    {
        return Some(idx);
    }
    party
        .iter()
        .position(|m| !m.is_egg && (species_field_hm_mask(m.species) & spec.mask_bit) != 0)
}

/// Guest-frame-paced bottom-screen touch + A confirmation sequence after pinning the selected ball
/// to Slot 1 of the Battle -> Bag -> Poké Balls pocket.
pub fn build_quick_throw_macro(reset_b_first: bool) -> Vec<MacroStep> {
    let mut steps = Vec::with_capacity(10);
    if reset_b_first {
        steps.push(MacroStep {
            touch: None,
            buttons: PadState::B, // Return from any manually-opened battle sub-screen
            frames: 8,
        });
        steps.push(MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 30,
        });
    }
    steps.extend([
        MacroStep {
            touch: Some((48, 212)), // Battle bottom screen: BAG button
            buttons: PadState::empty(),
            frames: 8,
        },
        MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 48,
        },
        MacroStep {
            touch: Some((236, 72)), // Top-right Poké Balls pocket button
            buttons: PadState::empty(),
            frames: 8,
        },
        MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 36,
        },
        MacroStep {
            touch: Some((84, 58)), // First Poké Ball card in pocket
            buttons: PadState::empty(),
            frames: 8,
        },
        MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 26,
        },
        MacroStep {
            touch: None,
            buttons: PadState::A, // Confirm USE prompt
            frames: 8,
        },
        MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 6,
        },
    ]);
    steps
}

pub fn build_battle_move_macro(slot: u8, mega: bool, reset_b_first: bool) -> Vec<MacroStep> {
    let mut steps = Vec::with_capacity(8);
    if reset_b_first {
        steps.push(MacroStep {
            touch: None,
            buttons: PadState::B,
            frames: 8,
        });
        steps.push(MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 30,
        });
    }
    steps.extend([
        MacroStep {
            touch: Some((160, 100)), // FIGHT center panel
            buttons: PadState::empty(),
            frames: 8,
        },
        MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 38,
        },
    ]);
    if mega {
        steps.push(MacroStep {
            touch: Some((160, 208)), // MEGA EVOLUTION button
            buttons: PadState::empty(),
            frames: 8,
        });
        steps.push(MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 16,
        });
    }
    let pt = BATTLE_MOVE_COORDS[(slot as usize).min(3)];
    steps.push(MacroStep {
        touch: Some(pt),
        buttons: PadState::empty(),
        frames: 8,
    });
    steps.push(MacroStep {
        touch: None,
        buttons: PadState::empty(),
        frames: 6,
    });
    steps
}

pub fn build_battle_main_tap_macro(pt: (u16, u16), reset_b_first: bool) -> Vec<MacroStep> {
    let mut steps = Vec::with_capacity(4);
    if reset_b_first {
        steps.push(MacroStep {
            touch: None,
            buttons: PadState::B,
            frames: 8,
        });
        steps.push(MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 30,
        });
    }
    steps.extend([
        MacroStep {
            touch: Some(pt),
            buttons: PadState::empty(),
            frames: 8,
        },
        MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 6,
        },
    ]);
    steps
}

pub fn build_button_tap_macro(buttons: PadState) -> Vec<MacroStep> {
    vec![
        MacroStep {
            touch: None,
            buttons,
            frames: 8,
        },
        MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 4,
        },
    ]
}

pub fn build_touch_tap_macro(pt: (u16, u16)) -> Vec<MacroStep> {
    vec![
        MacroStep {
            touch: Some(pt),
            buttons: PadState::empty(),
            frames: 8,
        },
        MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 6,
        },
    ]
}

pub fn build_interact_macro() -> Vec<MacroStep> {
    vec![MacroStep {
        touch: None,
        buttons: PadState::A,
        frames: 5,
    }]
}

/// Single-button overworld `Y` Key Item shortcut macro (closes X-Menu first if open).
pub fn build_y_key_item_macro(was_x_open: bool) -> Vec<MacroStep> {
    let mut steps = Vec::with_capacity(4);
    if was_x_open {
        steps.push(MacroStep {
            touch: None,
            buttons: PadState::B,
            frames: 6,
        });
        steps.push(MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 26,
        });
    }
    steps.extend([
        MacroStep {
            touch: None,
            buttons: PadState::Y,
            frames: 8,
        },
        MacroStep {
            touch: None,
            buttons: PadState::empty(),
            frames: 6,
        },
    ]);
    steps
}

struct ActiveYItemBorrow {
    select_addr: u32,
    item_id: u16,
    orig_select: [u16; 4],
    frames_remaining: u16,
}

#[derive(Default)]
pub struct FieldAndBattleController {
    active_y_borrow: Option<ActiveYItemBorrow>,
    macro_queue: VecDeque<MacroStep>,
    prev_raw_bottom_in_battle: bool,
    battle_needs_b_reset: bool,
    save_dialog_watch: Option<(bool, u16)>,
    saw_town_map_open: bool,
    fly_watch_frames: u16,
}

impl FieldAndBattleController {
    pub fn is_macro_busy(&self) -> bool {
        !self.macro_queue.is_empty()
    }

    pub fn is_fly_mode_active(&self) -> bool {
        TOWN_MAP_FLY_MODE.load(Ordering::Acquire)
    }

    pub fn reset(&mut self) {
        self.active_y_borrow = None;
        self.macro_queue.clear();
        self.prev_raw_bottom_in_battle = false;
        self.battle_needs_b_reset = false;
        self.save_dialog_watch = None;
        self.saw_town_map_open = false;
        self.fly_watch_frames = 0;
        crate::one_screen::set_save_dialog_active(false);
        crate::one_screen::set_profile_app_active(false);
        PENDING_UI_ACTION.store(0, Ordering::Release);
        PENDING_BOTTOM_TAP_XY.store(0, Ordering::Release);
        PENDING_USE_KEY_ITEM.store(0, Ordering::Release);
        CANCEL_Y_BORROW.store(false, Ordering::Release);
        TOWN_MAP_FLY_MODE.store(false, Ordering::Release);
        publish_borrow_summary(None);
    }

    pub fn enqueue_touch_tap(&mut self, x: u16, y: u16) {
        self.macro_queue.clear();
        self.macro_queue.extend(build_touch_tap_macro((x, y)));
    }

    pub fn enqueue_button_tap(&mut self, button: PadState) {
        self.macro_queue.clear();
        self.macro_queue.extend(build_button_tap_macro(button));
    }

    pub fn restore_y_item_borrow(&mut self, mem: &mut Memory) {
        let Some(borrow) = self.active_y_borrow.take() else {
            return;
        };
        if mem.is_readable(borrow.select_addr, 8) && mem.is_writable(borrow.select_addr, 8) {
            let mut raw = [0u8; 8];
            for (i, id) in borrow.orig_select.iter().enumerate() {
                raw[i * 2..i * 2 + 2].copy_from_slice(&id.to_le_bytes());
            }
            mem.write_bytes(borrow.select_addr, &raw);
        }
    }

    fn trigger_key_item_via_y(&mut self, mem: &mut Memory, item_id: u16) -> Option<String> {
        let delta = live_ram_delta();
        if key_items_has_item(mem, delta, item_id) == Some(false) {
            return Some(if item_id == ITEM_TOWN_MAP {
                "Town Map not found in Key Items".to_owned()
            } else {
                "Key item not found in Bag".to_owned()
            });
        }
        self.restore_y_item_borrow(mem);
        CANCEL_Y_BORROW.store(false, Ordering::Release);
        let Some(select_addr) = find_live_item_info_select_addr(mem, delta) else {
            log::warn!(
                "ItemInfo6.SelectItems scan failed (delta=0x{:X}); cannot auto-press Y for item {}",
                delta,
                item_id
            );
            return Some(if item_id == ITEM_TOWN_MAP {
                "Register Town Map to Y in Bag to open".to_owned()
            } else {
                "Register item to Y in Bag to use".to_owned()
            });
        };
        let mut orig_raw = [0u8; 8];
        mem.read_bytes(select_addr, &mut orig_raw);
        let orig_select = [
            u16::from_le_bytes([orig_raw[0], orig_raw[1]]),
            u16::from_le_bytes([orig_raw[2], orig_raw[3]]),
            u16::from_le_bytes([orig_raw[4], orig_raw[5]]),
            u16::from_le_bytes([orig_raw[6], orig_raw[7]]),
        ];
        let mut patched = [0u8; 8];
        patched[0..2].copy_from_slice(&item_id.to_le_bytes());
        mem.write_bytes(select_addr, &patched);

        self.active_y_borrow = Some(ActiveYItemBorrow {
            select_addr,
            item_id,
            orig_select,
            frames_remaining: 75,
        });

        let was_x_open = crate::one_screen::is_x_menu_open_live();
        if item_id == ITEM_TOWN_MAP {
            TOWN_MAP_FLY_MODE.store(false, Ordering::Release);
        }
        crate::one_screen::request_x_menu_open(false);
        self.macro_queue.clear();
        self.macro_queue.extend(build_y_key_item_macro(was_x_open));
        Some(match item_id {
            450 | 713 => "Equipping Skateboard…".to_owned(),
            ITEM_TOWN_MAP => "Opening Kalos Town Map…".to_owned(),
            _ => "Using Key Item…".to_owned(),
        })
    }

    /// Legacy lifecycle hook kept as a safe no-op for external callers: field moves no longer
    /// mutate party PK6 RAM, so only Fly mode tracking state is cleared when appropriate.
    pub fn restore_active_borrow(&mut self, _mem: &mut Memory, in_battle: bool) -> Option<String> {
        if in_battle {
            TOWN_MAP_FLY_MODE.store(false, Ordering::Release);
            self.saw_town_map_open = false;
            self.fly_watch_frames = 0;
        }
        publish_borrow_summary(None);
        None
    }

    pub fn sync_before_frame(
        &mut self,
        mem: &mut Memory,
        battle_hook: &mut BattleHook,
        field_hook: &mut FieldHook,
        cfg: &PokeZConfig,
        in_battle: bool,
        raw_bottom_visible: bool,
    ) -> Option<String> {
        let mut toast: Option<String> = None;

        if !in_battle {
            self.prev_raw_bottom_in_battle = false;
            self.battle_needs_b_reset = false;
        } else {
            if self.prev_raw_bottom_in_battle && !raw_bottom_visible {
                self.battle_needs_b_reset = true;
            }
            self.prev_raw_bottom_in_battle = raw_bottom_visible;
        }

        if TOWN_MAP_FLY_MODE.load(Ordering::Acquire) {
            let map_open = (live_cro_flags() & CRO_FLAG_TOWN_MAP) != 0;
            if in_battle {
                TOWN_MAP_FLY_MODE.store(false, Ordering::Release);
                self.saw_town_map_open = false;
                self.fly_watch_frames = 0;
            } else if map_open {
                self.saw_town_map_open = true;
                self.fly_watch_frames = 0;
            } else if self.saw_town_map_open {
                TOWN_MAP_FLY_MODE.store(false, Ordering::Release);
                self.saw_town_map_open = false;
                self.fly_watch_frames = 0;
            } else {
                self.fly_watch_frames = self.fly_watch_frames.saturating_add(1);
                if self.fly_watch_frames > 180 {
                    TOWN_MAP_FLY_MODE.store(false, Ordering::Release);
                    self.fly_watch_frames = 0;
                }
            }
        } else {
            self.saw_town_map_open = false;
            self.fly_watch_frames = 0;
        }

        if let Some((mut saw_st52, frames)) = self.save_dialog_watch {
            if in_battle || !crate::one_screen::is_save_dialog_active() {
                crate::one_screen::set_save_dialog_active(false);
                self.save_dialog_watch = None;
            } else {
                let st = field_hook.last_cur_state();
                if st == 52 {
                    saw_st52 = true;
                }
                if (saw_st52 && field_hook.is_field_menu_live() && matches!(st, 1 | 39 | 41))
                    || (!saw_st52 && frames >= 60)
                {
                    crate::one_screen::set_save_dialog_active(false);
                    self.save_dialog_watch = None;
                } else {
                    self.save_dialog_watch = Some((saw_st52, frames.saturating_add(1)));
                }
            }
        }

        if CANCEL_Y_BORROW.swap(false, Ordering::AcqRel) {
            self.active_y_borrow = None;
        }
        if let Some(yb) = self.active_y_borrow.as_mut() {
            yb.frames_remaining = yb.frames_remaining.saturating_sub(1);
            let expired = yb.frames_remaining == 0;
            let map_open = (live_cro_flags() & CRO_FLAG_TOWN_MAP) != 0;
            if in_battle || (yb.item_id == ITEM_TOWN_MAP && map_open) || expired {
                self.restore_y_item_borrow(mem);
            }
        }

        let _ = PENDING_RESTORE_FIELD.swap(false, Ordering::AcqRel);

        let party = if !in_battle {
            let delta = live_ram_delta();
            let party_base = addr_with_delta(PARTY_BASE_ADDR, delta);
            let mut raw = [0u8; LIVE_PARTY_SLOT_LEN];
            let mut list = Vec::with_capacity(6);
            for i in 0..6usize {
                let addr = party_base.wrapping_add((i as u32) * STRIDE_PARTY_RAM);
                if !mem.is_readable(addr, LIVE_PARTY_SLOT_LEN as u32) {
                    break;
                }
                mem.read_bytes(addr, &mut raw);
                if let Some(mon) = parse_live_ram_party_slot(i + 1, &raw) {
                    list.push((i, mon));
                }
            }
            let mut obstacle_slots = [-1i16; 5];
            if cfg.hm_freedom {
                let summaries: Vec<PartyMonSummary> =
                    list.iter().map(|(_, m)| m.clone()).collect();
                for (idx, &mv_id) in OBSTACLE_HM_MOVE_IDS.iter().enumerate() {
                    if let Some(spec) = field_move_spec(mv_id) {
                        if let Some(vec_idx) = choose_field_user_slot(&summaries, spec) {
                            obstacle_slots[idx] = list[vec_idx].0 as i16;
                        }
                    }
                }
            }
            field_hook.sync_hm_freedom_table(mem, cfg.hm_freedom, obstacle_slots);
            list
        } else {
            Vec::new()
        };

        if let Some(outcome) = field_hook.poll_field_skill_result(mem) {
            toast = Some(match outcome.result {
                0 => {
                    if outcome.skill_id == 5 {
                        TOWN_MAP_FLY_MODE.store(true, Ordering::Release);
                        self.saw_town_map_open = false;
                        self.fly_watch_frames = 0;
                        "[HOOK] Direct Fly TownMap".to_owned()
                    } else {
                        format!(
                            "[HOOK] Field Skill: {} ({})",
                            outcome.move_name, outcome.pokemon_name
                        )
                    }
                }
                2 => format!(
                    "{} requires the appropriate Kalos Gym Badge",
                    outcome.move_name
                ),
                3 => "Already surfing!".to_owned(),
                _ => field_skill_cant_use_toast(outcome.skill_id, outcome.move_name),
            });
            if outcome.result != 0 && field_hook.last_cur_state() == 44 {
                self.macro_queue.clear();
                self.macro_queue.extend(build_button_tap_macro(PadState::B));
            }
        }

        let req_move = PENDING_FIELD_MOVE.swap(0, Ordering::AcqRel);
        if req_move != 0 {
            if in_battle {
                toast = Some("Field moves can only be used in the overworld".to_owned());
            } else if let (Some(spec), Some(skill_id)) =
                (field_move_spec(req_move), move_id_to_field_skill_id(req_move))
            {
                let summaries: Vec<PartyMonSummary> =
                    party.iter().map(|(_, m)| m.clone()).collect();
                let knows_move = summaries
                    .iter()
                    .any(|m| !m.is_egg && m.moves.contains(&spec.move_id));
                if !knows_move && !cfg.hm_freedom {
                    toast = Some(
                        "Enable HM Freedom in Pokémon Z Settings to use field moves without teaching them"
                            .to_owned(),
                    );
                } else if let Some(vec_idx) = choose_field_user_slot(&summaries, spec) {
                    let (ram_idx, mon) = &party[vec_idx];
                    let pokemon_name = if mon.nickname.is_empty() {
                        format!("#{}", mon.species)
                    } else {
                        mon.nickname.clone()
                    };
                    if crate::one_screen::is_x_menu_open_live() {
                        crate::one_screen::request_x_menu_open(false);
                    }
                    match field_hook.try_use_field_skill(
                        mem,
                        skill_id,
                        *ram_idx as u8,
                        spec.move_id,
                        spec.name,
                        pokemon_name,
                    ) {
                        Ok(()) => {
                            if skill_id == 5 {
                                TOWN_MAP_FLY_MODE.store(true, Ordering::Release);
                                self.saw_town_map_open = false;
                                self.fly_watch_frames = 0;
                            }
                        }
                        Err(_) => {
                            toast = Some("Move in the overworld and try again".to_owned());
                        }
                    }
                } else {
                    toast = Some(format!("No Pokémon in your party can use {}", spec.name));
                }
            }
        }

        let req_key_item = PENDING_USE_KEY_ITEM.swap(0, Ordering::AcqRel);
        if req_key_item != 0 {
            if in_battle {
                toast = Some("Key items can only be used in the overworld".to_owned());
            } else {
                toast = self.trigger_key_item_via_y(mem, req_key_item);
            }
        }

        let req_ball = PENDING_THROW_BALL.swap(0, Ordering::AcqRel);
        if req_ball != 0 {
            if !in_battle {
                toast = Some("Poké Ball Quick-Throw works during wild battles".to_owned());
            } else if self.is_macro_busy() {
                // Ignore duplicate tap while an action macro is still in flight
            } else {
                match battle_hook.try_throw_pokeball(mem, req_ball) {
                    DirectResult::Handled(msg) => {
                        self.battle_needs_b_reset = false;
                        toast = msg.map(str::to_owned);
                    }
                    DirectResult::HandledMsg(msg) => {
                        self.battle_needs_b_reset = false;
                        toast = Some(msg);
                    }
                    DirectResult::Fallback => {
                        if let Some(qty) = pin_pokeball_in_live_ram(mem, req_ball) {
                            let reset_b = std::mem::take(&mut self.battle_needs_b_reset);
                            self.macro_queue.clear();
                            self.macro_queue.extend(build_quick_throw_macro(reset_b));
                            toast = Some(format!(
                                "[MACRO: {}] Throwing Poké Ball (×{qty})…",
                                battle_hook.last_fallback_reason()
                            ));
                        } else {
                            toast = Some("Selected Poké Ball not in Bag".to_owned());
                        }
                    }
                }
            }
        }

        let req_item = PENDING_BATTLE_ITEM.swap(0, Ordering::AcqRel);
        if (req_item & (1u64 << 63)) != 0 {
            if !in_battle {
                toast = Some("In-Battle Bag items work during battles".to_owned());
            } else if !self.is_macro_busy() {
                let item_id = (req_item & 0xFFFF) as u16;
                let target_slot = ((req_item >> 16) & 0xFF) as u8;
                let move_slot = ((req_item >> 24) & 0xFF) as u8;
                match battle_hook.try_battle_item(mem, item_id, target_slot, move_slot) {
                    DirectResult::Handled(msg) => {
                        self.battle_needs_b_reset = false;
                        toast = msg.map(str::to_owned);
                    }
                    DirectResult::HandledMsg(msg) => {
                        self.battle_needs_b_reset = false;
                        toast = Some(msg);
                    }
                    DirectResult::Fallback => {
                        let reset_b = std::mem::take(&mut self.battle_needs_b_reset);
                        crate::one_screen::request_raw_bottom(true);
                        self.macro_queue.clear();
                        self.macro_queue
                            .extend(build_battle_main_tap_macro((48, 212), reset_b));
                        toast = Some(format!(
                            "[MACRO: {}] Opening 3DS Bag…",
                            battle_hook.last_fallback_reason()
                        ));
                    }
                }
            }
        }

        let req_move_tgt = PENDING_BATTLE_MOVE_TARGET.swap(0, Ordering::AcqRel);
        if (req_move_tgt & (1u32 << 31)) != 0 && in_battle && !self.is_macro_busy() {
            let slot = (req_move_tgt & 0xFF) as u8;
            let want_mega = ((req_move_tgt >> 8) & 0xFF) != 0;
            let target_pos = ((req_move_tgt >> 16) & 0xFF) as u8;
            match battle_hook.try_battle_move(mem, slot, want_mega, Some(target_pos)) {
                DirectResult::Handled(msg) => {
                    self.battle_needs_b_reset = false;
                    toast = msg.map(str::to_owned);
                }
                DirectResult::HandledMsg(msg) => {
                    self.battle_needs_b_reset = false;
                    toast = Some(msg);
                }
                DirectResult::Fallback => {
                    let reset_b = std::mem::take(&mut self.battle_needs_b_reset);
                    self.macro_queue.clear();
                    self.macro_queue
                        .extend(build_battle_move_macro(slot, want_mega, reset_b));
                    toast = Some(format!(
                        "[MACRO: {}] Tapping Move #{}…",
                        battle_hook.last_fallback_reason(),
                        slot + 1
                    ));
                }
            }
        }

        let req_tap = PENDING_BOTTOM_TAP_XY.swap(0, Ordering::AcqRel);
        if (req_tap & 0x8000_0000) != 0 && !self.is_macro_busy() {
            let x = ((req_tap >> 16) & 0x1FF) as u16;
            let y = (req_tap & 0xFF) as u16;
            self.macro_queue.clear();
            self.macro_queue.extend(build_touch_tap_macro((x, y)));
            if toast.is_none() {
                toast = Some("[MACRO] Running touch/button macro…".to_owned());
            }
        }

        let ui_act = PENDING_UI_ACTION.swap(0, Ordering::AcqRel);
        if ui_act != 0 {
            let macro_len_before = self.macro_queue.len();
            match ui_act {
                1..=4 if in_battle => {
                    if !self.is_macro_busy() {
                        match battle_hook.try_battle_move(mem, (ui_act - 1) as u8, false, None) {
                            DirectResult::Handled(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = msg.map(str::to_owned);
                            }
                            DirectResult::HandledMsg(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = Some(msg);
                            }
                            DirectResult::Fallback => {
                                let reset_b = std::mem::take(&mut self.battle_needs_b_reset);
                                self.macro_queue.clear();
                                self.macro_queue.extend(build_battle_move_macro(
                                    (ui_act - 1) as u8,
                                    false,
                                    reset_b,
                                ));
                                toast = Some(format!(
                                    "[MACRO: {}] Tapping Move #{}…",
                                    battle_hook.last_fallback_reason(),
                                    ui_act
                                ));
                            }
                        }
                    }
                }
                11..=14 if in_battle => {
                    if !self.is_macro_busy() {
                        match battle_hook.try_battle_move(mem, (ui_act - 11) as u8, true, None) {
                            DirectResult::Handled(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = msg.map(str::to_owned);
                            }
                            DirectResult::HandledMsg(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = Some(msg);
                            }
                            DirectResult::Fallback => {
                                let reset_b = std::mem::take(&mut self.battle_needs_b_reset);
                                self.macro_queue.clear();
                                self.macro_queue.extend(build_battle_move_macro(
                                    (ui_act - 11) as u8,
                                    true,
                                    reset_b,
                                ));
                                toast = Some(format!(
                                    "[MACRO: {}] Tapping Mega Move #{}…",
                                    battle_hook.last_fallback_reason(),
                                    ui_act - 10
                                ));
                            }
                        }
                    }
                }
                20 if in_battle => {
                    if !self.is_macro_busy() {
                        crate::one_screen::request_raw_bottom(true);
                        match battle_hook.try_battle_menu_action(mem, 4) {
                            DirectResult::Handled(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = msg.map(str::to_owned);
                            }
                            DirectResult::HandledMsg(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = Some(msg);
                            }
                            DirectResult::Fallback => {
                                let reset_b = std::mem::take(&mut self.battle_needs_b_reset);
                                self.macro_queue.clear();
                                self.macro_queue
                                    .extend(build_battle_main_tap_macro((48, 212), reset_b));
                                toast = Some(format!(
                                    "[MACRO: {}] Tapping Bag…",
                                    battle_hook.last_fallback_reason()
                                ));
                            }
                        }
                    }
                }
                21 if in_battle => {
                    if !self.is_macro_busy() {
                        crate::one_screen::request_raw_bottom(true);
                        match battle_hook.try_battle_menu_action(mem, 5) {
                            DirectResult::Handled(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = msg.map(str::to_owned);
                            }
                            DirectResult::HandledMsg(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = Some(msg);
                            }
                            DirectResult::Fallback => {
                                let reset_b = std::mem::take(&mut self.battle_needs_b_reset);
                                self.macro_queue.clear();
                                self.macro_queue
                                    .extend(build_battle_main_tap_macro((272, 212), reset_b));
                                toast = Some(format!(
                                    "[MACRO: {}] Tapping Pokémon…",
                                    battle_hook.last_fallback_reason()
                                ));
                            }
                        }
                    }
                }
                22 if in_battle => {
                    if !self.is_macro_busy() {
                        match battle_hook.try_battle_menu_action(mem, 2) {
                            DirectResult::Handled(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = msg.map(str::to_owned);
                            }
                            DirectResult::HandledMsg(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = Some(msg);
                            }
                            DirectResult::Fallback => {
                                let reset_b = std::mem::take(&mut self.battle_needs_b_reset);
                                self.macro_queue.clear();
                                self.macro_queue
                                    .extend(build_battle_main_tap_macro((160, 214), reset_b));
                                toast = Some(format!(
                                    "[MACRO: {}] Tapping Run…",
                                    battle_hook.last_fallback_reason()
                                ));
                            }
                        }
                    }
                }
                71..=76 if in_battle => {
                    if !self.is_macro_busy() {
                        let target_slot = (ui_act - 71) as u8;
                        match battle_hook.try_battle_switch(mem, target_slot) {
                            DirectResult::Handled(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = msg.map(str::to_owned);
                            }
                            DirectResult::HandledMsg(msg) => {
                                self.battle_needs_b_reset = false;
                                toast = Some(msg);
                            }
                            DirectResult::Fallback => {
                                let reset_b = std::mem::take(&mut self.battle_needs_b_reset);
                                crate::one_screen::request_raw_bottom(true);
                                self.macro_queue.clear();
                                self.macro_queue
                                    .extend(build_battle_main_tap_macro((272, 212), reset_b));
                                toast = Some(format!(
                                    "[MACRO: {}] Opening 3DS Switch…",
                                    battle_hook.last_fallback_reason()
                                ));
                            }
                        }
                    }
                }
                77 if in_battle || battle_hook.is_shinka_prompt_live() => {
                    match battle_hook.try_battle_yesno(mem, true) {
                        DirectResult::Handled(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            self.macro_queue.clear();
                            self.macro_queue.extend(build_button_tap_macro(PadState::A));
                            toast = Some(format!(
                                "[MACRO: {}] Prompt YES…",
                                battle_hook.last_fallback_reason()
                            ));
                        }
                    }
                }
                78 if in_battle || battle_hook.is_shinka_prompt_live() => {
                    match battle_hook.try_battle_yesno(mem, false) {
                        DirectResult::Handled(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            self.macro_queue.clear();
                            self.macro_queue.extend(build_button_tap_macro(PadState::B));
                            toast = Some(format!(
                                "[MACRO: {}] Prompt NO…",
                                battle_hook.last_fallback_reason()
                            ));
                        }
                    }
                }
                79 if in_battle => {
                    match battle_hook.try_cancel_pokelist(mem) {
                        DirectResult::Handled(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            self.macro_queue.clear();
                            self.macro_queue.extend(build_button_tap_macro(PadState::B));
                            toast = Some(format!(
                                "[MACRO: {}] Cancel Switch…",
                                battle_hook.last_fallback_reason()
                            ));
                        }
                    }
                }
                85..=88 if in_battle || battle_hook.is_waza_forget_live() => {
                    let slot = (ui_act - 85) as u8;
                    match battle_hook.try_waza_forget(mem, Some(slot)) {
                        DirectResult::Handled(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            crate::one_screen::request_raw_bottom(true);
                            toast = Some(format!(
                                "[MACRO: {}] Opening 3DS Move Forget…",
                                battle_hook.last_fallback_reason()
                            ));
                        }
                    }
                }
                89 if in_battle || battle_hook.is_waza_forget_live() => {
                    match battle_hook.try_waza_forget(mem, None) {
                        DirectResult::Handled(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            self.battle_needs_b_reset = false;
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            self.macro_queue.clear();
                            self.macro_queue.extend(build_button_tap_macro(PadState::B));
                            toast = Some(format!(
                                "[MACRO: {}] Cancel Move Learn…",
                                battle_hook.last_fallback_reason()
                            ));
                        }
                    }
                }
                30 => {
                    self.macro_queue.clear();
                    self.macro_queue.extend(build_button_tap_macro(PadState::A));
                }
                31 => {
                    self.macro_queue.clear();
                    self.macro_queue.extend(build_button_tap_macro(PadState::B));
                }
                32 => {
                    self.macro_queue.clear();
                    self.macro_queue.extend(build_touch_tap_macro((16, 16)));
                }
                33 => {
                    self.enqueue_button_tap(PadState::Y);
                }
                34 => {
                    self.enqueue_button_tap(PadState::L);
                }
                35 => {
                    self.enqueue_button_tap(PadState::R);
                }
                36 => {
                    self.enqueue_button_tap(PadState::X);
                }
                40..=45 => {
                    crate::one_screen::mark_x_menu_submenu_launched();
                    crate::one_screen::request_x_menu_open(false);
                    crate::one_screen::request_raw_bottom(true);
                    let slot = (ui_act - 40) as u8;
                    match field_hook.try_open_xmenu_submenu(mem, slot, true) {
                        DirectResult::Handled(msg) => {
                            self.macro_queue.clear();
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            self.macro_queue.clear();
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            let pt = XMENU_SLOT_COORDS[slot as usize];
                            self.macro_queue.clear();
                            self.macro_queue.extend(build_touch_tap_macro(pt));
                            toast = Some(format!(
                                "[MACRO: {}] Opening X-Menu item…",
                                field_hook.last_fallback_detail()
                            ));
                        }
                    }
                }
                46 => {
                    crate::one_screen::request_x_menu_open(false);
                    self.macro_queue.clear();
                    self.macro_queue.extend(build_button_tap_macro(PadState::B));
                }
                47 => {
                    crate::one_screen::request_x_menu_open(false);
                    crate::one_screen::request_raw_bottom(true);
                    self.macro_queue.clear();
                    self.macro_queue.extend(build_button_tap_macro(PadState::B));
                }
                48..=50 => {
                    let was_x_open = crate::one_screen::is_x_menu_open_live();
                    let in_submenu = (crate::one_screen::ui_state_bits() & (1 << 11)) == 0;
                    crate::one_screen::request_x_menu_open(false);
                    crate::one_screen::request_raw_bottom(true);
                    let mode = (ui_act - 47) as u8; // 48->1 (PSS), 49->2 (Amie), 50->3 (SuperTrainingHub)
                    crate::one_screen::request_sheet3_mode(mode);
                    let label = match ui_act {
                        48 => "PSS",
                        49 => "Pokémon-Amie",
                        _ => "Super Training Hub",
                    };
                    if in_submenu {
                        crate::one_screen::request_subscreen_tab_sync(mode);
                        self.macro_queue.clear();
                        self.macro_queue.extend(build_button_tap_macro(PadState::B));
                        toast = Some(format!("[MACRO: submenu-open] Opening {label}…"));
                    } else if was_x_open {
                        match field_hook.try_set_subscreen_tab(mem, mode, true) {
                            DirectResult::Handled(msg) => {
                                toast = msg.map(str::to_owned);
                            }
                            DirectResult::HandledMsg(msg) => {
                                toast = Some(msg);
                            }
                            DirectResult::Fallback => {
                                crate::one_screen::request_subscreen_tab_sync(mode);
                                toast = Some(format!(
                                    "[MACRO: {}] Opening {label}…",
                                    field_hook.last_fallback_detail()
                                ));
                            }
                        }
                        self.macro_queue.clear();
                        self.macro_queue.extend(build_button_tap_macro(PadState::B));
                    } else {
                        match field_hook.try_set_subscreen_tab(mem, mode, false) {
                            DirectResult::Handled(msg) => {
                                toast = msg.map(str::to_owned);
                            }
                            DirectResult::HandledMsg(msg) => {
                                toast = Some(msg);
                            }
                            DirectResult::Fallback => {
                                crate::one_screen::request_subscreen_tab_sync(mode);
                                toast = Some(format!(
                                    "[MACRO: {}] Opening {label}…",
                                    field_hook.last_fallback_detail()
                                ));
                            }
                        }
                    }
                }
                53 => {
                    crate::one_screen::set_save_dialog_active(false);
                    crate::one_screen::set_profile_app_active(false);
                    self.save_dialog_watch = None;
                    crate::one_screen::request_sheet3_mode(0);
                    crate::one_screen::request_raw_bottom(false);
                    if !in_battle && field_hook.is_in_pss_subscreen() {
                        if field_hook.last_cur_state() == 3 {
                            self.macro_queue.clear();
                            self.macro_queue.extend(build_button_tap_macro(PadState::B));
                            self.macro_queue.push_back(MacroStep {
                                touch: None,
                                buttons: PadState::empty(),
                                frames: 20,
                            });
                            self.macro_queue.extend(build_button_tap_macro(PadState::B));
                        } else {
                            self.enqueue_button_tap(PadState::B);
                        }
                        toast = Some("Closing PSS & returning to Overworld…".to_owned());
                    } else {
                        toast = Some("Returned to Overworld".to_owned());
                    }
                }
                54 => {
                    self.macro_queue.clear();
                    self.macro_queue.extend(build_touch_tap_macro((18, 14)));
                }
                55 => {
                    self.macro_queue.clear();
                    self.macro_queue.extend(build_touch_tap_macro((302, 14)));
                }
                56 => {
                    let stitched = crate::one_screen::toggle_amie_stitched();
                    toast = Some(if stitched {
                        "Amie: Stitched 2-Screen Minigame Canvas".to_owned()
                    } else {
                        "Amie: Full-Screen 1:1 Touch View".to_owned()
                    });
                }
                57 => {
                    let hud_on = crate::one_screen::toggle_arena_top_hud();
                    toast = Some(if hud_on {
                        "Arena Timer/Score HUD: Shown".to_owned()
                    } else {
                        "Arena Timer/Score HUD: Hidden (Max Shooter View)".to_owned()
                    });
                }
                58 => {
                    match field_hook.try_open_super_training_regimens(mem) {
                        DirectResult::Handled(msg) => {
                            self.macro_queue.clear();
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            self.macro_queue.clear();
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            self.macro_queue.clear();
                            self.macro_queue.extend(build_touch_tap_macro((28, 174)));
                            toast = Some(format!(
                                "[MACRO: {}] Opening Super Training Regimens…",
                                field_hook.last_fallback_detail()
                            ));
                        }
                    }
                }
                80 => {
                    match field_hook.try_open_super_training_party(mem) {
                        DirectResult::Handled(msg) => {
                            self.macro_queue.clear();
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            self.macro_queue.clear();
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            self.macro_queue.clear();
                            self.macro_queue.extend(build_touch_tap_macro((296, 174)));
                            toast = Some(format!(
                                "[MACRO: {}] Switching Super Training Pokémon…",
                                field_hook.last_fallback_detail()
                            ));
                        }
                    }
                }
                59 => {
                    self.macro_queue.clear();
                    self.macro_queue.extend(build_touch_tap_macro((288, 178)));
                    toast = Some("Returning to Super Training…".to_owned());
                }
                60 | 61 | 62 | 63 | 64 => {
                    let need_b = field_hook.needs_b_for_pss_subproc(ui_act);
                    match field_hook.try_pss_subproc(mem, ui_act) {
                        DirectResult::Handled(msg) => {
                            if need_b {
                                self.enqueue_button_tap(PadState::B);
                            }
                            if ui_act == 63 {
                                crate::one_screen::set_profile_app_active(true);
                            }
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            if need_b {
                                self.enqueue_button_tap(PadState::B);
                            }
                            if ui_act == 63 {
                                crate::one_screen::set_profile_app_active(true);
                            }
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            let reason = field_hook.last_fallback_detail();
                            match ui_act {
                                60 => {
                                    self.enqueue_touch_tap(160, 14);
                                    toast = Some(format!("[MACRO: {reason}] Opening PSS Menu…"));
                                }
                                61 => {
                                    crate::one_screen::request_pss_shortcut(1);
                                    toast = Some(format!("[MACRO: {reason}] Opening O-Powers…"));
                                }
                                62 => {
                                    crate::one_screen::request_pss_shortcut(2);
                                    toast = Some(format!("[MACRO: {reason}] Opening Holo Caster…"));
                                }
                                63 => {
                                    crate::one_screen::request_pss_shortcut(3);
                                    toast = Some(format!("[MACRO: {reason}] Opening PSS Profile…"));
                                }
                                _ => {
                                    crate::one_screen::request_pss_shortcut(4);
                                    toast = Some(format!("[MACRO: {reason}] Opening PSS Settings…"));
                                }
                            }
                        }
                    }
                }
                65 => {
                    self.enqueue_button_tap(PadState::B);
                    toast = Some("Returning to PSS Hub…".to_owned());
                }
                66 => {
                    self.enqueue_button_tap(PadState::UP);
                }
                67 => {
                    self.enqueue_button_tap(PadState::DOWN);
                }
                68 => {
                    self.enqueue_button_tap(PadState::LEFT);
                }
                69 => {
                    self.enqueue_button_tap(PadState::RIGHT);
                }
                70 => {
                    let exp = crate::one_screen::toggle_dual_preview_expanded();
                    toast = Some(if exp {
                        "Expanded Top Preview".to_owned()
                    } else {
                        "Returned to Interactive Split View".to_owned()
                    });
                }
                81 => {
                    crate::one_screen::set_salon_color_tab(false);
                }
                82 => {
                    crate::one_screen::set_salon_color_tab(true);
                }
                51 if !in_battle => {
                    let was_x_open = crate::one_screen::is_x_menu_open_live();
                    crate::one_screen::request_x_menu_open(false);
                    match field_hook.try_open_save(mem, true) {
                        DirectResult::Handled(msg) => {
                            crate::one_screen::request_raw_bottom(false);
                            crate::one_screen::set_save_dialog_active(true);
                            self.save_dialog_watch = Some((false, 0));
                            self.macro_queue.clear();
                            toast = msg.map(str::to_owned);
                        }
                        DirectResult::HandledMsg(msg) => {
                            crate::one_screen::request_raw_bottom(false);
                            crate::one_screen::set_save_dialog_active(true);
                            self.save_dialog_watch = Some((false, 0));
                            self.macro_queue.clear();
                            toast = Some(msg);
                        }
                        DirectResult::Fallback => {
                            crate::one_screen::set_save_dialog_active(false);
                            self.save_dialog_watch = None;
                            crate::one_screen::request_raw_bottom(true);
                            if !was_x_open {
                                self.macro_queue.clear();
                                self.macro_queue.extend(build_button_tap_macro(PadState::X));
                            }
                            toast = Some(format!(
                                "[MACRO: {}] Classic 3DS screen open — tap Save to save your game",
                                field_hook.last_fallback_detail()
                            ));
                        }
                    }
                }
                52 if !in_battle => {
                    toast = self.trigger_key_item_via_y(mem, ITEM_TOWN_MAP);
                }
                _ => {}
            }
                if toast.is_none()
                && self.macro_queue.len() > macro_len_before
                && matches!(
                    ui_act,
                    30..=32 | 46..=47 | 59 | 65..=69
                )
            {
                toast = Some("[MACRO] Running touch/button macro…".to_owned());
            }
        }

        toast
    }

    pub fn apply_macro_input(
        &mut self,
        configured: &mut InputState,
        user_touched_or_pressed: bool,
    ) {
        if user_touched_or_pressed && !self.macro_queue.is_empty() {
            self.macro_queue.clear();
            return;
        }
        if let Some(front) = self.macro_queue.front_mut() {
            if let Some(pt) = front.touch {
                configured.touch = Some(pt);
            }
            configured.buttons |= front.buttons;
            front.frames = front.frames.saturating_sub(1);
            if front.frames == 0 {
                self.macro_queue.pop_front();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_mon(slot: usize, species: u16, is_egg: bool, moves: [u16; 4]) -> PartyMonSummary {
        PartyMonSummary {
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
            level: 20,
            exp: 8000,
            hp: 50,
            hp_max: 50,
            held_item: 0,
            ability: 1,
            nature: 0,
            moves,
            ivs: [15; 6],
            evs: [0; 6],
            is_shiny: false,
            is_egg,
            egg_cycles: 0,
            egg_steps: 0,
            egg_steps_flame: 0,
        }
    }

    #[test]
    fn quick_throw_macro_has_expected_sequence_and_a_confirm() {
        let steps = build_quick_throw_macro(false);
        assert_eq!(steps.len(), 8);
        assert_eq!(steps[0].touch, Some((48, 212)));
        assert_eq!(steps[2].touch, Some((236, 72)));
        assert_eq!(steps[4].touch, Some((84, 58)));
        assert_eq!(steps[6].buttons, PadState::A);

        let steps_with_b = build_quick_throw_macro(true);
        assert_eq!(steps_with_b.len(), 10);
        assert_eq!(steps_with_b[0].buttons, PadState::B);
        assert_eq!(steps_with_b[2].touch, Some((48, 212)));
    }

    #[test]
    fn battle_move_and_action_macros_hit_expected_gen6_coords() {
        let normal = build_battle_move_macro(2, false, false);
        assert_eq!(normal.len(), 4);
        assert_eq!(normal[0].touch, Some((160, 100)));
        assert_eq!(normal[2].touch, Some((80, 140)));

        let mega = build_battle_move_macro(1, true, true);
        assert_eq!(mega.len(), 8);
        assert_eq!(mega[0].buttons, PadState::B);
        assert_eq!(mega[2].touch, Some((160, 100)));
        assert_eq!(mega[4].touch, Some((160, 208)));
        assert_eq!(mega[6].touch, Some((240, 60)));

        let run = build_battle_main_tap_macro((160, 214), false);
        assert_eq!(run.len(), 2);
        assert_eq!(run[0].touch, Some((160, 214)));

        let mut ctrl = FieldAndBattleController::default();
        assert!(!ctrl.is_macro_busy());
        ctrl.macro_queue.extend(mega);
        assert!(ctrl.is_macro_busy());
    }

    #[test]
    fn battle_macro_ignores_duplicate_tap_while_busy() {
        let cfg = PokeZConfig::default();
        let mut mem = Memory::new(false, 0);
        let mut ctrl = FieldAndBattleController::default();

        let mut hook = BattleHook::default();
        let mut fhook = FieldHook::default();
        request_ui_action(1);
        ctrl.sync_before_frame(&mut mem, &mut hook, &mut fhook, &cfg, true, false);
        assert!(ctrl.is_macro_busy());
        let first_len = ctrl.macro_queue.len();
        assert_eq!(ctrl.macro_queue.front().unwrap().touch, Some((160, 100)));

        // A second battle command while the first macro is still running is ignored
        request_ui_action(22);
        ctrl.sync_before_frame(&mut mem, &mut hook, &mut fhook, &cfg, true, false);
        assert_eq!(ctrl.macro_queue.len(), first_len);
        assert_eq!(ctrl.macro_queue.front().unwrap().touch, Some((160, 100)));
    }

    #[test]
    fn battle_macro_prepends_b_reset_only_after_raw_bottom_return() {
        let cfg = PokeZConfig::default();
        let mut mem = Memory::new(false, 0);
        let mut ctrl = FieldAndBattleController::default();
        let mut hook = BattleHook::default();
        let mut fhook = FieldHook::default();

        // Standard Corner Cluster move without prior raw bottom screen -> no B reset
        request_ui_action(1);
        ctrl.sync_before_frame(&mut mem, &mut hook, &mut fhook, &cfg, true, false);
        assert_eq!(ctrl.macro_queue.front().unwrap().touch, Some((160, 100)));
        assert!(ctrl.macro_queue.front().unwrap().buttons.is_empty());
        ctrl.macro_queue.clear();

        // User reveals raw 3DS screen in battle, then returns to Corner Cluster
        ctrl.sync_before_frame(&mut mem, &mut hook, &mut fhook, &cfg, true, true);
        ctrl.sync_before_frame(&mut mem, &mut hook, &mut fhook, &cfg, true, false);
        request_ui_action(22);
        ctrl.sync_before_frame(&mut mem, &mut hook, &mut fhook, &cfg, true, false);
        assert_eq!(ctrl.macro_queue.front().unwrap().buttons, PadState::B);

        // Next battle action after reset is consumed does not prepend B again
        ctrl.macro_queue.clear();
        request_ui_action(2);
        ctrl.sync_before_frame(&mut mem, &mut hook, &mut fhook, &cfg, true, false);
        assert_eq!(ctrl.macro_queue.front().unwrap().touch, Some((160, 100)));
        assert!(ctrl.macro_queue.front().unwrap().buttons.is_empty());
    }

    #[test]
    fn apply_macro_input_advances_frames_and_cancels_on_manual_input() {
        let mut ctrl = FieldAndBattleController::default();
        ctrl.macro_queue.extend(build_interact_macro()); // 5 frames of PadState::A

        let mut input = InputState::default();
        ctrl.apply_macro_input(&mut input, false);
        assert_eq!(input.buttons, PadState::A);
        assert_eq!(ctrl.macro_queue.front().unwrap().frames, 4);

        // User input cancels remaining queued macro frames immediately
        let mut manual = InputState::default();
        ctrl.apply_macro_input(&mut manual, true);
        assert!(ctrl.macro_queue.is_empty());
        assert!(manual.buttons.is_empty());
    }

    #[test]
    fn choose_field_user_slot_and_skill_mapping_work() {
        assert_eq!(move_id_to_field_skill_id(15), Some(0));
        assert_eq!(move_id_to_field_skill_id(57), Some(1));
        assert_eq!(move_id_to_field_skill_id(127), Some(2));
        assert_eq!(move_id_to_field_skill_id(70), Some(3));
        assert_eq!(move_id_to_field_skill_id(249), Some(4));
        assert_eq!(move_id_to_field_skill_id(19), Some(5));
        assert_eq!(move_id_to_field_skill_id(148), Some(6));
        assert_eq!(move_id_to_field_skill_id(91), Some(8));
        assert_eq!(move_id_to_field_skill_id(230), Some(9));
        assert_eq!(move_id_to_field_skill_id(33), None);

        let surf = field_move_spec(57).unwrap();
        let party = vec![
            dummy_mon(1, 133, true, [10, 0, 0, 0]),    // Egg (must be skipped)
            dummy_mon(2, 653, false, [10, 52, 0, 0]),  // Fennekin
            dummy_mon(3, 656, false, [1, 57, 98, 64]), // Knows Surf directly
        ];
        assert_eq!(choose_field_user_slot(&party, surf), Some(2));

        let party2 = vec![
            dummy_mon(1, 133, true, [10, 0, 0, 0]),
            dummy_mon(2, 656, false, [1, 45, 0, 0]),
        ];
        // Without dex cache loaded or Surf known, must NOT fall back to an incompatible slot
        assert_eq!(choose_field_user_slot(&party2, surf), None);
    }

    #[test]
    fn field_moves_never_mutate_live_party_pk6_bytes() {
        let mut mem = Memory::new(false, 0x0400_0000);
        let blk = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x2000)
            .unwrap();
        mem.map(
            0x08CE_0000,
            blk.addr,
            0x2000,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );
        let party_base = addr_with_delta(PARTY_BASE_ADDR, live_ram_delta());
        let mut mon_bytes = vec![0u8; LIVE_PARTY_SLOT_LEN];
        mon_bytes[0..4].copy_from_slice(&0x1234_5678u32.to_le_bytes()); // non-zero PV
        mon_bytes[8..10].copy_from_slice(&656u16.to_le_bytes()); // Froakie
        mon_bytes[0x5A..0x5C].copy_from_slice(&1u16.to_le_bytes()); // Pound
        mon_bytes[0x62] = 35;
        mon_bytes[0xEC..0xF0].copy_from_slice(&32u32.to_le_bytes()); // Lv. 5 cur HP
        mon_bytes[0xF0..0xF2].copy_from_slice(&20u16.to_le_bytes());
        mon_bytes[0xF2..0xF4].copy_from_slice(&20u16.to_le_bytes());
        mem.write_bytes(party_base, &mon_bytes);

        let mut before = vec![0u8; LIVE_PARTY_SLOT_LEN];
        mem.read_bytes(party_base, &mut before);

        let mut ctrl = FieldAndBattleController::default();
        let mut bh = BattleHook::default();
        let mut fh = FieldHook::default();
        let mut cfg = PokeZConfig::default();
        cfg.hm_freedom = true;

        request_field_move(15); // Cut
        let _ = ctrl.sync_before_frame(&mut mem, &mut bh, &mut fh, &cfg, false, false);
        request_field_move(19); // Fly
        let _ = ctrl.sync_before_frame(&mut mem, &mut bh, &mut fh, &cfg, false, false);

        let mut after = vec![0u8; LIVE_PARTY_SLOT_LEN];
        mem.read_bytes(party_base, &mut after);
        assert_eq!(before, after, "PK6 party bytes must remain untouched");
    }

    #[test]
    fn y_key_item_macro_sequence_is_valid() {
        let direct = build_y_key_item_macro(false);
        assert_eq!(direct.len(), 2);
        assert_eq!(direct[0].buttons, PadState::Y);
        assert!(direct.iter().all(|s| s.touch.is_none()));

        let from_x = build_y_key_item_macro(true);
        assert_eq!(from_x.len(), 4);
        assert_eq!(from_x[0].buttons, PadState::B);
        assert_eq!(from_x[2].buttons, PadState::Y);
        assert!(from_x.iter().all(|s| s.touch.is_none()));
    }
}
