//! Generic Vulkan 3D scene-injection engine (`Phase 4B` / `4C`).
//!
//! Observes 3DS top-screen 3D draw calls inside a command list to lock onto the active overworld
//! `Projection` + `View` matrices and native color/depth render targets, then injects additional
//! textured 3D `BCH\0` actors (e.g., 3D Following Pokémon and roaming 3D Wild Pokémon) into that
//! same hardware-depth-tested Vulkan pass with zero modifications to game code.

use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Scene3DTexture {
    pub width: u32,
    pub height: u32,
    pub texels: Arc<[[u8; 4]]>,
}

#[derive(Debug, Clone)]
pub struct Scene3DSubMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub texture: Option<Scene3DTexture>,
    pub alpha_blend: bool,
    pub wrap_s: u8,
    pub wrap_t: u8,
    pub alpha_mask_texture: Option<Scene3DTexture>,
    pub alpha_mask_uvs: Vec<[f32; 2]>,
    pub alpha_mask_wrap_s: u8,
    pub alpha_mask_wrap_t: u8,
}

#[derive(Debug, Clone)]
pub struct Scene3DModel {
    pub submeshes: Vec<Scene3DSubMesh>,
    pub min_y: f32,
    pub height: f32,
    pub max_radius: f32,
}

#[derive(Debug, Clone)]
pub struct Scene3DInstance {
    pub model: Arc<Scene3DModel>,
    pub world_pos: [f32; 3],
    pub yaw_rad: f32,
    pub scale: f32,
    pub bob_y: f32,
    pub tilt_rad: f32,
    pub shadow_radius: f32,
    pub tint: [f32; 3],
    pub depth_bias: f32,
    pub water_clip_y: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Scene3DCameraHint {
    pub player_world_pos: [f32; 3],
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Scene3DCameraStats {
    pub locked: bool,
    pub player_in_view: bool,
    pub cam_world_pos: [f32; 3],
    pub draws_scanned: u32,
    pub proj_seen: u32,
    pub view_seen: u32,
    pub mode: u8,
    pub last_proj_slot: u8,
    pub last_view_slot: u8,
    pub instances_drawn: u32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CapturedTarget {
    pub(crate) registers_target_addr: u32,
    pub(crate) registers_depth_addr: u32,
    pub(crate) color_format_reg: u32,
    pub(crate) depth_format_reg: u32,
    pub(crate) depth_color_mask_reg: u32,
    pub(crate) depthmap_enable_reg: u32,
    pub(crate) depth_range_reg: u32,
    pub(crate) depth_near_reg: u32,
    pub(crate) viewport_xy_reg: u32,
    pub(crate) viewport_w_reg: u32,
    pub(crate) viewport_h_reg: u32,
    pub(crate) fb_dims_reg: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) viewport: (f32, f32, f32, f32),
    pub(crate) upside_down: bool,
    pub(crate) rotated_90: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CapturedCamera {
    pub(crate) proj: [[f32; 4]; 4],
    pub(crate) view: [[f32; 4]; 4],
    pub(crate) world_offset: [f32; 3],
    pub(crate) target: CapturedTarget,
    pub(crate) score: f32,
    pub(crate) hits: u32,
    pub(crate) mode: u8,
    pub(crate) fresh: bool,
    pub(crate) proj_slot: usize,
    pub(crate) view_slot: usize,
}

const IN_FRAME_SCORE_MAX: f32 = 1.45;

pub(crate) struct Scene3DState {
    pub(crate) hint: Scene3DCameraHint,
    pub(crate) prev_player_world_pos: Option<[f32; 3]>,
    pub(crate) lock_anchor: Option<(usize, usize, [f32; 3], [f32; 3])>,
    pub(crate) frozen_slots: Vec<((usize, usize), [f32; 3])>,
    pub(crate) instances: Vec<Scene3DInstance>,
    pub(crate) last_slots: Option<(usize, usize, u8)>,
    pub(crate) clusters: Vec<CapturedCamera>,
    pub(crate) captured: Option<CapturedCamera>,
    pub(crate) pending_camera: Option<CapturedCamera>,
    pub(crate) pending_age: u8,
    pub(crate) injected_targets: Vec<(u32, u8)>,
    pub(crate) draws_scanned: u32,
    pub(crate) proj_seen: u32,
    pub(crate) view_seen: u32,
    pub(crate) stats: Scene3DCameraStats,
    pub(crate) white_tex: Scene3DTexture,
    pub(crate) shadow_tex: Scene3DTexture,
    pub(crate) water_ring_tex: Scene3DTexture,
}

fn build_water_ripple_texture() -> Scene3DTexture {
    const SIZE: usize = 64;
    let half = (SIZE as f32) * 0.5;
    let mut texels = Vec::with_capacity(SIZE * SIZE);
    for y in 0..SIZE {
        let dy = ((y as f32) + 0.5) / half - 1.0;
        for x in 0..SIZE {
            let dx = ((x as f32) + 0.5) / half - 1.0;
            let r = (dx * dx + dy * dy).sqrt();
            let outer = if (0.70..=0.98).contains(&r) {
                let d = (r - 0.84) / 0.14;
                ((1.0 - d * d).max(0.0)).powf(1.4) * 155.0
            } else {
                0.0
            };
            let inner = if (0.42..=0.60).contains(&r) {
                let d = (r - 0.51) / 0.09;
                ((1.0 - d * d).max(0.0)).powf(1.5) * 95.0
            } else {
                0.0
            };
            let alpha = outer.max(inner).round().clamp(0.0, 160.0) as u8;
            texels.push([225u8, 246, 255, alpha]);
        }
    }
    Scene3DTexture {
        width: SIZE as u32,
        height: SIZE as u32,
        texels: Arc::from(texels),
    }
}

fn build_contact_shadow_texture() -> Scene3DTexture {
    const SIZE: usize = 64;
    let half = (SIZE as f32) * 0.5;
    let mut texels = Vec::with_capacity(SIZE * SIZE);
    for y in 0..SIZE {
        let dy = ((y as f32) + 0.5) / half - 1.0;
        for x in 0..SIZE {
            let dx = ((x as f32) + 0.5) / half - 1.0;
            let r = (dx * dx + dy * dy).sqrt();
            let alpha = if r <= 0.65 {
                152u8
            } else if r < 1.0 {
                let t = (r - 0.65) / 0.35;
                (152.0 * (1.0 - t) * (1.0 - t)).round().clamp(0.0, 152.0) as u8
            } else {
                0u8
            };
            texels.push([10u8, 14, 22, alpha]);
        }
    }
    Scene3DTexture {
        width: SIZE as u32,
        height: SIZE as u32,
        texels: Arc::from(texels),
    }
}

impl Default for Scene3DState {
    fn default() -> Self {
        let white: Arc<[[u8; 4]]> = Arc::from(vec![[0xFF, 0xFF, 0xFF, 0xFF]; 64]);
        Self {
            hint: Scene3DCameraHint::default(),
            prev_player_world_pos: None,
            lock_anchor: None,
            frozen_slots: Vec::with_capacity(8),
            instances: Vec::new(),
            last_slots: None,
            clusters: Vec::with_capacity(24),
            captured: None,
            pending_camera: None,
            pending_age: 0,
            injected_targets: Vec::with_capacity(4),
            draws_scanned: 0,
            proj_seen: 0,
            view_seen: 0,
            stats: Scene3DCameraStats::default(),
            white_tex: Scene3DTexture {
                width: 8,
                height: 8,
                texels: white,
            },
            shadow_tex: build_contact_shadow_texture(),
            water_ring_tex: build_water_ripple_texture(),
        }
    }
}

impl Scene3DState {
    pub(crate) fn on_frame_begin(
        &mut self,
        hint: Scene3DCameraHint,
        instances: Vec<Scene3DInstance>,
    ) {
        let teleported = hint.enabled
            && self
                .prev_player_world_pos
                .is_some_and(|prev| dist_xz_3(hint.player_world_pos, prev) > 120.0);
        self.prev_player_world_pos = if hint.enabled {
            Some(hint.player_world_pos)
        } else {
            None
        };
        self.hint = hint;
        self.instances = instances;
        if !self.hint.enabled || self.instances.is_empty() || teleported {
            self.pending_camera = None;
            self.pending_age = 0;
            self.injected_targets.clear();
            self.last_slots = None;
            self.captured = None;
            self.clusters.clear();
            self.lock_anchor = None;
            self.frozen_slots.clear();
        } else {
            for (_, age) in &mut self.injected_targets {
                *age = age.saturating_add(1);
            }
            self.injected_targets.retain(|(_, age)| *age < 3);
            if self.pending_camera.is_some() {
                self.pending_age = self.pending_age.saturating_add(1);
                if self.pending_age >= 3 {
                    self.pending_camera = None;
                    self.pending_age = 0;
                }
            }
        }
    }

    pub(crate) fn on_target_switched(&mut self) {
        self.draws_scanned = 0;
    }

    pub(crate) fn was_target_injected(&self, target_addr: u32) -> bool {
        self.injected_targets.iter().any(|&(t, _)| t == target_addr)
    }

    pub(crate) fn mark_target_injected(&mut self, target_addr: u32) {
        if let Some((_, age)) = self
            .injected_targets
            .iter_mut()
            .find(|(t, _)| *t == target_addr)
        {
            *age = 0;
        } else {
            if self.injected_targets.len() >= 8 {
                self.injected_targets.remove(0);
            }
            self.injected_targets.push((target_addr, 0));
        }
        if self
            .pending_camera
            .as_ref()
            .is_some_and(|p| p.target.registers_target_addr.abs_diff(target_addr) <= 0x1000)
        {
            self.pending_camera = None;
            self.pending_age = 0;
        }
    }

    pub(crate) fn pending_matches_target(&self, addr: u32) -> bool {
        if self.instances.is_empty() {
            return false;
        }
        let Some(p) = self.pending_camera.as_ref() else {
            return false;
        };
        let ((c_start, c_len), _) = target_color_and_depth_ranges(&p.target);
        addr_in_buffer_range(addr, c_start, c_len)
    }

    pub(crate) fn pending_matches_texture_addr(&self, addr: u32) -> bool {
        if self.instances.is_empty() {
            return false;
        }
        let Some(p) = self.pending_camera.as_ref() else {
            return false;
        };
        let ((c_start, c_len), depth_range) = target_color_and_depth_ranges(&p.target);
        addr_in_buffer_range(addr, c_start, c_len)
            || depth_range.is_some_and(|(d_start, d_len)| addr_in_buffer_range(addr, d_start, d_len))
    }

    pub(crate) fn record_injected(&mut self, drawn: u32) {
        self.pending_camera = None;
        self.pending_age = 0;
        if drawn > 0 {
            self.stats.instances_drawn = drawn;
        }
    }

    pub(crate) fn on_buffer_cleared(&mut self, addr: u32, len: u32) {
        let end = addr.saturating_add(len);
        self.injected_targets.retain(|&(t, _)| t < addr || t >= end);
        if self
            .pending_camera
            .as_ref()
            .is_some_and(|p| p.target.registers_target_addr >= addr && p.target.registers_target_addr < end)
        {
            self.pending_camera = None;
            self.pending_age = 0;
        }
    }

    pub(crate) fn on_buffer_presented(&mut self, input_addr: u32, is_top_screen_present: bool) {
        if is_top_screen_present {
            self.injected_targets.clear();
            self.pending_camera = None;
            self.pending_age = 0;
            return;
        }
        self.injected_targets
            .retain(|&(t, _)| t.abs_diff(input_addr) > 0x1000);
        if self
            .pending_camera
            .as_ref()
            .is_some_and(|p| p.target.registers_target_addr.abs_diff(input_addr) <= 0x1000)
        {
            self.pending_camera = None;
            self.pending_age = 0;
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn instances_drawn_for_test(&self) -> u32 {
        self.stats.instances_drawn
    }

    pub(crate) fn begin_list(&mut self) {
        self.clusters.clear();
        self.captured = None;
        self.draws_scanned = 0;
        self.proj_seen = 0;
        self.view_seen = 0;
    }

    fn is_slot_frozen(&self, ps: usize, vs: usize, view: &[[f32; 4]; 4]) -> bool {
        slot_is_frozen(&self.frozen_slots, ps, vs, view)
    }

    fn mark_slot_frozen(&mut self, ps: usize, vs: usize, cam_pos: [f32; 3]) {
        if let Some((_, existing_cam)) = self
            .frozen_slots
            .iter_mut()
            .find(|(slots, _)| *slots == (ps, vs))
        {
            *existing_cam = cam_pos;
        } else {
            if self.frozen_slots.len() >= 8 {
                self.frozen_slots.remove(0);
            }
            self.frozen_slots.push(((ps, vs), cam_pos));
        }
    }

    fn clear_if_slot_moved(&mut self, ps: usize, vs: usize, view: &[[f32; 4]; 4]) {
        let cam_pos = view_camera_world_pos(view);
        self.frozen_slots
            .retain(|&(slots, fcam)| slots != (ps, vs) || dist_3(cam_pos, fcam) <= 0.5);
    }

    fn clear_moved_frozen_slots(
        &mut self,
        uniforms: &[[f32; 4]],
        player_pos: [f32; 3],
        target: CapturedTarget,
    ) {
        if self.frozen_slots.is_empty() {
            return;
        }
        self.frozen_slots.retain(|&((fps, fvs), fcam)| {
            if let Some(cap) = eval_slot_pair(uniforms, fps, fvs, player_pos, target, false) {
                dist_3(view_camera_world_pos(&cap.view), fcam) <= 0.5
            } else {
                true
            }
        });
    }

    fn record_capture(&mut self, cap: CapturedCamera) {
        let same_view = |a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]| -> bool {
            (0..3).all(|r| (0..4).all(|c| (a[r][c] - b[r][c]).abs() <= 1e-2))
        };
        let frozen_slots = &self.frozen_slots;
        let rank_key = |c: &CapturedCamera| {
            let not_frozen = !slot_is_frozen(frozen_slots, c.proj_slot, c.view_slot, &c.view);
            let shared_or_adj =
                c.mode == 1 && (is_adjacent_proj_view(c.proj_slot, c.view_slot) || c.hits >= 2);
            let adjacent_block = c.mode == 1 && is_adjacent_proj_view(c.proj_slot, c.view_slot);
            let in_frame = c.mode == 1 && c.score <= IN_FRAME_SCORE_MAX;
            (
                std::cmp::Reverse(c.mode),
                not_frozen,
                c.fresh,
                shared_or_adj,
                adjacent_block,
                in_frame,
            )
        };
        let cmp_cluster = |a: &CapturedCamera, b: &CapturedCamera| {
            rank_key(a)
                .cmp(&rank_key(b))
                .then_with(|| a.hits.cmp(&b.hits))
                .then_with(|| b.score.total_cmp(&a.score))
        };
        if let Some(existing) = self.clusters.iter_mut().find(|c| {
            c.proj_slot == cap.proj_slot
                && c.view_slot == cap.view_slot
                && c.mode == cap.mode
                && c.target
                    .registers_target_addr
                    .abs_diff(cap.target.registers_target_addr)
                    <= 0x1000
                && (c.world_offset[0] - cap.world_offset[0]).abs() <= 1e-2
                && (c.world_offset[2] - cap.world_offset[2]).abs() <= 1e-2
                && same_view(&c.view, &cap.view)
        }) {
            existing.hits = existing.hits.saturating_add(1);
            let fresh = existing.fresh || cap.fresh;
            if cap.score < existing.score {
                let hits = existing.hits;
                *existing = CapturedCamera { hits, fresh, ..cap };
            } else {
                existing.fresh = fresh;
            }
        } else if self.clusters.len() < 24 {
            self.clusters.push(CapturedCamera { hits: 1, ..cap });
        } else if let Some((idx, worst)) = self
            .clusters
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| cmp_cluster(a, b))
        {
            if cmp_cluster(&cap, worst).is_gt()
                && (cap.mode < worst.mode || (cap.fresh && !worst.fresh) || worst.hits <= 1)
            {
                self.clusters[idx] = CapturedCamera { hits: 1, ..cap };
            }
        }
        // Pick the shared uninjected live world-space ViewMtx cluster
        let injected_targets = &self.injected_targets;
        let was_injected = |addr: u32| injected_targets.iter().any(|&(t, _)| t == addr);
        self.captured = self
            .clusters
            .iter()
            .filter(|c| !was_injected(c.target.registers_target_addr))
            .max_by(|a, b| cmp_cluster(a, b))
            .or_else(|| self.clusters.iter().max_by(|a, b| cmp_cluster(a, b)))
            .copied();
        if let Some(c) = self.captured {
            if !was_injected(c.target.registers_target_addr) {
                let keep_better_pending = self.pending_camera.as_ref().is_some_and(|p| {
                    if p.target
                        .registers_target_addr
                        .abs_diff(c.target.registers_target_addr)
                        > 0x1000
                    {
                        return false;
                    }
                    if p.mode < c.mode {
                        return true;
                    }
                    if p.mode == c.mode {
                        let p_frozen =
                            slot_is_frozen(frozen_slots, p.proj_slot, p.view_slot, &p.view);
                        let c_frozen =
                            slot_is_frozen(frozen_slots, c.proj_slot, c.view_slot, &c.view);
                        if !p_frozen && c_frozen {
                            return true;
                        }
                        if p_frozen == c_frozen
                            && is_adjacent_proj_view(p.proj_slot, p.view_slot)
                            && !is_adjacent_proj_view(c.proj_slot, c.view_slot)
                        {
                            return true;
                        }
                    }
                    false
                });
                if !keep_better_pending {
                    self.pending_camera = Some(c);
                    self.pending_age = 0;
                }
            }
        }
    }

    pub(crate) fn end_list(&mut self, drawn: u32) {
        // Ignore 2D bottom-screen / non-3D command lists so top-screen camera stats stay intact
        if self.draws_scanned == 0 && self.captured.is_none() {
            return;
        }
        if let Some(cap) = self.captured {
            let instances_drawn = if drawn == 0
                && (self.was_target_injected(cap.target.registers_target_addr)
                    || self.pending_camera.is_some())
            {
                self.stats.instances_drawn.max(1)
            } else {
                drawn
            };
            if cap.mode == 1 {
                let cam_pos = view_camera_world_pos(&cap.view);
                let p = self.hint.player_world_pos;
                self.clear_if_slot_moved(cap.proj_slot, cap.view_slot, &cap.view);
                if is_adjacent_proj_view(cap.proj_slot, cap.view_slot) {
                    // Never blacklist adjacent world-camera blocks on stationary/slow-panning
                    // panoramic cameras (e.g. Parfum Palace front lawn).
                    self.frozen_slots
                        .retain(|&(s, _)| s != (cap.proj_slot, cap.view_slot));
                    self.lock_anchor = None;
                } else if self.is_slot_frozen(cap.proj_slot, cap.view_slot, &cap.view) {
                    // No other non-frozen mode-1 camera existed in this frame (e.g. fixed-camera interior)
                    self.frozen_slots
                        .retain(|&(s, _)| s != (cap.proj_slot, cap.view_slot));
                    self.lock_anchor = Some((cap.proj_slot, cap.view_slot, p, cam_pos));
                } else if let Some((aps, avs, anchor_p, anchor_cam)) = self.lock_anchor {
                    if aps == cap.proj_slot && avs == cap.view_slot {
                        if dist_3(cam_pos, anchor_cam) > 0.35 {
                            self.lock_anchor = Some((aps, avs, p, cam_pos));
                        } else if dist_xz_3(p, anchor_p) >= 10.0 {
                            self.mark_slot_frozen(aps, avs, anchor_cam);
                            self.lock_anchor = None;
                        }
                    } else {
                        self.lock_anchor = Some((cap.proj_slot, cap.view_slot, p, cam_pos));
                    }
                } else {
                    self.lock_anchor = Some((cap.proj_slot, cap.view_slot, p, cam_pos));
                }
            }
            self.last_slots =
                if cap.mode == 1 && !self.is_slot_frozen(cap.proj_slot, cap.view_slot, &cap.view) {
                    Some((cap.proj_slot, cap.view_slot, 1))
                } else {
                    None
                };
            self.stats = Scene3DCameraStats {
                locked: true,
                player_in_view: cap.mode == 1 && cap.score <= 1.65,
                cam_world_pos: view_camera_world_pos(&cap.view),
                draws_scanned: self.draws_scanned,
                proj_seen: self.proj_seen,
                view_seen: self.view_seen,
                mode: cap.mode,
                last_proj_slot: cap.proj_slot as u8,
                last_view_slot: cap.view_slot as u8,
                instances_drawn,
            };
        } else {
            self.last_slots = None;
            self.stats = Scene3DCameraStats {
                locked: false,
                player_in_view: false,
                cam_world_pos: [0.0; 3],
                draws_scanned: self.draws_scanned,
                proj_seen: self.proj_seen,
                view_seen: self.view_seen,
                mode: 0,
                last_proj_slot: 0,
                last_view_slot: 0,
                instances_drawn: 0,
            };
        }
    }

    /// Inspects a 3D top-screen draw's float uniforms and registers to capture the active overworld
    /// `Projection` and `View` (or combined `ViewProj`) matrices cleanly.
    pub(crate) fn observe_draw(
        &mut self,
        uniforms: &[[f32; 4]],
        written_mask: u128,
        target: CapturedTarget,
    ) {
        if !self.hint.enabled || self.instances.is_empty() {
            return;
        }
        let short_side = target.width.min(target.height);
        let long_side = target.width.max(target.height);
        let vp_short = target.viewport.2.min(target.viewport.3);
        let vp_long = target.viewport.2.max(target.viewport.3);
        if short_side < 200 || long_side < 360 || vp_short < 220.0 || vp_long < 380.0 {
            return;
        }
        self.draws_scanned += 1;
        let locked_m1 = self.captured.is_some_and(|c| {
            c.mode == 1
                && c.fresh
                && c.score <= IN_FRAME_SCORE_MAX
                && is_adjacent_proj_view(c.proj_slot, c.view_slot)
                && !self.is_slot_frozen(c.proj_slot, c.view_slot, &c.view)
                && c.hits >= 6
                && !self.was_target_injected(c.target.registers_target_addr)
        });
        if self.draws_scanned > 512 || (self.draws_scanned > 48 && locked_m1) {
            return;
        }

        let view_is_fresh = |vs: usize| -> bool {
            vs < 94 && (written_mask & (0b111u128 << vs)) == (0b111u128 << vs)
        };

        // Fast path: check cached live world-space (proj_slot, view_slot, mode=1) first
        if let Some((ps, vs, mode)) = self.last_slots {
            if mode == 1 {
                if let Some(mut cap) =
                    eval_slot_pair(uniforms, ps, vs, self.hint.player_world_pos, target, true)
                        .filter(|c| c.mode == 1)
                {
                    let cam_pos = view_camera_world_pos(&cap.view);
                    self.clear_if_slot_moved(ps, vs, &cap.view);
                    let went_frozen = !is_adjacent_proj_view(ps, vs)
                        && self
                            .lock_anchor
                            .is_some_and(|(aps, avs, anchor_p, anchor_cam)| {
                                aps == ps
                                    && avs == vs
                                    && dist_3(cam_pos, anchor_cam) <= 0.35
                                    && dist_xz_3(self.hint.player_world_pos, anchor_p) >= 10.0
                            });
                    if went_frozen {
                        self.mark_slot_frozen(ps, vs, cam_pos);
                        self.last_slots = None;
                        self.lock_anchor = None;
                    } else {
                        if !is_adjacent_proj_view(ps, vs) {
                            if let Some((aps, avs, _, anchor_cam)) = self.lock_anchor {
                                if aps == ps && avs == vs && dist_3(cam_pos, anchor_cam) > 0.35 {
                                    self.lock_anchor =
                                        Some((ps, vs, self.hint.player_world_pos, cam_pos));
                                }
                            }
                        }
                        cap.fresh = view_is_fresh(vs);
                        self.record_capture(cap);
                        if cap.fresh
                            && !self.is_slot_frozen(ps, vs, &cap.view)
                            && cap.score <= IN_FRAME_SCORE_MAX
                            && (is_adjacent_proj_view(ps, vs) || self.draws_scanned > 32)
                        {
                            self.clear_moved_frozen_slots(
                                uniforms,
                                self.hint.player_world_pos,
                                target,
                            );
                            return;
                        }
                    }
                }
            }
        }

        // Full scan for perspective Projection matrix candidates
        let max_slot = uniforms.len().saturating_sub(4);
        let mut proj_candidates: [Option<(usize, bool)>; 8] = [None; 8];
        let mut proj_len = 0usize;
        let mut s = 0usize;
        while s <= max_slot && proj_len < proj_candidates.len() {
            if let Some(rot90) = classify_projection(&uniforms[s..s + 4]) {
                proj_candidates[proj_len] = Some((s, rot90));
                proj_len += 1;
                s += 4;
                continue;
            }
            s += 1;
        }
        self.proj_seen = self.proj_seen.max(proj_len as u32);

        // Scan 3-row orthonormal View matrix candidates
        let mut views_found = 0u32;
        let max_view = uniforms.len().saturating_sub(3);
        if proj_len > 0 {
            for vs in 0..=max_view {
                if !is_orthonormal_view(&uniforms[vs..vs + 3]) {
                    continue;
                }
                views_found += 1;
                let fresh = view_is_fresh(vs);
                for &(ps, rot90) in proj_candidates[..proj_len].iter().flatten() {
                    if vs >= ps && vs < ps + 4 {
                        continue;
                    }
                    if let Some(mut cap) =
                        eval_slot_pair(uniforms, ps, vs, self.hint.player_world_pos, target, false)
                    {
                        cap.target.rotated_90 = rot90;
                        cap.fresh = fresh;
                        self.clear_if_slot_moved(ps, vs, &cap.view);
                        self.record_capture(cap);
                    }
                }
            }
        }
        self.view_seen = self.view_seen.max(views_found);

        // Fallback: scan for combined 4x4 ViewProj matrices when separate Proj + View weren't present
        if self.captured.is_none() && proj_len == 0 {
            for ps in 0..=max_slot {
                if let Some(mut cap) = eval_combined_vp(uniforms, ps, self.hint.player_world_pos, target) {
                    cap.fresh = ps < 93 && (written_mask & (0b1111u128 << ps)) == (0b1111u128 << ps);
                    self.record_capture(cap);
                }
            }
        }
    }
}

/// Checks whether a 4×4 row-major matrix is a PICA200 perspective projection matrix.
/// Returns `Some(false)` for standard Y-up/X-right or `Some(true)` for 90°-rotated 3DS top-screen.
pub fn classify_projection(m: &[[f32; 4]]) -> Option<bool> {
    if m.len() < 4 {
        return None;
    }
    let [r0, r1, r2, r3] = [m[0], m[1], m[2], m[3]];
    // Bottom row must be [0, 0, ±1, 0] (allow float24 rounding).
    if r3[0].abs() > 0.02 || r3[1].abs() > 0.02 || r3[3].abs() > 0.02 || (r3[2].abs() - 1.0).abs() > 0.15 {
        return None;
    }
    // Depth row [0, 0, m22, m23] with valid near/far projection coefficients.
    if r2[0].abs() > 0.02 || r2[1].abs() > 0.02 || r2[2].abs() < 0.05 || r2[3].abs() < 0.01 {
        return None;
    }
    let finite = r0.iter().chain(r1.iter()).chain(r2.iter()).chain(r3.iter()).all(|v| v.is_finite());
    if !finite {
        return None;
    }
    let std_diag = (0.05..=256.0).contains(&r0[0].abs())
        && (0.05..=256.0).contains(&r1[1].abs())
        && r0[1].abs() < 0.05
        && r1[0].abs() < 0.05;
    if std_diag {
        return Some(false);
    }
    let rot_anti = (0.05..=256.0).contains(&r0[1].abs())
        && (0.05..=256.0).contains(&r1[0].abs())
        && r0[0].abs() < 0.05
        && r1[1].abs() < 0.05;
    rot_anti.then_some(true)
}

fn target_color_and_depth_ranges(t: &CapturedTarget) -> ((u32, u32), Option<(u32, u32)>) {
    let color_bpp = match (t.color_format_reg >> 16) & 7 {
        0 => 4u32,
        1 => 3u32,
        _ => 2u32,
    };
    let pixels = t.width.saturating_mul(t.height);
    let color_len = pixels.saturating_mul(color_bpp).max(0x1000);
    let depth_bpp = match t.depth_format_reg & 3 {
        0 => 2u32,
        2 => 3u32,
        _ => 4u32,
    };
    let depth_len = pixels.saturating_mul(depth_bpp).max(0x1000);
    let depth = (t.registers_depth_addr != 0).then_some((t.registers_depth_addr, depth_len));
    ((t.registers_target_addr, color_len), depth)
}

#[inline]
fn addr_in_buffer_range(addr: u32, start: u32, len: u32) -> bool {
    let end = start.saturating_add(len);
    (addr >= start && addr < end) || start.abs_diff(addr) <= 0x1000
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn view_camera_world_pos(v: &[[f32; 4]; 4]) -> [f32; 3] {
    [
        -(v[0][0] * v[0][3] + v[1][0] * v[1][3] + v[2][0] * v[2][3]),
        -(v[0][1] * v[0][3] + v[1][1] * v[1][3] + v[2][1] * v[2][3]),
        -(v[0][2] * v[0][3] + v[1][2] * v[1][3] + v[2][2] * v[2][3]),
    ]
}

fn dist_xz_3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn dist_3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn is_adjacent_proj_view(ps: usize, vs: usize) -> bool {
    vs == ps + 4 || ps == vs + 3
}

fn slot_is_frozen(
    frozen_slots: &[((usize, usize), [f32; 3])],
    ps: usize,
    vs: usize,
    view: &[[f32; 4]; 4],
) -> bool {
    let cam_pos = view_camera_world_pos(view);
    frozen_slots
        .iter()
        .any(|&(slots, fcam)| slots == (ps, vs) && dist_3(cam_pos, fcam) <= 0.5)
}

pub fn is_orthonormal_view(rows: &[[f32; 4]]) -> bool {
    if rows.len() < 3 {
        return false;
    }
    let a = [rows[0][0], rows[0][1], rows[0][2]];
    let b = [rows[1][0], rows[1][1], rows[1][2]];
    let c = [rows[2][0], rows[2][1], rows[2][2]];
    for v in [a, b, c] {
        let len2 = dot3(v, v);
        if !len2.is_finite() || !(0.85..=1.18).contains(&len2) {
            return false;
        }
    }
    if dot3(a, b).abs() > 0.08 || dot3(a, c).abs() > 0.08 || dot3(b, c).abs() > 0.08 {
        return false;
    }
    // Reject left-handed mirror reflection View matrices (det ≈ -1.0) so offscreen planar
    // mirror passes (Boutique / indoor mirrors) never get misidentified as the main camera.
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let det = dot3(cross, c);
    if !det.is_finite() || det < 0.5 {
        return false;
    }
    // Reject rolled/upside-down NPC skeletal bone ModelView matrices (Pokémon X/Y cameras
    // never barrel-roll >~20° or flip upside down, even in straight bird's-eye route cameras).
    if rows[0][1].abs() > 0.35 || rows[1][1] < -0.05 {
        return false;
    }
    rows.iter().all(|r| r.iter().all(|v| v.is_finite() && v.abs() < 500_000.0))
}

#[inline]
pub fn mul_mat4_vec4(m: &[[f32; 4]; 4], v: [f32; 4]) -> [f32; 4] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2] + m[0][3] * v[3],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2] + m[1][3] * v[3],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2] + m[2][3] * v[3],
        m[3][0] * v[0] + m[3][1] * v[1] + m[3][2] * v[2] + m[3][3] * v[3],
    ]
}

fn candidate_world_offsets(player_pos: [f32; 3]) -> [(u8, [f32; 3]); 3] {
    let chunk_ox = (player_pos[0] / 720.0).floor() * 720.0;
    let chunk_oz = (player_pos[2] / 720.0).floor() * 720.0;
    [
        (1, [0.0, 0.0, 0.0]),
        (2, [chunk_ox, 0.0, chunk_oz]),
        (2, [chunk_ox + 360.0, 0.0, chunk_oz + 360.0]),
    ]
}

fn eval_slot_pair(
    uniforms: &[[f32; 4]],
    ps: usize,
    vs: usize,
    player_pos: [f32; 3],
    mut target: CapturedTarget,
    allow_offscreen: bool,
) -> Option<CapturedCamera> {
    if ps + 4 > uniforms.len() || vs + 3 > uniforms.len() {
        return None;
    }
    let rot90 = classify_projection(&uniforms[ps..ps + 4])?;
    let (vw, vh) = (target.viewport.2, target.viewport.3);
    if (vw < vh && !rot90) || (vw > vh && rot90) {
        return None;
    }
    if !is_orthonormal_view(&uniforms[vs..vs + 3]) {
        return None;
    }
    let proj = [uniforms[ps], uniforms[ps + 1], uniforms[ps + 2], uniforms[ps + 3]];
    let view = [
        uniforms[vs],
        uniforms[vs + 1],
        uniforms[vs + 2],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let sign_z = proj[3][2];
    let probe_points = [
        player_pos,
        [player_pos[0], player_pos[1] + 12.0, player_pos[2]],
        [player_pos[0], player_pos[1] + 20.0, player_pos[2]],
    ];
    let mut best: Option<CapturedCamera> = None;
    for (mode, offset) in candidate_world_offsets(player_pos) {
        for &probe in &probe_points {
            let rel = [
                probe[0] - offset[0],
                probe[1] - offset[1],
                probe[2] - offset[2],
                1.0,
            ];
            let eye = mul_mat4_vec4(&view, rel);
            if !eye[2].is_finite() {
                continue;
            }
            let depth_ok = if sign_z < 0.0 {
                eye[2] <= -2.0 && eye[2] >= -100_000.0
            } else {
                eye[2] >= 2.0 && eye[2] <= 100_000.0
            };
            if !depth_ok {
                continue;
            }
            let clip = mul_mat4_vec4(&proj, eye);
            let w = clip[3];
            if !w.is_finite() || w <= 1.0 {
                continue;
            }
            let ndc_x = clip[0] / w;
            let ndc_y = clip[1] / w;
            let ndc_z = clip[2] / w;
            if ndc_x.abs() > 1.04 || ndc_y.abs() > 1.04 || ndc_z < -1.05 || ndc_z > 0.05 {
                continue;
            }
            target.rotated_90 = rot90;
            let score = (mode as f32 - 1.0) * 0.25 + ndc_x * ndc_x + ndc_y * ndc_y;
            if best.is_none_or(|b| score < b.score) {
                best = Some(CapturedCamera {
                    proj,
                    view,
                    world_offset: offset,
                    target,
                    score,
                    hits: 1,
                    mode,
                    fresh: false,
                    proj_slot: ps,
                    view_slot: vs,
                });
            }
        }
    }
    if best.is_none() && allow_offscreen && is_adjacent_proj_view(ps, vs) {
        let cam_pos = view_camera_world_pos(&view);
        if dist_3(cam_pos, player_pos) <= 2400.0 {
            let eye = mul_mat4_vec4(&view, [player_pos[0], player_pos[1], player_pos[2], 1.0]);
            let mut score = 10.0f32;
            if eye[2].is_finite() {
                let depth_ok = if sign_z < 0.0 {
                    eye[2] <= -2.0 && eye[2] >= -100_000.0
                } else {
                    eye[2] >= 2.0 && eye[2] <= 100_000.0
                };
                if depth_ok {
                    let clip = mul_mat4_vec4(&proj, eye);
                    let w = clip[3];
                    if w.is_finite() && w > 1.0 {
                        let ndc_x = clip[0] / w;
                        let ndc_y = clip[1] / w;
                        score = (2.0 + ndc_x * ndc_x + ndc_y * ndc_y).min(9.9);
                    }
                }
            }
            target.rotated_90 = rot90;
            best = Some(CapturedCamera {
                proj,
                view,
                world_offset: [0.0; 3],
                target,
                score,
                hits: 1,
                mode: 1,
                fresh: false,
                proj_slot: ps,
                view_slot: vs,
            });
        }
    }
    best
}

fn eval_combined_vp(
    uniforms: &[[f32; 4]],
    ps: usize,
    player_pos: [f32; 3],
    target: CapturedTarget,
) -> Option<CapturedCamera> {
    if ps + 4 > uniforms.len() {
        return None;
    }
    let m = [uniforms[ps], uniforms[ps + 1], uniforms[ps + 2], uniforms[ps + 3]];
    if m.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    let w_dir = [m[3][0], m[3][1], m[3][2]];
    let len2 = dot3(w_dir, w_dir);
    if !(0.85..=1.18).contains(&len2) {
        return None;
    }
    let probe_points = [
        player_pos,
        [player_pos[0], player_pos[1] + 12.0, player_pos[2]],
        [player_pos[0], player_pos[1] + 20.0, player_pos[2]],
    ];
    let mut best: Option<CapturedCamera> = None;
    for (_, offset) in candidate_world_offsets(player_pos) {
        for &probe in &probe_points {
            let rel = [
                probe[0] - offset[0],
                probe[1] - offset[1],
                probe[2] - offset[2],
                1.0,
            ];
            let clip = mul_mat4_vec4(&m, rel);
            let w = clip[3];
            if !w.is_finite() || !(2.0..=100_000.0).contains(&w) {
                continue;
            }
            let ndc_x = clip[0] / w;
            let ndc_y = clip[1] / w;
            let ndc_z = clip[2] / w;
            if ndc_x.abs() > 0.98 || ndc_y.abs() > 0.98 || ndc_z < -1.05 || ndc_z > 0.05 {
                continue;
            }
            let score = 0.6 + ndc_x * ndc_x + ndc_y * ndc_y;
            if best.is_none_or(|b| score < b.score) {
                best = Some(CapturedCamera {
                    proj: m,
                    view: [
                        [1.0, 0.0, 0.0, 0.0],
                        [0.0, 1.0, 0.0, 0.0],
                        [0.0, 0.0, 1.0, 0.0],
                        [0.0, 0.0, 0.0, 1.0],
                    ],
                    world_offset: offset,
                    target,
                    score,
                    hits: 1,
                    mode: 3,
                    fresh: false,
                    proj_slot: ps,
                    view_slot: ps,
                });
            }
        }
    }
    best
}

/// Builds a model-to-world matrix `T(world + bob) * Ry(yaw) * Rz(tilt) * S(scale) * T(0, -min_y, 0)`.
pub fn instance_model_matrix(inst: &Scene3DInstance) -> [[f32; 4]; 4] {
    let (sy, cy) = inst.yaw_rad.sin_cos();
    let (st, ct) = inst.tilt_rad.sin_cos();
    let sc = inst.scale;
    // Rotation Ry(yaw) * Rz(tilt) scaled uniformly by sc
    let r00 = cy * ct * sc;
    let r01 = -cy * st * sc;
    let r02 = sy * sc;
    let r10 = st * sc;
    let r11 = ct * sc;
    let r12 = 0.0f32;
    let r20 = -sy * ct * sc;
    let r21 = sy * st * sc;
    let r22 = cy * sc;

    let min_y = inst.model.min_y;
    let tx = inst.world_pos[0] - r01 * min_y;
    let ty = inst.world_pos[1] + inst.bob_y - r11 * min_y;
    let tz = inst.world_pos[2] - r21 * min_y;

    [
        [r00, r01, r02, tx],
        [r10, r11, r12, ty],
        [r20, r21, r22, tz],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_standard_and_rotated_3ds_camera_matrices() {
        let mut uniforms = vec![[0.0f32; 4]; 40];
        // 90-degree rotated PICA top screen projection at slots 20..24
        uniforms[20] = [0.0, 2.4, 0.0, 0.0];
        uniforms[21] = [-1.44, 0.0, 0.0, 0.0];
        uniforms[22] = [0.0, 0.0, 1.005, 2.0];
        uniforms[23] = [0.0, 0.0, -1.0, 0.0];
        // Orthonormal camera view centered looking down onto player at (180, 0, 240) -> eye z = -150
        uniforms[10] = [1.0, 0.0, 0.0, -180.0];
        uniforms[11] = [0.0, 0.8, 0.6, -144.0];
        uniforms[12] = [0.0, -0.6, 0.8, -342.0]; // -0.6*0 + 0.8*240 - 342 = -150

        let mut st = Scene3DState::default();
        st.hint = Scene3DCameraHint {
            player_world_pos: [180.0, 0.0, 240.0],
            enabled: true,
        };
        let dummy_model = Arc::new(Scene3DModel {
            submeshes: Vec::new(),
            min_y: 0.0,
            height: 16.0,
            max_radius: 8.0,
        });
        st.instances.push(Scene3DInstance {
            model: dummy_model,
            world_pos: [180.0, 0.0, 224.0],
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        });

        let target = CapturedTarget {
            registers_target_addr: 0x1800_0000,
            registers_depth_addr: 0x1810_0000,
            color_format_reg: 0x0000_0004,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: true,
        };
        st.observe_draw(&uniforms, u128::MAX, target);
        let cap = st.captured.expect("should capture player-centered camera");
        assert_eq!(cap.proj_slot, 20);
        assert_eq!(cap.view_slot, 10);
        assert_eq!(cap.mode, 1);
        assert!(cap.target.rotated_90);
        assert!(cap.score < 0.01);

        // Telephoto FOV (f=12) + chunk-local View offset (7920, 0, 8640) -> mode 2
        let mut chunk_u = vec![[0.0f32; 4]; 40];
        chunk_u[20] = [0.0, 12.0, 0.0, 0.0];
        chunk_u[21] = [-7.2, 0.0, 0.0, 0.0];
        chunk_u[22] = [0.0, 0.0, 1.005, 2.0];
        chunk_u[23] = [0.0, 0.0, -1.0, 0.0];
        // Chunk-local player at (8307 - 7920 = 387, 0, 8721 - 8640 = 81)
        chunk_u[10] = [1.0, 0.0, 0.0, -387.0];
        chunk_u[11] = [0.0, 0.8, 0.6, -48.6];
        chunk_u[12] = [0.0, -0.6, 0.8, -214.8]; // 0.8*81 - 214.8 = -150
        st.hint.player_world_pos = [8307.0, 0.0, 8721.0];
        st.begin_list();
        st.observe_draw(&chunk_u, u128::MAX, target);
        let ccap = st.captured.expect("should capture chunk-local telephoto camera");
        assert_eq!(ccap.mode, 2);
        assert_eq!(ccap.world_offset, [7920.0, 0.0, 8640.0]);
    }

    #[test]
    fn prefers_majority_world_view_cluster_over_single_shifted_prop_modelview() {
        let mut world_u = vec![[0.0f32; 4]; 40];
        world_u[20] = [0.0, 2.4, 0.0, 0.0];
        world_u[21] = [-1.44, 0.0, 0.0, 0.0];
        world_u[22] = [0.0, 0.0, 1.005, 2.0];
        world_u[23] = [0.0, 0.0, -1.0, 0.0];
        // Shared terrain/world View matrix (slightly off-center vertically)
        world_u[10] = [1.0, 0.0, 0.0, -180.0];
        world_u[11] = [0.0, 0.8, 0.6, -158.0];
        world_u[12] = [0.0, -0.6, 0.8, -342.0];

        // 1 shifted prop ModelView that happens to center player at exact (0,0) NDC
        let mut prop_u = world_u.clone();
        prop_u[11] = [0.0, 0.8, 0.6, -144.0];

        let mut st = Scene3DState::default();
        st.hint = Scene3DCameraHint {
            player_world_pos: [180.0, 0.0, 240.0],
            enabled: true,
        };
        let dummy_model = Arc::new(Scene3DModel {
            submeshes: Vec::new(),
            min_y: 0.0,
            height: 16.0,
            max_radius: 8.0,
        });
        st.instances.push(Scene3DInstance {
            model: dummy_model,
            world_pos: [180.0, 0.0, 220.0],
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        });
        let target = CapturedTarget {
            registers_target_addr: 0x1800_0000,
            registers_depth_addr: 0x1810_0000,
            color_format_reg: 0x0000_0004,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: true,
        };
        st.observe_draw(&prop_u, u128::MAX, target);
        for _ in 0..5 {
            st.observe_draw(&world_u, u128::MAX, target);
        }
        let cap = st.captured.expect("majority world View wins");
        assert_eq!(cap.hits, 5);
        assert!((cap.view[1][3] - (-158.0)).abs() < 1e-3);
    }

    #[test]
    fn prevents_duplicate_injection_per_target_until_clear_or_present() {
        let mut st = Scene3DState::default();
        let addr = 0x1800_0000u32;
        assert!(!st.was_target_injected(addr));
        st.mark_target_injected(addr);
        assert!(st.was_target_injected(addr));
        assert!(!st.was_target_injected(0x1810_0000));

        // Clearing an unrelated range leaves the guard intact
        st.on_buffer_cleared(0x1820_0000, 0x1000);
        assert!(st.was_target_injected(addr));

        // Display transfer / copy resets the presented target for the next frame
        st.on_buffer_presented(addr, false);
        assert!(!st.was_target_injected(addr));

        // Memory fill clear over the target also resets the guard
        st.mark_target_injected(addr);
        st.on_buffer_cleared(addr, 0x10000);
        assert!(!st.was_target_injected(addr));
    }

    #[test]
    fn rejects_reflected_mirror_view_matrix_and_unrotated_portrait_pass() {
        let mut uniforms = vec![[0.0f32; 4]; 40];
        // Valid 90-deg rotated 3DS top screen projection
        uniforms[20] = [0.0, 2.4, 0.0, 0.0];
        uniforms[21] = [-1.44, 0.0, 0.0, 0.0];
        uniforms[22] = [0.0, 0.0, 1.005, 2.0];
        uniforms[23] = [0.0, 0.0, -1.0, 0.0];
        // Reflected View matrix across Z (row 2 negated => det = -1.0, left-handed mirror)
        uniforms[10] = [1.0, 0.0, 0.0, -180.0];
        uniforms[11] = [0.0, 0.8, 0.6, -144.0];
        uniforms[12] = [0.0, 0.6, -0.8, 42.0]; // -(-0.6*0 + 0.8*240 ...) flipped sign
        assert!(!is_orthonormal_view(&uniforms[10..13]));

        let mut st = Scene3DState::default();
        st.hint = Scene3DCameraHint {
            player_world_pos: [180.0, 0.0, 240.0],
            enabled: true,
        };
        let dummy_model = Arc::new(Scene3DModel {
            submeshes: Vec::new(),
            min_y: 0.0,
            height: 16.0,
            max_radius: 8.0,
        });
        st.instances.push(Scene3DInstance {
            model: dummy_model,
            world_pos: [180.0, 0.0, 224.0],
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        });
        let target = CapturedTarget {
            registers_target_addr: 0x1800_0000,
            registers_depth_addr: 0x1810_0000,
            color_format_reg: 0x0000_0004,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: false,
        };
        st.observe_draw(&uniforms, u128::MAX, target);
        assert!(st.captured.is_none(), "mirror view matrix must be rejected");

        // Now restore right-handed View matrix, but supply an UNROTATED standard projection into 240x400 portrait target
        uniforms[20] = [1.44, 0.0, 0.0, 0.0];
        uniforms[21] = [0.0, 2.4, 0.0, 0.0];
        uniforms[12] = [0.0, -0.6, 0.8, -342.0];
        st.begin_list();
        st.observe_draw(&uniforms, u128::MAX, target);
        assert!(st.captured.is_none(), "non-rotated proj on portrait buffer must be rejected");
    }

    #[test]
    fn rejects_smaller_mirror_rtt_viewport_even_inside_large_pot_buffer() {
        let mut uniforms = vec![[0.0f32; 4]; 40];
        uniforms[20] = [0.0, 2.4, 0.0, 0.0];
        uniforms[21] = [-1.44, 0.0, 0.0, 0.0];
        uniforms[22] = [0.0, 0.0, 1.005, 2.0];
        uniforms[23] = [0.0, 0.0, -1.0, 0.0];
        uniforms[10] = [1.0, 0.0, 0.0, -180.0];
        uniforms[11] = [0.0, 0.8, 0.6, -144.0];
        uniforms[12] = [0.0, -0.6, 0.8, -342.0];

        let mut st = Scene3DState::default();
        st.hint = Scene3DCameraHint {
            player_world_pos: [180.0, 0.0, 240.0],
            enabled: true,
        };
        let dummy_model = Arc::new(Scene3DModel {
            submeshes: Vec::new(),
            min_y: 0.0,
            height: 16.0,
            max_radius: 8.0,
        });
        st.instances.push(Scene3DInstance {
            model: dummy_model,
            world_pos: [180.0, 0.0, 224.0],
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        });

        // 256x256 mirror RTT viewport inside a 256x512 POT texture buffer -> rejected!
        let mirror_rtt = CapturedTarget {
            registers_target_addr: 0x1850_0000,
            registers_depth_addr: 0x1860_0000,
            color_format_reg: 0x0000_0004,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 256,
            height: 512,
            viewport: (0.0, 0.0, 256.0, 256.0),
            upside_down: true,
            rotated_90: true,
        };
        st.observe_draw(&uniforms, u128::MAX, mirror_rtt);
        assert!(st.captured.is_none(), "256x256 mirror RTT viewport must not capture camera");

        // Offscreen 3D post-process target (512x512 POT buffer with 240x400 top-screen viewport) -> accepted!
        let postproc_3d_target = CapturedTarget {
            width: 512,
            height: 512,
            viewport: (0.0, 0.0, 240.0, 400.0),
            ..mirror_rtt
        };
        st.observe_draw(&uniforms, u128::MAX, postproc_3d_target);
        assert!(st.captured.is_some(), "offscreen 3D buffer with 240x400 viewport must capture camera");
    }

    #[test]
    fn shadow_texture_has_soft_circular_falloff() {
        let st = Scene3DState::default();
        assert_eq!(st.shadow_tex.width, 64);
        assert_eq!(st.shadow_tex.height, 64);
        let center = st.shadow_tex.texels[32 * 64 + 32];
        let mid_ring = st.shadow_tex.texels[32 * 64 + 52]; // r ~ 0.64 <= 0.72
        let corner = st.shadow_tex.texels[0]; // r ~ 1.41 >= 1.0
        assert!(center[3] >= 150, "center alpha={}", center[3]);
        assert!(mid_ring[3] > 100, "mid_ring alpha={}", mid_ring[3]);
        assert_eq!(corner[3], 0, "corner must be transparent");
    }

    #[test]
    fn self_heals_injected_targets_and_pending_camera_across_postproc_presents_and_frames() {
        let mut st = Scene3DState::default();
        let hint_on = Scene3DCameraHint {
            player_world_pos: [100.0, 0.0, 100.0],
            enabled: true,
        };
        let inst = Scene3DInstance {
            model: Arc::new(Scene3DModel {
                submeshes: Vec::new(),
                min_y: 0.0,
                height: 10.0,
                max_radius: 5.0,
            }),
            world_pos: [100.0, 0.0, 100.0],
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 5.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };

        // 1. Offscreen 3D buffer marked injected -> top-screen present of DIFFERENT composited buffer clears it!
        st.on_frame_begin(hint_on, vec![inst.clone()]);
        st.mark_target_injected(0x0010_0000);
        assert!(st.was_target_injected(0x0010_0000));
        st.on_buffer_presented(0x0090_0000, false); // Bottom/small present does NOT clear unrelated 3D target
        assert!(st.was_target_injected(0x0010_0000));
        st.on_buffer_presented(0x0090_0000, true); // Top-screen present clears ALL injected targets
        assert!(!st.was_target_injected(0x0010_0000));

        // 2. Without any present/clear, injected_targets expires after 3 frames so it can never wedge permanently
        st.mark_target_injected(0x0020_0000);
        st.on_frame_begin(hint_on, vec![inst.clone()]); // age 1
        assert!(st.was_target_injected(0x0020_0000));
        st.on_frame_begin(hint_on, vec![inst.clone()]); // age 2
        assert!(st.was_target_injected(0x0020_0000));
        st.on_frame_begin(hint_on, vec![inst.clone()]); // age 3 -> expired
        assert!(!st.was_target_injected(0x0020_0000));

        // 3. record_injected(0) and disabled on_frame_begin always clear pending_camera and last_slots
        st.pending_camera = Some(CapturedCamera {
            proj: [[0.0; 4]; 4],
            view: [[0.0; 4]; 4],
            world_offset: [0.0; 3],
            target: CapturedTarget {
                registers_target_addr: 0x0010_0000,
                registers_depth_addr: 0x0020_0000,
                color_format_reg: 0,
                depth_format_reg: 0,
                depth_color_mask_reg: 0,
                depthmap_enable_reg: 0,
                depth_range_reg: 0,
                depth_near_reg: 0,
                viewport_xy_reg: 0,
                viewport_w_reg: 0,
                viewport_h_reg: 0,
                fb_dims_reg: 0,
                width: 240,
                height: 400,
                viewport: (0.0, 0.0, 240.0, 400.0),
                upside_down: false,
                rotated_90: true,
            },
            score: 0.0,
            hits: 1,
            mode: 1,
            fresh: true,
            proj_slot: 0,
            view_slot: 4,
        });
        st.record_injected(0);
        assert!(st.pending_camera.is_none());

        st.last_slots = Some((10, 20, 1));
        st.mark_target_injected(0x0030_0000);
        st.on_frame_begin(Scene3DCameraHint::default(), Vec::new());
        assert!(st.last_slots.is_none());
        assert!(!st.was_target_injected(0x0030_0000));
    }

    #[test]
    fn separates_clusters_by_render_target_and_arms_main_target_after_prepass_flush() {
        let mut uniforms = vec![[0.0f32; 4]; 40];
        uniforms[20] = [0.0, 2.4, 0.0, 0.0];
        uniforms[21] = [-1.44, 0.0, 0.0, 0.0];
        uniforms[22] = [0.0, 0.0, 1.005, 2.0];
        uniforms[23] = [0.0, 0.0, -1.0, 0.0];
        uniforms[10] = [1.0, 0.0, 0.0, -180.0];
        uniforms[11] = [0.0, 0.8, 0.6, -144.0];
        uniforms[12] = [0.0, -0.6, 0.8, -342.0];

        let mut st = Scene3DState::default();
        let hint_on = Scene3DCameraHint {
            player_world_pos: [180.0, 0.0, 240.0],
            enabled: true,
        };
        let inst = Scene3DInstance {
            model: Arc::new(Scene3DModel {
                submeshes: Vec::new(),
                min_y: 0.0,
                height: 16.0,
                max_radius: 8.0,
            }),
            world_pos: [180.0, 0.0, 224.0],
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };
        st.on_frame_begin(hint_on, vec![inst]);
        st.begin_list();

        let target_pre = CapturedTarget {
            registers_target_addr: 0x0010_0000,
            registers_depth_addr: 0x0020_0000,
            color_format_reg: 0x0000_0004,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: true,
        };
        let target_main = CapturedTarget {
            registers_target_addr: 0x0040_0000,
            registers_depth_addr: 0x0050_0000,
            ..target_pre
        };

        // 2 pre-pass draws to target_pre (even if > 48 prior draws don't block main target)
        st.observe_draw(&uniforms, u128::MAX, target_pre);
        st.observe_draw(&uniforms, u128::MAX, target_pre);
        assert!(st.pending_matches_target(target_pre.registers_target_addr));

        // Simulate flushing pre-pass on target switch and switching to target_main
        st.mark_target_injected(target_pre.registers_target_addr);
        st.record_injected(1);
        st.on_target_switched();

        // Main scene draws to target_main with exact same camera matrices -> must form separate
        // cluster and arm pending_camera for target_main instead of merging into target_pre!
        st.observe_draw(&uniforms, u128::MAX, target_main);
        assert_eq!(st.clusters.len(), 2);
        assert!(st.pending_matches_target(target_main.registers_target_addr));
        assert_eq!(
            st.captured.expect("main cluster selected").target.registers_target_addr,
            target_main.registers_target_addr
        );
    }

    #[test]
    fn resets_camera_slots_and_targets_on_world_teleport() {
        let mut st = Scene3DState::default();
        let inst = Scene3DInstance {
            model: Arc::new(Scene3DModel {
                submeshes: Vec::new(),
                min_y: 0.0,
                height: 10.0,
                max_radius: 5.0,
            }),
            world_pos: [369.0, 0.0, 729.0],
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 5.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };
        st.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: [369.0, 0.0, 729.0],
                enabled: true,
            },
            vec![inst.clone()],
        );
        st.last_slots = Some((20, 10, 1));
        st.mark_target_injected(0x0010_0000);
        st.pending_camera = Some(CapturedCamera {
            proj: [[0.0; 4]; 4],
            view: [[0.0; 4]; 4],
            world_offset: [0.0; 3],
            target: CapturedTarget {
                registers_target_addr: 0x0010_0000,
                registers_depth_addr: 0x0020_0000,
                color_format_reg: 0,
                depth_format_reg: 0,
                depth_color_mask_reg: 0,
                depthmap_enable_reg: 0,
                depth_range_reg: 0,
                depth_near_reg: 0,
                viewport_xy_reg: 0,
                viewport_w_reg: 0,
                viewport_h_reg: 0,
                fb_dims_reg: 0,
                width: 240,
                height: 400,
                viewport: (0.0, 0.0, 240.0, 400.0),
                upside_down: false,
                rotated_90: true,
            },
            score: 0.0,
            hits: 1,
            mode: 1,
            fresh: true,
            proj_slot: 20,
            view_slot: 10,
        });

        // Warp from Santalune Forest (369, 729) back to Route 3 (9000, 10080) with enabled=true
        st.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: [9000.0, 0.0, 10080.0],
                enabled: true,
            },
            vec![inst],
        );
        assert!(st.last_slots.is_none());
        assert!(st.pending_camera.is_none());
        assert!(st.captured.is_none());
        assert!(st.clusters.is_empty());
        assert!(!st.was_target_injected(0x0010_0000));
    }

    #[test]
    fn prefers_world_mode1_v90_over_more_frequent_chunk_mode2_v1_and_never_caches_mode2() {
        let target = CapturedTarget {
            registers_target_addr: 0x0010_0000,
            registers_depth_addr: 0x0020_0000,
            color_format_reg: 0x0000_0004,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: true,
        };
        // Route 3 world pos: (9000, 74, 10800) => chunk_ox = (9000/720).floor()*720 = 8640,
        // chunk_oz = (10800/720).floor()*720 = 10800.
        let r3_pos = [9000.0f32, 74.0, 10800.0];
        let mut st = Scene3DState::default();
        let dummy_model = Arc::new(Scene3DModel {
            submeshes: Vec::new(),
            min_y: 0.0,
            height: 16.0,
            max_radius: 8.0,
        });
        let inst = Scene3DInstance {
            model: dummy_model,
            world_pos: r3_pos,
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };

        // Build 96-slot bank matching Route 3 (`P:c86`, chunk-local `V:c1` mode=2, world `V:c90` mode=1)
        let mut u_both = vec![[0.0f32; 4]; 96];
        u_both[86] = [0.0, 2.4, 0.0, 0.0];
        u_both[87] = [-1.44, 0.0, 0.0, 0.0];
        u_both[88] = [0.0, 0.0, 1.005, 2.0];
        u_both[89] = [0.0, 0.0, -1.0, 0.0];

        // V:c1 = chunk-local View looking at rel (9000-8640=360, 74, 10800-10800=0) -> eye (0, 0, -150)
        // NOTE: in world coords (offset 0), V:c1 places rel at x = 9000-360 = +8640 -> outside NDC -> ONLY matches mode 2!
        u_both[1] = [1.0, 0.0, 0.0, -360.0];
        u_both[2] = [0.0, 1.0, 0.0, -74.0];
        u_both[3] = [0.0, 0.0, 1.0, -150.0];

        // V:c90 = true world-space View looking at world (9000, 74, 10800) -> eye (0, 0, -150) -> matches mode 1!
        u_both[90] = [1.0, 0.0, 0.0, -9000.0];
        u_both[91] = [0.0, 1.0, 0.0, -74.0];
        u_both[92] = [0.0, 0.0, 1.0, -10950.0];

        // Chunk-only uniform bank (no V:c90 yet, only V:c1)
        let mut u_m2_only = u_both.clone();
        u_m2_only[90] = [0.0; 4];
        u_m2_only[91] = [0.0; 4];
        u_m2_only[92] = [0.0; 4];

        // 1) After 60 mode-2 draws across >8 distinct V:c1 offsets, draw #61 with V:c90 is STILL
        //    scanned (not halted at 48!) and locks mode 1 (P:c86, V:c90) over the 60-hit m2 clusters.
        st.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: r3_pos,
                enabled: true,
            },
            vec![inst.clone()],
        );
        st.begin_list();
        for k in 0..60 {
            let mut u = u_m2_only.clone();
            u[1][3] = -360.0 + ((k % 12) as f32) * 0.25;
            st.observe_draw(&u, u128::MAX, target);
        }
        assert_eq!(st.captured.expect("m2 fallback before m1").mode, 2);
        st.observe_draw(&u_both, u128::MAX, target);
        let cap = st.captured.expect("m1 V:c90 must win over m2");
        assert_eq!(cap.mode, 1);
        assert_eq!(cap.proj_slot, 86);
        assert_eq!(cap.view_slot, 90);
        st.end_list(0);
        assert_eq!(st.last_slots, Some((86, 90, 1)));

        // 2) If a list ONLY sees m2 (V:c1), end_list must NOT cache last_slots so the next list full-scans m1
        st.on_buffer_presented(target.registers_target_addr, true);
        st.last_slots = None;
        st.begin_list();
        st.observe_draw(&u_m2_only, u128::MAX, target);
        assert_eq!(st.captured.expect("m2 only").mode, 2);
        st.end_list(0);
        assert!(st.last_slots.is_none(), "mode 2 must NEVER be cached in last_slots");

        // 3) Multi-list protection: List 1 locks m1 P:c86 V:c90 into pending_camera for `target`;
        //    List 2 has only m2 P:c86 V:c1 for `target` -> must NOT overwrite pending_camera with m2!
        st.begin_list();
        st.observe_draw(&u_both, u128::MAX, target);
        assert_eq!(st.pending_camera.expect("m1 armed").mode, 1);
        st.end_list(0);
        st.begin_list();
        st.observe_draw(&u_m2_only, u128::MAX, target);
        let p_after = st.pending_camera.expect("pending remains armed");
        assert_eq!(p_after.mode, 1, "m2 list must not downgrade m1 pending_camera");
        assert_eq!(p_after.view_slot, 90);
        st.end_list(0);

        // 4) Even if last_slots held (86, 1, 1) from an earlier small zone, when V:c1 degrades to
        //    mode 2 at Route 3 coords, observe_draw rejects the fast path and full-scans m1 V:c90!
        st.pending_camera = None;
        st.last_slots = Some((86, 1, 1));
        st.begin_list();
        st.observe_draw(&u_both, u128::MAX, target);
        let cap4 = st.captured.expect("fast path degradation triggers full scan");
        assert_eq!(cap4.mode, 1);
        assert_eq!(cap4.view_slot, 90);
    }

    #[test]
    fn rejects_stale_or_frozen_startup_view_slot_in_favor_of_live_v90() {
        let target = CapturedTarget {
            registers_target_addr: 0x0010_0000,
            registers_depth_addr: 0x0020_0000,
            color_format_reg: 0x0000_0004,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: true,
        };
        let p0 = [8811.0f32, 74.0, 10971.0];
        let p2 = [8865.0f32, 74.0, 10935.0]; // 3 tiles E / 2 tiles N -> ndc_r2 ~ 0.175 > 0.08 relative to View(p0)

        let dummy_model = Arc::new(Scene3DModel {
            submeshes: Vec::new(),
            min_y: 0.0,
            height: 16.0,
            max_radius: 8.0,
        });
        let inst = Scene3DInstance {
            model: dummy_model,
            world_pos: p0,
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };

        let make_bank = |view_c4_pos: [f32; 3], view_c90_pos: [f32; 3]| {
            let mut u = vec![[0.0f32; 4]; 96];
            u[86] = [0.0, 2.4, 0.0, 0.0];
            u[87] = [-1.44, 0.0, 0.0, 0.0];
            u[88] = [0.0, 0.0, 1.005, 2.0];
            u[89] = [0.0, 0.0, -1.0, 0.0];
            // V:c4 (frozen/stale slot)
            u[4] = [1.0, 0.0, 0.0, -view_c4_pos[0]];
            u[5] = [0.0, 1.0, 0.0, -view_c4_pos[1]];
            u[6] = [0.0, 0.0, 1.0, -view_c4_pos[2] - 150.0];
            // V:c90 (live camera slot)
            u[90] = [1.0, 0.0, 0.0, -view_c90_pos[0]];
            u[91] = [0.0, 1.0, 0.0, -view_c90_pos[1]];
            u[92] = [0.0, 0.0, 1.0, -view_c90_pos[2] - 150.0];
            u
        };

        // Case A: Leftover untouched V:c4 holds View(p0) while only V:c90 was written this frame
        let mut st = Scene3DState::default();
        let u_a = make_bank(p0, p0);
        let mask_v90_only = 0b111u128 << 90;
        st.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p0,
                enabled: true,
            },
            vec![inst.clone()],
        );
        st.begin_list();
        for _ in 0..8 {
            st.observe_draw(&u_a, mask_v90_only, target);
        }
        let cap_a = st.captured.expect("fresh V:c90 must win on frame 0");
        assert_eq!(cap_a.view_slot, 90);
        assert!(cap_a.fresh);
        st.end_list(1);

        // Case B: 30 FPS cadence + realistic XY feet offset (ndc_y ≈ -0.35 -> score ≈ 0.12 <= 0.30).
        // Player moves 2.5u per 60 Hz frame across 6 frames while V:c90 updates only on even frames
        // and stale V:c4 sits nearby -> V:c90 stays locked on every frame with zero blacklisting!
        let mut st_fps = Scene3DState::default();
        let mut cam_anchor = p0;
        let stale_c4_pos = [p0[0], p0[1], p0[2] - 4.0];
        for f in 0..6usize {
            let p_cur = [p0[0] + (f as f32) * 2.5, p0[1], p0[2]];
            if f % 2 == 0 {
                // Keep camera ~0.146 NDC below screen center (score ≈ 0.12) matching XY feet framing
                cam_anchor = [p_cur[0], p_cur[1], p_cur[2] - 22.0];
            }
            let u_f = make_bank(stale_c4_pos, cam_anchor);
            let mask_f = if f % 2 == 0 {
                0b111u128 << 90
            } else {
                // On 60 Hz off-frames before display_transfer, V:c90 still holds the previous frame's write bit
                0b111u128 << 90
            };
            st_fps.on_frame_begin(
                Scene3DCameraHint {
                    player_world_pos: p_cur,
                    enabled: true,
                },
                vec![inst.clone()],
            );
            st_fps.begin_list();
            for _ in 0..8 {
                st_fps.observe_draw(&u_f, mask_f, target);
            }
            let cap_f = st_fps.captured.expect("V:c90 stays locked across 30 FPS cadence");
            assert_eq!(cap_f.view_slot, 90, "frame {f} switched away from V:c90");
            assert!(
                st_fps.frozen_slots.is_empty(),
                "frame {f} must not blacklist V:c90"
            );
            st_fps.end_list(1);
            assert_eq!(st_fps.last_slots, Some((86, 90, 1)));
            if f % 2 == 0 {
                st_fps.on_buffer_presented(target.registers_target_addr, true);
            }
        }

        // Case C: Non-fresh fast-path non-adjacent V:c4 upgrades immediately to fresh V:c90 at 0.0u
        // movement; and even if V:c4 stays fresh, cumulative drift >= 10u breaks frozen lock and
        // later clears (86, 4) from frozen_slots as soon as V:c4 updates.
        let mut st_up = Scene3DState::default();
        let mut u_c4_only = make_bank(p0, p0);
        u_c4_only[90..93].fill([0.0; 4]);
        st_up.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p0,
                enabled: true,
            },
            vec![inst.clone()],
        );
        st_up.begin_list();
        st_up.observe_draw(&u_c4_only, 0b111u128 << 4, target);
        assert_eq!(st_up.captured.expect("fade-in V:c4").view_slot, 4);
        st_up.end_list(1);

        let u_both_p0 = make_bank(p0, p0);
        st_up.on_buffer_presented(target.registers_target_addr, true);
        st_up.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p0,
                enabled: true,
            },
            vec![inst.clone()],
        );
        st_up.begin_list();
        st_up.observe_draw(&u_both_p0, 0b111u128 << 90, target);
        let cap_up = st_up
            .captured
            .expect("fresh V:c90 replaces stale non-fresh V:c4 even at 0.0u");
        assert_eq!(cap_up.view_slot, 90);
        st_up.end_list(1);
        assert_eq!(st_up.last_slots, Some((86, 90, 1)));

        let mut st_b = Scene3DState::default();
        st_b.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p0,
                enabled: true,
            },
            vec![inst.clone()],
        );
        st_b.last_slots = Some((86, 4, 1));
        st_b.begin_list();
        st_b.observe_draw(&u_c4_only, u128::MAX, target);
        assert_eq!(st_b.captured.expect("initial V:c4").view_slot, 4);
        st_b.end_list(1);

        let p_far = [p0[0] + 12.0, p0[1], p0[2]];
        let u_b1 = make_bank(p0, p_far);
        st_b.on_buffer_presented(target.registers_target_addr, true);
        st_b.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p_far,
                enabled: true,
            },
            vec![inst.clone()],
        );
        st_b.begin_list();
        st_b.observe_draw(&u_b1, u128::MAX, target);
        assert!(!st_b.frozen_slots.is_empty());
        let cap_b = st_b.captured.expect("live moving V:c90 replaces frozen V:c4");
        assert_eq!(cap_b.view_slot, 90);
        st_b.end_list(1);
        assert_eq!(st_b.last_slots, Some((86, 90, 1)));

        // When V:c4 updates to p_far on the next frame, frozen_slots clears (86, 4) automatically
        let u_b2 = make_bank(p_far, p_far);
        st_b.on_buffer_presented(target.registers_target_addr, true);
        st_b.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p_far,
                enabled: true,
            },
            vec![inst.clone()],
        );
        st_b.begin_list();
        st_b.observe_draw(&u_b2, u128::MAX, target);
        st_b.end_list(1);
        assert!(
            st_b.frozen_slots.is_empty(),
            "frozen V:c4 must clear as soon as its matrix moves"
        );

        // Case D: Fixed-camera interior (only V:c90 exists, camera pos stays at p0 as player walks 14u)
        let mut st_d = Scene3DState::default();
        let mut u_d0 = make_bank(p0, p0);
        u_d0[4..7].fill([0.0; 4]);
        st_d.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p0,
                enabled: true,
            },
            vec![inst.clone()],
        );
        st_d.begin_list();
        st_d.observe_draw(&u_d0, 0b111u128 << 90, target);
        assert_eq!(st_d.captured.expect("interior initial V:c90").view_slot, 90);
        st_d.end_list(1);

        let p_interior_walk = [p0[0] + 14.0, p0[1], p0[2]];
        st_d.on_buffer_presented(target.registers_target_addr, true);
        st_d.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p_interior_walk,
                enabled: true,
            },
            vec![inst.clone()],
        );
        st_d.begin_list();
        st_d.observe_draw(&u_d0, 0b111u128 << 90, target);
        assert_eq!(
            st_d.captured.expect("fixed-camera V:c90 still wins").view_slot,
            90
        );
        st_d.end_list(1);
        assert!(
            st_d.frozen_slots.is_empty(),
            "fixed-camera interior un-freezes V:c90"
        );
        assert_eq!(st_d.last_slots, Some((86, 90, 1)));

        // Case E: Off-center drifted V:c4 (score > 0.30) loses to in-frame V:c90 (score <= 0.30)
        // even if V:c4 has more hits and no last_slots history.
        let mut st_c = Scene3DState::default();
        let mut u_c_only_c4 = make_bank(p0, p0);
        u_c_only_c4[90..93].fill([0.0; 4]);
        let p_off = [p2[0] + 24.0, p2[1], p2[2]];
        let u_c_both = make_bank(p0, p_off);
        st_c.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p_off,
                enabled: true,
            },
            vec![inst],
        );
        st_c.begin_list();
        for _ in 0..40 {
            st_c.observe_draw(&u_c_only_c4, u128::MAX, target);
        }
        for _ in 0..5 {
            st_c.observe_draw(&u_c_both, u128::MAX, target);
        }
        let cap_c = st_c.captured.expect("in-frame V:c90 beats off-center V:c4");
        assert_eq!(cap_c.view_slot, 90);

        // Case F: Frame 0 startup / post-battle adjacent camera priority: 55 draws of non-adjacent
        // UnivReg slot V:c25 (fresh=true, score=0.0) must NOT trigger early cutoff at draw #48 or
        // outrank adjacent ViewMtx P:c86 V:c90 appearing at draw #56 with XY feet offset (score~0.12).
        let mut st_f = Scene3DState::default();
        let mut u_c25_only = vec![[0.0f32; 4]; 96];
        u_c25_only[86] = [0.0, 2.4, 0.0, 0.0];
        u_c25_only[87] = [-1.44, 0.0, 0.0, 0.0];
        u_c25_only[88] = [0.0, 0.0, 1.005, 2.0];
        u_c25_only[89] = [0.0, 0.0, -1.0, 0.0];
        u_c25_only[25] = [1.0, 0.0, 0.0, -p0[0]];
        u_c25_only[26] = [0.0, 1.0, 0.0, -p0[1]];
        u_c25_only[27] = [0.0, 0.0, 1.0, -p0[2] - 150.0];

        let mut u_c90_with_c25 = u_c25_only.clone();
        u_c90_with_c25[90] = [1.0, 0.0, 0.0, -p0[0]];
        u_c90_with_c25[91] = [0.0, 1.0, 0.0, -p0[1]];
        u_c90_with_c25[92] = [0.0, 0.0, 1.0, -(p0[2] - 22.0) - 150.0]; // score ~ 0.12 <= 0.30

        st_f.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: p0,
                enabled: true,
            },
            vec![Scene3DInstance {
                model: Arc::new(Scene3DModel {
                    submeshes: Vec::new(),
                    min_y: 0.0,
                    height: 16.0,
                    max_radius: 8.0,
                }),
                world_pos: p0,
                yaw_rad: 0.0,
                scale: 1.0,
                bob_y: 0.0,
                tilt_rad: 0.0,
                shadow_radius: 7.0,
                tint: [1.0, 1.0, 1.0],
                depth_bias: 0.0,
                water_clip_y: None,
            }],
        );
        st_f.begin_list();
        for _ in 0..55 {
            st_f.observe_draw(&u_c25_only, u128::MAX, target);
        }
        st_f.observe_draw(&u_c90_with_c25, u128::MAX, target);
        let cap_adj = st_f
            .captured
            .expect("adjacent P:c86 V:c90 must override 55 hits of non-adjacent V:c25 on Frame 0");
        assert_eq!(cap_adj.proj_slot, 86);
        assert_eq!(cap_adj.view_slot, 90);
        st_f.end_list(1);
        assert_eq!(st_f.last_slots, Some((86, 90, 1)));
    }

    #[test]
    fn matches_depth_buffer_and_color_subrow_strips_for_dof_postproc() {
        let mut st = Scene3DState::default();
        let inst = Scene3DInstance {
            model: Arc::new(Scene3DModel {
                submeshes: Vec::new(),
                min_y: 0.0,
                height: 10.0,
                max_radius: 5.0,
            }),
            world_pos: [100.0, 0.0, 100.0],
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 5.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };
        st.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: [100.0, 0.0, 100.0],
                enabled: true,
            },
            vec![inst],
        );
        st.pending_camera = Some(CapturedCamera {
            proj: [[0.0; 4]; 4],
            view: [[0.0; 4]; 4],
            world_offset: [0.0; 3],
            target: CapturedTarget {
                registers_target_addr: 0x0010_0000,
                registers_depth_addr: 0x0020_0000,
                color_format_reg: 0, // Rgba8 -> 240*400*4 = 384,000 bytes (0x5DC00)
                depth_format_reg: 3, // Depth24Stencil8 -> 384,000 bytes (0x5DC00)
                depth_color_mask_reg: 0x0000_1F61,
                depthmap_enable_reg: 1,
                depth_range_reg: 0,
                depth_near_reg: 0,
                viewport_xy_reg: 0,
                viewport_w_reg: 0,
                viewport_h_reg: 0,
                fb_dims_reg: 0,
                width: 240,
                height: 400,
                viewport: (0.0, 0.0, 240.0, 400.0),
                upside_down: true,
                rotated_90: true,
            },
            score: 0.0,
            hits: 1,
            mode: 1,
            fresh: true,
            proj_slot: 0,
            view_slot: 4,
        });

        // Color sub-row strip mid-framebuffer (e.g. half-buffer DOF blur read) matches both helpers
        assert!(st.pending_matches_target(0x0013_C000));
        assert!(st.pending_matches_texture_addr(0x0013_C000));
        // Depth buffer and depth sub-row strip match texture helper so DOF depth reads flush scene3d
        assert!(!st.pending_matches_target(0x0020_0000));
        assert!(st.pending_matches_texture_addr(0x0020_0000));
        assert!(st.pending_matches_texture_addr(0x0023_C000));
        // Unrelated buffer does not match
        assert!(!st.pending_matches_texture_addr(0x0030_0000));
    }

    #[test]
    fn captures_route4_birdseye_and_telephoto_cameras() {
        // Route 4 hedge-maze bird's-eye camera (`AD[3] sub[6]` 0x08C0: pitch=-81.64 deg, dist=272.5)
        let pitch = (-81.64f32).to_radians();
        let (sp, cp) = pitch.sin_cos();
        let player = [8300.0f32, 0.0, 9600.0];
        let mut u = vec![[0.0f32; 4]; 40];
        u[20] = [0.0, 3.73, 0.0, 0.0];
        u[21] = [-2.24, 0.0, 0.0, 0.0];
        u[22] = [0.0, 0.0, 1.016, 32.0];
        u[23] = [0.0, 0.0, -1.0, 0.0];
        // Right-handed View looking almost straight down onto `player` at eye_z = -272.5
        let r0 = [1.0f32, 0.0, 0.0];
        let r1 = [0.0f32, cp, -sp];
        let r2 = [0.0f32, sp, cp];
        u[10] = [r0[0], r0[1], r0[2], -dot3(r0, player)];
        u[11] = [r1[0], r1[1], r1[2], -dot3(r1, player)];
        u[12] = [r2[0], r2[1], r2[2], -dot3(r2, player) - 272.5];

        let mut st = Scene3DState::default();
        let dummy_inst = Scene3DInstance {
            model: Arc::new(Scene3DModel {
                submeshes: Vec::new(),
                min_y: 0.0,
                height: 16.0,
                max_radius: 8.0,
            }),
            world_pos: player,
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };
        st.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: player,
                enabled: true,
            },
            vec![dummy_inst],
        );
        let target = CapturedTarget {
            registers_target_addr: 0x1800_0000,
            registers_depth_addr: 0x1810_0000,
            color_format_reg: 0,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: true,
        };
        st.observe_draw(&u, u128::MAX, target);
        let cap = st.captured.expect("bird's-eye Route 4 camera must capture cleanly");
        assert_eq!(cap.mode, 1);

        // Ultra-telephoto projection (focal > 32.0) also classifies cleanly
        u[20] = [0.0, 60.0, 0.0, 0.0];
        u[21] = [-36.0, 0.0, 0.0, 0.0];
        st.begin_list();
        st.observe_draw(&u, u128::MAX, target);
        assert!(st.captured.is_some());
    }

    #[test]
    fn locks_lumiose_behind_shoulder_camera_when_feet_clip_bottom_edge() {
        // Behind-the-shoulder Lumiose camera where player feet (y=0) sit below bottom screen edge
        // (eye_y = -21, eye_z = -46 -> with fy=2.4, ndc = 2.4*(-21)/46 = -1.096, rejected!),
        // whereas torso probe (y+12 -> eye_y = -9 -> ndc = -0.470) projects cleanly in-frame.
        let player = [2250.0f32, 0.0, 3600.0];
        let mut u = vec![[0.0f32; 4]; 40];
        u[20] = [0.0, 2.4, 0.0, 0.0];
        u[21] = [-1.44, 0.0, 0.0, 0.0];
        u[22] = [0.0, 0.0, 1.005, 2.0];
        u[23] = [0.0, 0.0, -1.0, 0.0];
        u[10] = [1.0, 0.0, 0.0, -player[0]];
        u[11] = [0.0, 1.0, 0.0, -21.0];
        u[12] = [0.0, 0.0, 1.0, -(player[2] + 46.0)];

        let mut st = Scene3DState::default();
        let dummy_inst = Scene3DInstance {
            model: Arc::new(Scene3DModel {
                submeshes: Vec::new(),
                min_y: 0.0,
                height: 16.0,
                max_radius: 8.0,
            }),
            world_pos: player,
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };
        st.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: player,
                enabled: true,
            },
            vec![dummy_inst],
        );
        let target = CapturedTarget {
            registers_target_addr: 0x1800_0000,
            registers_depth_addr: 0x1810_0000,
            color_format_reg: 0,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: true,
        };
        st.observe_draw(&u, u128::MAX, target);
        let cap = st.captured.expect("Lumiose over-the-shoulder camera must lock via torso probe");
        assert_eq!(cap.mode, 1);
        assert!(cap.score <= 0.70, "expected score <= 0.70, got {}", cap.score);
    }

    #[test]
    fn cutscene_pan_keeps_world_camera_and_rejects_rolled_npc_bone_matrix() {
        let player = [180.0f32, 0.0, 240.0];
        let mut u = vec![[0.0f32; 4]; 40];
        // Adjacent world camera slots 20..24 (Proj) + 24..27 (View)
        u[20] = [0.0, 2.4, 0.0, 0.0];
        u[21] = [-1.44, 0.0, 0.0, 0.0];
        u[22] = [0.0, 0.0, 1.005, 2.0];
        u[23] = [0.0, 0.0, -1.0, 0.0];
        u[24] = [1.0, 0.0, 0.0, -180.0];
        u[25] = [0.0, 0.8, 0.6, -144.0];
        u[26] = [0.0, -0.6, 0.8, -342.0];

        // Rolled / upside-down NPC bone ModelView matrix must be rejected by is_orthonormal_view
        let mut upside_down = u[24..27].to_vec();
        upside_down[1] = [0.0, -0.8, 0.6, -10.0];
        assert!(!is_orthonormal_view(&upside_down));
        let mut rolled = u[24..27].to_vec();
        rolled[0] = [0.6, 0.8, 0.0, -10.0];
        rolled[1] = [-0.8, 0.6, 0.0, -10.0];
        assert!(!is_orthonormal_view(&rolled));

        let mut st = Scene3DState::default();
        let dummy_inst = Scene3DInstance {
            model: Arc::new(Scene3DModel {
                submeshes: Vec::new(),
                min_y: 0.0,
                height: 16.0,
                max_radius: 8.0,
            }),
            world_pos: player,
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };
        let target = CapturedTarget {
            registers_target_addr: 0x1800_0000,
            registers_depth_addr: 0x1810_0000,
            color_format_reg: 0,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: true,
        };
        // Frame 1: initial lock on world camera (20, 24)
        st.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: player,
                enabled: true,
            },
            vec![dummy_inst.clone()],
        );
        st.observe_draw(&u, u128::MAX, target);
        st.end_list(1);
        assert!(st.stats.locked);
        assert!(st.stats.player_in_view);

        // Frame 2: cutscene pans camera +350 units away so player is off-screen, while a stray
        // non-adjacent upright matrix sits at slot 4..7. Adjacent world camera (20, 24) stays locked!
        u[4] = [1.0, 0.0, 0.0, -180.0];
        u[5] = [0.0, 0.8, 0.6, -144.0];
        u[6] = [0.0, -0.6, 0.8, -342.0];
        u[24] = [1.0, 0.0, 0.0, -530.0]; // panned X far from player=180
        st.on_frame_begin(
            Scene3DCameraHint {
                player_world_pos: player,
                enabled: true,
            },
            vec![dummy_inst],
        );
        st.begin_list();
        for _ in 0..4 {
            st.observe_draw(&u, u128::MAX, target);
        }
        st.end_list(1);
        assert!(st.stats.locked);
        assert_eq!(st.stats.last_view_slot, 24);
        assert!(!st.stats.player_in_view);
    }

    #[test]
    fn panoramic_zoomed_out_camera_stays_locked_while_player_runs_near_bottom_edge() {
        // Parfum Palace front-lawn zoomed-out camera: stationary/slow adjacent P:c86 + V:c90
        // keeps player near bottom edge (ndc_y ~ -0.84) & sweeping horizontally (ndc_x ~ -0.45..+0.45)
        // for score ~ 0.65..0.95 (> 0.70 old threshold) while player moves > 30 units.
        let mut st = Scene3DState::default();
        let cam_center = [1000.0f32, 0.0, 1000.0];
        let cam_z_dist = 300.0f32;
        let fy = 2.4f32;
        let fx = 1.44f32;
        let player_y = 0.0f32;
        let cam_eye_offset_y = 105.0f32;

        let inst = Scene3DInstance {
            model: Arc::new(Scene3DModel {
                submeshes: Vec::new(),
                min_y: 0.0,
                height: 16.0,
                max_radius: 8.0,
            }),
            world_pos: cam_center,
            yaw_rad: 0.0,
            scale: 1.0,
            bob_y: 0.0,
            tilt_rad: 0.0,
            shadow_radius: 7.0,
            tint: [1.0, 1.0, 1.0],
            depth_bias: 0.0,
            water_clip_y: None,
        };
        let target = CapturedTarget {
            registers_target_addr: 0x1800_0000,
            registers_depth_addr: 0x1810_0000,
            color_format_reg: 0,
            depth_format_reg: 3,
            depth_color_mask_reg: 0x0000_1F61,
            depthmap_enable_reg: 1,
            depth_range_reg: 0,
            depth_near_reg: 0,
            viewport_xy_reg: 0,
            viewport_w_reg: 0,
            viewport_h_reg: 0,
            fb_dims_reg: 0,
            width: 240,
            height: 400,
            viewport: (0.0, 0.0, 240.0, 400.0),
            upside_down: true,
            rotated_90: true,
        };

        for step in 0..8usize {
            let p_cur = [
                cam_center[0] - 90.0 + (step as f32) * 24.0,
                player_y,
                cam_center[2],
            ];
            let mut u = vec![[0.0f32; 4]; 96];
            u[86] = [0.0, fy, 0.0, 0.0];
            u[87] = [-fx, 0.0, 0.0, 0.0];
            u[88] = [0.0, 0.0, 1.005, 2.0];
            u[89] = [0.0, 0.0, -1.0, 0.0];
            // Stray non-adjacent matrix V:c4 closer to player
            u[4] = [1.0, 0.0, 0.0, -p_cur[0]];
            u[5] = [0.0, 1.0, 0.0, -(player_y + 10.0)];
            u[6] = [0.0, 0.0, 1.0, -(p_cur[2] + 150.0)];
            // Stationary adjacent panoramic camera P:c86 + V:c90
            u[90] = [1.0, 0.0, 0.0, -cam_center[0]];
            u[91] = [0.0, 1.0, 0.0, -cam_eye_offset_y];
            u[92] = [0.0, 0.0, 1.0, -(cam_center[2] + cam_z_dist)];

            st.on_frame_begin(
                Scene3DCameraHint {
                    player_world_pos: p_cur,
                    enabled: true,
                },
                vec![inst.clone()],
            );
            st.begin_list();
            for _ in 0..10 {
                st.observe_draw(&u, (0b111u128 << 90) | (0b111u128 << 4), target);
            }
            let cap = st
                .captured
                .expect("zoomed-out panoramic V:c90 must remain captured across player run");
            assert_eq!(cap.view_slot, 90, "step {step} flickered off panoramic V:c90");
            st.end_list(1);
            assert!(st.stats.locked);
            assert!(st.stats.player_in_view);
            assert!(
                st.frozen_slots.is_empty(),
                "adjacent panoramic camera must never enter frozen_slots (step {step})"
            );
            st.on_buffer_presented(target.registers_target_addr, true);
        }
    }
}
