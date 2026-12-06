//! CRO-driven Smart One-Screen scene detection & Fold/mobile adaptive layout.

use crate::pokexy_config::PokeZConfig;
use crate::settings::{Advanced, Layout};
use crate::touch_controls::bits;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    BootOrTitle,
    Overworld,
    Cutscene,
    Battle,
    Menu,
}

fn normalize_cro_name(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    lower.strip_suffix(".cro").unwrap_or(&lower).to_owned()
}

pub fn classify_scene<'a, I: IntoIterator<Item = &'a str>>(modules: I) -> SceneKind {
    let mut has_battle = false;
    let mut has_field = false;
    let mut has_cutscene = false;
    let mut has_menu = false;

    for raw in modules {
        let name = normalize_cro_name(raw);
        if name.is_empty() {
            continue;
        }
        if name == "dllbattle" || name == "dllcolosseum" || name == "dllsparring" {
            has_battle = true;
        } else if name == "dllfield" || name.starts_with("dllfieldevent") {
            has_field = true;
        } else if matches!(
            name.as_str(),
            "dllshinkademo" | "dlleggdemo" | "dlldendoudemo" | "dllstaffroll" | "dllfielddemo"
        ) {
            has_cutscene = true;
        } else if matches!(
            name.as_str(),
            "dllbag"
                | "dllpokelist"
                | "dllbox"
                | "dllboxsearch"
                | "dllpcmenu"
                | "dllstatus"
                | "dllconfig"
                | "dllreport"
                | "dllgameclearsave"
                | "dllstartmenu"
                | "dllstrinput"
                | "dllnumberinput"
                | "dlldialogcommon"
                | "dllpoke3select"
                | "dllkisekae"
                | "dllsalon"
                | "dllnuts"
                | "dllphotoviewer"
                | "dllpokeviewer"
                | "dllcaptureregister"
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
                | "dllpssassistpower"
                | "dllpsscharamenu"
                | "dllpssconfig"
                | "dllpssfavorite"
                | "dllpssiconselect"
                | "dllpssmessagewindow"
                | "dllpssplayselect"
                | "dllpssruleselect"
                | "dllpuzzle"
                | "dllsubscreentutorial"
                | "dllhologrammail"
                | "dllpromotion"
                | "dlleshop"
                | "dllcommendation"
                | "dllcommwait"
                | "dllfatalerrorproc"
                | "dllkawaigari"
                | "dllkawaigariarrange"
                | "dllsparringmenu"
                | "dlllangselect"
                | "dllintro"
                | "dlltitle"
        ) {
            has_menu = true;
        }
    }

    if has_battle {
        SceneKind::Battle
    } else if has_menu {
        SceneKind::Menu
    } else if has_field {
        SceneKind::Overworld
    } else if has_cutscene {
        SceneKind::Cutscene
    } else {
        SceneKind::BootOrTitle
    }
}

pub struct OneScreenState {
    last_cro_sig: String,
    scene: SceneKind,
    manual_override: Option<bool>,
    x_peek: bool,
    prev_x_down: bool,
    prev_b_down: bool,
}

impl Default for OneScreenState {
    fn default() -> Self {
        Self {
            last_cro_sig: String::new(),
            scene: SceneKind::BootOrTitle,
            manual_override: None,
            x_peek: false,
            prev_x_down: false,
            prev_b_down: false,
        }
    }
}

impl OneScreenState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn update_cros<'a, I: IntoIterator<Item = &'a str>>(&mut self, modules: I) {
        let mut names: Vec<String> = modules.into_iter().map(normalize_cro_name).collect();
        names.sort();
        names.dedup();
        let sig = names.join(",");
        if sig == self.last_cro_sig {
            return;
        }
        self.last_cro_sig = sig;
        let new_scene = classify_scene(names.iter().map(String::as_str));
        log::info!("One-Screen CROs: [{}] -> {:?}", self.last_cro_sig, new_scene);
        if new_scene != self.scene {
            self.manual_override = None;
            self.x_peek = false;
            self.scene = new_scene;
        }
    }

    pub fn observe_buttons(&mut self, pad_bits: u32) {
        let x_down = (pad_bits & bits::X) != 0;
        let b_down = (pad_bits & bits::B) != 0;
        let x_pressed = x_down && !self.prev_x_down;
        let b_pressed = b_down && !self.prev_b_down;
        self.prev_x_down = x_down;
        self.prev_b_down = b_down;

        if self.scene == SceneKind::Overworld {
            if x_pressed {
                self.x_peek = !self.x_peek;
                self.manual_override = None;
            } else if b_pressed && self.x_peek {
                self.x_peek = false;
            }
        }
    }

    pub fn toggle_manual(&mut self) -> bool {
        let next = !self.bottom_visible();
        self.manual_override = Some(next);
        self.x_peek = false;
        next
    }

    pub fn bottom_visible(&self) -> bool {
        if let Some(forced) = self.manual_override {
            return forced;
        }
        match self.scene {
            SceneKind::Overworld | SceneKind::Cutscene => self.x_peek,
            SceneKind::BootOrTitle | SceneKind::Battle | SceneKind::Menu => true,
        }
    }
}

pub fn effective_display(
    base: &Advanced,
    ww: u32,
    wh: u32,
    cfg: &PokeZConfig,
    sub_visible: bool,
) -> Advanced {
    if !cfg.one_screen_mode {
        return base.clone();
    }
    let mut out = base.clone();
    out.swap_screens = false;

    if !sub_visible {
        out.layout = Layout::TopOnly;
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
                out.bottom_x = 8;
                out.bottom_y = 35;
                out.bottom_size = 84;
            } else if aspect < 1.55 {
                // Fold unfolded inner display (~2160x1848)
                out.top_x = 0;
                out.top_y = 0;
                out.top_size = 100;
                out.bottom_x = 28;
                out.bottom_y = 55;
                out.bottom_size = 44;
            } else {
                // Wide landscape phone (~20:9) or landscape cover display
                let top_w_pct = ((h * (400.0 / 240.0)) / w * 100.0)
                    .round()
                    .clamp(40.0, 100.0) as i32;
                out.top_x = ((100 - top_w_pct) / 2).clamp(0, 100);
                out.top_y = 0;
                out.top_size = 100;
                out.bottom_x = 31;
                out.bottom_y = 26;
                out.bottom_size = 38;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
            SceneKind::Menu
        );
        assert_eq!(
            classify_scene(["DllShinkaDemo"]),
            SceneKind::Cutscene
        );
    }

    #[test]
    fn overworld_x_peek_manual_toggle_and_battle_reset() {
        let mut st = OneScreenState::default();
        assert!(st.bottom_visible()); // BootOrTitle shows bottom screen

        st.update_cros(["DllField"]);
        assert!(!st.bottom_visible()); // Overworld auto-hides

        // Press X -> reveals X-Menu
        st.observe_buttons(bits::X);
        assert!(st.bottom_visible());
        st.observe_buttons(0);
        assert!(st.bottom_visible());

        // Press B -> dismisses X-Menu
        st.observe_buttons(bits::B);
        assert!(!st.bottom_visible());
        st.observe_buttons(0);

        // Manual PIP toggle forces shown until scene changes
        assert!(st.toggle_manual());
        assert!(st.bottom_visible());
        assert!(!st.toggle_manual());
        assert!(!st.bottom_visible());

        // Entering Battle clears manual override and auto-shows
        st.update_cros(["DllField", "DllBattle"]);
        assert!(st.bottom_visible());

        // Returning to Overworld auto-hides
        st.update_cros(["DllField"]);
        assert!(!st.bottom_visible());
    }

    #[test]
    fn computes_fold_landscape_and_portrait_layouts() {
        let base = Advanced::default();
        let mut cfg = PokeZConfig::default();

        // Hidden -> TopOnly
        let hidden = effective_display(&base, 2160, 1848, &cfg, false);
        assert_eq!(hidden.layout, Layout::TopOnly);
        assert!(!hidden.swap_screens);

        // Floating Sheet on Z Fold unfolded
        let fold = effective_display(&base, 2160, 1848, &cfg, true);
        assert_eq!(fold.layout, Layout::Custom);
        assert_eq!((fold.top_x, fold.top_y, fold.top_size), (0, 0, 100));
        assert_eq!((fold.bottom_x, fold.bottom_y, fold.bottom_size), (28, 55, 44));

        // Floating Sheet on 20:9 wide phone
        let wide = effective_display(&base, 2400, 1080, &cfg, true);
        assert_eq!(wide.layout, Layout::Custom);
        assert!(wide.top_x > 0 && wide.bottom_size == 38);

        // Floating Sheet on Portrait
        let port = effective_display(&base, 1080, 2400, &cfg, true);
        assert_eq!(port.layout, Layout::Custom);
        assert_eq!((port.bottom_x, port.bottom_y, port.bottom_size), (8, 35, 84));

        // Large Top Split & Full Swap
        cfg.one_screen_sub_style = 1;
        assert_eq!(effective_display(&base, 2160, 1848, &cfg, true).layout, Layout::LargeTop);
        cfg.one_screen_sub_style = 2;
        assert_eq!(effective_display(&base, 2160, 1848, &cfg, true).layout, Layout::BottomOnly);
    }
}
