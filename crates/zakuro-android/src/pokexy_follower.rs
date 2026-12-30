//! 3D Following Pokémon controller (Phase 4B) — all 721 Gen 1–6 Pokémon (`#001–#721`).
//!
//! Tracks live player `Situation6` world coordinates, builds a smooth arc-length breadcrumb trail
//! behind the player, loads the lead conscious party Pokémon's real 3D `BCH\0` model and shiny/normal
//! textures zero-copy from `a/0/0/7`, and feeds a hardware-depth-tested `Scene3DInstance` to Vulkan.

use crate::pokexy_anim::PokemonAnimator;
use crate::pokexy_config::PokeZConfig;
use crate::pokexy_live::{self, SituationPose};
use crate::pokexy_models::PokemonModelLibrary;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, RwLock};
use zakuro_fs::Title;
use zakuro_gpu::scene3d::{Scene3DCameraStats, Scene3DInstance, Scene3DModel};

const TRAIL_CAP: usize = 64;
const FOLLOW_ARC_DIST: f32 = 24.0;
const MIN_SEPARATION: f32 = 19.0;
const BREADCRUMB_STEP: f32 = 2.0;
const INTERACT_MAX_DIST: f32 = 32.0;
const INTERACT_MIN_FACING_DOT: f32 = 0.5; // cos(60°) forward cone toward follower

static FOLLOWER_STATUS: RwLock<String> = RwLock::new(String::new());

pub fn status_summary() -> String {
    let s = FOLLOWER_STATUS.read().unwrap_or_else(|e| e.into_inner());
    if s.is_empty() {
        "Waiting for overworld".to_owned()
    } else {
        s.clone()
    }
}

fn set_status(msg: String) {
    *FOLLOWER_STATUS.write().unwrap_or_else(|e| e.into_inner()) = msg;
}

pub struct FollowerController {
    library: Option<PokemonModelLibrary>,
    trail: VecDeque<[f32; 3]>,
    last_zone_id: i32,
    last_player_pos: Option<[f32; 3]>,
    current_pos: [f32; 3],
    current_yaw: f32,
    walk_phase: f32,
    walk_bob_blend: f32,
    smooth_move_speed: f32,
    is_walking: bool,
    interact_hop: f32,
    prev_a_pressed: bool,
    pending_interact_cry: Option<(u16, u8)>,
    interact_cry_cooldown: u16,
    fallback_facing_rot: Option<u16>,
    warp_awaiting_facing: bool,
    warp_init_rot: u16,
    active_key: Option<(u16, u8, bool, bool)>,
    active_model: Option<Arc<Scene3DModel>>,
    active_animator: Option<PokemonAnimator>,
    active_fail_status: String,
    status_tick: u32,
    last_visible: bool,
    recalled: bool,
    recall_blend: f32,
    clear_frames: u8,
    climb_hold_frames: u8,
    recall_reason: &'static str,
    event_anchor: Option<([f32; 3], [f32; 3])>,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecallEvalContext {
    pub env_clipped: bool,
    pub npc_clipped: bool,
    pub player_overlap: bool,
    pub cutscene_cam_away: bool,
    pub player_climbing: bool,
}

impl RecallEvalContext {
    pub(crate) fn recall_reason(self) -> Option<&'static str> {
        if self.cutscene_cam_away {
            Some("cutscene")
        } else if self.player_climbing {
            Some("climbing")
        } else if self.npc_clipped {
            Some("npc-clip")
        } else if self.env_clipped {
            Some("env-clip")
        } else if self.player_overlap {
            Some("player-clip")
        } else {
            None
        }
    }
}

const RECALL_CLEAR_HYSTERESIS_FRAMES: u8 = 12;
const CLIMB_HOLD_FRAMES: u8 = 24;
const NPC_RECALL_RADIUS: f32 = 14.5;
const NPC_REAPPEAR_RADIUS: f32 = 17.5;
const PLAYER_CLIP_RADIUS: f32 = 11.5;
const ENV_FOOTPRINT_PROBE: f32 = 4.5;

impl Default for FollowerController {
    fn default() -> Self {
        Self::new()
    }
}

impl FollowerController {
    pub fn new() -> Self {
        Self {
            library: None,
            trail: VecDeque::with_capacity(TRAIL_CAP),
            last_zone_id: -1,
            last_player_pos: None,
            current_pos: [0.0; 3],
            current_yaw: 0.0,
            walk_phase: 0.0,
            walk_bob_blend: 0.0,
            smooth_move_speed: 0.0,
            is_walking: false,
            interact_hop: 0.0,
            prev_a_pressed: false,
            pending_interact_cry: None,
            interact_cry_cooldown: 0,
            fallback_facing_rot: None,
            warp_awaiting_facing: false,
            warp_init_rot: 0,
            active_key: None,
            active_model: None,
            active_animator: None,
            active_fail_status: String::new(),
            status_tick: 0,
            last_visible: false,
            recalled: false,
            recall_blend: 1.0,
            clear_frames: 0,
            climb_hold_frames: 0,
            recall_reason: "",
            event_anchor: None,
        }
    }

    pub fn attach_title(&mut self, title: &Title, files_dir: Option<&Path>) {
        self.clear();
        let mut lib = PokemonModelLibrary::open(title);
        if let (Some(l), Some(dir)) = (lib.as_mut(), files_dir) {
            l.attach_sm_walk_pack(dir);
        }
        self.library = lib;
        let n = self.library.as_ref().map_or(0, |l| l.entry_count());
        set_status(if n > 0 {
            format!("Library indexed ({n} entries)")
        } else {
            "a/0/0/7 library missing".to_owned()
        });
    }

    pub fn library_mut(&mut self) -> Option<&mut PokemonModelLibrary> {
        self.library.as_mut()
    }

    pub fn clear(&mut self) {
        self.trail.clear();
        self.last_zone_id = -1;
        self.last_player_pos = None;
        self.walk_bob_blend = 0.0;
        self.smooth_move_speed = 0.0;
        self.interact_hop = 0.0;
        self.pending_interact_cry = None;
        self.interact_cry_cooldown = 0;
        self.fallback_facing_rot = None;
        self.warp_awaiting_facing = false;
        self.warp_init_rot = 0;
        self.active_key = None;
        self.active_model = None;
        self.active_animator = None;
        self.active_fail_status.clear();
        self.status_tick = 0;
        self.last_visible = false;
        self.recalled = false;
        self.recall_blend = 1.0;
        self.clear_frames = 0;
        self.climb_hold_frames = 0;
        self.recall_reason = "";
        self.event_anchor = None;
        set_status("Waiting for overworld".to_owned());
    }

    /// Returns live `(world_pos, is_walking)` for native `EffectEncKusa` grass disturbance.
    pub fn active_grass_actor(&self) -> Option<([f32; 3], bool)> {
        (self.last_visible && self.active_key.is_some()).then_some((self.current_pos, self.is_walking))
    }

    /// Consumes a queued follower interaction cry `(species, form)` triggered by pressing `A`.
    pub fn take_pending_cry(&mut self) -> Option<(u16, u8)> {
        self.pending_interact_cry.take()
    }

    pub fn step_frame(
        &mut self,
        gpu_stats: Scene3DCameraStats,
        cfg: &PokeZConfig,
        in_battle: bool,
        in_cutscene_or_event: bool,
        a_pressed: bool,
        player_input_xz: Option<[f32; 2]>,
    ) -> Option<Scene3DInstance> {
        self.last_visible = false;
        self.interact_cry_cooldown = self.interact_cry_cooldown.saturating_sub(1);
        self.status_tick = self.status_tick.wrapping_add(1);
        let update_diag = self.status_tick.is_multiple_of(30);

        // Hot-reload newly imported BYOD Sun/Moon Walk/Run pack without rebooting the ROM
        // (runs even if follower itself is disabled so 3D Wilds still get newly imported packs)
        if update_diag
            && self
                .library
                .as_mut()
                .is_some_and(PokemonModelLibrary::check_sm_walk_pack_reload)
        {
            self.active_key = None;
        }

        if !cfg.following_pokemon {
            self.prev_a_pressed = a_pressed;
            if update_diag {
                set_status("Disabled in Settings".to_owned());
            }
            return None;
        }
        if in_battle {
            self.prev_a_pressed = a_pressed;
            if update_diag {
                set_status("Hidden in battle".to_owned());
            }
            return None;
        }
        let Some(pose) = pokexy_live::live_player_pose() else {
            self.prev_a_pressed = a_pressed;
            if update_diag {
                set_status("No Situation6 pose yet".to_owned());
            }
            return None;
        };
        let Some((species, form, is_female, is_shiny)) = pokexy_live::live_lead_follower_mon() else {
            self.prev_a_pressed = a_pressed;
            if update_diag {
                set_status("No conscious Party mon yet".to_owned());
            }
            return None;
        };

        // Load/cache the real 3D model + skeletal animator when party lead changes (NEVER per-frame!)
        let key = (species, form, is_female, is_shiny);
        if self.active_key != Some(key) {
            self.active_key = Some(key);
            self.active_animator = self
                .library
                .as_mut()
                .and_then(|lib| lib.load_animated_with_gender(species, form, is_female, is_shiny));
            self.active_model = if let Some(anim) = &self.active_animator {
                Some(anim.rest_snapshot())
            } else {
                self.library
                    .as_mut()
                    .and_then(|lib| lib.load_with_gender(species, form, is_female, is_shiny))
            };
            if self.active_model.is_none() {
                let n = self.library.as_ref().map_or(0, |l| l.entry_count());
                let diag = self
                    .library
                    .as_mut()
                    .map(|lib| lib.diagnose_species(species, form))
                    .unwrap_or_else(|| "noLib".to_owned());
                self.active_fail_status =
                    format!("No 3D model #{species:03} f{form} (lib={n} {diag})");
                set_status(self.active_fail_status.clone());
            } else {
                self.active_fail_status.clear();
            }
        }
        let Some(static_model) = self.active_model.as_ref().cloned() else {
            self.prev_a_pressed = a_pressed;
            return None;
        };

        let a_just_pressed = a_pressed && !self.prev_a_pressed;
        self.prev_a_pressed = a_pressed;

        let effective_pose = if pokexy_live::has_live_player_facing_rot() {
            self.fallback_facing_rot = None;
            pose
        } else {
            if let Some([ix, iz]) = player_input_xz {
                if ix * ix + iz * iz >= 1e-4 {
                    let rad = ix.atan2(iz).rem_euclid(std::f32::consts::TAU);
                    self.fallback_facing_rot =
                        Some((rad * 65536.0 / std::f32::consts::TAU).round() as u16);
                }
            }
            let mut p = pose;
            if let Some(r) = self.fallback_facing_rot {
                p.rot = r;
            }
            p
        };

        let prev_p_pos = self.last_player_pos;
        let prev_zone = self.last_zone_id;
        let interact_allowed = a_just_pressed && !self.recalled && !in_cutscene_or_event;
        if self.step_pose(&effective_pose, interact_allowed) {
            if let Some(anim) = self.active_animator.as_mut() {
                anim.trigger_cheer();
            }
            if self.interact_cry_cooldown == 0 {
                self.pending_interact_cry = Some((species, form));
                self.interact_cry_cooldown = 36;
            }
        }

        let is_fly = crate::pokexy_dex::species_is_flying(species);
        let (scale, shadow_radius) = crate::pokexy_models::overworld_pokemon_scale(
            &static_model,
            crate::pokexy_dex::species_height_cm(species),
        );
        let (airborne_blend, anim_extra_lift) = self.active_animator.as_ref().map_or_else(
            || {
                let b = if is_fly && !crate::pokexy_models::is_grounded_flying_species(species) {
                    1.0
                } else {
                    0.0
                };
                (b, 0.0)
            },
            |a| a.airborne_hover_state(is_fly, species, scale),
        );
        let is_airborne = airborne_blend >= 0.45;
        let zone = effective_pose.zone_id as i32;
        let p_pos = [
            effective_pose.world_x,
            effective_pose.world_y,
            effective_pose.world_z,
        ];
        let env_clipped = check_environment_clipping(zone, p_pos, self.current_pos, is_airborne);
        let npc_thresh = if self.recalled {
            NPC_REAPPEAR_RADIUS
        } else {
            NPC_RECALL_RADIUS
        };
        let npc_clipped =
            pokexy_live::any_live_npc_within(zone, self.current_pos[0], self.current_pos[2], npc_thresh);
        let player_overlap = dist_xz(self.current_pos, p_pos) < PLAYER_CLIP_RADIUS;
        let cutscene_cam_away = self.eval_cutscene_cam_away(in_cutscene_or_event, gpu_stats, p_pos);
        let map_climbing = check_player_climbing(zone, p_pos);
        let player_climbing = self.update_climb_state(prev_p_pos, prev_zone, &effective_pose, map_climbing);
        let re_anchored = self.step_recall_state(
            RecallEvalContext {
                env_clipped,
                npc_clipped,
                player_overlap,
                cutscene_cam_away,
                player_climbing,
            },
            &effective_pose,
            is_airborne,
        );
        let _ = re_anchored;

        if self.recall_blend <= 0.04 {
            if update_diag {
                set_status(format!("Recalled ({})", self.recall_reason));
            }
            return None;
        }

        let (model, has_skeletal, has_sm_walk, sm_diag, has_cheer, clips) =
            if let Some(anim) = self.active_animator.as_mut() {
                (
                    anim.step(self.is_walking, self.smooth_move_speed),
                    anim.has_skeletal_clips(),
                    anim.has_sm_walk_clips(),
                    anim.sm_diag_tag(),
                    anim.has_cheer_clip(),
                    anim.clip_count,
                )
            } else {
                (static_model, false, false, None, false, 0)
            };

        if update_diag {
            let st = gpu_stats;
            let sm = model.submeshes.len();
            let vc: usize = model.submeshes.iter().map(|s| s.positions.len()).sum();
            let tc = model.submeshes.iter().filter(|s| s.texture.is_some()).count();
            let (ws, wt) = model
                .submeshes
                .iter()
                .max_by_key(|s| s.positions.len())
                .map_or((0, 0), |s| (s.wrap_s, s.wrap_t));
            let cam = if st.locked {
                format!(
                    "Cam LOCK m{} P:c{} V:c{} drew {}",
                    st.mode, st.last_proj_slot, st.last_view_slot, st.instances_drawn
                )
            } else {
                format!(
                    "Cam NONE (d={} p={} v={})",
                    st.draws_scanned, st.proj_seen, st.view_seen
                )
            };
            let anim_tag = if let Some(d) = sm_diag {
                format!("a{clips}+SM({d})")
            } else if has_sm_walk {
                format!("a{clips}+SM")
            } else {
                format!("a{clips}")
            };
            set_status(format!(
                "#{species:03}{} ({sm}m/{vc}v/{tc}t {anim_tag} w{ws},{wt} y{:.1}) · {cam}",
                if is_shiny { "★" } else { "" },
                self.current_pos[1],
            ));
        }

        // Compute natural world scale so any Gen 1-6 Pokémon stands at balanced Kalos overworld size
        let (scale, shadow_radius) = crate::pokexy_models::overworld_pokemon_scale(
            &model,
            crate::pokexy_dex::species_height_cm(species),
        );

        let target_bob = if self.is_walking { 1.0 } else { 0.0 };
        self.walk_bob_blend += (target_bob - self.walk_bob_blend) * 0.18;
        let hop_y = if self.interact_hop > 0.0 {
            (self.interact_hop * std::f32::consts::PI).sin().abs() * 5.0
        } else {
            0.0
        };
        let base_hop = if has_cheer { hop_y * 0.25 } else { hop_y };
        let trot_bob = if has_sm_walk {
            0.0
        } else {
            self.walk_phase.sin().abs() * 0.65 * self.walk_bob_blend
        };
        let (hover_y, shadow_scale) = crate::pokexy_models::flying_hover_offset_blended(
            airborne_blend,
            anim_extra_lift,
            false,
            self.walk_phase,
        );
        let walk_bob = trot_bob + base_hop + hover_y * self.recall_blend;
        let eff_scale = scale * self.recall_blend;
        let shadow_radius = shadow_radius * shadow_scale * self.recall_blend;
        let tint = if self.recall_blend < 0.99 {
            [1.0, 0.55 + 0.45 * self.recall_blend, 0.55 + 0.45 * self.recall_blend]
        } else {
            [1.0, 1.0, 1.0]
        };
        let tilt_rad = if has_skeletal {
            0.0
        } else {
            self.walk_phase.sin() * 0.03 * self.walk_bob_blend
        };

        self.last_visible = true;
        Some(Scene3DInstance {
            model,
            world_pos: self.current_pos,
            yaw_rad: self.current_yaw,
            scale: eff_scale,
            bob_y: walk_bob,
            tilt_rad,
            shadow_radius,
            tint,
            depth_bias: 0.0,
            water_clip_y: None,
        })
    }

    pub(crate) fn eval_cutscene_cam_away(
        &mut self,
        in_cutscene_or_event: bool,
        gpu_stats: Scene3DCameraStats,
        p_pos: [f32; 3],
    ) -> bool {
        if in_cutscene_or_event {
            if gpu_stats.locked && gpu_stats.mode == 1 {
                self.event_anchor
                    .get_or_insert((p_pos, gpu_stats.cam_world_pos));
            }
        } else {
            self.event_anchor = None;
            return false;
        }
        let cam_panned_away = gpu_stats.locked
            && gpu_stats.mode == 1
            && self.event_anchor.is_some_and(|(ap, ac)| {
                let dp = ((p_pos[0] - ap[0]).powi(2)
                    + (p_pos[1] - ap[1]).powi(2)
                    + (p_pos[2] - ap[2]).powi(2))
                .sqrt();
                let dc = ((gpu_stats.cam_world_pos[0] - ac[0]).powi(2)
                    + (gpu_stats.cam_world_pos[1] - ac[1]).powi(2)
                    + (gpu_stats.cam_world_pos[2] - ac[2]).powi(2))
                .sqrt();
                dc > 28.0 && dp < 8.0
            });
        let cam_far_from_player = gpu_stats.locked
            && gpu_stats.mode == 1
            && ((gpu_stats.cam_world_pos[0] - p_pos[0]).powi(2)
                + (gpu_stats.cam_world_pos[1] - p_pos[1]).powi(2)
                + (gpu_stats.cam_world_pos[2] - p_pos[2]).powi(2))
            .sqrt()
                > 380.0;
        !gpu_stats.locked
            || gpu_stats.mode != 1
            || !gpu_stats.player_in_view
            || cam_panned_away
            || cam_far_from_player
    }

    pub(crate) fn step_recall_state(
        &mut self,
        ctx: RecallEvalContext,
        pose: &SituationPose,
        is_airborne: bool,
    ) -> bool {
        let mut re_anchored = false;
        if let Some(reason) = ctx.recall_reason() {
            self.recalled = true;
            self.clear_frames = 0;
            self.recall_reason = reason;
        } else if self.recalled {
            self.clear_frames = self.clear_frames.saturating_add(1);
            if self.clear_frames >= RECALL_CLEAR_HYSTERESIS_FRAMES {
                let prev_reason = self.recall_reason;
                self.recalled = false;
                self.clear_frames = 0;
                self.recall_reason = "";
                let p_pos = [pose.world_x, pose.world_y, pose.world_z];
                let player_yaw = (pose.rot as f32) * std::f32::consts::TAU / 65536.0;
                let zone = pose.zone_id as i32;
                let need_reanchor = prev_reason == "climbing"
                    || (self.current_pos[1] - p_pos[1]).abs() > 8.0
                    || dist_xz(self.current_pos, p_pos) < MIN_SEPARATION * 0.95
                    || check_environment_clipping(zone, p_pos, self.current_pos, is_airborne);
                if need_reanchor {
                    let spawn = pick_warp_spawn_pos(p_pos, player_yaw, zone);
                    self.trail.clear();
                    self.trail.push_front(spawn);
                    self.trail.push_front(p_pos);
                    self.current_pos = spawn;
                    self.current_yaw = player_yaw;
                    re_anchored = true;
                }
            }
        }
        if self.recalled {
            if self.recall_reason == "cutscene" {
                self.recall_blend = 0.0;
            } else {
                self.recall_blend = (self.recall_blend - 0.16).max(0.0);
            }
        } else {
            self.recall_blend = (self.recall_blend + 0.14).min(1.0);
        }
        re_anchored
    }

    /// Pure kinematics step for player trail tracking, warp reset, smooth yaw, and hop trigger.
    /// Returns `true` on the frame a follower interaction (`A` nearby) newly triggers.
    pub(crate) fn step_pose(&mut self, pose: &SituationPose, a_just_pressed: bool) -> bool {
        let prev_follower_pos = self.current_pos;
        let p_pos = [pose.world_x, pose.world_y, pose.world_z];
        let zone = pose.zone_id as i32;
        let player_yaw = (pose.rot as f32) * std::f32::consts::TAU / 65536.0;

        let jump_dist = self
            .last_player_pos
            .map(|prev| dist_xz(prev, p_pos))
            .unwrap_or(999.0);
        if self.last_player_pos.is_none() || jump_dist > 90.0 {
            let spawn = pick_warp_spawn_pos(p_pos, player_yaw, zone);
            self.trail.clear();
            self.trail.push_front(spawn);
            self.trail.push_front(p_pos);
            self.current_pos = spawn;
            self.current_yaw = player_yaw;
            self.is_walking = false;
            self.smooth_move_speed = 0.0;
            self.walk_bob_blend = 0.0;
            self.last_zone_id = zone;
            self.last_player_pos = Some(p_pos);
            self.warp_awaiting_facing = true;
            self.warp_init_rot = pose.rot;
            return false;
        }
        self.last_zone_id = zone;

        let prev_p_pos = self.last_player_pos;
        let moved = prev_p_pos.map(|prev| dist_xz(prev, p_pos)).unwrap_or(0.0);
        if self.warp_awaiting_facing {
            if moved > 0.35 {
                self.warp_awaiting_facing = false;
            } else if pose.rot != self.warp_init_rot {
                // Player's live FieldMoveModel spawned 1-2 frames after warp with true facing yaw:
                // re-anchor behind the player so stale frame-0 Situation6 rot never strands us in front.
                let spawn = pick_warp_spawn_pos(p_pos, player_yaw, zone);
                self.trail.clear();
                self.trail.push_front(spawn);
                self.trail.push_front(p_pos);
                self.current_pos = spawn;
                self.current_yaw = player_yaw;
                self.warp_init_rot = pose.rot;
                self.warp_awaiting_facing = false;
                self.last_player_pos = Some(p_pos);
                return false;
            }
        }
        self.last_player_pos = Some(p_pos);

        let move_dir = if moved > 0.25 {
            prev_p_pos.map(|prev| [(p_pos[0] - prev[0]) / moved, (p_pos[2] - prev[2]) / moved])
        } else {
            None
        };

        if let Some([mx, mz]) = move_dir {
            while self.trail.len() > 1 {
                let Some(&back_pt) = self.trail.back() else {
                    break;
                };
                let fwd = (back_pt[0] - p_pos[0]) * mx + (back_pt[2] - p_pos[2]) * mz;
                if fwd > 2.0 {
                    self.trail.pop_back();
                } else {
                    break;
                }
            }
        }

        if let Some(&front) = self.trail.front() {
            if dist_xz(front, p_pos) >= BREADCRUMB_STEP {
                self.trail.push_front(p_pos);
                while self.trail.len() > TRAIL_CAP {
                    self.trail.pop_back();
                }
            }
        } else {
            self.trail.push_front(p_pos);
        }

        let mut target = sample_trail_at_distance(&self.trail, FOLLOW_ARC_DIST).unwrap_or(self.current_pos);
        // Never allow breadcrumb target to collapse onto player's heels or keep pushing ahead in front
        if dist_xz(target, p_pos) < MIN_SEPARATION {
            let away_x = self.current_pos[0] - p_pos[0];
            let away_z = self.current_pos[2] - p_pos[2];
            let away_len = (away_x * away_x + away_z * away_z).sqrt();
            let (ux, uz) = if let Some([mx, mz]) = move_dir {
                let ahead = away_x * mx + away_z * mz;
                if away_len <= 1e-3 {
                    (-mx, -mz)
                } else if ahead > 0.20 * away_len {
                    // Steer laterally & backward out of the player's walk line instead of snowplowing
                    let mut sx = -mz;
                    let mut sz = mx;
                    if away_x * sx + away_z * sz < -0.5 {
                        sx = -sx;
                        sz = -sz;
                    }
                    let ex = sx * 0.85 - mx * 0.52;
                    let ez = sz * 0.85 - mz * 0.52;
                    let el = (ex * ex + ez * ez).sqrt().max(1e-4);
                    (ex / el, ez / el)
                } else {
                    (away_x / away_len, away_z / away_len)
                }
            } else if away_len > 1e-3 {
                (away_x / away_len, away_z / away_len)
            } else {
                (-player_yaw.sin(), -player_yaw.cos())
            };
            target[0] = p_pos[0] + ux * MIN_SEPARATION;
            target[2] = p_pos[2] + uz * MIN_SEPARATION;
            // Anchor Y from the trail elevation at (target_x, target_z), never dragging across bridges
            target[1] = sample_trail_ground_y(&self.trail, target[0], target[2], self.current_pos[1]);
        }

        let dx = target[0] - self.current_pos[0];
        let dy = target[1] - self.current_pos[1];
        let dz = target[2] - self.current_pos[2];
        let rem = (dx * dx + dz * dz).sqrt();
        if rem > 0.35 || moved > 0.25 {
            let lerp = if moved > 0.2 { 0.28 } else { 0.18 };
            self.current_pos[0] += dx * lerp;
            self.current_pos[2] += dz * lerp;
            if dy.abs() > 12.0 {
                self.current_pos[1] = target[1];
            } else {
                self.current_pos[1] += dy * 0.35;
            }
            if rem > 0.35 {
                let desired_yaw = dx.atan2(dz);
                self.current_yaw = lerp_angle(self.current_yaw, desired_yaw, 0.22);
            }
            self.walk_phase = (self.walk_phase + 0.28) % std::f32::consts::TAU;
            self.is_walking = true;
        } else {
            // Settle Y onto the follower's OWN trail elevation target[1], not player p_pos[1]
            self.current_pos[1] += (target[1] - self.current_pos[1]) * 0.35;
            let to_px = p_pos[0] - self.current_pos[0];
            let to_pz = p_pos[2] - self.current_pos[2];
            if to_px * to_px + to_pz * to_pz > 1.0 {
                let look_yaw = to_px.atan2(to_pz);
                self.current_yaw = lerp_angle(self.current_yaw, look_yaw, 0.12);
            }
            self.walk_phase = (self.walk_phase + 0.05) % std::f32::consts::TAU;
            self.is_walking = false;
        }

        // Hard minimum-separation floor so the follower never overlaps Calem's model
        let sep = dist_xz(self.current_pos, p_pos);
        let min_floor = MIN_SEPARATION * 0.92;
        if sep < min_floor {
            let (mut ux, mut uz) = if sep > 1e-3 {
                (
                    (self.current_pos[0] - p_pos[0]) / sep,
                    (self.current_pos[2] - p_pos[2]) / sep,
                )
            } else {
                (-player_yaw.sin(), -player_yaw.cos())
            };
            if let Some([mx, mz]) = move_dir {
                if ux * mx + uz * mz > 0.30 {
                    let mut sx = -mz;
                    let mut sz = mx;
                    if ux * sx + uz * sz < -0.05 {
                        sx = -sx;
                        sz = -sz;
                    }
                    let ex = sx * 0.85 - mx * 0.52;
                    let ez = sz * 0.85 - mz * 0.52;
                    let el = (ex * ex + ez * ez).sqrt().max(1e-4);
                    ux = ex / el;
                    uz = ez / el;
                }
            }
            self.current_pos[0] = p_pos[0] + ux * min_floor;
            self.current_pos[2] = p_pos[2] + uz * min_floor;
            self.current_pos[1] = sample_trail_ground_y(
                &self.trail,
                self.current_pos[0],
                self.current_pos[2],
                self.current_pos[1],
            );
        }

        let mut triggered_interact = false;
        if self.interact_hop > 0.0 {
            self.interact_hop = (self.interact_hop - 0.05).max(0.0);
        } else if a_just_pressed && is_facing_follower(p_pos, player_yaw, self.current_pos) {
            // Hop cheerfully only when the player is nearby AND facing the follower
            self.interact_hop = 1.0;
            triggered_interact = true;
        }
        let inst_speed = if self.is_walking {
            dist_xz(prev_follower_pos, self.current_pos)
        } else {
            0.0
        };
        self.smooth_move_speed += (inst_speed - self.smooth_move_speed) * 0.35;
        if !self.is_walking && self.smooth_move_speed < 0.02 {
            self.smooth_move_speed = 0.0;
        }
        triggered_interact
    }

    /// Detects rock-wall / vertical climbing from map climb tiles and steep vertical player motion.
    pub(crate) fn update_climb_state(
        &mut self,
        prev_p_pos: Option<[f32; 3]>,
        prev_zone: i32,
        pose: &SituationPose,
        map_climbing: bool,
    ) -> bool {
        let p_pos = [pose.world_x, pose.world_y, pose.world_z];
        let zone = pose.zone_id as i32;
        let jump_dist = prev_p_pos.map(|prev| dist_xz(prev, p_pos)).unwrap_or(999.0);
        if prev_zone != zone || jump_dist > 90.0 {
            self.climb_hold_frames = 0;
        } else if let Some(prev) = prev_p_pos {
            let d_xz = dist_xz(prev, p_pos);
            let abs_dy = (p_pos[1] - prev[1]).abs();
            if abs_dy >= 0.45 && abs_dy > d_xz * 1.15 {
                self.climb_hold_frames = CLIMB_HOLD_FRAMES;
            } else if map_climbing {
                self.climb_hold_frames = self.climb_hold_frames.max(6);
            } else if self.climb_hold_frames > 0 {
                if abs_dy >= 0.25 && abs_dy > d_xz * 0.9 {
                    self.climb_hold_frames = CLIMB_HOLD_FRAMES;
                } else if abs_dy < 0.15 && d_xz >= 0.45 {
                    self.climb_hold_frames = self.climb_hold_frames.saturating_sub(3);
                } else {
                    self.climb_hold_frames = self.climb_hold_frames.saturating_sub(1);
                }
            }
        }
        map_climbing || self.climb_hold_frames > 0
    }
}

fn check_map_player_climbing(
    m: &crate::pokexy_map::ZoneMapSnapshot,
    p_pos: [f32; 3],
) -> bool {
    let plx = ((p_pos[0] - 9.0) / 18.0).round() as i32;
    let ply = ((p_pos[2] - 9.0) / 18.0).round() as i32;
    if m.is_climb_tile(plx, ply) {
        return true;
    }
    if m.is_near_climb_tile(plx, ply) {
        match m.ground_y_at_elevation(plx, ply, p_pos[1]) {
            Some(gy) if (p_pos[1] - gy).abs() > 10.0 => return true,
            None if is_solid_follower_tile(m.tile_at_elevation(plx, ply, p_pos[1]), false) => {
                return true;
            }
            _ => {}
        }
    }
    false
}

fn check_player_climbing(zone: i32, p_pos: [f32; 3]) -> bool {
    crate::pokexy_map::with_live_zone_map(|m| {
        if m.zone_id as i32 != zone {
            return false;
        }
        check_map_player_climbing(m, p_pos)
    })
    .unwrap_or(false)
}

fn is_solid_follower_tile(tid: u8, allow_water: bool) -> bool {
    match tid {
        0 | 2 | 10..=13 | 18 | 19 | 21 | 24 | 25 | 28..=30 | 45 => true,
        8 | 9 => !allow_water,
        _ => false,
    }
}

fn check_map_environment_clipping(
    m: &crate::pokexy_map::ZoneMapSnapshot,
    p_pos: [f32; 3],
    f_pos: [f32; 3],
    is_airborne: bool,
) -> bool {
    let to_tile = |wx: f32, wz: f32| -> (i32, i32) {
        (
            ((wx - 9.0) / 18.0).round() as i32,
            ((wz - 9.0) / 18.0).round() as i32,
        )
    };
    let (ftx, fty) = to_tile(f_pos[0], f_pos[2]);
    if is_solid_follower_tile(m.tile_at_elevation(ftx, fty, f_pos[1]), is_airborne) {
        return true;
    }
    if m.is_indoor {
        for (ox, oz) in [
            (ENV_FOOTPRINT_PROBE, 0.0),
            (-ENV_FOOTPRINT_PROBE, 0.0),
            (0.0, ENV_FOOTPRINT_PROBE),
            (0.0, -ENV_FOOTPRINT_PROBE),
        ] {
            let (ptx, pty) = to_tile(f_pos[0] + ox, f_pos[2] + oz);
            let tid = m.tile_at_elevation(ptx, pty, f_pos[1]);
            if tid != 8 && tid != 9 && is_solid_follower_tile(tid, is_airborne) {
                return true;
            }
        }
    }
    let (plx, ply) = to_tile(p_pos[0], p_pos[2]);
    if let Some(gy) = m.ground_y_at_elevation(ftx, fty, f_pos[1]) {
        if (gy - f_pos[1]).abs() > 14.0 && (f_pos[1] - p_pos[1]).abs() > 20.0 {
            return true;
        }
    }
    if !m.is_indoor {
        return false;
    }
    let blocked_around_player = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .filter(|&(dx, dy)| {
            is_solid_follower_tile(m.tile_at_elevation(plx + dx, ply + dy, p_pos[1]), is_airborne)
        })
        .count();
    blocked_around_player >= 3
}

fn check_environment_clipping(
    zone: i32,
    p_pos: [f32; 3],
    f_pos: [f32; 3],
    is_airborne: bool,
) -> bool {
    crate::pokexy_map::with_live_zone_map(|m| {
        if m.zone_id as i32 != zone {
            return false;
        }
        check_map_environment_clipping(m, p_pos, f_pos, is_airborne)
    })
    .unwrap_or(false)
}

fn pick_warp_spawn_pos(p_pos: [f32; 3], player_yaw: f32, zone: i32) -> [f32; 3] {
    let candidates = [
        (player_yaw + std::f32::consts::PI, FOLLOW_ARC_DIST),
        (player_yaw + 3.0 * std::f32::consts::FRAC_PI_4, MIN_SEPARATION),
        (player_yaw - 3.0 * std::f32::consts::FRAC_PI_4, MIN_SEPARATION),
        (player_yaw + std::f32::consts::FRAC_PI_2, MIN_SEPARATION),
        (player_yaw - std::f32::consts::FRAC_PI_2, MIN_SEPARATION),
    ];
    let pt_at = |ang: f32, dist: f32| -> [f32; 3] {
        [
            p_pos[0] + ang.sin() * dist,
            p_pos[1],
            p_pos[2] + ang.cos() * dist,
        ]
    };
    let mut walkable_flags = [None; 5];
    let has_map = crate::pokexy_map::with_live_zone_map(|m| {
        if m.zone_id as i32 != zone {
            return false;
        }
        for (i, &(ang, dist)) in candidates.iter().enumerate() {
            let c = pt_at(ang, dist);
            let tx = ((c[0] - 9.0) / 18.0).round() as i32;
            let ty = ((c[2] - 9.0) / 18.0).round() as i32;
            let tid = m.tile_at_elevation(tx, ty, p_pos[1]);
            let level_ok = m
                .ground_y_at_elevation(tx, ty, p_pos[1])
                .is_none_or(|gy| (gy - p_pos[1]).abs() <= 12.0);
            walkable_flags[i] =
                Some(!is_solid_follower_tile(tid, false) && !m.is_climb_tile(tx, ty) && level_ok);
        }
        true
    })
    .unwrap_or(false);
    if has_map {
        for (i, &(ang, dist)) in candidates.iter().enumerate() {
            if walkable_flags[i] == Some(true) {
                return pt_at(ang, dist);
            }
        }
        return pt_at(player_yaw + std::f32::consts::PI, MIN_SEPARATION * 0.95);
    }
    pt_at(candidates[0].0, candidates[0].1)
}

#[inline]
fn is_facing_follower(p_pos: [f32; 3], player_yaw: f32, follower_pos: [f32; 3]) -> bool {
    let dx = follower_pos[0] - p_pos[0];
    let dz = follower_pos[2] - p_pos[2];
    let dist = (dx * dx + dz * dz).sqrt();
    if dist > INTERACT_MAX_DIST {
        return false;
    }
    if dist <= 1e-3 {
        return true;
    }
    let dot = (dx * player_yaw.sin() + dz * player_yaw.cos()) / dist;
    dot >= INTERACT_MIN_FACING_DOT
}

#[inline]
fn dist_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dz = a[2] - b[2];
    (dx * dx + dz * dz).sqrt()
}

fn lerp_angle(cur: f32, target: f32, t: f32) -> f32 {
    let mut diff = (target - cur + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    diff *= t;
    cur + diff
}

fn sample_trail_ground_y(trail: &VecDeque<[f32; 3]>, x: f32, z: f32, fallback_y: f32) -> f32 {
    if trail.is_empty() {
        return fallback_y;
    }
    let mut best_d2 = 36.0f32 * 36.0;
    let mut best_y = fallback_y;
    let mut prev: Option<[f32; 3]> = None;
    for &cur in trail {
        let dx = x - cur[0];
        let dz = z - cur[2];
        let d2 = dx * dx + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_y = cur[1];
        }
        if let Some(p) = prev {
            let vx = cur[0] - p[0];
            let vz = cur[2] - p[2];
            let len2 = vx * vx + vz * vz;
            if len2 > 1e-4 {
                let t = (((x - p[0]) * vx + (z - p[2]) * vz) / len2).clamp(0.0, 1.0);
                let px = p[0] + vx * t;
                let pz = p[2] + vz * t;
                let sd2 = (x - px) * (x - px) + (z - pz) * (z - pz);
                if sd2 < best_d2 {
                    best_d2 = sd2;
                    best_y = p[1] + (cur[1] - p[1]) * t;
                }
            }
        }
        prev = Some(cur);
    }
    best_y
}

fn sample_trail_at_distance(trail: &VecDeque<[f32; 3]>, want: f32) -> Option<[f32; 3]> {
    let mut iter = trail.iter();
    let mut prev = *iter.next()?;
    let mut acc = 0.0f32;
    for &cur in iter {
        let seg = ((cur[0] - prev[0]).powi(2) + (cur[2] - prev[2]).powi(2)).sqrt();
        if acc + seg >= want && seg > 1e-4 {
            let f = (want - acc) / seg;
            return Some([
                prev[0] + (cur[0] - prev[0]) * f,
                prev[1] + (cur[1] - prev[1]) * f,
                prev[2] + (cur[2] - prev[2]) * f,
            ]);
        }
        acc += seg;
        prev = cur;
    }
    Some(prev)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follower_tracks_breadcrumb_trail_and_resets_on_zone_warp() {
        let mut fc = FollowerController::new();
        let mut pose = SituationPose {
            zone_id: 1,
            tile_x: 0.0,
            tile_y: 0.0,
            world_x: 100.0,
            world_y: 0.0,
            world_z: 100.0,
            rot: 0,
        };
        fc.step_pose(&pose, false);
        assert_eq!(fc.last_zone_id, 1);

        // Walk forward +X by 40 units in small increments
        for i in 1..=20 {
            pose.world_x = 100.0 + (i as f32) * 2.0;
            fc.step_pose(&pose, false);
        }
        assert!(fc.current_pos[0] > 105.0 && fc.current_pos[0] < 138.0);

        // Keep player ~24 units East (+X) of trailing follower within INTERACT_MAX_DIST (32.0)
        // Facing away (+X = 16384) must NOT trigger follower interact even when close
        pose.rot = 16384;
        assert!(!fc.step_pose(&pose, true));
        assert_eq!(fc.interact_hop, 0.0);

        // Turn to face follower (-X = 49152) -> triggers interact hop + cooldown
        pose.rot = 49152;
        assert!(fc.step_pose(&pose, true));
        assert!(fc.interact_hop > 0.0);
        // Pressing A again mid-hop respects the hop cooldown before re-triggering.
        assert!(!fc.step_pose(&pose, true));
        for _ in 0..25 {
            fc.step_pose(&pose, false);
        }
        assert!(fc.step_pose(&pose, true));

        // Teleport to a different zone -> snaps cleanly behind player
        pose.zone_id = 42;
        pose.rot = 0;
        pose.world_x = 500.0;
        pose.world_z = 500.0;
        fc.step_pose(&pose, false);
        assert_eq!(fc.last_zone_id, 42);
        assert!((fc.current_pos[2] - (500.0 - FOLLOW_ARC_DIST)).abs() < 1.0);
    }

    #[test]
    fn follower_never_overlaps_player_during_uturn_or_circle() {
        let mut fc = FollowerController::new();
        let mut pose = SituationPose {
            zone_id: 259,
            tile_x: 20.0,
            tile_y: 25.0,
            world_x: 200.0,
            world_y: 0.0,
            world_z: 200.0,
            rot: 0,
        };
        fc.step_pose(&pose, false);

        // Walk North (+Z) by 60 units
        for i in 1..=30 {
            pose.world_z = 200.0 + (i as f32) * 2.0;
            fc.step_pose(&pose, false);
        }
        // Sharp 180° U-turn straight back South (-Z) through follower's position!
        pose.rot = 32768;
        for i in 1..=30 {
            pose.world_z = 260.0 - (i as f32) * 2.0;
            fc.step_pose(&pose, false);
            let sep = dist_xz([pose.world_x, pose.world_y, pose.world_z], fc.current_pos);
            assert!(
                sep >= MIN_SEPARATION * 0.91,
                "follower overlapped player at step {i}: sep={sep}"
            );
        }
    }

    #[test]
    fn follower_preserves_own_ground_elevation_when_player_stops_on_bridge() {
        let mut fc = FollowerController::new();
        let mut pose = SituationPose {
            zone_id: 259,
            tile_x: 20.0,
            tile_y: 25.0,
            world_x: 200.0,
            world_y: 0.0,
            world_z: 200.0,
            rot: 0,
        };
        fc.step_pose(&pose, false);
        // Walk flat along y = 0 for 40 units
        for i in 1..=20 {
            pose.world_z = 200.0 + (i as f32) * 2.0;
            fc.step_pose(&pose, false);
        }
        // Climb onto a higher bridge (y rises from 0 to 14 over 20 units) and stop
        for i in 1..=10 {
            pose.world_z = 240.0 + (i as f32) * 2.0;
            pose.world_y = (i as f32) * 1.4;
            fc.step_pose(&pose, false);
        }
        // Settle in idle while player stands on bridge (y=14) and follower rests behind on lower ramp/ground
        for _ in 0..10 {
            fc.step_pose(&pose, false);
        }
        assert!(
            fc.current_pos[1] < 8.0,
            "follower on lower ground should not float up to bridge y=14, got {}",
            fc.current_pos[1]
        );
    }

    #[test]
    fn follower_does_not_jump_in_front_across_seamless_zone_border() {
        let mut fc = FollowerController::new();
        let mut pose = SituationPose {
            zone_id: 259,
            tile_x: 20.0,
            tile_y: 25.0,
            world_x: 200.0,
            world_y: 0.0,
            world_z: 200.0,
            rot: 32768, // Facing North (-Z)
        };
        fc.step_pose(&pose, false);
        // Walk steadily North (-Z) toward seamless Aquacorde -> Route 2 bridge exit
        for i in 1..=25 {
            pose.world_z = 200.0 - (i as f32) * 2.0; // reaches z = 150
            fc.step_pose(&pose, false);
        }
        assert!(
            fc.current_pos[2] > pose.world_z + 10.0,
            "follower should be behind player (+Z), got {}",
            fc.current_pos[2]
        );

        // Seamless zone border transition (zone 259 -> zone 260) with normal 2-unit step and stale rot = 0
        pose.zone_id = 260;
        pose.world_z = 148.0;
        pose.rot = 0;
        fc.step_pose(&pose, false);
        assert_eq!(fc.last_zone_id, 260);
        assert!(
            fc.current_pos[2] > pose.world_z + 10.0,
            "follower must stay behind player across seamless zone border, not jump in front ({})",
            fc.current_pos[2]
        );
    }

    #[test]
    fn follower_interact_requires_facing_within_cone() {
        let mut fc = FollowerController::new();
        let mut pose = SituationPose {
            zone_id: 53,
            tile_x: 10.0,
            tile_y: 10.0,
            world_x: 200.0,
            world_y: 0.0,
            world_z: 200.0,
            rot: 0, // South (+Z)
        };
        fc.step_pose(&pose, false);
        // Walk South (+Z) so follower trails behind at North (-Z)
        for i in 1..=20 {
            pose.world_z = 200.0 + (i as f32) * 2.0;
            fc.step_pose(&pose, false);
        }
        assert!(fc.current_pos[2] < pose.world_z - 15.0);

        // Facing South (+Z, rot=0, away 180°) or East (+X, rot=16384, 90° perpendicular) must not trigger
        for bad_rot in [0u16, 16384, 49152] {
            pose.rot = bad_rot;
            assert!(
                !fc.step_pose(&pose, true),
                "should not interact when rot={bad_rot} away/perpendicular from follower"
            );
            assert_eq!(fc.interact_hop, 0.0);
        }

        // Facing diagonally toward follower (~45° = NE, rot ≈ 24576) -> triggers!
        pose.rot = 24576;
        assert!(fc.step_pose(&pose, true));
        for _ in 0..25 {
            fc.step_pose(&pose, false);
        }

        // Facing directly North (-Z, rot=32768) -> triggers!
        pose.rot = 32768;
        assert!(fc.step_pose(&pose, true));
        for _ in 0..25 {
            fc.step_pose(&pose, false);
        }

        // Facing directly toward follower from > INTERACT_MAX_DIST (32.0 units) must not trigger
        fc.current_pos[2] = pose.world_z - 36.0;
        assert!(!fc.step_pose(&pose, true));
    }

    #[test]
    fn follower_reanchors_on_late_warp_facing_and_escapes_front_snowplow() {
        let mut fc = FollowerController::new();
        // Frame 0 on indoor warp: stale Situation6 rot=0 (South, +Z) spawns follower at -Z
        let mut pose = SituationPose {
            zone_id: 54,
            tile_x: 10.0,
            tile_y: 12.0,
            world_x: 200.0,
            world_y: 0.0,
            world_z: 200.0,
            rot: 0,
        };
        fc.step_pose(&pose, false);
        assert!(fc.current_pos[2] < pose.world_z);

        // Frame 1 (stationary): true FieldMoveModel facing North (-Z, rot=32768) arrives -> re-anchors behind player at +Z!
        pose.rot = 32768;
        fc.step_pose(&pose, false);
        assert!(
            fc.current_pos[2] > pose.world_z + 15.0,
            "expected re-anchored follower behind player (+Z), got {}",
            fc.current_pos[2]
        );

        // Even if follower starts directly in front (-Z) of a player walking straight North (-Z),
        // it must sidestep out of the path and settle behind (+Z) without zero lateral player input.
        fc.current_pos = [pose.world_x, 0.0, pose.world_z - 20.0];
        fc.trail.clear();
        fc.trail.push_front([pose.world_x, 0.0, pose.world_z - 20.0]);
        fc.trail.push_front([pose.world_x, 0.0, pose.world_z]);
        fc.warp_awaiting_facing = false;
        for i in 1..=25 {
            pose.world_z = 200.0 - (i as f32) * 2.0;
            fc.step_pose(&pose, false);
            let sep = dist_xz([pose.world_x, pose.world_y, pose.world_z], fc.current_pos);
            assert!(
                sep >= MIN_SEPARATION * 0.90,
                "snowplow step {i} violated min separation: {sep}"
            );
        }
        assert!(
            fc.current_pos[2] > pose.world_z,
            "expected follower to escape in front and move behind player (+Z), got fz={} pz={}",
            fc.current_pos[2],
            pose.world_z
        );
    }

    #[test]
    fn follower_recalls_on_solid_wall_elevator_alcove_and_pops_back_out_when_clear() {
        // 5x5 map: open room except top-center 1-tile elevator alcove at (2, 1) surrounded on W/N/E by walls (02)
        let mut tiles = [1u8; 25];
        for x in 0..5 {
            tiles[x] = 2; // row 0 wall
        }
        tiles[1 * 5 + 1] = 2; // (1,1) wall
        tiles[1 * 5 + 3] = 2; // (3,1) wall
        let tiles_hex: String = tiles.iter().map(|b| format!("{b:02X}")).collect();
        let map = crate::pokexy_map::ZoneMapSnapshot {
            zone_id: 77,
            name: "Sycamore Lab".to_owned(),
            is_indoor: true,
            map_matrix: 1,
            origin_x: 0,
            origin_y: 0,
            width: 5,
            height: 5,
            tiles_hex,
            render_seq: 1,
            warps: Vec::new(),
            trainers: Vec::new(),
            items: Vec::new(),
            npcs: Vec::new(),
            tile_y: Vec::new(),
            upper_layers: std::collections::HashMap::new(),
            climb_tiles: std::collections::HashSet::new(),
        };

        let tw = |tx: f32| tx * 18.0 + 9.0;
        let p_open = [tw(2.0), 0.0, tw(3.0)];
        // Open floor -> no clipping
        assert!(!check_map_environment_clipping(
            &map,
            p_open,
            [tw(2.0), 0.0, tw(4.0)],
            false
        ));
        // Follower on solid wall -> clipped
        assert!(check_map_environment_clipping(
            &map,
            p_open,
            [tw(1.0), 0.0, tw(1.0)],
            false
        ));
        // Footprint probe within 4.5 units of wall tile (1, 1) -> clipped
        assert!(check_map_environment_clipping(
            &map,
            p_open,
            [tw(2.0) - 5.0, 0.0, tw(1.0)],
            false
        ));
        // Player stepped inside 1-tile elevator alcove (2, 1) -> 3 blocked neighbors -> clipped!
        assert!(check_map_environment_clipping(
            &map,
            [tw(2.0), 0.0, tw(1.0)],
            [tw(2.0), 0.0, tw(2.0)],
            false
        ));

        // Elevated bridge deck flanked by water (e.g. Parfum Palace garden bridge):
        // tiles along the 2-tile walkway can probe adjacent water edges and have tile_y at water level (0.0)
        // while player & follower both cross at elevated bridge height (y = 24.0) -> must NOT recall!
        let mut bridge_grid = [8u8; 25];
        for y in 0..5 {
            bridge_grid[y * 5 + 2] = 32; // bridge stone column
        }
        let bridge_map = crate::pokexy_map::ZoneMapSnapshot {
            zone_id: 210,
            name: "Parfum Palace".to_owned(),
            is_indoor: false,
            map_matrix: 0,
            origin_x: 0,
            origin_y: 0,
            width: 5,
            height: 5,
            tiles_hex: bridge_grid.iter().map(|t| format!("{t:02x}")).collect(),
            render_seq: 1,
            warps: Vec::new(),
            trainers: Vec::new(),
            items: Vec::new(),
            npcs: Vec::new(),
            tile_y: vec![0.0; 25],
            upper_layers: std::collections::HashMap::new(),
            climb_tiles: std::collections::HashSet::new(),
        };
        assert!(!check_map_environment_clipping(
            &bridge_map,
            [tw(2.0) + 5.0, 24.0, tw(3.0)],
            [tw(2.0) + 5.5, 24.0, tw(2.0)],
            false
        ));
        // Stepping directly into water tile itself still triggers recall for non-airborne followers
        assert!(check_map_environment_clipping(
            &bridge_map,
            [tw(2.0), 0.0, tw(3.0)],
            [tw(1.0), 0.0, tw(2.0)],
            false
        ));

        // Outdoor 2-tile garden path flanked by hedges (29), Poké Ball statue walls (2), and stone bridge parapets (28):
        // walking close to the edge must NOT recall when follower's center tile (2, y) is walkable.
        let mut garden_grid = [29u8; 25];
        for y in 0..5 {
            garden_grid[y * 5 + 1] = if y < 2 { 2 } else { 28 };
            garden_grid[y * 5 + 2] = 32;
            garden_grid[y * 5 + 3] = 32;
            garden_grid[y * 5 + 4] = 29;
        }
        let garden_map = crate::pokexy_map::ZoneMapSnapshot {
            zone_id: 302,
            name: "Parfum Palace".to_owned(),
            is_indoor: false,
            map_matrix: 48,
            origin_x: 0,
            origin_y: 0,
            width: 5,
            height: 5,
            tiles_hex: garden_grid.iter().map(|t| format!("{t:02x}")).collect(),
            render_seq: 1,
            warps: Vec::new(),
            trainers: Vec::new(),
            items: Vec::new(),
            npcs: Vec::new(),
            tile_y: vec![0.0; 25],
            upper_layers: std::collections::HashMap::new(),
            climb_tiles: std::collections::HashSet::new(),
        };
        assert!(!check_map_environment_clipping(
            &garden_map,
            [tw(2.0) - 4.0, 0.0, tw(3.0)],
            [tw(2.0) - 5.0, 0.0, tw(2.0)],
            false
        ));
        assert!(!check_map_environment_clipping(
            &garden_map,
            [tw(3.0) + 4.5, 0.0, tw(3.0)],
            [tw(3.0) + 5.5, 0.0, tw(2.0)],
            false
        ));
        // Stepping directly into the solid hedge/parapet tile itself still recalls
        assert!(check_map_environment_clipping(
            &garden_map,
            [tw(2.0), 0.0, tw(3.0)],
            [tw(1.0), 0.0, tw(2.0)],
            false
        ));

        // Palace-side bridge ramp descent: player stepped down to tile_y = 6.0 (so |pgy - p_pos[1]| == 0)
        // while follower is still trailing 1-2 tiles up the arch at y = 22.0 over a tile whose coll
        // sampled lower ground (y = 0.0 or -27.0) -> |f_y - p_y| = 16.0 <= 20.0, must NOT recall!
        let mut ramp_tile_y = vec![0.0f32; 25];
        ramp_tile_y[3 * 5 + 2] = 6.0;
        let ramp_map = crate::pokexy_map::ZoneMapSnapshot {
            tile_y: ramp_tile_y,
            ..garden_map
        };
        assert!(!check_map_environment_clipping(
            &ramp_map,
            [tw(2.0), 6.0, tw(3.0)],
            [tw(2.0), 22.0, tw(2.0)],
            false
        ));
        // Genuine vertical cliff/floor desync (player at y = 0.0, follower stranded at y = 28.0) still recalls
        assert!(check_map_environment_clipping(
            &ramp_map,
            [tw(2.0), 0.0, tw(3.0)],
            [tw(2.0), 28.0, tw(2.0)],
            false
        ));

        // Route 8 high-cliff overhang above ocean water (`base_tile = 8`, `base_y = -237.5`,
        // `upper_layers` walkable `1` at `y = +15.0`) + outdoor cliff tip with 3 blocked sides
        // must NOT recall the follower!
        let mut cliff_upper = std::collections::HashMap::new();
        for y in 2..=4 {
            cliff_upper.insert(y * 5 + 2, vec![(1u8, 15.0f32)]);
        }
        let cliff_overhang_map = crate::pokexy_map::ZoneMapSnapshot {
            zone_id: 266,
            name: "Route 8".to_owned(),
            is_indoor: false,
            map_matrix: 3,
            origin_x: 0,
            origin_y: 0,
            width: 5,
            height: 5,
            tiles_hex: vec![8u8; 25].iter().map(|t| format!("{t:02x}")).collect(),
            render_seq: 1,
            warps: Vec::new(),
            trainers: Vec::new(),
            items: Vec::new(),
            npcs: Vec::new(),
            tile_y: vec![-237.5; 25],
            upper_layers: cliff_upper,
            climb_tiles: std::collections::HashSet::new(),
        };
        assert!(!check_map_environment_clipping(
            &cliff_overhang_map,
            [tw(2.0), 15.0, tw(4.0)],
            [tw(2.0), 15.0, tw(3.0)],
            false
        ));

        // Now verify smooth Poké Ball recall -> hysteresis -> pop-out state machine
        let mut fc = FollowerController::new();
        let pose = SituationPose {
            zone_id: 77,
            tile_x: 2.0,
            tile_y: 3.0,
            world_x: tw(2.0),
            world_y: 0.0,
            world_z: tw(3.0),
            rot: 0,
        };
        fc.step_pose(&pose, false);
        for _ in 0..8 {
            fc.step_recall_state(
                RecallEvalContext {
                    env_clipped: true,
                    ..RecallEvalContext::default()
                },
                &pose,
                false,
            );
        }
        assert!(fc.recalled);
        assert_eq!(fc.recall_blend, 0.0);
        assert_eq!(fc.recall_reason, "env-clip");

        // Single clear frame stays recalled due to 12-frame hysteresis
        fc.step_recall_state(RecallEvalContext::default(), &pose, false);
        assert!(fc.recalled);
        // After 12 clear frames, pops back out smoothly
        for _ in 0..20 {
            fc.step_recall_state(RecallEvalContext::default(), &pose, false);
        }
        assert!(!fc.recalled);
        assert!((fc.recall_blend - 1.0).abs() < 1e-4);
    }

    #[test]
    fn follower_recalls_on_npc_overlap_and_cutscene_camera_pan_and_blocks_interact() {
        let mut fc = FollowerController::new();
        let mut pose = SituationPose {
            zone_id: 88,
            tile_x: 10.0,
            tile_y: 12.0,
            world_x: 189.0,
            world_y: 0.0,
            world_z: 225.0,
            rot: 0,
        };
        fc.step_pose(&pose, false);
        assert!(!fc.recalled);

        // NPC walking into follower space recalls it cleanly
        for _ in 0..8 {
            fc.step_recall_state(
                RecallEvalContext {
                    npc_clipped: true,
                    ..RecallEvalContext::default()
                },
                &pose,
                false,
            );
        }
        assert!(fc.recalled);
        assert_eq!(fc.recall_reason, "npc-clip");
        assert_eq!(fc.recall_blend, 0.0);

        // Clear NPC -> pops back out
        for _ in 0..20 {
            fc.step_recall_state(RecallEvalContext::default(), &pose, false);
        }
        assert!(!fc.recalled);
        assert!((fc.recall_blend - 1.0).abs() < 1e-4);

        // Cutscene panning camera away recalls follower and A interact is gated off while recalled
        for _ in 0..8 {
            fc.step_recall_state(
                RecallEvalContext {
                    cutscene_cam_away: true,
                    ..RecallEvalContext::default()
                },
                &pose,
                false,
            );
        }
        assert!(fc.recalled);
        assert_eq!(fc.recall_reason, "cutscene");
        pose.rot = 32768; // facing follower
        let interact_allowed = false;
        assert!(!fc.step_pose(&pose, interact_allowed));
    }

    #[test]
    fn follower_immediately_recalls_on_cutscene_camera_pan_even_when_player_in_view() {
        let mut fc = FollowerController::new();
        let pose = SituationPose {
            zone_id: 160,
            tile_x: 30.0,
            tile_y: 35.0,
            world_x: 540.0,
            world_y: 0.0,
            world_z: 630.0,
            rot: 0,
        };
        let p_pos = [pose.world_x, pose.world_y, pose.world_z];
        fc.step_pose(&pose, false);

        // Initial frame of event (Gym intro): camera still near player (`player_in_view = true`)
        let stats_start = Scene3DCameraStats {
            locked: true,
            player_in_view: true,
            cam_world_pos: [540.0, 120.0, 760.0],
            mode: 1,
            ..Scene3DCameraStats::default()
        };
        let away_0 = fc.eval_cutscene_cam_away(true, stats_start, p_pos);
        assert!(!away_0);
        fc.step_recall_state(
            RecallEvalContext {
                cutscene_cam_away: away_0,
                ..RecallEvalContext::default()
            },
            &pose,
            false,
        );
        assert!(!fc.recalled);

        // Camera pans +60 units during Gym intro while player stands still & remains in view
        let stats_panned = Scene3DCameraStats {
            locked: true,
            player_in_view: true,
            cam_world_pos: [540.0, 180.0, 700.0],
            mode: 1,
            ..Scene3DCameraStats::default()
        };
        let away_1 = fc.eval_cutscene_cam_away(true, stats_panned, p_pos);
        assert!(away_1, "camera pan > 28u during event must recall follower");
        fc.step_recall_state(
            RecallEvalContext {
                cutscene_cam_away: away_1,
                ..RecallEvalContext::default()
            },
            &pose,
            false,
        );
        assert!(fc.recalled);
        assert_eq!(fc.recall_reason, "cutscene");
        assert_eq!(
            fc.recall_blend, 0.0,
            "cutscene recall must snap blend to 0.0 immediately"
        );
    }

    #[test]
    fn follower_recalls_on_climbing_wall_and_reanchors_at_top_without_stair_false_positives() {
        // 5x5 synthetic Cyllage-style climb wall:
        // y=0..=1 upper ledge (y = 54.0, walkable except wall at (2, 1))
        // y=1 x=2 climb wall face (tile 2 + climb_tiles), y=2 x=2 climb pad at bottom (y = 0.0)
        let mut tiles = [48u8; 25];
        tiles[1 * 5 + 2] = 2; // climbing wall face at (2, 1)
        let mut tile_y = vec![0.0f32; 25];
        for y in 0..=1 {
            for x in 0..5 {
                tile_y[y * 5 + x] = 54.0;
            }
        }
        let mut climb_tiles = std::collections::HashSet::new();
        climb_tiles.insert(2 * 5 + 2); // (2, 2) climb pad
        climb_tiles.insert(1 * 5 + 2); // (2, 1) climb wall
        let gym_map = crate::pokexy_map::ZoneMapSnapshot {
            zone_id: 160,
            name: "Cyllage City · Gym".to_owned(),
            is_indoor: true,
            map_matrix: 58,
            origin_x: 0,
            origin_y: 0,
            width: 5,
            height: 5,
            tiles_hex: tiles.iter().map(|t| format!("{t:02X}")).collect(),
            render_seq: 1,
            warps: Vec::new(),
            trainers: Vec::new(),
            items: Vec::new(),
            npcs: Vec::new(),
            tile_y,
            upper_layers: std::collections::HashMap::new(),
            climb_tiles,
        };
        let tw = |tx: f32| tx * 18.0 + 9.0;

        // 1. Flat walkable floor beside the wall -> NOT climbing
        assert!(!check_map_player_climbing(&gym_map, [tw(1.0), 0.0, tw(2.0)]));
        // 2. Standing/stepping onto climb pad (2, 2) -> climbing
        assert!(check_map_player_climbing(&gym_map, [tw(2.0), 0.0, tw(2.0)]));
        // 3. Paused stationary or moving sideways on climb wall (2, 1) -> climbing
        assert!(check_map_player_climbing(&gym_map, [tw(2.0), 27.0, tw(1.0)]));
        // 4. Seam tile adjacent to wall while elevated mid-wall -> climbing
        assert!(check_map_player_climbing(&gym_map, [tw(1.0), 27.0, tw(1.0)]));

        // 5. Kinematics: ordinary 45° stairs (dy=0.7, d_xz=1.0) must NOT trigger climb recall
        let mut fc = FollowerController::new();
        let mut stair_pose = SituationPose {
            zone_id: 160,
            tile_x: 1.0,
            tile_y: 2.0,
            world_x: tw(1.0),
            world_y: 0.0,
            world_z: tw(3.0),
            rot: 0,
        };
        fc.step_pose(&stair_pose, false);
        for _ in 0..8 {
            let prev_p = fc.last_player_pos;
            let prev_z = fc.last_zone_id;
            stair_pose.world_z -= 1.0;
            stair_pose.world_y += 0.7;
            fc.step_pose(&stair_pose, false);
            let climbing = fc.update_climb_state(prev_p, prev_z, &stair_pose, false);
            assert!(!climbing, "ordinary stairs must not trigger climb recall");
        }

        // 6. Vertical climb ascending steeply -> recalls, stays recalled while stationary mid-wall,
        //    and re-anchors cleanly at top floor (y = 54.0) once back on walkable flat ground!
        let mut climb_pose = SituationPose {
            zone_id: 160,
            tile_x: 2.0,
            tile_y: 2.0,
            world_x: tw(2.0),
            world_y: 0.0,
            world_z: tw(2.0),
            rot: 32768,
        };
        fc.step_pose(&climb_pose, false);
        for step in 0..30 {
            let prev_p = fc.last_player_pos;
            let prev_z = fc.last_zone_id;
            if step < 10 {
                climb_pose.world_y += 1.8;
            } else if step < 20 {
                // Mid-wall near (2, 1)
                climb_pose.world_z = tw(1.0);
                climb_pose.world_y += 3.6;
            }
            let map_c = check_map_player_climbing(&gym_map, [climb_pose.world_x, climb_pose.world_y, climb_pose.world_z]);
            fc.step_pose(&climb_pose, false);
            let player_climbing = fc.update_climb_state(prev_p, prev_z, &climb_pose, map_c);
            fc.step_recall_state(
                RecallEvalContext {
                    player_climbing,
                    ..RecallEvalContext::default()
                },
                &climb_pose,
                false,
            );
            assert!(fc.recalled, "follower should stay recalled throughout climb step {step}");
        }
        assert_eq!(fc.recall_reason, "climbing");

        // Land at top walkable ledge (1, 0) at y = 54.0 and walk horizontally clear of climb wall
        climb_pose.world_x = tw(1.0);
        climb_pose.world_z = tw(0.0);
        climb_pose.world_y = 54.0;
        let mut saw_reanchor = false;
        for _ in 0..25 {
            let prev_p = fc.last_player_pos;
            let prev_z = fc.last_zone_id;
            climb_pose.world_x -= 0.6;
            let map_c = check_map_player_climbing(&gym_map, [climb_pose.world_x, climb_pose.world_y, climb_pose.world_z]);
            fc.step_pose(&climb_pose, false);
            let player_climbing = fc.update_climb_state(prev_p, prev_z, &climb_pose, map_c);
            if fc.step_recall_state(
                RecallEvalContext {
                    player_climbing,
                    ..RecallEvalContext::default()
                },
                &climb_pose,
                false,
            ) {
                saw_reanchor = true;
            }
        }
        assert!(saw_reanchor, "follower should re-anchor behind player on upper ledge");
        assert!(!fc.recalled, "follower should pop back out once clear of climb");
        assert!((fc.current_pos[1] - 54.0).abs() < 1e-3);
    }
}
