//! CRO-driven Smart One-Screen scene detection & Fold/mobile adaptive layout.

use crate::pokexy_config::PokeZConfig;
use crate::settings::{Advanced, Layout};
use crate::touch_controls::bits;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI8, AtomicU32, AtomicU8, Ordering};

static PENDING_RAW_BOTTOM: AtomicI8 = AtomicI8::new(-1);
static PENDING_X_MENU: AtomicI8 = AtomicI8::new(-1);
static PENDING_X_SUBMENU_LAUNCHED: AtomicBool = AtomicBool::new(false);
static SHEET3_MODE: AtomicU8 = AtomicU8::new(0); // 0=None, 1=PssOffline, 2=Amie, 3=SuperTrainingHub
static PENDING_SUBSCREEN_TAB_SYNC: AtomicU8 = AtomicU8::new(0);
static PENDING_PSS_SHORTCUT: AtomicU8 = AtomicU8::new(0); // 1=O-Powers, 2=HoloCaster, 3=Profile, 4=Settings
static AMIE_STITCHED: AtomicBool = AtomicBool::new(false);
static ARENA_TOP_HUD: AtomicBool = AtomicBool::new(true);
static DUAL_PREVIEW_EXPANDED: AtomicBool = AtomicBool::new(false);
static SALON_COLOR_TAB: AtomicBool = AtomicBool::new(false);
static LIVE_UI_STATE_BITS: AtomicU32 = AtomicU32::new(0);
static LIVE_CRO_FLAGS: AtomicU32 = AtomicU32::new(0);
static SAVE_DIALOG_ACTIVE: AtomicBool = AtomicBool::new(false);
static PROFILE_APP_ACTIVE: AtomicBool = AtomicBool::new(false);
static BOOT_SKIP_ACTIVE: AtomicBool = AtomicBool::new(false);
static TOWN_MAP_RECT_X: AtomicI32 = AtomicI32::new(0);

pub const CRO_FLAG_BAG: u32 = 1 << 0;
pub const CRO_FLAG_TOWN_MAP: u32 = 1 << 1;
pub const CRO_FLAG_OTHER_SUBMENU: u32 = 1 << 2;
pub const CRO_FLAG_FIELD: u32 = 1 << 3;
pub const CRO_FLAG_DUAL_FULLSCREEN: u32 = 1 << 4;
pub const CRO_FLAG_BOTTOM_FULLSCREEN: u32 = 1 << 5;

pub fn set_save_dialog_active(active: bool) {
    SAVE_DIALOG_ACTIVE.store(active, Ordering::Release);
}

pub fn is_save_dialog_active() -> bool {
    SAVE_DIALOG_ACTIVE.load(Ordering::Acquire)
}

pub fn set_profile_app_active(active: bool) {
    PROFILE_APP_ACTIVE.store(active, Ordering::Release);
}

pub fn is_profile_app_active() -> bool {
    PROFILE_APP_ACTIVE.load(Ordering::Acquire)
}

pub fn set_boot_skip_active(active: bool) {
    BOOT_SKIP_ACTIVE.store(active, Ordering::Release);
}

pub fn is_boot_skip_active() -> bool {
    BOOT_SKIP_ACTIVE.load(Ordering::Acquire)
}

pub fn is_dual_fullscreen_active(scene: SceneKind) -> bool {
    scene == SceneKind::Menu && (live_cro_flags() & CRO_FLAG_DUAL_FULLSCREEN) != 0
}

pub fn is_bottom_fullscreen_active(scene: SceneKind) -> bool {
    (scene == SceneKind::Overworld && is_save_dialog_active())
        || (scene == SceneKind::Menu && (live_cro_flags() & CRO_FLAG_BOTTOM_FULLSCREEN) != 0)
        || (scene == SceneKind::BootOrTitle && is_profile_app_active())
}

/// Extracts raw anti-aliased premultiplied white caption text from the top
/// 3DS screen's dark-navy caption box while Profile (`app_id = 20`) is active.
/// Returns `(premul_rgba, crop_w, crop_h, min_active_row, max_active_row)`.
pub fn extract_profile_top_caption_rgba(
    top_rgba: &[u8],
    top_w: u32,
    top_h: u32,
) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    let needed = (top_w as usize).checked_mul(top_h as usize)?.checked_mul(4)?;
    if top_w == 0 || top_h == 0 || top_rgba.len() < needed {
        return None;
    }
    let x0 = (top_w * 56) / 400;
    let x1 = (top_w * 344) / 400;
    let y0 = (top_h * 196) / 240;
    let y1 = (top_h * 231) / 240;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let cw = x1 - x0;
    let ch = y1 - y0;
    let total = (cw as usize) * (ch as usize);
    let mut navy_count = 0usize;
    let mut out = vec![0u8; total * 4];
    let mut min_row = ch;
    let mut max_row = 0u32;

    for cy in 0..ch {
        let sy = y0 + cy;
        let mut row_active = false;
        for cx in 0..cw {
            let sx = x0 + cx;
            let src_i = ((sy * top_w + sx) * 4) as usize;
            let r = top_rgba[src_i];
            let g = top_rgba[src_i + 1];
            let b = top_rgba[src_i + 2];
            if r < 48 && g < 70 && b > r.saturating_add(15) {
                navy_count += 1;
            }
            let m = r.min(g);
            let a = if m <= 36 {
                0u8
            } else if m >= 216 {
                255u8
            } else {
                (((m - 36) as u32 * 255) / 180) as u8
            };
            if a > 0 {
                let dst_i = ((cy * cw + cx) * 4) as usize;
                out[dst_i] = a;
                out[dst_i + 1] = a;
                out[dst_i + 2] = a;
                out[dst_i + 3] = a;
                if a > 24 {
                    row_active = true;
                }
            }
        }
        if row_active {
            if cy < min_row {
                min_row = cy;
            }
            if cy > max_row {
                max_row = cy;
            }
        }
    }

    // Require the dark-navy caption box to be visible (>= 35% of crop pixels)
    // and at least one bright white text row.
    if navy_count * 100 < total * 35 || min_row > max_row {
        return None;
    }
    Some((out, cw, ch, min_row, max_row))
}

pub fn live_cro_flags() -> u32 {
    LIVE_CRO_FLAGS.load(Ordering::Acquire)
}
static TOWN_MAP_RECT_Y: AtomicI32 = AtomicI32::new(0);
static TOWN_MAP_RECT_W: AtomicI32 = AtomicI32::new(0);
static TOWN_MAP_RECT_H: AtomicI32 = AtomicI32::new(0);
static TOWN_MAP_WIN_W: AtomicI32 = AtomicI32::new(0);
static TOWN_MAP_WIN_H: AtomicI32 = AtomicI32::new(0);
static TOWN_MAP_TOUCH_X: AtomicI32 = AtomicI32::new(-1);
static TOWN_MAP_TOUCH_Y: AtomicI32 = AtomicI32::new(-1);
static TOWN_MAP_TOUCH_SEQ: AtomicU32 = AtomicU32::new(0);
static DUAL_TOP_RECT_X: AtomicI32 = AtomicI32::new(0);
static DUAL_TOP_RECT_Y: AtomicI32 = AtomicI32::new(0);
static DUAL_TOP_RECT_W: AtomicI32 = AtomicI32::new(0);
static DUAL_TOP_RECT_H: AtomicI32 = AtomicI32::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    BootOrTitle,
    Overworld,
    Cutscene,
    Battle,
    Menu,
    TownMap,
    SuperTrainingArena,
    SuperTrainingHub,
    Amie,
    PssOffline,
    ShopSell,
    Wardrobe,
    StrInput,
    LangSelect,
    Intro,
    StarterSelect,
    AmieMinigame,
    EggHatch,
    Evolution,
    CaptureRegister,
    HoloCasterArchive,
    HoloCasterPlayback,
    PhotoViewfinder,
    PhotoReview,
    PrVideoTimeline,
    PrVideoAssetEditor,
    SalonHairstyle,
    SalonHairColor,
}

impl SceneKind {
    pub fn code(self) -> u32 {
        match self {
            Self::BootOrTitle => 0,
            Self::Overworld => 1,
            Self::Cutscene => 2,
            Self::Battle => 3,
            Self::Menu => 4,
            Self::TownMap => 5,
            Self::SuperTrainingArena => 6,
            Self::SuperTrainingHub => 7,
            Self::Amie => 8,
            Self::PssOffline => 9,
            Self::ShopSell => 10,
            Self::Wardrobe => 11,
            Self::StrInput => 12,
            Self::LangSelect => 13,
            Self::Intro => 14,
            Self::StarterSelect => 15,
            Self::AmieMinigame => 16,
            Self::EggHatch => 17,
            Self::Evolution => 18,
            Self::CaptureRegister => 19,
            Self::HoloCasterArchive => 20,
            Self::HoloCasterPlayback => 21,
            Self::PhotoViewfinder => 22,
            Self::PhotoReview => 23,
            Self::PrVideoTimeline => 24,
            Self::PrVideoAssetEditor => 25,
            Self::SalonHairstyle => 26,
            Self::SalonHairColor => 27,
        }
    }

    pub fn is_split_left_43(self) -> bool {
        matches!(self, Self::TownMap | Self::SuperTrainingHub | Self::PssOffline)
    }

    pub fn is_sheet3_scene(self) -> bool {
        matches!(
            self,
            Self::SuperTrainingArena
                | Self::SuperTrainingHub
                | Self::Amie
                | Self::AmieMinigame
                | Self::PssOffline
        )
    }

    pub fn is_dual_bottom_primary(self) -> bool {
        matches!(
            self,
            Self::ShopSell
                | Self::Wardrobe
                | Self::HoloCasterArchive
                | Self::PrVideoAssetEditor
        )
    }

    pub fn is_dual_top_stack(self) -> bool {
        matches!(
            self,
            Self::PhotoViewfinder
                | Self::PrVideoTimeline
                | Self::SalonHairstyle
                | Self::SalonHairColor
        )
    }

    pub fn allows_battle_flag(self) -> bool {
        matches!(self, Self::Battle | Self::Overworld | Self::Menu)
    }
}

pub fn request_sheet3_mode(mode: u8) {
    SHEET3_MODE.store(mode.min(3), Ordering::Release);
}

pub fn sheet3_mode() -> u8 {
    SHEET3_MODE.load(Ordering::Acquire)
}

pub fn request_subscreen_tab_sync(mode: u8) {
    PENDING_SUBSCREEN_TAB_SYNC.store(mode.min(3), Ordering::Release);
}

pub fn take_subscreen_tab_sync() -> u8 {
    PENDING_SUBSCREEN_TAB_SYNC.swap(0, Ordering::AcqRel)
}

pub fn request_pss_shortcut(code: u8) {
    PENDING_PSS_SHORTCUT.store(code.min(4), Ordering::Release);
}

pub fn take_pss_shortcut() -> u8 {
    PENDING_PSS_SHORTCUT.swap(0, Ordering::AcqRel)
}

/// Samples an 8x6 grid across `x in [25%, 75%]`, `y in [28%, 68%]` of an RGBA8 3DS bottom-screen
/// frame to identify which Overworld bottom tab is currently active: `1=PSS`, `2=Amie`, `3=Super Training`.
pub fn classify_overworld_subscreen_rgba(pixels: &[u8], width: u32, height: u32) -> Option<u8> {
    if width < 8 || height < 8 || pixels.len() < (width as usize * height as usize * 4) {
        return None;
    }
    let mut votes = [0u32; 4]; // [unused, pss, amie, st]
    for gy in 0..6u32 {
        let py = ((height as f32) * (0.28 + (gy as f32 / 5.0) * 0.40))
            .round()
            .clamp(0.0, (height - 1) as f32) as u32;
        for gx in 0..8u32 {
            let px = ((width as f32) * (0.25 + (gx as f32 / 7.0) * 0.50))
                .round()
                .clamp(0.0, (width - 1) as f32) as u32;
            let off = ((py * width + px) * 4) as usize;
            let r = pixels[off] as i32;
            let g = pixels[off + 1] as i32;
            let b = pixels[off + 2] as i32;
            if r > 165 && g > 125 && b < 115 && r > b + 45 {
                votes[1] += 1; // PSS yellow/gold
            } else if r > 150 && b > 90 && r > g + 18 && r >= b {
                votes[2] += 1; // Amie pink/rose
            } else if b > 145 && b > r + 35 && g > 65 {
                votes[3] += 1; // Super Training blue/cyan
            }
        }
    }
    let mut ranked = [(1u8, votes[1]), (2u8, votes[2]), (3u8, votes[3])];
    ranked.sort_by(|a, b| b.1.cmp(&a.1));
    if ranked[0].1 >= 6 && ranked[0].1 > ranked[1].1 {
        Some(ranked[0].0)
    } else {
        None
    }
}

/// Chooses the shortest 3-tab carousel direction (`true = right`, `false = left`) from `current`
/// to `desired`, where `1=PSS`, `2=Amie`, `3=Super Training` (XY order: Amie <-> ST <-> PSS).
pub fn choose_subscreen_tab_arrow(current: u8, desired: u8) -> Option<bool> {
    match (current, desired) {
        (c, d) if c == d => None,
        (2, 3) | (3, 1) | (1, 2) => Some(true),
        (3, 2) | (1, 3) | (2, 1) => Some(false),
        _ => None,
    }
}

pub fn toggle_amie_stitched() -> bool {
    let next = !AMIE_STITCHED.load(Ordering::Acquire);
    AMIE_STITCHED.store(next, Ordering::Release);
    next
}

pub fn amie_stitched() -> bool {
    AMIE_STITCHED.load(Ordering::Acquire)
}

pub fn toggle_arena_top_hud() -> bool {
    let next = !ARENA_TOP_HUD.load(Ordering::Acquire);
    ARENA_TOP_HUD.store(next, Ordering::Release);
    next
}

pub fn arena_top_hud() -> bool {
    ARENA_TOP_HUD.load(Ordering::Acquire)
}

pub fn toggle_dual_preview_expanded() -> bool {
    let next = !DUAL_PREVIEW_EXPANDED.load(Ordering::Acquire);
    DUAL_PREVIEW_EXPANDED.store(next, Ordering::Release);
    next
}

pub fn dual_preview_expanded() -> bool {
    DUAL_PREVIEW_EXPANDED.load(Ordering::Acquire)
}

pub fn set_salon_color_tab(color: bool) {
    SALON_COLOR_TAB.store(color, Ordering::Release);
}

pub fn salon_color_tab() -> bool {
    SALON_COLOR_TAB.load(Ordering::Acquire)
}

pub fn publish_town_map_rect(x: i32, y: i32, w: i32, h: i32, ww: i32, wh: i32) {
    TOWN_MAP_RECT_X.store(x, Ordering::Release);
    TOWN_MAP_RECT_Y.store(y, Ordering::Release);
    TOWN_MAP_RECT_W.store(w, Ordering::Release);
    TOWN_MAP_RECT_H.store(h, Ordering::Release);
    TOWN_MAP_WIN_W.store(ww, Ordering::Release);
    TOWN_MAP_WIN_H.store(wh, Ordering::Release);
}

pub fn publish_dual_top_rect(x: i32, y: i32, w: i32, h: i32) {
    DUAL_TOP_RECT_X.store(x, Ordering::Release);
    DUAL_TOP_RECT_Y.store(y, Ordering::Release);
    DUAL_TOP_RECT_W.store(w, Ordering::Release);
    DUAL_TOP_RECT_H.store(h, Ordering::Release);
}

pub fn sync_scene_rects(desired: &Advanced, ww: u32, wh: u32, eff_scene: SceneKind) {
    if eff_scene.is_split_left_43() {
        let (rx, ry, rw, rh) = compute_custom_bottom_rect(desired, ww, wh);
        publish_town_map_rect(rx, ry, rw, rh, ww as i32, wh as i32);
    } else if eff_scene == SceneKind::Amie
        || eff_scene.is_dual_bottom_primary()
        || eff_scene.is_dual_top_stack()
    {
        let dual_scene = eff_scene.is_dual_bottom_primary() || eff_scene.is_dual_top_stack();
        let places = crate::geometry::places(desired, ww, wh, false);
        if let Some((v, _)) = places.iter().find(|(_, sh)| *sh == zakuro_gpu::Shown::Bottom) {
            publish_town_map_rect(
                v.x.round() as i32,
                v.y.round() as i32,
                v.width.round() as i32,
                v.height.round() as i32,
                ww as i32,
                wh as i32,
            );
        } else if dual_scene {
            publish_town_map_rect(0, 0, 0, 0, ww as i32, wh as i32);
        }
        if dual_scene {
            if let Some((v, _)) = places
                .iter()
                .find(|(_, sh)| matches!(*sh, zakuro_gpu::Shown::Top | zakuro_gpu::Shown::Both))
            {
                publish_dual_top_rect(
                    v.x.round() as i32,
                    v.y.round() as i32,
                    v.width.round() as i32,
                    v.height.round() as i32,
                );
            } else {
                publish_dual_top_rect(0, 0, 0, 0);
            }
        }
    }
}

pub fn publish_town_map_touch(tx: u16, ty: u16) {
    TOWN_MAP_TOUCH_X.store(tx as i32, Ordering::Release);
    TOWN_MAP_TOUCH_Y.store(ty as i32, Ordering::Release);
    TOWN_MAP_TOUCH_SEQ.fetch_add(1, Ordering::AcqRel);
}

pub fn town_map_state() -> [i32; 13] {
    [
        TOWN_MAP_RECT_X.load(Ordering::Acquire),
        TOWN_MAP_RECT_Y.load(Ordering::Acquire),
        TOWN_MAP_RECT_W.load(Ordering::Acquire),
        TOWN_MAP_RECT_H.load(Ordering::Acquire),
        TOWN_MAP_WIN_W.load(Ordering::Acquire),
        TOWN_MAP_WIN_H.load(Ordering::Acquire),
        TOWN_MAP_TOUCH_X.load(Ordering::Acquire),
        TOWN_MAP_TOUCH_Y.load(Ordering::Acquire),
        TOWN_MAP_TOUCH_SEQ.load(Ordering::Acquire) as i32,
        DUAL_TOP_RECT_X.load(Ordering::Acquire),
        DUAL_TOP_RECT_Y.load(Ordering::Acquire),
        DUAL_TOP_RECT_W.load(Ordering::Acquire),
        DUAL_TOP_RECT_H.load(Ordering::Acquire),
    ]
}

pub fn request_raw_bottom(show: bool) {
    PENDING_RAW_BOTTOM.store(if show { 1 } else { 0 }, Ordering::Release);
}

pub fn request_x_menu_open(open: bool) {
    PENDING_X_MENU.store(if open { 1 } else { 0 }, Ordering::Release);
}

pub fn mark_x_menu_submenu_launched() {
    PENDING_X_SUBMENU_LAUNCHED.store(true, Ordering::Release);
}

pub fn ui_state_bits() -> u32 {
    LIVE_UI_STATE_BITS.load(Ordering::Acquire)
}

pub fn is_x_menu_open_live() -> bool {
    (LIVE_UI_STATE_BITS.load(Ordering::Acquire) & (1 << 1)) != 0
}

pub fn publish_ui_state(
    in_battle: bool,
    x_menu_open: bool,
    raw_bottom_visible: bool,
    macro_busy: bool,
    scene: SceneKind,
    fly_mode: bool,
    raw_overworld: bool,
    amie_switch_screen: bool,
    pss_subscreen: bool,
    overworld_ready: bool,
    battle_prompt_state: u8,
    waza_forget_live: bool,
) {
    let bits = ((in_battle as u32) << 0)
        | ((x_menu_open as u32) << 1)
        | ((raw_bottom_visible as u32) << 2)
        | ((macro_busy as u32) << 3)
        | ((scene.code() & 0xF) << 4)
        | ((fly_mode as u32) << 8)
        | ((amie_stitched() as u32) << 9)
        | ((arena_top_hud() as u32) << 10)
        | ((raw_overworld as u32) << 11)
        | ((amie_switch_screen as u32) << 12)
        | ((pss_subscreen as u32) << 13)
        | ((dual_preview_expanded() as u32) << 14)
        | ((overworld_ready as u32) << 15)
        | (((battle_prompt_state as u32) & 0x7) << 16)
        | (((crate::pokexy_facility_hook::active_facility_kind() as u32) & 0x3) << 19)
        | (((scene.code() >> 4) & 0x3) << 21)
        | ((waza_forget_live as u32) << 23);
    LIVE_UI_STATE_BITS.store(bits, Ordering::Release);
}

fn normalize_cro_name(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    lower.strip_suffix(".cro").unwrap_or(&lower).to_owned()
}

fn inspect_cros<'a, I: IntoIterator<Item = &'a str>>(modules: I) -> (SceneKind, u32) {
    let mut has_strinput = false;
    let mut has_capture_register = false;
    let mut has_photo_viewer = false;
    let mut has_hologram_mail = false;
    let mut has_promotion = false;
    let mut has_salon = false;
    let mut has_lang = false;
    let mut has_intro = false;
    let mut has_starter = false;
    let mut has_battle = false;
    let mut has_town_map = false;
    let mut has_st_arena = false;
    let mut has_st_hub = false;
    let mut has_amie = false;
    let mut has_amie_minigame = false;
    let mut has_egg_hatch = false;
    let mut has_evolution = false;
    let mut has_pss = false;
    let mut has_wardrobe = false;
    let mut has_shop_sell = false;
    let mut has_zukan = false;
    let mut has_field = false;
    let mut has_cutscene = false;
    let mut has_menu = false;
    let mut flags = 0u32;

    for raw in modules {
        let name = normalize_cro_name(raw);
        if name.is_empty() {
            continue;
        }
        if name == "dllbag" {
            flags |= CRO_FLAG_BAG;
        }
        if name == "dlltownmap" {
            flags |= CRO_FLAG_TOWN_MAP;
        }
        if name.starts_with("dllzukan")
            || name.starts_with("dlltrainercard")
            || matches!(
                name.as_str(),
                "dllpokelist" | "dllconfig" | "dllreport" | "dllstatus"
            )
        {
            flags |= CRO_FLAG_OTHER_SUBMENU;
        }
        if name == "dllstrinput" {
            has_strinput = true;
        } else if name == "dllcaptureregister" {
            has_capture_register = true;
        } else if name == "dllphotoviewer" {
            has_photo_viewer = true;
        } else if name == "dlllangselect" {
            has_lang = true;
        } else if name == "dllintro" {
            has_intro = true;
        } else if name == "dllpoke3select" {
            has_starter = true;
        } else if name == "dllbattle" || name == "dllcolosseum" {
            has_battle = true;
        } else if name == "dllsparring" {
            has_st_arena = true;
        } else if name == "dllsparringmenu" {
            has_st_hub = true;
        } else if name == "dlltownmap" {
            has_town_map = true;
        } else if matches!(name.as_str(), "dllheading" | "dllnuts" | "dllpuzzle") {
            has_amie_minigame = true;
        } else if name == "dlleggdemo" {
            has_egg_hatch = true;
        } else if name == "dllshinkademo" {
            has_evolution = true;
        } else if matches!(name.as_str(), "dllkawaigari" | "dllkawaigariarrange")
            || name.starts_with("dllkawaigari")
        {
            has_amie = true;
        } else if name == "dllhologrammail" {
            has_hologram_mail = true;
        } else if name == "dllpromotion" {
            has_promotion = true;
        } else if name == "dllpssiconselect" {
            flags |= CRO_FLAG_DUAL_FULLSCREEN;
            has_menu = true;
        } else if name == "dllpssassistpower" || name.starts_with("dllpss") {
            has_pss = true;
        } else if name == "dllsalon" || name.starts_with("dllsalon") {
            has_salon = true;
        } else if name == "dllkisekae"
            || name.starts_with("dllkisekae")
            || name.starts_with("dllboutique")
        {
            has_wardrobe = true;
        } else if name == "dllbag" {
            has_shop_sell = true;
        } else if name == "dllfield" || name.starts_with("dllfieldevent") {
            has_field = true;
            flags |= CRO_FLAG_FIELD;
        } else if matches!(
            name.as_str(),
            "dlldendoudemo" | "dllstaffroll" | "dllfielddemo"
        ) {
            has_cutscene = true;
        } else if matches!(
            name.as_str(),
            "dllpokelist"
                | "dllbox"
                | "dllboxsearch"
                | "dllpcmenu"
                | "dllstatus"
                | "dllconfig"
                | "dllreport"
                | "dllgameclearsave"
                | "dllstartmenu"
                | "dllnumberinput"
                | "dlldialogcommon"
                | "dllpokeviewer"
                | "dllgift"
                | "dllgts"
                | "dllfriendentry"
                | "dllrandomtrade"
                | "dllbattlepartyselect"
                | "dllbattlematch"
                | "dllbattlehouseconnect"
                | "dllbattlevideoplayer"
                | "dllbattlevideosave"
                | "dlllivecup"
                | "dllsubscreentutorial"
                | "dlleshop"
                | "dllcommendation"
                | "dllcommwait"
                | "dllfatalerrorproc"
                | "dlltitle"
        ) || name.starts_with("dllzukan")
            || name.starts_with("dlltrainercard")
        {
            if name.starts_with("dllzukan") {
                has_zukan = true;
            }
            if matches!(name.as_str(), "dllreport" | "dllgameclearsave") {
                flags |= CRO_FLAG_BOTTOM_FULLSCREEN;
            }
            has_menu = true;
        }
    }

    let scene = if has_strinput {
        SceneKind::StrInput
    } else if has_capture_register {
        SceneKind::CaptureRegister
    } else if has_photo_viewer {
        SceneKind::PhotoReview
    } else if has_hologram_mail {
        SceneKind::HoloCasterArchive
    } else if has_promotion {
        SceneKind::PrVideoTimeline
    } else if has_salon {
        SceneKind::SalonHairstyle
    } else if has_lang {
        SceneKind::LangSelect
    } else if has_intro {
        SceneKind::Intro
    } else if has_starter {
        SceneKind::StarterSelect
    } else if has_egg_hatch {
        SceneKind::EggHatch
    } else if has_evolution {
        SceneKind::Evolution
    } else if has_battle {
        SceneKind::Battle
    } else if has_amie_minigame {
        SceneKind::AmieMinigame
    } else if has_st_arena {
        SceneKind::SuperTrainingArena
    } else if has_town_map && !has_zukan {
        SceneKind::TownMap
    } else if has_st_hub {
        SceneKind::SuperTrainingHub
    } else if has_amie {
        SceneKind::Amie
    } else if has_pss {
        SceneKind::PssOffline
    } else if has_wardrobe {
        SceneKind::Wardrobe
    } else if has_shop_sell && !has_menu {
        SceneKind::ShopSell
    } else if has_menu {
        SceneKind::Menu
    } else if has_cutscene {
        SceneKind::Cutscene
    } else if has_field {
        SceneKind::Overworld
    } else {
        SceneKind::BootOrTitle
    };
    (scene, flags)
}

pub fn classify_scene<'a, I: IntoIterator<Item = &'a str>>(modules: I) -> SceneKind {
    inspect_cros(modules).0
}

pub struct OneScreenState {
    last_cro_sig: String,
    scene: SceneKind,
    manual_override: Option<bool>,
    battle_pad_override: Option<bool>,
    x_peek: bool,
    x_menu_open: bool,
    x_menu_launched_submenu: bool,
    menu_exited_to_overworld: bool,
    prev_x_down: bool,
    prev_b_down: bool,
}

impl Default for OneScreenState {
    fn default() -> Self {
        Self {
            last_cro_sig: String::new(),
            scene: SceneKind::BootOrTitle,
            manual_override: None,
            battle_pad_override: None,
            x_peek: false,
            x_menu_open: false,
            x_menu_launched_submenu: false,
            menu_exited_to_overworld: false,
            prev_x_down: false,
            prev_b_down: false,
        }
    }
}

impl OneScreenState {
    pub fn reset(&mut self) {
        *self = Self::default();
        crate::pokexy_strinput_hook::reset_strinput_state();
        crate::pokexy_intro_hook::reset_intro_state();
        crate::pokexy_facility_hook::reset_facility_state();
        crate::pokexy_field_hook::reset_camera3d_state();
        PENDING_RAW_BOTTOM.store(-1, Ordering::Release);
        PENDING_X_MENU.store(-1, Ordering::Release);
        PENDING_X_SUBMENU_LAUNCHED.store(false, Ordering::Release);
        SHEET3_MODE.store(0, Ordering::Release);
        PENDING_SUBSCREEN_TAB_SYNC.store(0, Ordering::Release);
        AMIE_STITCHED.store(false, Ordering::Release);
        ARENA_TOP_HUD.store(true, Ordering::Release);
        DUAL_PREVIEW_EXPANDED.store(false, Ordering::Release);
        SALON_COLOR_TAB.store(false, Ordering::Release);
        LIVE_UI_STATE_BITS.store(0, Ordering::Release);
        LIVE_CRO_FLAGS.store(0, Ordering::Release);
        SAVE_DIALOG_ACTIVE.store(false, Ordering::Release);
        PROFILE_APP_ACTIVE.store(false, Ordering::Release);
        BOOT_SKIP_ACTIVE.store(false, Ordering::Release);
        DUAL_TOP_RECT_X.store(0, Ordering::Release);
        DUAL_TOP_RECT_Y.store(0, Ordering::Release);
        DUAL_TOP_RECT_W.store(0, Ordering::Release);
        DUAL_TOP_RECT_H.store(0, Ordering::Release);
    }

    pub fn scene(&self) -> SceneKind {
        self.scene
    }

    pub fn effective_scene(&self) -> SceneKind {
        if self.scene == SceneKind::Overworld {
            match crate::pokexy_field_hook::camera3d_state() {
                1 => return SceneKind::PhotoViewfinder,
                2 => return SceneKind::PhotoReview,
                _ => {}
            }
            match sheet3_mode() {
                1 => SceneKind::PssOffline,
                2 => SceneKind::Amie,
                3 => SceneKind::SuperTrainingHub,
                _ => SceneKind::Overworld,
            }
        } else if self.scene == SceneKind::HoloCasterArchive
            && (crate::pokexy_facility_hook::is_hologram_playing() || dual_preview_expanded())
        {
            SceneKind::HoloCasterPlayback
        } else if self.scene == SceneKind::PrVideoTimeline
            && crate::pokexy_facility_hook::promotion_edit_mode() == 1
        {
            SceneKind::PrVideoAssetEditor
        } else if self.scene == SceneKind::SalonHairstyle && salon_color_tab() {
            SceneKind::SalonHairColor
        } else {
            self.scene
        }
    }

    pub fn x_menu_open(&self) -> bool {
        self.x_menu_open
    }

    pub fn drain_requests(&mut self) {
        match PENDING_RAW_BOTTOM.swap(-1, Ordering::AcqRel) {
            0 => self.manual_override = Some(false),
            1 => {
                self.manual_override = Some(true);
                self.x_menu_open = false;
            }
            2 => self.manual_override = None,
            _ => {}
        }
        match PENDING_X_MENU.swap(-1, Ordering::AcqRel) {
            0 => self.x_menu_open = false,
            1 => {
                if self.scene == SceneKind::Overworld {
                    self.x_menu_open = true;
                    self.x_peek = false;
                    self.manual_override = None;
                    SHEET3_MODE.store(0, Ordering::Release);
                }
            }
            _ => {}
        }
        if PENDING_X_SUBMENU_LAUNCHED.swap(false, Ordering::AcqRel) {
            self.x_menu_launched_submenu = true;
            self.menu_exited_to_overworld = false;
        }
    }

    pub fn update_cros<'a, I: IntoIterator<Item = &'a str>>(
        &mut self,
        modules: I,
        native_gen6_ui: bool,
    ) {
        let mut names: Vec<String> = modules.into_iter().map(normalize_cro_name).collect();
        names.sort();
        names.dedup();
        let sig = names.join(",");
        if sig == self.last_cro_sig {
            return;
        }
        self.last_cro_sig = sig;
        let (new_scene, cro_flags) = inspect_cros(names.iter().map(String::as_str));
        LIVE_CRO_FLAGS.store(cro_flags, Ordering::Release);
        log::info!("One-Screen CROs: [{}] -> {:?} (flags=0x{:X})", self.last_cro_sig, new_scene, cro_flags);
        if new_scene != self.scene {
            let resync_x = self.scene == SceneKind::Menu
                && new_scene == SceneKind::Overworld
                && native_gen6_ui
                && self.x_menu_launched_submenu
                && !self.menu_exited_to_overworld;
            if matches!(new_scene, SceneKind::Battle | SceneKind::TownMap) {
                SHEET3_MODE.store(0, Ordering::Release);
            }
            if new_scene != SceneKind::Overworld {
                SAVE_DIALOG_ACTIVE.store(false, Ordering::Release);
            }
            if matches!(new_scene, SceneKind::Overworld | SceneKind::Battle) {
                PROFILE_APP_ACTIVE.store(false, Ordering::Release);
            }
            if !new_scene.is_dual_bottom_primary() && !new_scene.is_dual_top_stack() {
                DUAL_PREVIEW_EXPANDED.store(false, Ordering::Release);
            }
            if !matches!(
                new_scene,
                SceneKind::SalonHairstyle | SceneKind::SalonHairColor
            ) {
                SALON_COLOR_TAB.store(false, Ordering::Release);
            }
            self.manual_override = None;
            self.battle_pad_override = None;
            self.x_peek = false;
            self.x_menu_open = resync_x;
            self.scene = new_scene;
            if new_scene != SceneKind::Menu && !new_scene.is_dual_bottom_primary() {
                self.x_menu_launched_submenu = false;
                self.menu_exited_to_overworld = false;
            }
        }
    }

    pub fn effective_touch_visible(&self, cfg: &PokeZConfig) -> bool {
        if crate::pokexy_facility_hook::active_facility_kind() != 0
            && cfg.one_screen_mode
            && cfg.native_gen6_ui
        {
            return false;
        }
        let eff = self.effective_scene();
        if matches!(
            eff,
            SceneKind::TownMap
                | SceneKind::SuperTrainingHub
                | SceneKind::Amie
                | SceneKind::AmieMinigame
                | SceneKind::EggHatch
                | SceneKind::Evolution
                | SceneKind::CaptureRegister
                | SceneKind::HoloCasterArchive
                | SceneKind::HoloCasterPlayback
                | SceneKind::PhotoViewfinder
                | SceneKind::PhotoReview
                | SceneKind::PrVideoTimeline
                | SceneKind::PrVideoAssetEditor
                | SceneKind::SalonHairstyle
                | SceneKind::SalonHairColor
                | SceneKind::PssOffline
                | SceneKind::ShopSell
                | SceneKind::Wardrobe
        ) && cfg.one_screen_mode
            && cfg.native_gen6_ui
        {
            return false;
        }
        if cfg.one_screen_mode && cfg.native_gen6_ui {
            match eff {
                SceneKind::LangSelect
                    if crate::pokexy_intro_hook::is_lang_overlay_claiming_screen() =>
                {
                    return false;
                }
                SceneKind::StarterSelect
                    if crate::pokexy_intro_hook::is_starter_overlay_claiming_screen() =>
                {
                    return false;
                }
                SceneKind::StrInput if crate::pokexy_strinput_hook::is_session_live() => {
                    return false;
                }
                _ => {}
            }
        }
        if eff == SceneKind::SuperTrainingArena && cfg.one_screen_mode && cfg.native_gen6_ui {
            return true;
        }
        if (is_bottom_fullscreen_active(eff) || is_dual_fullscreen_active(eff))
            && cfg.one_screen_mode
            && cfg.native_gen6_ui
        {
            return false;
        }
        if cfg.battle_auto_hide && eff == SceneKind::Battle {
            self.battle_pad_override.unwrap_or(false)
        } else {
            cfg.touch_visible
        }
    }

    pub fn toggle_battle_pad(&mut self) -> bool {
        let next = !self.battle_pad_override.unwrap_or(false);
        self.battle_pad_override = Some(next);
        next
    }

    pub fn observe_buttons(
        &mut self,
        pad_bits: u32,
        touch: Option<(u16, u16)>,
        native_gen6_ui: bool,
    ) {
        let x_down = (pad_bits & bits::X) != 0;
        let b_down = (pad_bits & bits::B) != 0;
        let x_pressed = x_down && !self.prev_x_down;
        let b_pressed = b_down && !self.prev_b_down;
        self.prev_x_down = x_down;
        self.prev_b_down = b_down;

        if self.scene == SceneKind::Overworld {
            if x_pressed {
                SHEET3_MODE.store(0, Ordering::Release);
                if native_gen6_ui {
                    self.x_menu_open = !self.x_menu_open;
                    self.x_peek = false;
                    self.manual_override = None;
                } else {
                    self.x_peek = !self.x_peek;
                    self.manual_override = None;
                }
            } else if b_pressed {
                self.x_peek = false;
                self.x_menu_open = false;
            }
        } else if self.scene == SceneKind::Menu || self.scene.is_dual_bottom_primary() {
            // Bottom-right 3DS menu bar has X-close (left of return) and B-back (far right)
            if x_pressed || matches!(touch, Some((x, y)) if (240..=278).contains(&x) && y >= 204) {
                self.menu_exited_to_overworld = true;
            } else if b_pressed || matches!(touch, Some((x, y)) if x > 278 && y >= 204) {
                self.menu_exited_to_overworld = false;
            }
        }
    }

    pub fn toggle_manual(&mut self, cfg: &PokeZConfig) -> bool {
        let next = !self.bottom_visible(cfg);
        self.manual_override = Some(next);
        self.x_peek = false;
        self.x_menu_open = false;
        next
    }

    pub fn bottom_visible(&self, cfg: &PokeZConfig) -> bool {
        if let Some(forced) = self.manual_override {
            return forced;
        }
        let eff = self.effective_scene();
        if is_boot_skip_active()
            && cfg.one_screen_mode
            && cfg.native_gen6_ui
            && matches!(eff, SceneKind::BootOrTitle | SceneKind::Menu)
            && !is_profile_app_active()
        {
            return false;
        }
        if crate::pokexy_facility_hook::active_facility_kind() != 0
            && cfg.one_screen_mode
            && cfg.native_gen6_ui
        {
            return false;
        }
        if eff.is_sheet3_scene() {
            return true;
        }
        match eff {
            SceneKind::Overworld | SceneKind::Cutscene => {
                self.x_peek || (eff == SceneKind::Overworld && is_save_dialog_active())
            }
            SceneKind::EggHatch
            | SceneKind::Evolution
            | SceneKind::CaptureRegister
            | SceneKind::HoloCasterPlayback
            | SceneKind::PhotoReview => false,
            SceneKind::Battle | SceneKind::Intro => !(cfg.one_screen_mode && cfg.native_gen6_ui),
            SceneKind::StrInput => {
                !(cfg.one_screen_mode
                    && cfg.native_gen6_ui
                    && crate::pokexy_strinput_hook::is_session_live())
            }
            SceneKind::LangSelect => {
                !(cfg.one_screen_mode
                    && cfg.native_gen6_ui
                    && crate::pokexy_intro_hook::is_lang_overlay_claiming_screen())
            }
            SceneKind::StarterSelect => {
                !(cfg.one_screen_mode
                    && cfg.native_gen6_ui
                    && crate::pokexy_intro_hook::is_starter_overlay_claiming_screen())
            }
            SceneKind::BootOrTitle
            | SceneKind::Menu
            | SceneKind::TownMap
            | SceneKind::SuperTrainingArena
            | SceneKind::SuperTrainingHub
            | SceneKind::Amie
            | SceneKind::AmieMinigame
            | SceneKind::PssOffline
            | SceneKind::ShopSell
            | SceneKind::Wardrobe
            | SceneKind::HoloCasterArchive
            | SceneKind::PhotoViewfinder
            | SceneKind::PrVideoTimeline
            | SceneKind::PrVideoAssetEditor
            | SceneKind::SalonHairstyle
            | SceneKind::SalonHairColor => true,
        }
    }
}

pub fn compute_custom_bottom_rect(cfg: &Advanced, ww: u32, wh: u32) -> (i32, i32, i32, i32) {
    let layout_w = ww.max(1) as f32;
    let layout_h = wh.max(1) as f32;
    let size = (cfg.bottom_size.clamp(1, 100) as f32) / 100.0;
    let scale = (size * layout_w / 320.0).min(layout_h / 240.0);
    let width = 320.0 * scale;
    let height = 240.0 * scale;
    let x = ((cfg.bottom_x as f32 / 100.0) * layout_w)
        .min(layout_w - width)
        .max(0.0);
    let y = ((cfg.bottom_y as f32 / 100.0) * layout_h)
        .min(layout_h - height)
        .max(0.0);
    (
        x.round() as i32,
        y.round() as i32,
        width.round() as i32,
        height.round() as i32,
    )
}

pub fn effective_display(
    base: &Advanced,
    ww: u32,
    wh: u32,
    cfg: &PokeZConfig,
    sub_visible: bool,
    aspect_override: Option<f32>,
    scene: SceneKind,
    _raw_overworld: bool,
) -> Advanced {
    if !cfg.one_screen_mode {
        return base.clone();
    }
    let mut out = base.clone();
    out.swap_screens = false;
    if scene.is_split_left_43() && cfg.native_gen6_ui {
        out.layout = Layout::Custom;
        out.top_size = 0;
        let aspect = (ww.max(1) as f32) / (wh.max(1) as f32);
        let size_pct = ((0.66 / (0.75 * aspect)) * 100.0)
            .min(64.0)
            .clamp(32.0, 64.0)
            .round() as i32;
        out.bottom_x = 0;
        out.bottom_y = 8;
        out.bottom_size = size_pct;
        return out;
    }

    if scene.is_dual_bottom_primary() && cfg.native_gen6_ui {
        if dual_preview_expanded() {
            out.layout = Layout::TopOnly;
            out.swap_screens = false;
            return out;
        }
        out.layout = Layout::Custom;
        out.swap_screens = false;
        let aspect = (ww.max(1) as f32) / (wh.max(1) as f32);
        let bot_size = ((0.86 / (0.75 * aspect)) * 100.0)
            .min(66.0)
            .clamp(36.0, 66.0)
            .round() as i32;
        out.bottom_x = 0;
        out.bottom_y = 7;
        out.bottom_size = bot_size;
        let right_x = (bot_size + 1).min(68);
        let avail_w = (100 - right_x - 1).max(24);
        let top_size = avail_w.min(34);
        let top_x = right_x + (avail_w - top_size) / 2;
        out.top_x = top_x;
        out.top_y = 11;
        out.top_size = top_size;
        return out;
    }

    if scene.is_dual_top_stack() && cfg.native_gen6_ui {
        if dual_preview_expanded()
            || (scene == SceneKind::PrVideoTimeline
                && crate::pokexy_facility_hook::promotion_edit_mode() == 2)
        {
            out.layout = Layout::TopOnly;
            out.swap_screens = false;
            return out;
        }
        out.layout = Layout::Custom;
        out.swap_screens = false;
        let aspect = (ww.max(1) as f32) / (wh.max(1) as f32);
        let top_size = ((0.60 * (5.0 / 3.0) / aspect) * 100.0)
            .clamp(36.0, 96.0)
            .round() as i32;
        let top_x = ((100 - top_size) / 2).max(0);
        out.top_x = top_x;
        out.top_y = 6;
        out.top_size = top_size;
        let bot_size = ((0.28 * (4.0 / 3.0) / aspect) * 100.0)
            .clamp(16.0, 56.0)
            .round() as i32;
        out.bottom_x = 2;
        out.bottom_y = 69;
        out.bottom_size = bot_size;
        return out;
    }

    if let Some(target_aspect) = aspect_override {
        out.top_width = (240.0 * target_aspect).clamp(200.0, 640.0);
    }

    if scene == SceneKind::SuperTrainingArena && cfg.native_gen6_ui {
        out.layout = Layout::TopOnly;
        out.swap_screens = false;
        return out;
    }

    if scene == SceneKind::Amie && cfg.native_gen6_ui {
        if amie_stitched() {
            out.layout = Layout::Stacked;
            out.screen_gap = 0;
            out.swap_screens = false;
        } else {
            out.layout = Layout::BottomOnly;
            out.swap_screens = false;
        }
        return out;
    }

    if scene == SceneKind::AmieMinigame && cfg.native_gen6_ui {
        out.layout = Layout::Stacked;
        out.screen_gap = 0;
        out.swap_screens = false;
        return out;
    }

    if matches!(
        scene,
        SceneKind::EggHatch
            | SceneKind::Evolution
            | SceneKind::CaptureRegister
            | SceneKind::HoloCasterPlayback
            | SceneKind::PhotoReview
    ) && cfg.native_gen6_ui
    {
        out.layout = Layout::TopOnly;
        out.swap_screens = false;
        return out;
    }

    if is_bottom_fullscreen_active(scene) && cfg.native_gen6_ui {
        out.layout = Layout::BottomOnly;
        out.swap_screens = false;
        return out;
    }

    if is_dual_fullscreen_active(scene) && cfg.native_gen6_ui {
        let aspect = (ww.max(1) as f32) / (wh.max(1) as f32);
        out.swap_screens = false;
        if aspect < 1.45 {
            out.layout = Layout::Stacked;
            out.screen_gap = 0;
        } else {
            out.layout = Layout::Custom;
            out.top_x = 1;
            out.top_y = 12;
            out.top_size = 55;
            out.bottom_x = 57;
            out.bottom_y = 12;
            out.bottom_size = 42;
        }
        return out;
    }

    let in_battle = scene == SceneKind::Battle
        || (scene.allows_battle_flag() && crate::pokexy_live::live_in_battle());

    if scene == SceneKind::StrInput && cfg.native_gen6_ui && !sub_visible {
        let aspect = (ww.max(1) as f32) / (wh.max(1) as f32);
        let top_size = ((0.44 * (5.0 / 3.0) / aspect) * 100.0)
            .clamp(38.0, 92.0)
            .round() as i32;
        let top_x = ((100 - top_size) / 2).max(0);
        out.layout = Layout::Custom;
        out.swap_screens = false;
        out.top_x = top_x;
        out.top_y = 2;
        out.top_size = top_size;
        out.bottom_size = 0;
        return out;
    }

    if !sub_visible {
        let w = ww.max(1) as f32;
        let h = wh.max(1) as f32;
        let window_aspect = w / h;
        let top_aspect = out.top_width / 240.0;
        if in_battle && cfg.native_gen6_ui && window_aspect < top_aspect - 0.02 {
            let desired_w = (240.0 * (window_aspect / 0.771)).clamp(400.0, 440.0);
            if desired_w > out.top_width {
                out.top_width = desired_w;
            }
            let eff_top_aspect = out.top_width / 240.0;
            let top_size = ((0.771 * eff_top_aspect / window_aspect) * 100.0 + 0.05)
                .floor()
                .clamp(70.0, 100.0) as i32;
            out.layout = Layout::Custom;
            out.top_x = ((100 - top_size) / 2).max(0);
            out.top_y = 0;
            out.top_size = top_size;
            out.bottom_x = 0;
            out.bottom_y = 0;
            out.bottom_size = 0;
        } else {
            out.layout = Layout::TopOnly;
        }
        return out;
    }

    match cfg.one_screen_sub_style {
        1 => {
            out.layout = Layout::LargeTop;
            out.small_screen = 50;
        }
        2 => {
            out.layout = Layout::BottomOnly;
        }
        _ => {
            out.layout = Layout::Custom;
            let w = ww.max(1) as f32;
            let h = wh.max(1) as f32;
            let aspect = w / h;
            if aspect < 0.90 {
                // Portrait phone or folded Z Fold cover screen
                out.top_x = 0;
                out.top_y = 4;
                out.top_size = 100;
                out.bottom_x = 9;
                out.bottom_y = 36;
                out.bottom_size = 82;
            } else if aspect < 1.55 {
                // Fold unfolded inner display (~2160x1848): clear both D-pad/Y and bottom 8-pill bar
                out.top_x = 0;
                out.top_y = 0;
                out.top_size = 100;
                let bottom_size = 38;
                let bottom_h_pct = (bottom_size as f32) * 0.75 * aspect;
                out.bottom_size = bottom_size;
                out.bottom_x = 31;
                out.bottom_y = (84.0 - bottom_h_pct).round().clamp(14.0, 52.0) as i32;
            } else {
                // Wide landscape phone (~20:9) or landscape cover display
                let top_w_pct = ((h * (400.0 / 240.0)) / w * 100.0)
                    .round()
                    .clamp(40.0, 100.0) as i32;
                out.top_x = if aspect_override.is_some() {
                    0
                } else {
                    ((100 - top_w_pct) / 2).clamp(0, 100)
                };
                out.top_y = 0;
                out.top_size = 100;
                let bottom_size = 34;
                let bottom_h_pct = (bottom_size as f32) * 0.75 * aspect;
                out.bottom_size = bottom_size;
                out.bottom_x = 33;
                out.bottom_y = (84.0 - bottom_h_pct).round().clamp(8.0, 44.0) as i32;
            }
        }
    }
    out
}

/// Detects whether the 3DS Overworld Amie bottom screen is currently showing the
/// Switch Pokémon parchment picker rather than the main Poké Ball Cushion view.
pub fn detect_amie_switch_screen_rgba(pixels: &[u8], width: u32, height: u32) -> bool {
    if width < 8 || height < 8 || pixels.len() < (width as usize * height as usize * 4) {
        return false;
    }
    let py_top = ((height as f32) * 0.05)
        .round()
        .clamp(0.0, (height - 1) as f32) as u32;
    let mut dark_top = 0u32;
    for i in 0..10u32 {
        let px = ((width as f32) * (0.18 + (i as f32 / 9.0) * 0.64))
            .round()
            .clamp(0.0, (width - 1) as f32) as u32;
        let off = ((py_top * width + px) * 4) as usize;
        let r = pixels[off];
        let g = pixels[off + 1];
        if r < 95 && g < 105 {
            dark_top += 1;
        }
    }
    if dark_top > 2 {
        return false;
    }
    let mut cream_mid = 0u32;
    for gy in 0..3u32 {
        let py = ((height as f32) * (0.42 + (gy as f32) * 0.06))
            .round()
            .clamp(0.0, (height - 1) as f32) as u32;
        for gx in 0..4u32 {
            let px = ((width as f32) * (0.22 + (gx as f32 / 3.0) * 0.56))
                .round()
                .clamp(0.0, (width - 1) as f32) as u32;
            let off = ((py * width + px) * 4) as usize;
            let r = pixels[off];
            let g = pixels[off + 1];
            let b = pixels[off + 2];
            if r > 220 && g > 210 && b > 165 {
                cream_mid += 1;
            }
        }
    }
    cream_mid >= 4
}

/// Identified 3DS bottom-screen state while the Overworld PSS module is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PssScreenState {
    MainHub,
    MenuPage1,
    MenuPage2,
    Subscreen,
}

fn is_pss_dark_navy(r: u8, g: u8, b: u8) -> bool {
    b > r.saturating_add(20) && r < 60 && g < 85 && b > 55
}

fn count_pss_arrow_white(pixels: &[u8], width: u32, height: u32, x0: u32, x1: u32) -> u32 {
    let mut cnt = 0u32;
    let mut y = 104u32;
    while y <= 132 {
        let py = (y * height / 240).min(height - 1);
        let mut x = x0;
        while x <= x1 {
            let px = (x * width / 320).min(width - 1);
            let off = ((py * width + px) * 4) as usize;
            if pixels[off] > 205 && pixels[off + 1] > 205 && pixels[off + 2] > 205 {
                cnt += 1;
            }
            x += 2;
        }
        y += 2;
    }
    cnt
}

/// Classifies an RGBA8 3DS bottom-screen frame while PSS is active so direct-launch
/// macros can navigate reliably without blind sleeps and `frame_pss` auto-hides inside subscreens.
pub fn classify_pss_screen_rgba(pixels: &[u8], width: u32, height: u32) -> PssScreenState {
    if width < 8 || height < 8 || pixels.len() < (width as usize * height as usize * 4) {
        return PssScreenState::MainHub;
    }
    let mut top_navy = 0u32;
    let mut top_tot = 0u32;
    let mut y = 4u32;
    while y <= 18 {
        let py = (y * height / 240).min(height - 1);
        let mut x = 50u32;
        while x <= 120 {
            let px = (x * width / 320).min(width - 1);
            let off = ((py * width + px) * 4) as usize;
            top_tot += 1;
            if is_pss_dark_navy(pixels[off], pixels[off + 1], pixels[off + 2]) {
                top_navy += 1;
            }
            x += 4;
        }
        y += 2;
    }

    let mut bot_navy_mid = 0u32;
    let mut bot_tot = 0u32;
    let mut by = 218u32;
    while by <= 236 {
        let py = (by * height / 240).min(height - 1);
        let mut bx = 152u32;
        while bx <= 168 {
            let px = (bx * width / 320).min(width - 1);
            let off = ((py * width + px) * 4) as usize;
            bot_tot += 1;
            if is_pss_dark_navy(pixels[off], pixels[off + 1], pixels[off + 2]) {
                bot_navy_mid += 1;
            }
            bx += 2;
        }
        by += 2;
    }

    let has_top_navy = top_navy * 100 >= top_tot * 65;
    if has_top_navy && bot_navy_mid * 100 >= bot_tot * 65 {
        return PssScreenState::MainHub;
    }
    if has_top_navy && bot_navy_mid * 100 < bot_tot * 25 {
        let right_white = count_pss_arrow_white(pixels, width, height, 300, 317);
        let left_white = count_pss_arrow_white(pixels, width, height, 3, 20);
        if right_white > left_white && right_white >= 6 {
            return PssScreenState::MenuPage1;
        }
        if left_white >= 6 {
            return PssScreenState::MenuPage2;
        }
    }
    PssScreenState::Subscreen
}

/// Drops accidental user touches inside the masked top `◀ ▶` strip and masked bottom
/// 6-icon X-Menu bar when on Overworld Sheet 3 tabs while keeping custom UI cutouts
/// (Super Training green Regimens/Bags cradles and Amie's Main `PLAY` divet / Switch Back cutout) active.
pub fn filter_sheet3_overworld_touch(
    touch: Option<(u16, u16)>,
    raw_overworld: bool,
    eff_scene: SceneKind,
    amie_switch_screen: bool,
    pss_subscreen: bool,
) -> Option<(u16, u16)> {
    let (tx, ty) = touch?;
    if !raw_overworld {
        return Some((tx, ty));
    }
    let blocked = match eff_scene {
        SceneKind::SuperTrainingHub => {
            ty < 25 || ty >= 214 || (ty >= 207 && tx > 60 && tx < 260)
        }
        SceneKind::Amie => {
            if amie_switch_screen {
                false
            } else {
                ty < 26 || ty >= 204
            }
        }
        SceneKind::PssOffline => {
            if pss_subscreen {
                false
            } else {
                ty < 26 || ty >= 204
            }
        }
        _ => false,
    };
    if blocked {
        None
    } else {
        Some((tx, ty))
    }
}

/// Vanilla Pokémon X/Y 3DS top-screen camera aspect ratio (`5.0 / 3.0 = 400.0 / 240.0`).
const DEFAULT_ASPECT_BITS: u32 = 0x3FD5_5555;
const DEFAULT_ASPECT_BITS_ROUNDED: u32 = 0x3FD5_5556;
/// Known camera aspect float addresses across X/Y v1.0 & v1.5 updates.
const KNOWN_ASPECT_ADDRS: [u32; 3] = [0x080E_ADDC, 0x080E_B104, 0x080E_B10C];
const SCAN_START: u32 = 0x080E_8000;
const SCAN_END: u32 = 0x080F_0000;

#[derive(Default)]
pub struct CameraAspectPatcher {
    locked_addr: Option<u32>,
    last_written_bits: Option<u32>,
    scan_cooldown: u32,
    logged_lock: bool,
}

fn read_u32(mem: &mut zakuro_core::memory::Memory, addr: u32) -> Option<u32> {
    if !mem.is_readable(addr, 4) {
        return None;
    }
    let mut buf = [0u8; 4];
    mem.read_bytes(addr, &mut buf);
    Some(u32::from_le_bytes(buf))
}

impl CameraAspectPatcher {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Patches X/Y's camera aspect ratio float so 3D rendering matches the Fold/phone display
    /// without top/bottom letterboxing or geometric distortion.
    pub fn sync(
        &mut self,
        mem: &mut zakuro_core::memory::Memory,
        enabled: bool,
        target_aspect: f32,
    ) -> Option<f32> {
        if !enabled || target_aspect < 0.90 {
            if let (Some(addr), Some(written)) = (self.locked_addr, self.last_written_bits) {
                if read_u32(mem, addr) == Some(written) {
                    mem.write32_privileged(addr, DEFAULT_ASPECT_BITS);
                }
            }
            self.last_written_bits = None;
            return None;
        }

        let clamped_aspect = target_aspect.clamp(0.90, 2.50);
        let desired_bits = clamped_aspect.to_bits();

        if let Some(addr) = self.locked_addr {
            let valid = match read_u32(mem, addr) {
                Some(v) => {
                    v == DEFAULT_ASPECT_BITS
                        || v == DEFAULT_ASPECT_BITS_ROUNDED
                        || Some(v) == self.last_written_bits
                }
                None => false,
            };
            if !valid {
                self.locked_addr = None;
                self.last_written_bits = None;
                self.logged_lock = false;
            }
        }

        if self.locked_addr.is_none() {
            for addr in KNOWN_ASPECT_ADDRS {
                if matches!(
                    read_u32(mem, addr),
                    Some(DEFAULT_ASPECT_BITS | DEFAULT_ASPECT_BITS_ROUNDED)
                ) {
                    self.locked_addr = Some(addr);
                    break;
                }
            }
            if self.locked_addr.is_none() {
                if self.scan_cooldown == 0 {
                    let mut hits = Vec::new();
                    let mut addr = SCAN_START;
                    while addr < SCAN_END {
                        if matches!(
                            read_u32(mem, addr),
                            Some(DEFAULT_ASPECT_BITS | DEFAULT_ASPECT_BITS_ROUNDED)
                        ) {
                            hits.push(addr);
                            if hits.len() > 2 {
                                break;
                            }
                        }
                        addr = addr.wrapping_add(4);
                    }
                    if !hits.is_empty() && hits.len() <= 2 {
                        log::info!("Full-screen 3D camera scan hits: {hits:08X?}");
                        self.locked_addr = Some(hits[0]);
                    }
                    self.scan_cooldown = 60;
                } else {
                    self.scan_cooldown -= 1;
                }
            }
        }

        if let Some(addr) = self.locked_addr {
            if !self.logged_lock {
                log::info!(
                    "Full-screen 3D camera aspect locked at 0x{addr:08X} -> {:.3}",
                    clamped_aspect
                );
                self.logged_lock = true;
            }
            if read_u32(mem, addr) != Some(desired_bits) {
                mem.write32_privileged(addr, desired_bits);
            }
            self.last_written_bits = Some(desired_bits);
            return Some(clamped_aspect);
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static ONE_SCREEN_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn classifies_xy_cro_scenes() {
        assert_eq!(classify_scene(std::iter::empty()), SceneKind::BootOrTitle);
        assert_eq!(
            classify_scene(["DllSequence.cro", "DllBackGround", "DllField"]),
            SceneKind::Overworld
        );
        assert_eq!(
            classify_scene(["DllField", "DllBattle.cro"]),
            SceneKind::Battle
        );
        assert_eq!(
            classify_scene(["DllField", "DllBag"]),
            SceneKind::ShopSell
        );
        assert_eq!(
            classify_scene(["DllBattle", "DllBag"]),
            SceneKind::Battle
        );
        assert_eq!(
            classify_scene(["DllBag", "DllPokeList"]),
            SceneKind::Menu
        );
        assert_eq!(
            classify_scene(["DllField", "DllKisekae.cro"]),
            SceneKind::Wardrobe
        );
        assert_eq!(
            classify_scene(["DllField", "DllSalon.cro"]),
            SceneKind::SalonHairstyle
        );
        assert_eq!(
            classify_scene(["DllField", "DllPhotoViewer.cro"]),
            SceneKind::PhotoReview
        );
        assert_eq!(
            classify_scene(["DllField", "DllPromotion.cro"]),
            SceneKind::PrVideoTimeline
        );
        assert_eq!(
            classify_scene(["DllField", "DllZukan.cro"]),
            SceneKind::Menu
        );
        assert_eq!(
            classify_scene(["DllField", "DllZukan.cro", "DllTownMap.cro"]),
            SceneKind::Menu
        );
        assert_eq!(
            classify_scene(["DllField", "DllTownMap.cro"]),
            SceneKind::TownMap
        );
        assert_eq!(
            classify_scene(["DllField", "DllBag.cro", "DllTownMap.cro"]),
            SceneKind::TownMap
        );
        assert_eq!(
            classify_scene(["DllSparring.cro"]),
            SceneKind::SuperTrainingArena
        );
        assert_eq!(
            classify_scene(["DllField", "DllSparringMenu.cro"]),
            SceneKind::SuperTrainingHub
        );
        assert_eq!(
            classify_scene(["DllField", "DllKawaigari.cro"]),
            SceneKind::Amie
        );
        assert_eq!(
            classify_scene(["DllField", "DllPuzzle.cro"]),
            SceneKind::AmieMinigame
        );
        assert_eq!(
            classify_scene(["DllField", "DllHeading.cro"]),
            SceneKind::AmieMinigame
        );
        assert_eq!(
            classify_scene(["DllField", "DllNuts.cro"]),
            SceneKind::AmieMinigame
        );
        assert_eq!(
            classify_scene(["DllEggDemo.cro"]),
            SceneKind::EggHatch
        );
        assert_eq!(
            classify_scene(["DllField", "DllPssAssistPower.cro"]),
            SceneKind::PssOffline
        );
        let (pss_scene, pss_flags) = inspect_cros(["DllField", "DllPssIconSelect.cro"]);
        assert_eq!(pss_scene, SceneKind::Menu);
        assert_ne!(pss_flags & CRO_FLAG_DUAL_FULLSCREEN, 0);
        assert_eq!(classify_scene(["DllField", "DllHologramMail.cro"]), SceneKind::HoloCasterArchive);
        assert_eq!(
            classify_scene(["DllShinkaDemo"]),
            SceneKind::Evolution
        );
        assert_eq!(
            classify_scene(["DllBattle", "DllShinkaDemo"]),
            SceneKind::Evolution
        );
        assert_eq!(
            classify_scene(["DllBattle", "DllShinkaDemo", "DllField"]),
            SceneKind::Evolution
        );
        assert_eq!(
            classify_scene(["DllBattle", "DllEggDemo"]),
            SceneKind::EggHatch
        );

        let mini = effective_display(&Advanced::default(), 2208, 1768, &PokeZConfig::default(), true, None, SceneKind::AmieMinigame, false);
        assert_eq!(mini.layout, Layout::Stacked);
        assert_eq!(mini.screen_gap, 0);
        for cin in [SceneKind::EggHatch, SceneKind::Evolution] {
            let d = effective_display(&Advanced::default(), 2208, 1768, &PokeZConfig::default(), false, None, cin, false);
            assert_eq!(d.layout, Layout::TopOnly);
        }
    }

    #[test]
    fn sheet3_layouts_and_modes_configure_top_and_bottom_screens_cleanly() {
        let _guard = ONE_SCREEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = Advanced::default();
        let cfg = PokeZConfig::default();

        // Offline PSS & Super Training Hub use zero-overlap left-anchored 4:3 split
        for scene in [SceneKind::PssOffline, SceneKind::SuperTrainingHub] {
            let d = effective_display(&base, 2208, 1768, &cfg, true, None, scene, true);
            assert_eq!(d.layout, Layout::Custom);
            assert_eq!(d.top_size, 0);
            assert_eq!((d.bottom_x, d.bottom_y, d.bottom_size), (0, 8, 64));

            let sub = effective_display(&base, 2208, 1768, &cfg, true, None, scene, false);
            assert_eq!((sub.bottom_x, sub.bottom_y, sub.bottom_size), (0, 8, 64));
        }

        // Super Training Arena renders full-screen TopOnly (with optional camera aspect width)
        let arena = effective_display(
            &base,
            2208,
            1768,
            &cfg,
            true,
            Some(2208.0 / 1768.0),
            SceneKind::SuperTrainingArena,
            false,
        );
        assert_eq!(arena.layout, Layout::TopOnly);
        assert!(!arena.swap_screens);
        assert!((arena.top_width - 240.0 * (2208.0 / 1768.0)).abs() < 0.1);

        // Amie defaults to BottomOnly (1:1 Playroom), and Stitched toggles Stacked(gap=0) for minigames
        AMIE_STITCHED.store(false, Ordering::Release);
        let amie = effective_display(&base, 2208, 1768, &cfg, true, None, SceneKind::Amie, false);
        assert_eq!(amie.layout, Layout::BottomOnly);
        assert!(toggle_amie_stitched());
        let amie_stitched = effective_display(&base, 2208, 1768, &cfg, true, None, SceneKind::Amie, false);
        assert_eq!(amie_stitched.layout, Layout::Stacked);
        assert_eq!(amie_stitched.screen_gap, 0);
        AMIE_STITCHED.store(false, Ordering::Release);

        // Effective scene routes Sheet 3 overworld modes cleanly & hides virtual touch pad (except Arena)
        let mut st = OneScreenState::default();
        st.update_cros(["DllField"], true);
        request_sheet3_mode(2);
        assert_eq!(st.effective_scene(), SceneKind::Amie);
        assert!(st.bottom_visible(&cfg));
        assert!(!st.effective_touch_visible(&cfg));

        // Entering SuperTrainingArena keeps touch controls visible (stick to dodge)
        st.update_cros(["DllSparring"], true);
        assert_eq!(st.effective_scene(), SceneKind::SuperTrainingArena);
        assert!(st.effective_touch_visible(&cfg));

        // publish_ui_state encodes raw_overworld (bit 11), amie_switch_screen (bit 12),
        // pss_subscreen (bit 13), overworld_ready (bit 15), battle_prompt_state (bits 16..=18),
        // and waza_forget_live (bit 23)
        publish_ui_state(false, false, true, false, SceneKind::SuperTrainingHub, false, true, false, false, true, 0, false);
        assert_ne!(ui_state_bits() & (1 << 11), 0);
        assert_eq!(ui_state_bits() & (1 << 12), 0);
        assert_eq!(ui_state_bits() & (1 << 13), 0);
        assert_ne!(ui_state_bits() & (1 << 15), 0);
        assert_eq!((ui_state_bits() >> 16) & 0x7, 0);
        assert_eq!(ui_state_bits() & (1 << 23), 0);
        publish_ui_state(false, false, true, false, SceneKind::Amie, false, true, true, false, true, 0, false);
        assert_ne!(ui_state_bits() & (1 << 12), 0);
        publish_ui_state(false, false, true, false, SceneKind::PssOffline, false, true, false, true, true, 0, false);
        assert_ne!(ui_state_bits() & (1 << 13), 0);
        DUAL_PREVIEW_EXPANDED.store(true, Ordering::Release);
        publish_ui_state(false, false, true, false, SceneKind::Wardrobe, false, false, false, false, false, 0, false);
        assert_ne!(ui_state_bits() & (1 << 14), 0);
        DUAL_PREVIEW_EXPANDED.store(false, Ordering::Release);
        publish_ui_state(true, false, false, false, SceneKind::Battle, false, false, false, false, false, 4, true);
        assert_eq!(ui_state_bits() & (1 << 11), 0);
        assert_eq!(ui_state_bits() & (1 << 13), 0);
        assert_eq!(ui_state_bits() & (1 << 14), 0);
        assert_eq!(ui_state_bits() & (1 << 15), 0);
        assert_eq!((ui_state_bits() >> 16) & 0x7, 4);
        assert_ne!(ui_state_bits() & (1 << 23), 0);

        // ShopSell & Wardrobe enlarged dual split + expanded TopOnly + zero touch controls
        for scene in [SceneKind::ShopSell, SceneKind::Wardrobe] {
            DUAL_PREVIEW_EXPANDED.store(false, Ordering::Release);
            for (ww, wh) in [(2208u32, 1768u32), (2400u32, 1080u32)] {
                let d = effective_display(&base, ww, wh, &cfg, true, None, scene, false);
                assert_eq!(d.layout, Layout::Custom);
                assert!(!d.swap_screens);
                let places = crate::geometry::places(&d, ww, wh, false);
                let top_v = places.iter().find(|(_, sh)| *sh == zakuro_gpu::Shown::Top).unwrap().0;
                let bot_v = places.iter().find(|(_, sh)| *sh == zakuro_gpu::Shown::Bottom).unwrap().0;
                assert!(bot_v.x + bot_v.width <= top_v.x + 1.0, "bottom must sit cleanly left of top preview");
            }
            assert!(toggle_dual_preview_expanded());
            let exp = effective_display(&base, 2208, 1768, &cfg, true, None, scene, false);
            assert_eq!(exp.layout, Layout::TopOnly);
            DUAL_PREVIEW_EXPANDED.store(false, Ordering::Release);
        }
        st.update_cros(["DllField", "DllKisekae"], true);
        assert_eq!(st.effective_scene(), SceneKind::Wardrobe);
        assert!(!st.effective_touch_visible(&cfg));
        st.update_cros(["DllField", "DllBag"], true);
        assert_eq!(st.effective_scene(), SceneKind::ShopSell);
        assert!(!st.effective_touch_visible(&cfg));
        st.reset();
    }

    #[test]
    fn classifies_overworld_subscreen_colors_and_chooses_shortest_arrow() {
        let make_frame = |r: u8, g: u8, b: u8| {
            let mut px = vec![0u8; 320 * 240 * 4];
            for chunk in px.chunks_exact_mut(4) {
                chunk[0] = r;
                chunk[1] = g;
                chunk[2] = b;
                chunk[3] = 255;
            }
            px
        };
        assert_eq!(classify_overworld_subscreen_rgba(&make_frame(230, 190, 50), 320, 240), Some(1));
        assert_eq!(classify_overworld_subscreen_rgba(&make_frame(220, 140, 165), 320, 240), Some(2));
        assert_eq!(classify_overworld_subscreen_rgba(&make_frame(35, 130, 220), 320, 240), Some(3));
        assert_eq!(classify_overworld_subscreen_rgba(&make_frame(0, 0, 0), 320, 240), None);

        assert_eq!(choose_subscreen_tab_arrow(1, 1), None);
        assert_eq!(choose_subscreen_tab_arrow(2, 3), Some(true));
        assert_eq!(choose_subscreen_tab_arrow(3, 1), Some(true));
        assert_eq!(choose_subscreen_tab_arrow(1, 3), Some(false));
        assert_eq!(choose_subscreen_tab_arrow(2, 1), Some(false));
    }

    #[test]
    fn detects_amie_switch_pokemon_screen_and_filters_amie_cutouts() {
        // Synthetic Switch Pokémon frame: pastel top coin strip + cream parchment mid
        let mut switch_px = vec![0u8; 320 * 240 * 4];
        for y in 0..240usize {
            for x in 0..320usize {
                let off = (y * 320 + x) * 4;
                if y < 60 {
                    switch_px[off..off + 4].copy_from_slice(&[238, 198, 190, 255]);
                } else {
                    switch_px[off..off + 4].copy_from_slice(&[249, 251, 211, 255]);
                }
            }
        }
        assert!(detect_amie_switch_screen_rgba(&switch_px, 320, 240));

        // Synthetic Main Amie Cushion: dark navy top bar + dark cushion mid
        let mut main_px = vec![0u8; 320 * 240 * 4];
        for y in 0..240usize {
            for x in 0..320usize {
                let off = (y * 320 + x) * 4;
                if y < 30 {
                    main_px[off..off + 4].copy_from_slice(&[24, 34, 62, 255]);
                } else {
                    main_px[off..off + 4].copy_from_slice(&[105, 52, 60, 255]);
                }
            }
        }
        assert!(!detect_amie_switch_screen_rgba(&main_px, 320, 240));
    }

    #[test]
    fn filters_hidden_sheet3_overworld_top_and_bottom_strip_touches() {
        // Super Training: top bar & curved bottom X-menu icons blocked, green left/right buttons preserved
        assert_eq!(filter_sheet3_overworld_touch(Some((18, 14)), true, SceneKind::SuperTrainingHub, false, false), None);
        assert_eq!(filter_sheet3_overworld_touch(Some((160, 210)), true, SceneKind::SuperTrainingHub, false, false), None);
        assert_eq!(filter_sheet3_overworld_touch(Some((30, 222)), true, SceneKind::SuperTrainingHub, false, false), None);
        assert_eq!(
            filter_sheet3_overworld_touch(Some((28, 174)), true, SceneKind::SuperTrainingHub, false, false),
            Some((28, 174))
        );
        assert_eq!(
            filter_sheet3_overworld_touch(Some((36, 206)), true, SceneKind::SuperTrainingHub, false, false),
            Some((36, 206))
        );
        assert_eq!(
            filter_sheet3_overworld_touch(Some((286, 204)), true, SceneKind::SuperTrainingHub, false, false),
            Some((286, 204))
        );

        // Amie Main Cushion: top strip & all 6 bottom X-menu icons blocked; PLAY bottom edge stays tappable
        assert_eq!(filter_sheet3_overworld_touch(Some((18, 14)), true, SceneKind::Amie, false, false), None);
        assert_eq!(filter_sheet3_overworld_touch(Some((160, 210)), true, SceneKind::Amie, false, false), None);
        assert_eq!(filter_sheet3_overworld_touch(Some((290, 220)), true, SceneKind::Amie, false, false), None);
        assert_eq!(
            filter_sheet3_overworld_touch(Some((160, 198)), true, SceneKind::Amie, false, false),
            Some((160, 198))
        );

        // Amie Switch Pokémon: borderless mode passes all touches through cleanly
        assert_eq!(
            filter_sheet3_overworld_touch(Some((60, 16)), true, SceneKind::Amie, true, false),
            Some((60, 16))
        );
        assert_eq!(
            filter_sheet3_overworld_touch(Some((120, 220)), true, SceneKind::Amie, true, false),
            Some((120, 220))
        );
        assert_eq!(
            filter_sheet3_overworld_touch(Some((296, 220)), true, SceneKind::Amie, true, false),
            Some((296, 220))
        );

        // Offline PSS Main Hub: top bar & bottom X-menu strip blocked, Friends bar below top bar preserved
        assert_eq!(filter_sheet3_overworld_touch(Some((160, 14)), true, SceneKind::PssOffline, false, false), None);
        assert_eq!(filter_sheet3_overworld_touch(Some((160, 220)), true, SceneKind::PssOffline, false, false), None);
        assert_eq!(
            filter_sheet3_overworld_touch(Some((60, 32)), true, SceneKind::PssOffline, false, false),
            Some((60, 32))
        );

        // Offline PSS Subscreen (PSS Menu / Profile / Settings): all touches pass through unblocked
        assert_eq!(
            filter_sheet3_overworld_touch(Some((160, 14)), true, SceneKind::PssOffline, false, true),
            Some((160, 14))
        );
        assert_eq!(
            filter_sheet3_overworld_touch(Some((304, 224)), true, SceneKind::PssOffline, false, true),
            Some((304, 224))
        );

        // Submenus (!raw_overworld) & normal Overworld pass through untouched
        assert_eq!(
            filter_sheet3_overworld_touch(Some((300, 220)), false, SceneKind::Amie, false, false),
            Some((300, 220))
        );
        assert_eq!(
            filter_sheet3_overworld_touch(Some((160, 220)), true, SceneKind::Overworld, false, false),
            Some((160, 220))
        );
    }

    #[test]
    fn classifies_pss_screens_and_shortcut_requests() {
        let fill_rect = |buf: &mut [u8], x0: usize, x1: usize, y0: usize, y1: usize, rgba: [u8; 4]| {
            for y in y0..y1 {
                for x in x0..x1 {
                    let off = (y * 320 + x) * 4;
                    buf[off..off + 4].copy_from_slice(&rgba);
                }
            }
        };

        // MainHub: dark navy top bar + dark navy bottom bar + gold center
        let mut main_px = vec![0u8; 320 * 240 * 4];
        fill_rect(&mut main_px, 0, 320, 0, 240, [242, 200, 70, 255]);
        fill_rect(&mut main_px, 0, 320, 0, 22, [18, 35, 95, 255]);
        fill_rect(&mut main_px, 0, 320, 214, 240, [18, 35, 95, 255]);
        assert_eq!(classify_pss_screen_rgba(&main_px, 320, 240), PssScreenState::MainHub);

        // MenuPage1: dark navy top bar, gold bottom, white '>' arrow on right
        let mut p1_px = vec![0u8; 320 * 240 * 4];
        fill_rect(&mut p1_px, 0, 320, 0, 240, [242, 200, 70, 255]);
        fill_rect(&mut p1_px, 0, 320, 0, 22, [18, 35, 95, 255]);
        fill_rect(&mut p1_px, 302, 316, 106, 130, [240, 240, 240, 255]);
        assert_eq!(classify_pss_screen_rgba(&p1_px, 320, 240), PssScreenState::MenuPage1);

        // MenuPage2: dark navy top bar, gold bottom, white '<' arrow on left
        let mut p2_px = vec![0u8; 320 * 240 * 4];
        fill_rect(&mut p2_px, 0, 320, 0, 240, [242, 200, 70, 255]);
        fill_rect(&mut p2_px, 0, 320, 0, 22, [18, 35, 95, 255]);
        fill_rect(&mut p2_px, 4, 18, 106, 130, [240, 240, 240, 255]);
        assert_eq!(classify_pss_screen_rgba(&p2_px, 320, 240), PssScreenState::MenuPage2);

        // Subscreen (e.g. Profile / Settings / O-Powers): light top bar, non-menu layout
        let mut sub_px = vec![0u8; 320 * 240 * 4];
        fill_rect(&mut sub_px, 0, 320, 0, 240, [242, 200, 70, 255]);
        fill_rect(&mut sub_px, 0, 320, 0, 26, [215, 210, 205, 255]);
        fill_rect(&mut sub_px, 0, 320, 216, 240, [18, 35, 95, 255]);
        assert_eq!(classify_pss_screen_rgba(&sub_px, 320, 240), PssScreenState::Subscreen);

        request_pss_shortcut(3);
        assert_eq!(take_pss_shortcut(), 3);
        assert_eq!(take_pss_shortcut(), 0);
    }

    #[test]
    fn overworld_x_peek_manual_toggle_and_battle_reset() {
        let _guard = ONE_SCREEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = PokeZConfig::default();
        cfg.native_gen6_ui = false;
        let mut st = OneScreenState::default();
        assert!(st.bottom_visible(&cfg)); // BootOrTitle shows bottom screen

        st.update_cros(["DllField"], false);
        assert!(!st.bottom_visible(&cfg)); // Overworld auto-hides

        // Press X -> reveals X-Menu
        st.observe_buttons(bits::X, None, false);
        assert!(st.bottom_visible(&cfg));
        st.observe_buttons(0, None, false);
        assert!(st.bottom_visible(&cfg));

        // Press B -> dismisses X-Menu
        st.observe_buttons(bits::B, None, false);
        assert!(!st.bottom_visible(&cfg));
        st.observe_buttons(0, None, false);

        // Manual PIP toggle forces shown until scene changes
        assert!(st.toggle_manual(&cfg));
        assert!(st.bottom_visible(&cfg));
        assert!(!st.toggle_manual(&cfg));
        assert!(!st.bottom_visible(&cfg));

        // Entering Battle clears manual override and auto-shows when native_gen6_ui is off
        st.update_cros(["DllField", "DllBattle"], false);
        assert!(st.bottom_visible(&cfg));

        // Returning to Overworld auto-hides
        st.update_cros(["DllField"], false);
        assert!(!st.bottom_visible(&cfg));
    }

    #[test]
    fn native_gen6_ui_hides_battle_and_toggles_x_menu_with_raw_override() {
        let _guard = ONE_SCREEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = PokeZConfig::default();
        let mut st = OneScreenState::default();
        st.update_cros(["DllField"], true);
        assert!(!st.bottom_visible(&cfg));
        assert!(!st.x_menu_open());

        // Overworld X press opens native Kalos X-Menu without showing raw 3DS screen
        st.observe_buttons(bits::X, None, true);
        assert!(st.x_menu_open());
        assert!(!st.bottom_visible(&cfg));
        st.observe_buttons(0, None, true);

        // Press B closes native X-Menu
        st.observe_buttons(bits::B, None, true);
        assert!(!st.x_menu_open());
        st.observe_buttons(0, None, true);

        // Battle defaults to hidden raw 3DS bottom screen when native_gen6_ui is enabled
        st.update_cros(["DllField", "DllBattle"], true);
        assert!(!st.bottom_visible(&cfg));

        // Request raw 3DS screen toggle (e.g., Bag / Switch / 3DS fallback)
        request_raw_bottom(true);
        st.drain_requests();
        assert!(st.bottom_visible(&cfg));
        request_raw_bottom(false);
        st.drain_requests();
        assert!(!st.bottom_visible(&cfg));

        // Opening 3DS Bag/Party/Amie Menu scene always reveals 3DS screen
        st.update_cros(["DllField", "DllBag"], true);
        assert!(st.bottom_visible(&cfg));
    }

    #[test]
    fn menu_return_via_b_resyncs_x_menu_while_x_exits_to_overworld() {
        let _guard = ONE_SCREEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = PokeZConfig::default();
        let mut st = OneScreenState::default();
        st.update_cros(["DllField"], true);

        // Launch submenu from Kalos X-Menu (e.g. Pokédex / Party)
        mark_x_menu_submenu_launched();
        request_x_menu_open(false);
        request_raw_bottom(true);
        st.drain_requests();
        st.update_cros(["DllField", "DllZukan.cro"], true);
        assert_eq!(st.scene(), SceneKind::Menu);

        // Returning with B / back-arrow goes back to 3DS X-Menu -> resyncs native overlay open
        st.observe_buttons(bits::B, None, true);
        st.update_cros(["DllField"], true);
        assert!(st.x_menu_open());
        assert!(!st.bottom_visible(&cfg));

        // Relaunch submenu and exit directly via X (or bottom-bar X) -> stays closed in Overworld
        mark_x_menu_submenu_launched();
        st.drain_requests();
        st.update_cros(["DllField", "DllBag.cro"], true);
        st.observe_buttons(bits::X, None, true);
        st.update_cros(["DllField"], true);
        assert!(!st.x_menu_open());
    }

    #[test]
    fn computes_fold_landscape_and_portrait_layouts() {
        let _guard = ONE_SCREEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = Advanced::default();
        let mut cfg = PokeZConfig::default();

        // Hidden -> TopOnly with optional full-screen aspect width
        let hidden = effective_display(&base, 2160, 1848, &cfg, false, Some(1.25), SceneKind::Overworld, true);
        assert_eq!(hidden.layout, Layout::TopOnly);
        assert_eq!(hidden.top_width, 300.0);
        assert!(!hidden.swap_screens);

        // Overworld on Fold (5:3 top without vertical full-screen aspect) -> stays centered TopOnly
        let overworld_fold = effective_display(&base, 2160, 1848, &cfg, false, None, SceneKind::Overworld, true);
        assert_eq!(overworld_fold.layout, Layout::TopOnly);

        // Battle on Fold unfolded (2160x1848) -> top-aligned Custom with bottom hidden, clearing bottom bar for UI
        let battle_fold = effective_display(&base, 2160, 1848, &cfg, false, None, SceneKind::Battle, false);
        assert_eq!(battle_fold.layout, Layout::Custom);
        assert_eq!((battle_fold.top_x, battle_fold.top_y, battle_fold.top_size), (0, 0, 100));
        assert_eq!(battle_fold.bottom_size, 0);
        let battle_places = crate::geometry::places(&battle_fold, 2160, 1848, false);
        assert_eq!(battle_places.len(), 1);
        assert_eq!(battle_places[0].1, zakuro_gpu::Shown::Top);
        assert!((battle_places[0].0.y - 0.0).abs() < 0.01);
        assert_eq!(crate::geometry::touch(&battle_fold, 2160, 1848, 1080.0, 1600.0), None);

        // Battle on wider Fold inner screen (2208x1768) fills full width and fits above lower battle tray
        let battle_wide_fold = effective_display(&base, 2208, 1768, &cfg, false, None, SceneKind::Battle, false);
        assert_eq!(battle_wide_fold.layout, Layout::Custom);
        assert_eq!((battle_wide_fold.top_x, battle_wide_fold.top_y, battle_wide_fold.top_size), (0, 0, 100));
        let wide_fold_places = crate::geometry::places(&battle_wide_fold, 2208, 1768, false);
        assert_eq!(wide_fold_places.len(), 1);
        assert!((wide_fold_places[0].0.y - 0.0).abs() < 0.01);
        assert!((wide_fold_places[0].0.width - 2208.0).abs() < 0.01);
        assert!(wide_fold_places[0].0.height <= 1768.0 * 0.770);

        // Battle with dynamic camera aspect matching Fold upper 77% fills 100% width with zero side pillarbox
        let cam_aspect = 1024.0 / (773.0 * 0.770);
        let battle_fold_cam = effective_display(&base, 1024, 773, &cfg, false, Some(cam_aspect), SceneKind::Battle, false);
        assert_eq!((battle_fold_cam.top_x, battle_fold_cam.top_y, battle_fold_cam.top_size), (0, 0, 100));
        let cam_places = crate::geometry::places(&battle_fold_cam, 1024, 773, false);
        assert!((cam_places[0].0.width - 1024.0).abs() < 0.01);
        assert!(cam_places[0].0.height <= 773.0 * 0.772);

        // Battle on 1024x773 Fold inner display without dynamic aspect override fills 100% width & meets deckTop cleanly
        let battle_fold_no_cam = effective_display(&base, 1024, 773, &cfg, false, None, SceneKind::Battle, false);
        assert_eq!(battle_fold_no_cam.layout, Layout::Custom);
        assert_eq!((battle_fold_no_cam.top_x, battle_fold_no_cam.top_y, battle_fold_no_cam.top_size), (0, 0, 100));
        let no_cam_places = crate::geometry::places(&battle_fold_no_cam, 1024, 773, false);
        assert!((no_cam_places[0].0.width - 1024.0).abs() < 0.01);
        assert!(no_cam_places[0].0.height >= 773.0 * 0.768 && no_cam_places[0].0.height <= 773.0 * 0.772);

        // Battle on 20:9 wide phone -> no vertical letterbox, keeps TopOnly
        let battle_wide = effective_display(&base, 2400, 1080, &cfg, false, None, SceneKind::Battle, false);
        assert_eq!(battle_wide.layout, Layout::TopOnly);

        // Floating Sheet on Z Fold unfolded: clears bottom pill bar and side buttons
        let fold = effective_display(&base, 2160, 1848, &cfg, true, Some(2160.0 / 1848.0), SceneKind::Overworld, true);
        assert_eq!(fold.layout, Layout::Custom);
        assert_eq!((fold.top_x, fold.top_y, fold.top_size), (0, 0, 100));
        assert_eq!((fold.bottom_x, fold.bottom_size), (31, 38));
        assert!(fold.bottom_y <= 52);

        // Floating Sheet on 20:9 wide phone without aspect override centers top
        let wide = effective_display(&base, 2400, 1080, &cfg, true, None, SceneKind::Overworld, true);
        assert_eq!(wide.layout, Layout::Custom);
        assert!(wide.top_x > 0 && wide.bottom_size == 34 && wide.bottom_x == 33);

        // With aspect override on wide phone, top stretches edge-to-edge
        let wide_fs = effective_display(&base, 2400, 1080, &cfg, true, Some(2400.0 / 1080.0), SceneKind::Overworld, true);
        assert_eq!(wide_fs.top_x, 0);

        // Floating Sheet on Portrait
        let port = effective_display(&base, 1080, 2400, &cfg, true, None, SceneKind::Overworld, true);
        assert_eq!(port.layout, Layout::Custom);
        assert_eq!((port.bottom_x, port.bottom_y, port.bottom_size), (9, 36, 82));

        // Large Top Split & Full Swap
        cfg.one_screen_sub_style = 1;
        assert_eq!(effective_display(&base, 2160, 1848, &cfg, true, None, SceneKind::Overworld, true).layout, Layout::LargeTop);
        cfg.one_screen_sub_style = 2;
        assert_eq!(effective_display(&base, 2160, 1848, &cfg, true, None, SceneKind::Overworld, true).layout, Layout::BottomOnly);

        // Town Map Option 2 Fixed Split + Bottom Bar bounds (Fold unfolded & 20:9 wide phone)
        cfg.one_screen_sub_style = 0;
        let tm_fold = effective_display(&base, 2208, 1768, &cfg, true, None, SceneKind::TownMap, false);
        assert_eq!(tm_fold.layout, Layout::Custom);
        assert_eq!(tm_fold.top_size, 0);
        assert_eq!((tm_fold.bottom_x, tm_fold.bottom_y, tm_fold.bottom_size), (0, 8, 64));
        let (rx, ry, rw, rh) = compute_custom_bottom_rect(&tm_fold, 2208, 1768);
        assert!(rx == 0 && ry > 100 && rw > 1380 && rx + rw <= 1450 && ry + rh < 1260);

        let tm_phone = effective_display(&base, 2400, 1080, &cfg, true, None, SceneKind::TownMap, false);
        let (px, py, pw, ph) = compute_custom_bottom_rect(&tm_phone, 2400, 1080);
        assert!(px == 0 && py > 60 && pw > 850 && px + pw <= 1050 && py + ph < 850);

        // Profile (DllPssIconSelect): Stacked on Fold, side-by-side on wide phone
        let mut dual_st = OneScreenState::default();
        dual_st.update_cros(["DllField", "DllPssIconSelect.cro"], true);
        assert_eq!(dual_st.scene(), SceneKind::Menu);
        assert_ne!(live_cro_flags() & CRO_FLAG_DUAL_FULLSCREEN, 0);
        let dual_fold = effective_display(&base, 2208, 1768, &cfg, true, None, SceneKind::Menu, false);
        assert_eq!(dual_fold.layout, Layout::Stacked);
        assert_eq!(dual_fold.screen_gap, 0);
        let dual_wide = effective_display(&base, 2400, 1080, &cfg, true, None, SceneKind::Menu, false);
        assert_eq!(dual_wide.layout, Layout::Custom);
        assert_eq!((dual_wide.top_x, dual_wide.top_size, dual_wide.bottom_x, dual_wide.bottom_size), (1, 55, 57, 42));
        dual_st.reset();

        // Holo Caster (DllHologramMail): Archive (60/40 split) & Playback (TopOnly) with zero touch clutter
        let mut holo_st = OneScreenState::default();
        holo_st.update_cros(["DllField", "DllHologramMail.cro"], true);
        assert_eq!(holo_st.effective_scene(), SceneKind::HoloCasterArchive);
        assert_eq!(holo_st.effective_scene().code(), 20);
        assert!(holo_st.bottom_visible(&cfg));
        assert!(!holo_st.effective_touch_visible(&cfg));
        let holo_arch = effective_display(&base, 2208, 1768, &cfg, true, None, SceneKind::HoloCasterArchive, false);
        assert_eq!(holo_arch.layout, Layout::Custom);
        let _ = toggle_dual_preview_expanded();
        assert_eq!(holo_st.effective_scene(), SceneKind::HoloCasterPlayback);
        assert_eq!(holo_st.effective_scene().code(), 21);
        let holo_play = effective_display(&base, 2208, 1768, &cfg, false, None, SceneKind::HoloCasterPlayback, false);
        assert_eq!(holo_play.layout, Layout::TopOnly);
        assert!(!holo_st.effective_touch_visible(&cfg));
        holo_st.reset();

        // Save dialog in Overworld: full-screen BottomOnly with touch controls hidden, reverts cleanly
        let mut save_st = OneScreenState::default();
        save_st.update_cros(["DllField"], true);
        set_save_dialog_active(true);
        assert!(save_st.bottom_visible(&cfg));
        assert!(!save_st.effective_touch_visible(&cfg));
        let save_disp = effective_display(&base, 2208, 1768, &cfg, true, None, SceneKind::Overworld, false);
        assert_eq!(save_disp.layout, Layout::BottomOnly);
        set_save_dialog_active(false);
        assert!(!save_st.bottom_visible(&cfg));
        assert!(save_st.effective_touch_visible(&cfg));
        save_st.reset();

        // Save second stage (DllReport.cro) stays full-screen BottomOnly with touch controls hidden
        let mut rep_st = OneScreenState::default();
        rep_st.update_cros(["DllField", "DllReport.cro"], true);
        assert_eq!(rep_st.scene(), SceneKind::Menu);
        assert_ne!(live_cro_flags() & CRO_FLAG_BOTTOM_FULLSCREEN, 0);
        assert!(!rep_st.effective_touch_visible(&cfg));
        let rep_disp = effective_display(&base, 2208, 1768, &cfg, true, None, SceneKind::Menu, false);
        assert_eq!(rep_disp.layout, Layout::BottomOnly);
        rep_st.reset();

        // Profile (BootOrTitle while PROFILE_APP_ACTIVE is true): BottomOnly fullscreen + no touch controls; clears on Overworld
        let mut prof_st = OneScreenState::default();
        prof_st.update_cros(["DllField"], true);
        set_profile_app_active(true);
        let empty: [&str; 0] = [];
        prof_st.update_cros(empty, true);
        assert_eq!(prof_st.scene(), SceneKind::BootOrTitle);
        assert!(!is_dual_fullscreen_active(prof_st.scene()));
        assert!(is_bottom_fullscreen_active(prof_st.scene()));
        assert!(!prof_st.effective_touch_visible(&cfg));
        let prof_fold = effective_display(&base, 2208, 1768, &cfg, true, None, SceneKind::BootOrTitle, false);
        assert_eq!(prof_fold.layout, Layout::BottomOnly);
        let prof_wide = effective_display(&base, 2400, 1080, &cfg, true, None, SceneKind::BootOrTitle, false);
        assert_eq!(prof_wide.layout, Layout::BottomOnly);
        prof_st.update_cros(["DllField"], true);
        assert!(!is_profile_app_active());
        assert!(prof_st.effective_touch_visible(&cfg));
        prof_st.reset();

        // DllStrInput (Screen 32 Android IME): wins even when DllBattle is also loaded (Catch & Nickname),
        // falls back to native bottom+touch until the hook session is live, and once live hides raw
        // bottom + touch controls while keeping top 5:3 display centered in the upper ~44%.
        let mut str_st = OneScreenState::default();
        str_st.update_cros(["DllBattle.cro", "DllStrInput.cro"], true);
        assert_eq!(str_st.scene(), SceneKind::StrInput);
        crate::pokexy_strinput_hook::set_session_live_for_test(false);
        assert!(str_st.bottom_visible(&cfg));
        assert!(str_st.effective_touch_visible(&cfg));
        crate::pokexy_strinput_hook::set_session_live_for_test(true);
        assert!(!str_st.bottom_visible(&cfg));
        assert!(!str_st.effective_touch_visible(&cfg));
        let str_fold = effective_display(&base, 2208, 1768, &cfg, false, None, SceneKind::StrInput, false);
        assert_eq!(str_fold.layout, Layout::Custom);
        assert_eq!(str_fold.bottom_size, 0);
        assert_eq!(str_fold.top_y, 2);
        assert!(str_fold.top_size >= 50 && str_fold.top_x > 10);
        crate::pokexy_strinput_hook::set_session_live_for_test(false);
        str_st.reset();

        // Boot-skip active suppresses the bottom 3DS screen on BootOrTitle and Menu (DllTitle/DllStartMenu)
        // so the blank floating bottom-screen box never shows during Continue fast-boot.
        let mut boot_st = OneScreenState::default();
        set_boot_skip_active(true);
        assert!(!boot_st.bottom_visible(&cfg));
        let boot_disp = effective_display(&base, 2208, 1768, &cfg, false, None, SceneKind::BootOrTitle, false);
        assert_eq!(boot_disp.layout, Layout::TopOnly);
        boot_st.update_cros(["DllStartMenu.cro"], true);
        assert_eq!(boot_st.scene(), SceneKind::Menu);
        assert!(!boot_st.bottom_visible(&cfg));
        set_boot_skip_active(false);
        assert!(boot_st.bottom_visible(&cfg));
        boot_st.reset();

        // New Game Intro scenes (Screens 29, 30, 31): only hide bottom/touch when overlay is claiming,
        // so non-picker states (e.g. notices in state[3..8]) never softlock on a blank mosaic screen.
        let mut intro_st = OneScreenState::default();
        crate::pokexy_intro_hook::set_overlay_claiming_for_test(false, false);
        intro_st.update_cros(["DllLangSelect.cro"], true);
        assert_eq!(intro_st.scene(), SceneKind::LangSelect);
        assert!(intro_st.bottom_visible(&cfg));
        assert!(intro_st.effective_touch_visible(&cfg));
        crate::pokexy_intro_hook::set_overlay_claiming_for_test(true, false);
        assert!(!intro_st.bottom_visible(&cfg));
        assert!(!intro_st.effective_touch_visible(&cfg));
        crate::pokexy_intro_hook::set_overlay_claiming_for_test(false, false);

        intro_st.update_cros(["DllIntro.cro"], true);
        assert_eq!(intro_st.scene(), SceneKind::Intro);
        assert!(!intro_st.bottom_visible(&cfg));
        // Virtual A/B stay available during Intro dialogue states
        assert!(intro_st.effective_touch_visible(&cfg));
        // Child DllStrInput during intro switches to StrInput (Screen 32)
        intro_st.update_cros(["DllIntro.cro", "DllStrInput.cro"], true);
        assert_eq!(intro_st.scene(), SceneKind::StrInput);

        intro_st.update_cros(["DllPoke3Select.cro"], true);
        assert_eq!(intro_st.scene(), SceneKind::StarterSelect);
        assert!(intro_st.bottom_visible(&cfg));
        assert!(intro_st.effective_touch_visible(&cfg));
        crate::pokexy_intro_hook::set_overlay_claiming_for_test(false, true);
        assert!(!intro_st.bottom_visible(&cfg));
        assert!(!intro_st.effective_touch_visible(&cfg));
        crate::pokexy_intro_hook::set_overlay_claiming_for_test(false, false);
        intro_st.reset();
    }

    #[test]
    fn extract_profile_top_caption_rgba_filters_navy_box_and_keeps_white_text() {
        let w = 400u32;
        let h = 240u32;
        // Pure yellow screen -> no navy caption box -> None
        let mut yellow = vec![0u8; (w * h * 4) as usize];
        for px in yellow.chunks_exact_mut(4) {
            px.copy_from_slice(&[250, 200, 60, 255]);
        }
        assert!(extract_profile_top_caption_rgba(&yellow, w, h).is_none());

        // Add dark navy box (x 50..350, y 194..234) and a crisp white glyph row at y=206..209
        for y in 194..234u32 {
            for x in 50..350u32 {
                let i = ((y * w + x) * 4) as usize;
                yellow[i..i + 4].copy_from_slice(&[10, 28, 82, 255]);
            }
        }
        for y in 206..=208u32 {
            for x in 70..120u32 {
                let i = ((y * w + x) * 4) as usize;
                yellow[i..i + 4].copy_from_slice(&[248, 248, 252, 255]);
            }
        }
        let (rgba, cw, ch, min_r, max_r) =
            extract_profile_top_caption_rgba(&yellow, w, h).expect("caption extracted");
        assert_eq!((cw, ch), (288, 35));
        assert_eq!((min_r, max_r), (10, 12)); // 206 - 196 ..= 208 - 196
        // Navy background pixel is fully transparent
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        // White text pixel is full opaque premultiplied white
        let glyph_i = ((11 * cw + 20) * 4) as usize;
        assert_eq!(&rgba[glyph_i..glyph_i + 4], &[255, 255, 255, 255]);
    }

    #[test]
    fn capture_register_screen36_overrides_battle_and_hides_pad() {
        let _guard = ONE_SCREEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = OneScreenState::default();
        let cfg = PokeZConfig::default();
        st.update_cros(["DllBattle.cro", "DllCaptureRegister.cro"], true);
        assert_eq!(st.scene(), SceneKind::CaptureRegister);
        assert_eq!(st.scene().code(), 19);
        assert!(!st.bottom_visible(&cfg));
        assert!(!st.effective_touch_visible(&cfg));
        let disp = effective_display(
            &Advanced::default(),
            2208,
            1768,
            &cfg,
            false,
            None,
            SceneKind::CaptureRegister,
            false,
        );
        assert_eq!(disp.layout, Layout::TopOnly);

        publish_ui_state(
            true,
            false,
            false,
            false,
            SceneKind::CaptureRegister,
            false,
            false,
            false,
            false,
            false,
            0,
            false,
        );
        let bits = ui_state_bits();
        let decoded = ((bits >> 4) & 0xF) | (((bits >> 21) & 0x3) << 4);
        assert_eq!(decoded, 19);
        st.reset();
    }

    #[test]
    fn sheet9_creative_studio_layouts_classify_and_stack_cleanly() {
        let _guard = ONE_SCREEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = Advanced::default();
        let cfg = PokeZConfig::default();

        let mut st = OneScreenState::default();
        st.update_cros(["DllField", "DllPromotion.cro"], true);
        assert_eq!(st.effective_scene(), SceneKind::PrVideoTimeline);
        assert_eq!(st.effective_scene().code(), 24);
        assert!(st.bottom_visible(&cfg));
        assert!(!st.effective_touch_visible(&cfg));

        st.update_cros(["DllField", "DllSalon.cro"], true);
        assert_eq!(st.effective_scene(), SceneKind::SalonHairstyle);
        assert_eq!(st.effective_scene().code(), 26);
        set_salon_color_tab(true);
        assert_eq!(st.effective_scene(), SceneKind::SalonHairColor);
        assert_eq!(st.effective_scene().code(), 27);
        assert!(!st.effective_touch_visible(&cfg));

        st.update_cros(["DllField", "DllPhotoViewer.cro"], true);
        assert_eq!(st.effective_scene(), SceneKind::PhotoReview);
        assert_eq!(st.effective_scene().code(), 23);
        assert!(!st.bottom_visible(&cfg));
        assert!(!st.effective_touch_visible(&cfg));

        // Verify 70/30 stack does not overlap Top (5:3) and Bottom (4:3) on Fold & 20:9 phones
        for scene in [
            SceneKind::PhotoViewfinder,
            SceneKind::PrVideoTimeline,
            SceneKind::SalonHairstyle,
            SceneKind::SalonHairColor,
        ] {
            DUAL_PREVIEW_EXPANDED.store(false, Ordering::Release);
            for (ww, wh) in [(2208u32, 1768u32), (2400u32, 1080u32)] {
                let d = effective_display(&base, ww, wh, &cfg, true, None, scene, false);
                assert_eq!(d.layout, Layout::Custom);
                assert!(!d.swap_screens);
                let places = crate::geometry::places(&d, ww, wh, false);
                let top_v = places.iter().find(|(_, sh)| *sh == zakuro_gpu::Shown::Top).unwrap().0;
                let bot_v = places.iter().find(|(_, sh)| *sh == zakuro_gpu::Shown::Bottom).unwrap().0;
                assert!(
                    top_v.y + top_v.height <= bot_v.y + 2.0,
                    "{scene:?} on {ww}x{wh}: top_bottom={} should clear bot_top={}",
                    top_v.y + top_v.height,
                    bot_v.y
                );
            }
            assert!(toggle_dual_preview_expanded());
            let exp = effective_display(&base, 2208, 1768, &cfg, true, None, scene, false);
            assert_eq!(exp.layout, Layout::TopOnly);
            DUAL_PREVIEW_EXPANDED.store(false, Ordering::Release);
        }

        // PrVideoAssetEditor uses 60/40 horizontal split
        let ast = effective_display(&base, 2208, 1768, &cfg, true, None, SceneKind::PrVideoAssetEditor, false);
        assert_eq!(ast.layout, Layout::Custom);
        let places = crate::geometry::places(&ast, 2208, 1768, false);
        let top_v = places.iter().find(|(_, sh)| *sh == zakuro_gpu::Shown::Top).unwrap().0;
        let bot_v = places.iter().find(|(_, sh)| *sh == zakuro_gpu::Shown::Bottom).unwrap().0;
        assert!(bot_v.x + bot_v.width <= top_v.x + 1.0);

        st.reset();
    }

    #[test]
    fn intro_and_lang_outrank_battle_and_gate_battle_flag() {
        assert_eq!(
            classify_scene(["DllIntro.cro", "DllBattle.cro"]),
            SceneKind::Intro
        );
        assert_eq!(
            classify_scene(["DllLangSelect.cro", "DllBattle.cro"]),
            SceneKind::LangSelect
        );
        assert_eq!(
            classify_scene(["DllPoke3Select.cro", "DllBattle.cro"]),
            SceneKind::StarterSelect
        );
        assert_eq!(
            classify_scene(["DllField.cro", "DllFieldDemo.cro", "DllSequence.cro"]),
            SceneKind::Cutscene
        );
        assert!(!SceneKind::BootOrTitle.allows_battle_flag());
        assert!(!SceneKind::LangSelect.allows_battle_flag());
        assert!(!SceneKind::Intro.allows_battle_flag());
        assert!(!SceneKind::StarterSelect.allows_battle_flag());
        assert!(!SceneKind::Cutscene.allows_battle_flag());
        assert!(SceneKind::Battle.allows_battle_flag());
        assert!(SceneKind::Overworld.allows_battle_flag());
        assert!(SceneKind::Menu.allows_battle_flag());
    }
}
