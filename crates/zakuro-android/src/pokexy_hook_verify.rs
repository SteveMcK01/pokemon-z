//! Scenario-verified runtime toast filtering & verification for `Pokemon Z` CRO hooks.
//!
//! Only the 25 untested hooks from `hook_input_tracker.md` produce user-facing popups, and
//! only AFTER observing the actual target state transition in-game (e.g. `WaitAct` root menu
//! advancing, `WaitPokeList` / `WaitYesNo` exiting, target CRO loading/exiting, or multi-state
//! telemetry transitions). All 21 previously-tested hooks and generic `[MACRO]` fallback banners
//! are silenced cleanly.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const UNTESTED_HOOK_COUNT: usize = 25;
pub const PRE_TESTED_HOOK_COUNT: usize = 23;
pub const VERIFY_TIMEOUT_FRAMES: u16 = 180;
const TRACKER_FILE_NAME: &str = "hook_verify_tracker.json";
const MAX_STORED_EVENTS: usize = 150;

static RESET_GEN: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[repr(u8)]
pub enum UntestedHook {
    DirectMysteryGift = 0,
    BattleMoveMega = 1,
    BattleMoveMultiTarget = 2,
    BattleBagItem = 3,
    BattleVoluntarySwitch = 4,
    BattleForcedSwitch = 5,
    BattleShiftSwitch = 6,
    BattleShiftYesNo = 7,
    BattleMoveLearnYesNo = 8,
    BattleGiveUpMoveYesNo = 9,
    SuperTrainingRegimens = 10,
    SuperTrainingParty = 11,
    StrInputReader = 12,
    StrInputConfirm = 13,
    StrInputCancel = 14,
    LangSelect = 15,
    TrainerAppearance = 16,
    StarterSelect = 17,
    MoveReplacement = 18,
    MoveDeleter = 19,
    MoveRelearner = 20,
    BattleFacilitySelect = 21,
    HoloCasterTelemetry = 22,
    PhotoSpotsTelemetry = 23,
    PrVideoTelemetry = 24,
}

impl UntestedHook {
    pub const ALL: [UntestedHook; UNTESTED_HOOK_COUNT] = [
        Self::DirectMysteryGift,
        Self::BattleMoveMega,
        Self::BattleMoveMultiTarget,
        Self::BattleBagItem,
        Self::BattleVoluntarySwitch,
        Self::BattleForcedSwitch,
        Self::BattleShiftSwitch,
        Self::BattleShiftYesNo,
        Self::BattleMoveLearnYesNo,
        Self::BattleGiveUpMoveYesNo,
        Self::SuperTrainingRegimens,
        Self::SuperTrainingParty,
        Self::StrInputReader,
        Self::StrInputConfirm,
        Self::StrInputCancel,
        Self::LangSelect,
        Self::TrainerAppearance,
        Self::StarterSelect,
        Self::MoveReplacement,
        Self::MoveDeleter,
        Self::MoveRelearner,
        Self::BattleFacilitySelect,
        Self::HoloCasterTelemetry,
        Self::PhotoSpotsTelemetry,
        Self::PrVideoTelemetry,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::DirectMysteryGift => "direct_mystery_gift",
            Self::BattleMoveMega => "battle_move_mega",
            Self::BattleMoveMultiTarget => "battle_move_multi_target",
            Self::BattleBagItem => "battle_bag_item",
            Self::BattleVoluntarySwitch => "battle_voluntary_switch",
            Self::BattleForcedSwitch => "battle_forced_switch",
            Self::BattleShiftSwitch => "battle_shift_switch",
            Self::BattleShiftYesNo => "battle_shift_yesno",
            Self::BattleMoveLearnYesNo => "battle_move_learn_yesno",
            Self::BattleGiveUpMoveYesNo => "battle_giveup_move_yesno",
            Self::SuperTrainingRegimens => "super_training_regimens",
            Self::SuperTrainingParty => "super_training_party",
            Self::StrInputReader => "strinput_reader",
            Self::StrInputConfirm => "strinput_confirm",
            Self::StrInputCancel => "strinput_cancel",
            Self::LangSelect => "lang_select",
            Self::TrainerAppearance => "trainer_appearance",
            Self::StarterSelect => "starter_select",
            Self::MoveReplacement => "move_replacement",
            Self::MoveDeleter => "move_deleter",
            Self::MoveRelearner => "move_relearner",
            Self::BattleFacilitySelect => "battle_facility_select",
            Self::HoloCasterTelemetry => "holocaster_telemetry",
            Self::PhotoSpotsTelemetry => "photospots_telemetry",
            Self::PrVideoTelemetry => "pr_video_telemetry",
        }
    }

    pub const fn category(self) -> &'static str {
        match self {
            Self::DirectMysteryGift => "1. Boot & Title",
            Self::BattleMoveMega
            | Self::BattleMoveMultiTarget
            | Self::BattleBagItem
            | Self::BattleVoluntarySwitch
            | Self::BattleForcedSwitch
            | Self::BattleShiftSwitch
            | Self::BattleShiftYesNo
            | Self::BattleMoveLearnYesNo
            | Self::BattleGiveUpMoveYesNo => "2. Battle Engine",
            Self::SuperTrainingRegimens | Self::SuperTrainingParty => {
                "3. Overworld Subscreen, PSS & X-Menu"
            }
            Self::StrInputReader | Self::StrInputConfirm | Self::StrInputCancel => {
                "4. Universal Naming Keyboard (Screen 32)"
            }
            Self::LangSelect | Self::TrainerAppearance | Self::StarterSelect => {
                "5. New Game Intro (Screens 29–31)"
            }
            Self::MoveReplacement
            | Self::MoveDeleter
            | Self::MoveRelearner
            | Self::BattleFacilitySelect => "6. Move Learning & Battle Facilities",
            Self::HoloCasterTelemetry => "7. Holo Caster & Mid-Game Suites",
            Self::PhotoSpotsTelemetry | Self::PrVideoTelemetry => {
                "8. Lumiose Creative & Styling Studios"
            }
        }
    }

    pub const fn cro_target(self) -> &'static str {
        match self {
            Self::DirectMysteryGift => "DllStartMenu.cro",
            Self::BattleMoveMega
            | Self::BattleMoveMultiTarget
            | Self::BattleBagItem
            | Self::BattleVoluntarySwitch
            | Self::BattleForcedSwitch
            | Self::BattleShiftSwitch
            | Self::BattleShiftYesNo
            | Self::BattleMoveLearnYesNo
            | Self::BattleGiveUpMoveYesNo => "DllBattle.cro",
            Self::SuperTrainingRegimens | Self::SuperTrainingParty => "DllField.cro",
            Self::StrInputReader | Self::StrInputConfirm | Self::StrInputCancel => {
                "DllStrInput.cro"
            }
            Self::LangSelect => "DllLangSelect.cro",
            Self::TrainerAppearance => "DllIntro.cro",
            Self::StarterSelect => "DllPoke3Select.cro",
            Self::MoveReplacement | Self::MoveDeleter => "DllWazaOboe.cro",
            Self::MoveRelearner => "DllWazaOmoidashi.cro",
            Self::BattleFacilitySelect => "DllBattlePartySelect.cro",
            Self::HoloCasterTelemetry => "DllHologramMail.cro",
            Self::PhotoSpotsTelemetry => "DllField.cro (app::camera3d)",
            Self::PrVideoTelemetry => "DllPromotion.cro",
        }
    }

    pub const fn tracker_name(self) -> &'static str {
        match self {
            Self::DirectMysteryGift => "Direct Mystery Gift Launch",
            Self::BattleMoveMega => "Direct Battle Move + Mega Evolution",
            Self::BattleMoveMultiTarget => "Direct Multi-Battle Move Target",
            Self::BattleBagItem => "Direct In-Battle Bag Item + BagSave::SubItem",
            Self::BattleVoluntarySwitch => "Direct Voluntary Party Switch (Root menu)",
            Self::BattleForcedSwitch => "Direct Forced Switch on KO",
            Self::BattleShiftSwitch => "Direct Shift Switch & Cancel",
            Self::BattleShiftYesNo => "Direct Shift Battle Yes/No Prompt",
            Self::BattleMoveLearnYesNo => "Move Learn Yes/No Prompt + Live Pending Move ID",
            Self::BattleGiveUpMoveYesNo => "Give Up Learning Move Yes/No Prompt",
            Self::SuperTrainingRegimens => "Direct Super Training Regimens (ui_act=58)",
            Self::SuperTrainingParty => "Direct Super Training Party/Summary (ui_act=80)",
            Self::StrInputReader => "Live Naming Session Reader",
            Self::StrInputConfirm => "Direct Naming Confirm (FinishAndCopyOutput)",
            Self::StrInputCancel => "Direct Naming Cancel (FinishAndCopyOutput)",
            Self::LangSelect => "Direct Language Select",
            Self::TrainerAppearance => "Direct Trainer Appearance Select",
            Self::StarterSelect => "Direct Starter Pokémon Selection",
            Self::MoveReplacement => "Direct 5-Move Replacement",
            Self::MoveDeleter => "Direct Move Deleter (new_move == 0)",
            Self::MoveRelearner => "Direct Move Relearner",
            Self::BattleFacilitySelect => "Direct Battle Maison / Institute Registration",
            Self::HoloCasterTelemetry => "Holo Caster Archive vs Playback State Telemetry",
            Self::PhotoSpotsTelemetry => "Photo Spots Viewfinder vs Shooting/Review Telemetry",
            Self::PrVideoTelemetry => "PR Video Studio Timeline vs Asset Editor Telemetry",
        }
    }

    pub const fn index(self) -> usize {
        self as u8 as usize
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastAction {
    PassThrough(String),
    Suppress,
    Track(UntestedHook),
    MacroFallback(UntestedHook),
}

/// Snapshot of loaded CRO modules and live hook telemetry used to verify that a dispatched
/// hook actually produced its intended in-game state transition.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerifySnapshot {
    pub cro_start_menu: bool,
    pub cro_strinput: bool,
    pub cro_lang: bool,
    pub cro_intro: bool,
    pub cro_starter: bool,
    pub cro_waza_oboe: bool,
    pub cro_waza_omoidashi: bool,
    pub cro_bps: bool,
    pub cro_training: bool,
    pub cro_pokelist: bool,
    pub cro_hologram: bool,
    pub cro_promotion: bool,
    pub battle_root_live: bool,
    pub battle_yesno_live: bool,
    pub battle_pokelist_live: bool,
    pub battle_prompt_code: u8,
    pub pending_learn_move: u16,
    pub in_battle: bool,
    pub strinput_active: bool,
    pub strinput_live: bool,
    pub intro_step: u8,
    pub camera3d_state: u8,
    pub hologram_playing: bool,
    pub promo_edit_mode: u8,
    pub facility_kind: u8,
    pub last_move_multi_target: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PendingVerification {
    hook: UntestedHook,
    frames: u16,
    armed_prompt_code: u8,
    armed_intro_step: u8,
}

/// Filters hook toasts so tested hooks stay silent while the 25 untested hooks are
/// verified against post-frame game state transitions and persisted to `<filesDir>/hook_verify_tracker.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HookStats {
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub success_count: u32,
    #[serde(default)]
    pub first_verified_epoch_s: u64,
    #[serde(default)]
    pub last_verified_epoch_s: u64,
    #[serde(default)]
    pub timeout_count: u32,
    #[serde(default)]
    pub fallback_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HookVerifyEvent {
    pub epoch_s: u64,
    pub hook_id: String,
    pub hook_name: String,
    pub outcome: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PersistedHookTracker {
    #[serde(default = "default_schema_version")]
    version: u32,
    #[serde(default)]
    untested: BTreeMap<String, HookStats>,
    #[serde(default)]
    pre_tested_hits: BTreeMap<String, u32>,
    #[serde(default)]
    events: Vec<HookVerifyEvent>,
}

fn default_schema_version() -> u32 {
    1
}

struct PreTestedHookSpec {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    cro: &'static str,
    toast_prefix: &'static str,
}

const PRE_TESTED_HOOKS: [PreTestedHookSpec; PRE_TESTED_HOOK_COUNT] = [
    PreTestedHookSpec {
        id: "fast_boot_title",
        name: "Fast Boot: Skip Title Movie & Splash",
        category: "1. Boot & Title",
        cro: "DllTitle.cro",
        toast_prefix: "[HOOK] Fast Boot: Skipped Title",
    },
    PreTestedHookSpec {
        id: "fast_boot_overworld",
        name: "Fast Boot: Auto-Continue straight to Overworld",
        category: "1. Boot & Title",
        cro: "DllStartMenu.cro",
        toast_prefix: "[HOOK] Fast Boot → Overworld",
    },
    PreTestedHookSpec {
        id: "direct_new_game",
        name: "Direct New Game Launch",
        category: "1. Boot & Title",
        cro: "DllStartMenu.cro",
        toast_prefix: "[HOOK] Direct New Game",
    },
    PreTestedHookSpec {
        id: "battle_move_single",
        name: "Direct Battle Move (Slots 1–4, Single Battle)",
        category: "2. Battle Engine",
        cro: "DllBattle.cro",
        toast_prefix: "[HOOK] Direct Move #",
    },
    PreTestedHookSpec {
        id: "battle_pokeball_quick",
        name: "Direct Poké Ball Quick-Throw + BagSave::SubItem",
        category: "2. Battle Engine",
        cro: "DllBattle.cro",
        toast_prefix: "[HOOK] Direct Poké Ball",
    },
    PreTestedHookSpec {
        id: "battle_run",
        name: "Direct Battle Run",
        category: "2. Battle Engine",
        cro: "DllBattle.cro",
        toast_prefix: "[HOOK] Direct Run",
    },
    PreTestedHookSpec {
        id: "subscreen_pss",
        name: "Direct Subscreen Tab Switch: PSS",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct PSS",
    },
    PreTestedHookSpec {
        id: "subscreen_amie",
        name: "Direct Subscreen Tab Switch: Pokémon-Amie",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct Pokémon-Amie",
    },
    PreTestedHookSpec {
        id: "subscreen_st_hub",
        name: "Direct Subscreen Tab Switch: Super Training Hub",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct Super Training",
    },
    PreTestedHookSpec {
        id: "pss_menu",
        name: "Direct PSS Menu (ui_act=60)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct PSS Menu",
    },
    PreTestedHookSpec {
        id: "pss_opowers",
        name: "Direct O-Powers (ui_act=61)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct O-Powers",
    },
    PreTestedHookSpec {
        id: "pss_holocaster",
        name: "Direct Holo Caster (ui_act=62)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct Holo Caster",
    },
    PreTestedHookSpec {
        id: "pss_profile",
        name: "Direct PSS Profile (ui_act=63)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct PSS Profile",
    },
    PreTestedHookSpec {
        id: "pss_settings",
        name: "Direct PSS Settings (ui_act=64)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct PSS Settings",
    },
    PreTestedHookSpec {
        id: "xmenu_save",
        name: "Direct Save (EventReport, ui_act=51)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct Save",
    },
    PreTestedHookSpec {
        id: "xmenu_pokedex",
        name: "Direct X-Menu Pokédex (ui_act=40)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct Pokédex",
    },
    PreTestedHookSpec {
        id: "xmenu_party",
        name: "Direct X-Menu Party (ui_act=41)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct Party",
    },
    PreTestedHookSpec {
        id: "xmenu_bag",
        name: "Direct X-Menu Bag (ui_act=42)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct Bag",
    },
    PreTestedHookSpec {
        id: "xmenu_trainer_card",
        name: "Direct X-Menu Trainer Card (ui_act=43)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct Trainer Card",
    },
    PreTestedHookSpec {
        id: "xmenu_options",
        name: "Direct X-Menu Options (ui_act=45)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "DllField.cro",
        toast_prefix: "[HOOK] Direct Options",
    },
    PreTestedHookSpec {
        id: "registered_key_item",
        name: "Direct Town Map / Registered Key Item (ui_act=52)",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "ItemInfo6.SelectItems + PadState::Y",
        toast_prefix: "[HOOK] Registered Item",
    },
    PreTestedHookSpec {
        id: "field_skill_direct",
        name: "Direct Field Skill Hook",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "code.bin FieldSkill::Execute",
        toast_prefix: "[HOOK] Field Skill:",
    },
    PreTestedHookSpec {
        id: "field_fly_townmap",
        name: "Direct Fly TownMap Hook",
        category: "3. Overworld Subscreen, PSS & X-Menu",
        cro: "code.bin LaunchTownmapHelper + EventSorawotobu",
        toast_prefix: "[HOOK] Direct Fly TownMap",
    },
];

#[derive(Debug, Default)]
pub struct HookVerifyTracker {
    verified: [bool; UNTESTED_HOOK_COUNT],
    pending: Option<PendingVerification>,
    seen_holo_archive: bool,
    seen_holo_playing: bool,
    seen_cam_viewfinder: bool,
    seen_cam_review: bool,
    seen_promo_timeline: bool,
    seen_promo_asset: bool,
    logged_strinput_session: bool,
    logged_holo_session: bool,
    logged_cam_session: bool,
    logged_promo_session: bool,
    files_dir: Option<PathBuf>,
    stats: [HookStats; UNTESTED_HOOK_COUNT],
    pre_tested_hits: BTreeMap<String, u32>,
    events: Vec<HookVerifyEvent>,
    seen_reset_gen: u64,
}

pub fn classify_hook_toast(
    msg: &str,
    prompt_code: u8,
    pending_learn_move: u16,
    multi_target: bool,
) -> ToastAction {
    if msg.starts_with("[MACRO") {
        if msg.contains("Opening 3DS Bag…") {
            return ToastAction::MacroFallback(UntestedHook::BattleBagItem);
        }
        if msg.contains("Tapping Mega Move") {
            return ToastAction::MacroFallback(UntestedHook::BattleMoveMega);
        }
        if msg.contains("Opening Super Training Regimens") {
            return ToastAction::MacroFallback(UntestedHook::SuperTrainingRegimens);
        }
        if msg.contains("Switching Super Training Pokémon") {
            return ToastAction::MacroFallback(UntestedHook::SuperTrainingParty);
        }
        return ToastAction::Suppress;
    }

    if msg.starts_with("[BOOT:") {
        return ToastAction::Suppress;
    }

    if !msg.starts_with("[HOOK]") {
        return ToastAction::PassThrough(msg.to_owned());
    }

    if msg == "[HOOK] Direct Mystery Gift" {
        return ToastAction::Track(UntestedHook::DirectMysteryGift);
    }
    if msg.starts_with("[HOOK] Direct Mega Move #") {
        return ToastAction::Track(UntestedHook::BattleMoveMega);
    }
    if msg.starts_with("[HOOK] Direct Move #") {
        return if multi_target {
            ToastAction::Track(UntestedHook::BattleMoveMultiTarget)
        } else {
            ToastAction::Suppress
        };
    }
    if msg.starts_with("[HOOK] Direct Item #") {
        return ToastAction::Track(UntestedHook::BattleBagItem);
    }
    if msg.starts_with("[HOOK] Direct Switch →") {
        return ToastAction::Track(UntestedHook::BattleVoluntarySwitch);
    }
    if msg.starts_with("[HOOK] Forced Switch →") {
        return ToastAction::Track(UntestedHook::BattleForcedSwitch);
    }
    if msg.starts_with("[HOOK] Shift Switch →") || msg == "[HOOK] Shift Switch Cancelled" {
        return ToastAction::Track(UntestedHook::BattleShiftSwitch);
    }
    if msg.starts_with("[HOOK] Battle Prompt →") {
        let hook = if prompt_code == 7 {
            UntestedHook::BattleGiveUpMoveYesNo
        } else if prompt_code == 6 || pending_learn_move != 0 {
            UntestedHook::BattleMoveLearnYesNo
        } else {
            UntestedHook::BattleShiftYesNo
        };
        return ToastAction::Track(hook);
    }
    if msg == "[HOOK] Direct Super Training Regimens" {
        return ToastAction::Track(UntestedHook::SuperTrainingRegimens);
    }
    if msg == "[HOOK] Direct Super Training Party" {
        return ToastAction::Track(UntestedHook::SuperTrainingParty);
    }
    if msg == "[HOOK] StrInput Confirm" {
        return ToastAction::Track(UntestedHook::StrInputConfirm);
    }
    if msg == "[HOOK] StrInput Cancel" {
        return ToastAction::Track(UntestedHook::StrInputCancel);
    }
    if msg == "[HOOK] Direct Language Select" {
        return ToastAction::Track(UntestedHook::LangSelect);
    }
    if matches!(
        msg,
        "[HOOK] Direct Trainer Gender"
            | "[HOOK] Direct Trainer Appearance"
            | "[HOOK] Direct Appearance Back"
    ) {
        return ToastAction::Track(UntestedHook::TrainerAppearance);
    }
    if msg == "[HOOK] Direct Starter Select" {
        return ToastAction::Track(UntestedHook::StarterSelect);
    }
    if matches!(
        msg,
        "[HOOK] Direct 5-Move Replace" | "[HOOK] Direct 5-Move Cancel"
    ) {
        return ToastAction::Track(UntestedHook::MoveReplacement);
    }
    if msg == "[HOOK] Direct Move Deleter" {
        return ToastAction::Track(UntestedHook::MoveDeleter);
    }
    if matches!(
        msg,
        "[HOOK] Direct Move Relearner" | "[HOOK] Direct Move Relearner Cancel"
    ) {
        return ToastAction::Track(UntestedHook::MoveRelearner);
    }
    if msg == "[HOOK] Direct Battle Facility Select" {
        return ToastAction::Track(UntestedHook::BattleFacilitySelect);
    }

    ToastAction::Suppress
}

fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn format_epoch_utc(secs: u64) -> String {
    if secs == 0 {
        return "—".to_owned();
    }
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3_600;
    let mm = (rem % 3_600) / 60;
    let ss = rem % 60;
    // Howard Hinnant civil_from_days
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02} UTC")
}

fn load_persisted(files_dir: &Path) -> PersistedHookTracker {
    let path = files_dir.join(TRACKER_FILE_NAME);
    let Ok(text) = fs::read_to_string(&path) else {
        return PersistedHookTracker {
            version: 1,
            ..Default::default()
        };
    };
    serde_json::from_str(&text).unwrap_or_else(|_| PersistedHookTracker {
        version: 1,
        ..Default::default()
    })
}

fn save_persisted(files_dir: &Path, data: &PersistedHookTracker) {
    let path = files_dir.join(TRACKER_FILE_NAME);
    let tmp = files_dir.join(format!("{TRACKER_FILE_NAME}.tmp"));
    let Ok(json) = serde_json::to_string_pretty(data) else {
        return;
    };
    if fs::write(&tmp, json.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn reset_persisted_tracker(files_dir: &Path) -> Result<(), String> {
    let path = files_dir.join(TRACKER_FILE_NAME);
    let empty = PersistedHookTracker {
        version: 1,
        ..Default::default()
    };
    let json = serde_json::to_string_pretty(&empty).map_err(|e| e.to_string())?;
    let tmp = files_dir.join(format!("{TRACKER_FILE_NAME}.tmp"));
    fs::write(&tmp, json.as_bytes()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    RESET_GEN.fetch_add(1, Ordering::AcqRel);
    Ok(())
}

pub fn load_tracker_json(files_dir: &Path) -> String {
    let data = load_persisted(files_dir);
    let mut newly_verified = 0usize;
    let mut total_success_hits: u64 = 0;
    let mut hooks = Vec::with_capacity(PRE_TESTED_HOOK_COUNT + UNTESTED_HOOK_COUNT);

    for spec in PRE_TESTED_HOOKS {
        let hits = data.pre_tested_hits.get(spec.id).copied().unwrap_or(0);
        total_success_hits += hits as u64;
        hooks.push(serde_json::json!({
            "id": spec.id,
            "name": spec.name,
            "category": spec.category,
            "cro": spec.cro,
            "pre_tested": true,
            "verified": true,
            "success_count": hits,
            "first_verified_utc": "—",
            "last_verified_utc": "—",
            "timeout_count": 0,
            "fallback_count": 0,
        }));
    }

    for hook in UntestedHook::ALL {
        let st = data.untested.get(hook.id()).cloned().unwrap_or_default();
        if st.verified {
            newly_verified += 1;
        }
        total_success_hits += st.success_count as u64;
        hooks.push(serde_json::json!({
            "id": hook.id(),
            "name": hook.tracker_name(),
            "category": hook.category(),
            "cro": hook.cro_target(),
            "pre_tested": false,
            "verified": st.verified,
            "success_count": st.success_count,
            "first_verified_epoch_s": st.first_verified_epoch_s,
            "last_verified_epoch_s": st.last_verified_epoch_s,
            "first_verified_utc": format_epoch_utc(st.first_verified_epoch_s),
            "last_verified_utc": format_epoch_utc(st.last_verified_epoch_s),
            "timeout_count": st.timeout_count,
            "fallback_count": st.fallback_count,
        }));
    }

    let events: Vec<serde_json::Value> = data
        .events
        .iter()
        .rev()
        .map(|ev| {
            serde_json::json!({
                "epoch_s": ev.epoch_s,
                "utc": format_epoch_utc(ev.epoch_s),
                "hook_id": ev.hook_id,
                "hook_name": ev.hook_name,
                "outcome": ev.outcome,
            })
        })
        .collect();

    let total_hooks = PRE_TESTED_HOOK_COUNT + UNTESTED_HOOK_COUNT;
    let total_verified = PRE_TESTED_HOOK_COUNT + newly_verified;
    serde_json::json!({
        "ok": true,
        "total_hooks": total_hooks,
        "pre_tested_count": PRE_TESTED_HOOK_COUNT,
        "newly_verified_count": newly_verified,
        "total_untested": UNTESTED_HOOK_COUNT,
        "total_verified_count": total_verified,
        "remaining_count": UNTESTED_HOOK_COUNT.saturating_sub(newly_verified),
        "total_success_hits": total_success_hits,
        "hooks": hooks,
        "events": events,
    })
    .to_string()
}

pub fn render_tracker_markdown(files_dir: &Path) -> String {
    let data = load_persisted(files_dir);
    let newly_verified = UntestedHook::ALL
        .iter()
        .filter(|h| data.untested.get(h.id()).is_some_and(|s| s.verified))
        .count();
    let total_hooks = PRE_TESTED_HOOK_COUNT + UNTESTED_HOOK_COUNT;
    let total_verified = PRE_TESTED_HOOK_COUNT + newly_verified;
    let total_hits: u64 = data.pre_tested_hits.values().map(|&v| v as u64).sum::<u64>()
        + data
            .untested
            .values()
            .map(|s| s.success_count as u64)
            .sum::<u64>();

    let mut md = String::with_capacity(4096);
    md.push_str(&format!(
        "# Pokémon Z — Hook Input Verification Report ({total_verified}/{total_hooks} Verified)\n\n"
    ));
    md.push_str(&format!("- **Newly Verified In-Game:** {newly_verified} / {UNTESTED_HOOK_COUNT}\n"));
    md.push_str(&format!("- **Previously Tested Baseline:** {PRE_TESTED_HOOK_COUNT} / {PRE_TESTED_HOOK_COUNT}\n"));
    md.push_str(&format!("- **Total Successful Hook Detections Logged:** {total_hits}\n"));
    md.push_str(&format!("- **Exported:** {}\n\n---\n\n", format_epoch_utc(now_epoch_s())));

    let categories = [
        "1. Boot & Title",
        "2. Battle Engine",
        "3. Overworld Subscreen, PSS & X-Menu",
        "4. Universal Naming Keyboard (Screen 32)",
        "5. New Game Intro (Screens 29–31)",
        "6. Move Learning & Battle Facilities",
        "7. Holo Caster & Mid-Game Suites",
        "8. Lumiose Creative & Styling Studios",
    ];
    for cat in categories {
        md.push_str(&format!("## {cat}\n\n"));
        md.push_str("| Hook Function | CRO / Target | Tested | Successes | Timeouts / Fallbacks | Last Verified (UTC) |\n");
        md.push_str("| --- | --- | :---: | :---: | :---: | --- |\n");
        for spec in PRE_TESTED_HOOKS.iter().filter(|s| s.category == cat) {
            let hits = data.pre_tested_hits.get(spec.id).copied().unwrap_or(0);
            md.push_str(&format!(
                "| {} | `{}` | [x] | {} | 0 / 0 | Baseline |\n",
                spec.name, spec.cro, hits
            ));
        }
        for hook in UntestedHook::ALL.iter().copied().filter(|h| h.category() == cat) {
            let st = data.untested.get(hook.id()).cloned().unwrap_or_default();
            let mark = if st.verified { "x" } else { " " };
            md.push_str(&format!(
                "| {} | `{}` | [{}] | {} | {} / {} | {} |\n",
                hook.tracker_name(),
                hook.cro_target(),
                mark,
                st.success_count,
                st.timeout_count,
                st.fallback_count,
                format_epoch_utc(st.last_verified_epoch_s)
            ));
        }
        md.push('\n');
    }

    md.push_str("## Recent Verification Events\n\n");
    if data.events.is_empty() {
        md.push_str("_No in-game hook verification events recorded yet._\n");
    } else {
        md.push_str("| Timestamp (UTC) | Outcome | Hook |\n");
        md.push_str("| --- | --- | --- |\n");
        for ev in data.events.iter().rev().take(50) {
            md.push_str(&format!(
                "| {} | `{}` | {} |\n",
                format_epoch_utc(ev.epoch_s),
                ev.outcome,
                ev.hook_name
            ));
        }
    }
    md
}

impl HookVerifyTracker {
    pub fn attach_files_dir(&mut self, dir: &Path) {
        self.files_dir = Some(dir.to_path_buf());
        self.seen_reset_gen = RESET_GEN.load(Ordering::Acquire);
        let loaded = load_persisted(dir);
        self.verified = [false; UNTESTED_HOOK_COUNT];
        self.stats = Default::default();
        for hook in UntestedHook::ALL {
            if let Some(st) = loaded.untested.get(hook.id()) {
                self.verified[hook.index()] = st.verified;
                self.stats[hook.index()] = st.clone();
            }
        }
        self.pre_tested_hits = loaded.pre_tested_hits;
        self.events = loaded.events;
    }

    pub fn has_files_dir(&self) -> bool {
        self.files_dir.is_some()
    }

    pub fn reset(&mut self) {
        self.pending = None;
        self.seen_holo_archive = false;
        self.seen_holo_playing = false;
        self.seen_cam_viewfinder = false;
        self.seen_cam_review = false;
        self.seen_promo_timeline = false;
        self.seen_promo_asset = false;
        self.logged_strinput_session = false;
        self.logged_holo_session = false;
        self.logged_cam_session = false;
        self.logged_promo_session = false;
    }

    fn sync_reset_gen(&mut self) {
        let gen = RESET_GEN.load(Ordering::Acquire);
        if gen != self.seen_reset_gen {
            self.seen_reset_gen = gen;
            self.verified = [false; UNTESTED_HOOK_COUNT];
            self.stats = Default::default();
            self.pre_tested_hits.clear();
            self.events.clear();
            self.reset();
        }
    }

    fn persist(&self) {
        let Some(dir) = self.files_dir.as_deref() else {
            return;
        };
        let mut map = BTreeMap::new();
        for hook in UntestedHook::ALL {
            let st = &self.stats[hook.index()];
            if st.verified
                || st.success_count > 0
                || st.timeout_count > 0
                || st.fallback_count > 0
            {
                map.insert(hook.id().to_owned(), st.clone());
            }
        }
        let persisted = PersistedHookTracker {
            version: 1,
            untested: map,
            pre_tested_hits: self.pre_tested_hits.clone(),
            events: self.events.clone(),
        };
        save_persisted(dir, &persisted);
    }

    fn push_event(&mut self, hook_id: &str, hook_name: &str, outcome: &str, epoch_s: u64) {
        self.events.push(HookVerifyEvent {
            epoch_s,
            hook_id: hook_id.to_owned(),
            hook_name: hook_name.to_owned(),
            outcome: outcome.to_owned(),
        });
        if self.events.len() > MAX_STORED_EVENTS {
            let excess = self.events.len() - MAX_STORED_EVENTS;
            self.events.drain(0..excess);
        }
    }

    /// Records a verified hook transition; returns `Some(toast)` only on the first verification
    /// while still counting & persisting every repeat success.
    fn record_verified(&mut self, hook: UntestedHook) -> Option<String> {
        let idx = hook.index();
        let first_time = !self.verified[idx];
        let now = now_epoch_s();
        self.verified[idx] = true;
        let st = &mut self.stats[idx];
        st.verified = true;
        st.success_count = st.success_count.saturating_add(1);
        if st.first_verified_epoch_s == 0 {
            st.first_verified_epoch_s = now;
        }
        st.last_verified_epoch_s = now;
        self.push_event(hook.id(), hook.tracker_name(), "verified", now);
        self.persist();
        if first_time {
            Some(format!(
                "✓ HOOK VERIFIED — Tick off: {}",
                hook.tracker_name()
            ))
        } else {
            None
        }
    }

    fn record_failure(&mut self, hook: UntestedHook, outcome: &str) {
        let idx = hook.index();
        let now = now_epoch_s();
        let st = &mut self.stats[idx];
        if outcome == "timeout" {
            st.timeout_count = st.timeout_count.saturating_add(1);
        } else {
            st.fallback_count = st.fallback_count.saturating_add(1);
        }
        self.push_event(hook.id(), hook.tracker_name(), outcome, now);
        self.persist();
    }

    pub fn is_verified(&self, hook: UntestedHook) -> bool {
        self.verified[hook.index()]
    }

    pub fn success_count(&self, hook: UntestedHook) -> u32 {
        self.stats[hook.index()].success_count
    }

    /// Processes an outgoing runtime toast against tested/untested hook rules.
    /// Returns `Some(msg)` only when the toast should be shown immediately (non-hook user toasts
    /// or untested macro-fallback errors). Untested `[HOOK]` messages arm verification silently.
    pub fn observe_toast(&mut self, msg: String, snap: &VerifySnapshot) -> Option<String> {
        self.sync_reset_gen();
        match classify_hook_toast(
            &msg,
            snap.battle_prompt_code,
            snap.pending_learn_move,
            snap.last_move_multi_target,
        ) {
            ToastAction::PassThrough(s) => Some(s),
            ToastAction::Suppress => {
                if let Some(spec) = PRE_TESTED_HOOKS
                    .iter()
                    .find(|s| msg.starts_with(s.toast_prefix))
                {
                    let count = self.pre_tested_hits.entry(spec.id.to_owned()).or_insert(0);
                    *count = count.saturating_add(1);
                    self.persist();
                }
                None
            }
            ToastAction::MacroFallback(hook) => {
                self.record_failure(hook, "fallback");
                if self.verified[hook.index()] {
                    None
                } else {
                    Some(format!("✗ HOOK FELL BACK TO MACRO ({})", hook.tracker_name()))
                }
            }
            ToastAction::Track(hook) => {
                self.pending = Some(PendingVerification {
                    hook,
                    frames: 0,
                    armed_prompt_code: snap.battle_prompt_code,
                    armed_intro_step: snap.intro_step,
                });
                None
            }
        }
    }

    fn verify_pending(p: PendingVerification, snap: &VerifySnapshot) -> bool {
        match p.hook {
            UntestedHook::DirectMysteryGift => !snap.cro_start_menu,
            UntestedHook::BattleMoveMega
            | UntestedHook::BattleMoveMultiTarget
            | UntestedHook::BattleBagItem
            | UntestedHook::BattleVoluntarySwitch => !snap.battle_root_live || !snap.in_battle,
            UntestedHook::BattleForcedSwitch | UntestedHook::BattleShiftSwitch => {
                !snap.battle_pokelist_live || !snap.in_battle
            }
            UntestedHook::BattleShiftYesNo
            | UntestedHook::BattleMoveLearnYesNo
            | UntestedHook::BattleGiveUpMoveYesNo => {
                !snap.battle_yesno_live
                    || !snap.in_battle
                    || (p.armed_prompt_code != 0 && snap.battle_prompt_code != p.armed_prompt_code)
            }
            UntestedHook::SuperTrainingRegimens => snap.cro_training,
            UntestedHook::SuperTrainingParty => snap.cro_pokelist,
            UntestedHook::StrInputConfirm | UntestedHook::StrInputCancel => !snap.cro_strinput,
            UntestedHook::LangSelect => !snap.cro_lang,
            UntestedHook::TrainerAppearance => {
                !snap.cro_intro
                    || (p.armed_intro_step != 0
                        && snap.intro_step != 0
                        && snap.intro_step != p.armed_intro_step)
            }
            UntestedHook::StarterSelect => !snap.cro_starter,
            UntestedHook::MoveReplacement | UntestedHook::MoveDeleter => {
                !snap.cro_waza_oboe || snap.facility_kind != 1
            }
            UntestedHook::MoveRelearner => !snap.cro_waza_omoidashi || snap.facility_kind != 2,
            UntestedHook::BattleFacilitySelect => !snap.cro_bps || snap.facility_kind != 3,
            UntestedHook::StrInputReader
            | UntestedHook::HoloCasterTelemetry
            | UntestedHook::PhotoSpotsTelemetry
            | UntestedHook::PrVideoTelemetry => false,
        }
    }

    /// Evaluates active pending verifications and passive multi-state telemetry hooks after a frame.
    pub fn poll_after_frame(&mut self, snap: &VerifySnapshot) -> Vec<String> {
        self.sync_reset_gen();
        let mut out = Vec::new();

        if let Some(mut pending) = self.pending.take() {
            pending.frames = pending.frames.saturating_add(1);
            if Self::verify_pending(pending, snap) {
                if let Some(msg) = self.record_verified(pending.hook) {
                    out.push(msg);
                }
            } else if pending.frames >= VERIFY_TIMEOUT_FRAMES {
                let first_fail = !self.verified[pending.hook.index()];
                self.record_failure(pending.hook, "timeout");
                if first_fail {
                    out.push(format!(
                        "✗ HOOK TIMED OUT — {}: scene did not advance",
                        pending.hook.tracker_name()
                    ));
                }
            } else {
                self.pending = Some(pending);
            }
        }

        // Passive telemetry 1: Live Naming Session Reader
        if snap.strinput_active && snap.strinput_live {
            if !self.logged_strinput_session {
                self.logged_strinput_session = true;
                if let Some(msg) = self.record_verified(UntestedHook::StrInputReader) {
                    out.push(msg);
                }
            }
        } else {
            self.logged_strinput_session = false;
        }

        // Passive telemetry 2: Holo Caster Archive vs Playback
        if snap.cro_hologram {
            if snap.hologram_playing {
                self.seen_holo_playing = true;
            } else {
                self.seen_holo_archive = true;
            }
            if !self.logged_holo_session && self.seen_holo_archive && self.seen_holo_playing {
                self.logged_holo_session = true;
                if let Some(msg) = self.record_verified(UntestedHook::HoloCasterTelemetry) {
                    out.push(msg);
                }
            }
        } else {
            self.seen_holo_archive = false;
            self.seen_holo_playing = false;
            self.logged_holo_session = false;
        }

        // Passive telemetry 3: Photo Spots Viewfinder vs Shooting/Review
        if snap.camera3d_state == 1 {
            self.seen_cam_viewfinder = true;
        } else if snap.camera3d_state >= 2 {
            self.seen_cam_review = true;
        } else {
            self.seen_cam_viewfinder = false;
            self.seen_cam_review = false;
            self.logged_cam_session = false;
        }
        if !self.logged_cam_session && self.seen_cam_viewfinder && self.seen_cam_review {
            self.logged_cam_session = true;
            if let Some(msg) = self.record_verified(UntestedHook::PhotoSpotsTelemetry) {
                out.push(msg);
            }
        }

        // Passive telemetry 4: PR Video Studio Timeline vs Asset Editor
        if snap.cro_promotion {
            if snap.promo_edit_mode == 0 {
                self.seen_promo_timeline = true;
            } else {
                self.seen_promo_asset = true;
            }
            if !self.logged_promo_session && self.seen_promo_timeline && self.seen_promo_asset {
                self.logged_promo_session = true;
                if let Some(msg) = self.record_verified(UntestedHook::PrVideoTelemetry) {
                    out.push(msg);
                }
            }
        } else {
            self.seen_promo_timeline = false;
            self.seen_promo_asset = false;
            self.logged_promo_session = false;
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses_all_21_tested_hooks_and_passes_user_messages() {
        let mut tracker = HookVerifyTracker::default();
        let snap = VerifySnapshot::default();
        let tested = [
            "[HOOK] Fast Boot: Skipped Title",
            "[HOOK] Fast Boot → Overworld",
            "[HOOK] Direct Move #1",
            "[HOOK] Direct Poké Ball (×3)",
            "[HOOK] Direct Run",
            "[HOOK] Direct Fight",
            "[HOOK] Direct Bag",
            "[HOOK] Direct Pokémon",
            "[HOOK] Direct PSS",
            "[HOOK] Direct Pokémon-Amie",
            "[HOOK] Direct Super Training",
            "[HOOK] Direct PSS Menu",
            "[HOOK] Direct O-Powers",
            "[HOOK] Direct Holo Caster",
            "[HOOK] Direct PSS Profile",
            "[HOOK] Direct PSS Settings",
            "[HOOK] Direct Save",
            "[HOOK] Direct Pokédex",
            "[HOOK] Direct Party",
            "[HOOK] Direct Trainer Card",
            "[HOOK] Direct Options",
            "[HOOK] Direct X-Menu",
            "[MACRO] Running touch/button macro…",
            "[MACRO: no-cro] Tapping Move #2…",
            "[BOOT: boot_mode=normal]",
        ];
        for msg in tested {
            assert_eq!(
                tracker.observe_toast(msg.to_owned(), &snap),
                None,
                "tested toast must be suppressed: {msg}"
            );
            assert!(tracker.poll_after_frame(&snap).is_empty());
        }
        assert_eq!(
            tracker.observe_toast("Shiny Pikachu appeared!".to_owned(), &snap),
            Some("Shiny Pikachu appeared!".to_owned())
        );
    }

    #[test]
    fn verifies_active_untested_hook_only_after_transition_and_dedups() {
        let mut tracker = HookVerifyTracker::default();
        let mut snap = VerifySnapshot {
            in_battle: true,
            battle_root_live: true,
            ..Default::default()
        };

        // Arms silently on dispatch
        assert_eq!(
            tracker.observe_toast("[HOOK] Direct Mega Move #1".to_owned(), &snap),
            None
        );
        // No popup while menu is still live
        assert!(tracker.poll_after_frame(&snap).is_empty());

        // Menu closes / battle advances -> emits verification popup once
        snap.battle_root_live = false;
        let out = tracker.poll_after_frame(&snap);
        assert_eq!(
            out,
            vec!["✓ HOOK VERIFIED — Tick off: Direct Battle Move + Mega Evolution"]
        );
        assert!(tracker.is_verified(UntestedHook::BattleMoveMega));

        // Repeating the hook later stays silent once verified
        snap.battle_root_live = true;
        assert_eq!(
            tracker.observe_toast("[HOOK] Direct Mega Move #2".to_owned(), &snap),
            None
        );
        snap.battle_root_live = false;
        assert!(tracker.poll_after_frame(&snap).is_empty());
    }

    #[test]
    fn emits_timeout_if_untested_hook_never_advances_scene() {
        let mut tracker = HookVerifyTracker::default();
        let snap = VerifySnapshot {
            cro_lang: true,
            ..Default::default()
        };
        assert_eq!(
            tracker.observe_toast("[HOOK] Direct Language Select".to_owned(), &snap),
            None
        );
        for _ in 0..(VERIFY_TIMEOUT_FRAMES - 1) {
            assert!(tracker.poll_after_frame(&snap).is_empty());
        }
        let timed_out = tracker.poll_after_frame(&snap);
        assert_eq!(
            timed_out,
            vec!["✗ HOOK TIMED OUT — Direct Language Select: scene did not advance"]
        );
        assert!(!tracker.is_verified(UntestedHook::LangSelect));
    }

    #[test]
    fn verifies_all_four_passive_telemetry_hooks_across_state_transitions() {
        let mut tracker = HookVerifyTracker::default();

        // 1. Live Naming Session Reader
        let s1 = VerifySnapshot {
            strinput_active: true,
            strinput_live: true,
            ..Default::default()
        };
        assert_eq!(
            tracker.poll_after_frame(&s1),
            vec!["✓ HOOK VERIFIED — Tick off: Live Naming Session Reader"]
        );

        // 2. Holo Caster Archive -> Playback
        let holo_arch = VerifySnapshot {
            cro_hologram: true,
            hologram_playing: false,
            ..Default::default()
        };
        assert!(tracker.poll_after_frame(&holo_arch).is_empty());
        let holo_play = VerifySnapshot {
            cro_hologram: true,
            hologram_playing: true,
            ..Default::default()
        };
        assert_eq!(
            tracker.poll_after_frame(&holo_play),
            vec!["✓ HOOK VERIFIED — Tick off: Holo Caster Archive vs Playback State Telemetry"]
        );

        // 3. Photo Spots Viewfinder -> Review
        let cam_vf = VerifySnapshot {
            camera3d_state: 1,
            ..Default::default()
        };
        assert!(tracker.poll_after_frame(&cam_vf).is_empty());
        let cam_rev = VerifySnapshot {
            camera3d_state: 2,
            ..Default::default()
        };
        assert_eq!(
            tracker.poll_after_frame(&cam_rev),
            vec!["✓ HOOK VERIFIED — Tick off: Photo Spots Viewfinder vs Shooting/Review Telemetry"]
        );

        // 4. PR Video Timeline -> Asset Editor
        let pr_tl = VerifySnapshot {
            cro_promotion: true,
            promo_edit_mode: 0,
            ..Default::default()
        };
        assert!(tracker.poll_after_frame(&pr_tl).is_empty());
        let pr_asset = VerifySnapshot {
            cro_promotion: true,
            promo_edit_mode: 1,
            ..Default::default()
        };
        assert_eq!(
            tracker.poll_after_frame(&pr_asset),
            vec!["✓ HOOK VERIFIED — Tick off: PR Video Studio Timeline vs Asset Editor Telemetry"]
        );
    }

    #[test]
    fn distinguishes_multi_target_and_yesno_prompts_correctly() {
        let single = classify_hook_toast("[HOOK] Direct Move #1", 0, 0, false);
        assert_eq!(single, ToastAction::Suppress);

        let multi = classify_hook_toast("[HOOK] Direct Move #1", 0, 0, true);
        assert_eq!(multi, ToastAction::Track(UntestedHook::BattleMoveMultiTarget));

        let shift = classify_hook_toast("[HOOK] Battle Prompt → YES", 1, 0, false);
        assert_eq!(shift, ToastAction::Track(UntestedHook::BattleShiftYesNo));

        let learn = classify_hook_toast("[HOOK] Battle Prompt → YES", 6, 85, false);
        assert_eq!(learn, ToastAction::Track(UntestedHook::BattleMoveLearnYesNo));

        let giveup = classify_hook_toast("[HOOK] Battle Prompt → YES", 7, 0, false);
        assert_eq!(giveup, ToastAction::Track(UntestedHook::BattleGiveUpMoveYesNo));
    }

    #[test]
    fn persists_counts_timestamps_markdown_and_reset_on_disk() {
        let dir = std::env::temp_dir().join(format!("pokez_hook_verify_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut tracker = HookVerifyTracker::default();
        tracker.attach_files_dir(&dir);
        let mut snap = VerifySnapshot {
            in_battle: true,
            battle_root_live: true,
            ..Default::default()
        };

        // First verification -> toast emitted + persisted
        assert_eq!(tracker.observe_toast("[HOOK] Direct Mega Move #1".to_owned(), &snap), None);
        snap.battle_root_live = false;
        let first = tracker.poll_after_frame(&snap);
        assert_eq!(first.len(), 1);
        assert_eq!(tracker.success_count(UntestedHook::BattleMoveMega), 1);

        // Repeat success -> no duplicate toast, but increments count
        snap.battle_root_live = true;
        assert_eq!(tracker.observe_toast("[HOOK] Direct Mega Move #2".to_owned(), &snap), None);
        snap.battle_root_live = false;
        assert!(tracker.poll_after_frame(&snap).is_empty());
        assert_eq!(tracker.success_count(UntestedHook::BattleMoveMega), 2);

        // Also record a pre-tested baseline hit
        assert_eq!(tracker.observe_toast("[HOOK] Direct Run".to_owned(), &snap), None);

        // Reload fresh tracker from disk -> retains state
        let mut reloaded = HookVerifyTracker::default();
        reloaded.attach_files_dir(&dir);
        assert!(reloaded.is_verified(UntestedHook::BattleMoveMega));
        assert_eq!(reloaded.success_count(UntestedHook::BattleMoveMega), 2);

        // Check Markdown & JSON export
        let md = render_tracker_markdown(&dir);
        assert!(md.contains("24/48 Verified"));
        assert!(md.contains("| Direct Battle Move + Mega Evolution | `DllBattle.cro` | [x] | 2 |"));
        assert!(md.contains("| Direct Language Select | `DllLangSelect.cro` | [ ] | 0 |"));

        let json: serde_json::Value = serde_json::from_str(&load_tracker_json(&dir)).unwrap();
        assert_eq!(json["total_hooks"], 48);
        assert_eq!(json["newly_verified_count"], 1);
        assert_eq!(json["total_verified_count"], 24);
        assert_eq!(json["total_success_hits"], 3);

        // Reset clears persisted state & syncs live instance on next frame
        reset_persisted_tracker(&dir).unwrap();
        assert!(reloaded.poll_after_frame(&snap).is_empty());
        assert!(!reloaded.is_verified(UntestedHook::BattleMoveMega));
        assert_eq!(reloaded.success_count(UntestedHook::BattleMoveMega), 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
