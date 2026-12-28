//! Persistent Pokémon Z overlay, theme, controller, and fast-forward config.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const CONFIG_FILE: &str = "pokexy_settings.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PokeZConfig {
    /// 0 = Gen 1 Kanto Pokédex (default), 1 = Classic Slate
    pub ui_theme: u8,
    pub touch_visible: bool,
    pub touch_scale: u32,
    pub touch_opacity: u32,
    /// 0 = 2x, 1 = 3x, 2 = 4x, 3 = Max (unlimited)
    pub fast_forward_speed: u8,
    pub fast_forward_frame_skip: bool,
    /// 0 = 100% (Default), 1 = 150% Boost, 2 = 200% Boost
    pub cpu_clock_mode: u8,
    pub one_screen_mode: bool,
    /// 0 = Floating Sheet, 1 = Large Top Split, 2 = Full Swap
    pub one_screen_sub_style: u8,
    pub full_screen_3d: bool,
    pub battle_auto_hide: bool,
    pub native_gen6_ui: bool,
    /// 0 = System, 1 = Morning (08:00), 2 = Day (14:00), 3 = Evening (18:00), 4 = Mega Hour (20:30), 5 = Night (22:00)
    pub clock_override: u8,
    pub trade_evo_fixes: bool,
    pub catch_em_all: bool,
    /// 0 = Normal, 1 = 2x, 2 = 4x, 3 = 8x, 4 = 16x, 5 = 64x, 6 = Always Shiny
    pub shiny_odds_mode: u8,
    pub disable_shiny_lock: bool,
    pub no_random_encounters: bool,
    pub always_bite_fishing: bool,
    pub hard_level_cap: bool,
    /// 0 = Vanilla (Key Item), 1 = Always On (Modern), 2 = Always Off (Classic)
    pub exp_share_mode: u8,
    /// 0 = Off (Vanilla), 1 = Quick Prompt (<=5 steps), 2 = Auto-Renew
    pub repel_mode: u8,
    pub hm_freedom: bool,
    pub fly_anywhere: bool,
    pub no_outlines: bool,
    pub fast_movement: bool,
    pub grayscale_custom_boy: bool,
    pub skateboard_mode: bool,
    pub skateboard_board_color: u8,
    pub skateboard_wheel_color: u8,
    pub following_pokemon: bool,
    pub overworld_wilds: bool,
    pub overworld_wild_density: u8,
    pub last_pokeball_id: u16,
    pub pip_enabled: bool,
    pub pip_collapsed: bool,
    pub external_save_uri: String,
    pub external_save_label: String,
}

impl Default for PokeZConfig {
    fn default() -> Self {
        Self {
            ui_theme: 0,
            touch_visible: true,
            touch_scale: 100,
            touch_opacity: 85,
            fast_forward_speed: 1,
            fast_forward_frame_skip: true,
            cpu_clock_mode: 0,
            one_screen_mode: true,
            one_screen_sub_style: 0,
            full_screen_3d: true,
            battle_auto_hide: true,
            native_gen6_ui: true,
            clock_override: 0,
            trade_evo_fixes: true,
            catch_em_all: true,
            shiny_odds_mode: 0,
            disable_shiny_lock: false,
            no_random_encounters: false,
            always_bite_fishing: true,
            hard_level_cap: false,
            exp_share_mode: 0,
            repel_mode: 1,
            hm_freedom: true,
            fly_anywhere: true,
            no_outlines: false,
            fast_movement: false,
            grayscale_custom_boy: true,
            skateboard_mode: true,
            skateboard_board_color: 0,
            skateboard_wheel_color: 0,
            following_pokemon: true,
            overworld_wilds: true,
            overworld_wild_density: 4,
            last_pokeball_id: 4,
            pip_enabled: true,
            pip_collapsed: true,
            external_save_uri: String::new(),
            external_save_label: String::new(),
        }
    }
}

impl PokeZConfig {
    pub fn clamped(mut self) -> Self {
        self.ui_theme = if self.ui_theme == 1 { 1 } else { 0 };
        self.touch_scale = self.touch_scale.clamp(70, 140);
        self.touch_opacity = self.touch_opacity.clamp(20, 100);
        self.fast_forward_speed = self.fast_forward_speed.min(3);
        self.cpu_clock_mode = self.cpu_clock_mode.min(2);
        self.one_screen_sub_style = self.one_screen_sub_style.min(2);
        self.clock_override = self.clock_override.min(5);
        self.shiny_odds_mode = self.shiny_odds_mode.min(6);
        self.repel_mode = self.repel_mode.min(2);
        self.exp_share_mode = self.exp_share_mode.min(2);
        self.overworld_wild_density = self.overworld_wild_density.clamp(1, 6);
        self.skateboard_board_color = self.skateboard_board_color.min(9);
        self.skateboard_wheel_color = self.skateboard_wheel_color.min(9);
        if self.last_pokeball_id == 0 || self.last_pokeball_id > 750 {
            self.last_pokeball_id = 4;
        }
        self
    }

    pub fn clock_override_hour_min(&self) -> Option<(u8, u8)> {
        match self.clock_override {
            1 => Some((8, 0)),
            2 => Some((14, 0)),
            3 => Some((18, 0)),
            4 => Some((20, 30)),
            5 => Some((22, 0)),
            _ => None,
        }
    }

    pub fn fast_forward_percent(&self) -> i32 {
        match self.fast_forward_speed {
            0 => 200,
            1 => 300,
            2 => 400,
            _ => 0,
        }
    }

    pub fn cpu_clock_percent(&self) -> u16 {
        match self.cpu_clock_mode {
            1 => 150,
            2 => 200,
            _ => 100,
        }
    }

    pub fn load(files_dir: &Path) -> Self {
        let path = files_dir.join(CONFIG_FILE);
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Self>(&text)
                .map(Self::clamped)
                .unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, files_dir: &Path) -> Result<(), String> {
        let path = files_dir.join(CONFIG_FILE);
        let tmp = files_dir.join(format!("{CONFIG_FILE}.tmp"));
        let json = serde_json::to_string_pretty(&self.clone().clamped())
            .map_err(|e| format!("serialize PokeZConfig: {e}"))?;
        fs::write(&tmp, json.as_bytes()).map_err(|e| format!("write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &path).map_err(|e| format!("rename {}: {e}", path.display()))?;
        Ok(())
    }
}

static RELOAD_FLAG: AtomicBool = AtomicBool::new(false);

pub fn request_reload() {
    RELOAD_FLAG.store(true, Ordering::Release);
}

pub fn take_reload() -> bool {
    RELOAD_FLAG.swap(false, Ordering::AcqRel)
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_io_github_zakuro_android_Game_nativeReloadPokeZConfig(
    _env: jni::JNIEnv<'_>,
    _obj: jni::objects::JObject<'_>,
) {
    request_reload();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_clamping() {
        let dir = std::env::temp_dir().join(format!("pokez-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let cfg = PokeZConfig {
            ui_theme: 9,
            touch_visible: false,
            touch_scale: 250,
            touch_opacity: 5,
            fast_forward_speed: 2,
            fast_forward_frame_skip: false,
            cpu_clock_mode: 9,
            one_screen_mode: true,
            one_screen_sub_style: 9,
            full_screen_3d: false,
            battle_auto_hide: true,
            native_gen6_ui: false,
            clock_override: 9,
            trade_evo_fixes: true,
            catch_em_all: false,
            shiny_odds_mode: 9,
            disable_shiny_lock: true,
            no_random_encounters: true,
            always_bite_fishing: false,
            hard_level_cap: true,
            exp_share_mode: 9,
            repel_mode: 9,
            hm_freedom: true,
            fly_anywhere: false,
            no_outlines: true,
            fast_movement: true,
            grayscale_custom_boy: false,
            skateboard_mode: false,
            skateboard_board_color: 42,
            skateboard_wheel_color: 99,
            following_pokemon: false,
            overworld_wilds: false,
            overworld_wild_density: 99,
            last_pokeball_id: 999,
            pip_enabled: true,
            pip_collapsed: false,
            external_save_uri: "content://tree/abc".to_owned(),
            external_save_label: "PKForgeSaves".to_owned(),
        }
        .clamped();
        assert_eq!(cfg.ui_theme, 0);
        assert_eq!(cfg.touch_scale, 140);
        assert_eq!(cfg.touch_opacity, 20);
        assert_eq!(cfg.fast_forward_percent(), 400);
        assert!(!cfg.fast_forward_frame_skip);
        assert_eq!(cfg.cpu_clock_mode, 2);
        assert_eq!(cfg.cpu_clock_percent(), 200);
        assert_eq!(cfg.one_screen_sub_style, 2);
        assert_eq!(cfg.clock_override_hour_min(), Some((22, 0)));
        assert_eq!(cfg.shiny_odds_mode, 6);
        assert_eq!(cfg.repel_mode, 2);
        assert!(cfg.hm_freedom);
        assert!(!cfg.fly_anywhere);
        assert!(cfg.no_outlines);
        assert!(cfg.fast_movement);
        assert!(!cfg.grayscale_custom_boy);
        assert!(!cfg.skateboard_mode);
        assert_eq!(cfg.skateboard_board_color, 9);
        assert_eq!(cfg.skateboard_wheel_color, 9);
        assert!(!cfg.following_pokemon);
        assert!(!cfg.overworld_wilds);
        assert_eq!(cfg.overworld_wild_density, 6);
        assert_eq!(cfg.last_pokeball_id, 4);
        assert!(cfg.disable_shiny_lock);
        assert!(cfg.no_random_encounters);
        assert!(cfg.hard_level_cap);
        assert_eq!(cfg.exp_share_mode, 2);

        cfg.save(&dir).unwrap();
        let loaded = PokeZConfig::load(&dir);
        assert_eq!(loaded, cfg);

        let _ = fs::remove_dir_all(&dir);
    }
}
