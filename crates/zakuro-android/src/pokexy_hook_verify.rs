//! Scenario-verified runtime toast filtering & verification for `Pokemon Z` CRO hooks.
//!
//! Only the 25 untested hooks from `hook_input_tracker.md` produce user-facing popups, and
//! only AFTER observing the actual target state transition in-game (e.g. `WaitAct` root menu
//! advancing, `WaitPokeList` / `WaitYesNo` exiting, target CRO loading/exiting, or multi-state
//! telemetry transitions). All 21 previously-tested hooks and generic `[MACRO]` fallback banners
//! are silenced cleanly.

use serde::Serialize;

pub const UNTESTED_HOOK_COUNT: usize = 25;
pub const VERIFY_TIMEOUT_FRAMES: u16 = 180;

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
/// verified against post-frame game state transitions.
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

impl HookVerifyTracker {
    pub fn reset(&mut self) {
        self.pending = None;
        self.seen_holo_archive = false;
        self.seen_holo_playing = false;
        self.seen_cam_viewfinder = false;
        self.seen_cam_review = false;
        self.seen_promo_timeline = false;
        self.seen_promo_asset = false;
    }

    pub fn is_verified(&self, hook: UntestedHook) -> bool {
        self.verified[hook.index()]
    }

    /// Processes an outgoing runtime toast against tested/untested hook rules.
    /// Returns `Some(msg)` only when the toast should be shown immediately (non-hook user toasts
    /// or untested macro-fallback errors). Untested `[HOOK]` messages arm verification silently.
    pub fn observe_toast(&mut self, msg: String, snap: &VerifySnapshot) -> Option<String> {
        match classify_hook_toast(
            &msg,
            snap.battle_prompt_code,
            snap.pending_learn_move,
            snap.last_move_multi_target,
        ) {
            ToastAction::PassThrough(s) => Some(s),
            ToastAction::Suppress => None,
            ToastAction::MacroFallback(hook) => {
                if self.verified[hook.index()] {
                    None
                } else {
                    Some(format!("✗ HOOK FELL BACK TO MACRO ({})", hook.tracker_name()))
                }
            }
            ToastAction::Track(hook) => {
                if !self.verified[hook.index()] {
                    self.pending = Some(PendingVerification {
                        hook,
                        frames: 0,
                        armed_prompt_code: snap.battle_prompt_code,
                        armed_intro_step: snap.intro_step,
                    });
                }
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
        let mut out = Vec::new();

        if let Some(mut pending) = self.pending.take() {
            pending.frames = pending.frames.saturating_add(1);
            if Self::verify_pending(pending, snap) {
                self.verified[pending.hook.index()] = true;
                out.push(format!(
                    "✓ HOOK VERIFIED — Tick off: {}",
                    pending.hook.tracker_name()
                ));
            } else if pending.frames >= VERIFY_TIMEOUT_FRAMES {
                out.push(format!(
                    "✗ HOOK TIMED OUT — {}: scene did not advance",
                    pending.hook.tracker_name()
                ));
            } else {
                self.pending = Some(pending);
            }
        }

        // Passive telemetry 1: Live Naming Session Reader
        if !self.verified[UntestedHook::StrInputReader.index()]
            && snap.strinput_active
            && snap.strinput_live
        {
            self.verified[UntestedHook::StrInputReader.index()] = true;
            out.push(format!(
                "✓ HOOK VERIFIED — Tick off: {}",
                UntestedHook::StrInputReader.tracker_name()
            ));
        }

        // Passive telemetry 2: Holo Caster Archive vs Playback
        if snap.cro_hologram {
            if snap.hologram_playing {
                self.seen_holo_playing = true;
            } else {
                self.seen_holo_archive = true;
            }
            if !self.verified[UntestedHook::HoloCasterTelemetry.index()]
                && self.seen_holo_archive
                && self.seen_holo_playing
            {
                self.verified[UntestedHook::HoloCasterTelemetry.index()] = true;
                out.push(format!(
                    "✓ HOOK VERIFIED — Tick off: {}",
                    UntestedHook::HoloCasterTelemetry.tracker_name()
                ));
            }
        } else {
            self.seen_holo_archive = false;
            self.seen_holo_playing = false;
        }

        // Passive telemetry 3: Photo Spots Viewfinder vs Shooting/Review
        if snap.camera3d_state == 1 {
            self.seen_cam_viewfinder = true;
        } else if snap.camera3d_state >= 2 {
            self.seen_cam_review = true;
        } else {
            self.seen_cam_viewfinder = false;
            self.seen_cam_review = false;
        }
        if !self.verified[UntestedHook::PhotoSpotsTelemetry.index()]
            && self.seen_cam_viewfinder
            && self.seen_cam_review
        {
            self.verified[UntestedHook::PhotoSpotsTelemetry.index()] = true;
            out.push(format!(
                "✓ HOOK VERIFIED — Tick off: {}",
                UntestedHook::PhotoSpotsTelemetry.tracker_name()
            ));
        }

        // Passive telemetry 4: PR Video Studio Timeline vs Asset Editor
        if snap.cro_promotion {
            if snap.promo_edit_mode == 0 {
                self.seen_promo_timeline = true;
            } else {
                self.seen_promo_asset = true;
            }
            if !self.verified[UntestedHook::PrVideoTelemetry.index()]
                && self.seen_promo_timeline
                && self.seen_promo_asset
            {
                self.verified[UntestedHook::PrVideoTelemetry.index()] = true;
                out.push(format!(
                    "✓ HOOK VERIFIED — Tick off: {}",
                    UntestedHook::PrVideoTelemetry.tracker_name()
                ));
            }
        } else {
            self.seen_promo_timeline = false;
            self.seen_promo_asset = false;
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
}
