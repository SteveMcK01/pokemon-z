//! Direct ARM32 runtime hooks for Pokémon X/Y New Game Intro screens:
//! - `DllLangSelect.cro` (Screen 29: Language Select)
//! - `DllIntro.cro` (Screen 30: Trainer Gender & Appearance Select)
//! - `DllPoke3Select.cro` (Screen 31: Starter Pokémon Selection)
//!
//! Each hook scans the live CRO `.text` segment for verified unique ARM32 signatures,
//! places a position-independent ARMv6K trampoline + 32-byte mailbox in the trailing
//! `.text` zero cave before `seg[1]`, and publishes live state to the Android UI via JNI.

#![allow(dead_code)]

use crate::pokexy_battle_hook::{encode_arm_branch, encode_arm_cond_branch};
use crate::pokexy_patches::read_mapped_cro_prefix;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use zakuro_core::memory::Memory;
use zakuro_core::System;

const CRO_MAGIC: u32 = 0x304F_5243; // "CRO0"
const MAILBOX_SIZE: usize = 0x20;
const STALE_HB_THRESHOLD: u8 = 12;

// Mailbox offsets (bytes relative to `mailbox_addr`):
const MB_HEARTBEAT: u32 = 0x00;
const MB_CMD: u32 = 0x04;
const MB_ARG0: u32 = 0x08;
const MB_ACK_SEQ: u32 = 0x0C;
const MB_WORK_PTR: u32 = 0x10;
const MB_CUR_STATE: u32 = 0x14;
const MB_EXTRA: u32 = 0x18;

// Shared cave sizes (must fit within each CRO's verified trailing .text zero cave):
// DllLangSelect cave: 824 bytes; we use 0x100 (0xE0 code + 0x20 mailbox).
const LANG_CAVE_CODE_SIZE: usize = 0xE0;
const LANG_TOTAL_CAVE: usize = LANG_CAVE_CODE_SIZE + MAILBOX_SIZE;

// DllIntro cave: 3,384 bytes; we use 0x1E0 (0x1C0 code + 0x20 mailbox).
const INTRO_CAVE_CODE_SIZE: usize = 0x1C0;
const INTRO_TOTAL_CAVE: usize = INTRO_CAVE_CODE_SIZE + MAILBOX_SIZE;

// DllPoke3Select cave: 2,048 bytes; we use 0x100 (0xE0 code + 0x20 mailbox).
const POKE3_CAVE_CODE_SIZE: usize = 0xE0;
const POKE3_TOTAL_CAVE: usize = POKE3_CAVE_CODE_SIZE + MAILBOX_SIZE;

// ── DllLangSelect.cro constants & signatures ────────────────────────────────
const LANG_HOOK_OFFSET: usize = 0x10; // `ldr r5, [r4, #0x18]`
const LANG_DISPLACED_INSN: u32 = 0xE594_5018;
const LANG_CMD_SELECT: u32 = 1;

const LANG_UPDATE_SIG: [(u32, u32); 9] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xE590_4024, 0xFFFF_FFFF), // ldr r4, [r0, #0x24]
    (0xE59F_0000, 0xFFFF_F000), // ldr r0, [pc, #imm]
    (0xE594_100C, 0xFFFF_FFFF), // ldr r1, [r4, #0xc]  (cur_state)
    (LANG_DISPLACED_INSN, 0xFFFF_FFFF), // ldr r5, [r4, #0x18] <-- HOOK SITE
    (0xE080_1181, 0xFFFF_FFFF), // add r1, r0, r1, lsl #3
    (0xE591_0004, 0xFFFF_FFFF), // ldr r0, [r1, #0x4]
    (0xE591_1000, 0xFFFF_FFFF), // ldr r1, [r1]
    (0xE310_0001, 0xFFFF_FFFF), // tst r0, #1
];

// ── DllIntro.cro constants & signatures ─────────────────────────────────────
const INTRO_HOOK_OFFSET: usize = 0x1C; // `ldr r0, [r4, #0x24]`
const INTRO_DISPLACED_INSN: u32 = 0xE594_0024;
const INTRO_CMD_PREVIEW_GENDER: u32 = 1;
const INTRO_CMD_CONFIRM_GENDER: u32 = 2;
const INTRO_CMD_PREVIEW_SKIN: u32 = 3;
const INTRO_CMD_CONFIRM_SKIN: u32 = 4;
const INTRO_CMD_BACK_TO_GENDER: u32 = 5;

const INTRO_UPDATE_SIG: [(u32, u32); 11] = [
    (0xE92D_40F0, 0xFFFF_FFFF), // push {r4, r5, r6, r7, lr}
    (0xE1A0_6001, 0xFFFF_FFFF), // mov r6, r1
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (0xED2D_8B02, 0xFFFF_FFFF), // vpush {d8}
    (0xE24D_D014, 0xFFFF_FFFF), // sub sp, sp, #20
    (0xED90_0A0A, 0xFFFF_FFFF), // vldr s0, [r0, #0x28]
    (0xEB00_0000, 0xFF00_0000), // bl <timer_update>
    (INTRO_DISPLACED_INSN, 0xFFFF_FFFF), // ldr r0, [r4, #0x24] <-- HOOK SITE
    (0xE3A0_5000, 0xFFFF_FFFF), // mov r5, #0
    (0xE350_0028, 0xFFFF_FFFF), // cmp r0, #40
    (0x379F_F100, 0xFFFF_FFFF), // ldrlo pc, [pc, r0, lsl #2]
];

const INTRO_2D_SET_ANIM_SIG: [(u32, u32); 6] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xE351_0027, 0xFFFF_FFFF), // cmp r1, #39
    (0xE24D_D0D8, 0xFFFF_FFFF), // sub sp, sp, #216
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (0x379F_F101, 0xFFFF_FFFF), // ldrlo pc, [pc, r1, lsl #2]
    (0xEA00_0000, 0xFF00_0000), // b <exit>
];

// ── DllPoke3Select.cro constants & signatures ───────────────────────────────
const POKE3_HOOK_OFFSET: usize = 0x10; // `mov r5, #0`
const POKE3_DISPLACED_INSN: u32 = 0xE3A0_5000;
const POKE3_CMD_SELECT: u32 = 1;

const POKE3_UPDATE_SIG: [(u32, u32); 8] = [
    (0xE92D_4030, 0xFFFF_FFFF), // push {r4, r5, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (0xE590_0004, 0xFFFF_FFFF), // ldr r0, [r0, #0x4]
    (0xE24D_D014, 0xFFFF_FFFF), // sub sp, sp, #20
    (POKE3_DISPLACED_INSN, 0xFFFF_FFFF), // mov r5, #0 <-- HOOK SITE
    (0xE350_0009, 0xFFFF_FFFF), // cmp r0, #9
    (0x379F_F100, 0xFFFF_FFFF), // ldrlo pc, [pc, r0, lsl #2]
    (0xEA00_0000, 0xFF00_0000), // b <exit>
];

const POKE3_ON_SELECT_SIG: [(u32, u32); 8] = [
    (0xE92D_41F0, 0xFFFF_FFFF), // push {r4, r5, r6, r7, r8, lr}
    (0xE1A0_4001, 0xFFFF_FFFF), // mov r4, r1
    (0xE1A0_6000, 0xFFFF_FFFF), // mov r6, r0
    (0xEB00_0000, 0xFF00_0000), // bl GetGameData
    (0xE590_001C, 0xFFFF_FFFF), // ldr r0, [r0, #0x1c]
    (0xE596_5040, 0xFFFF_FFFF), // ldr r5, [r6, #0x40]
    (0xE354_0003, 0xFFFF_FFFF), // cmp r4, #3
    (0xE590_0000, 0xFFFF_FFFF), // ldr r0, [r0]
];

// ── Shared state & command bridge ───────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct IntroSnapshot {
    pub lang_cro_loaded: bool,
    pub lang_active: bool,
    pub lang_session_id: u32,
    pub lang_state: u32,
    pub intro_active: bool,
    pub intro_session_id: u32,
    pub intro_state: u32,
    pub gender: u32,
    pub skin: u32,
    pub starter_active: bool,
    pub starter_session_id: u32,
    pub starter_trio: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingIntroCmd {
    LangSelect(u32),
    IntroGender { gender: u32, confirm: bool },
    IntroSkin { skin: u32, confirm: bool },
    IntroBack,
    StarterSelect(u32),
}

struct SharedIntroBridge {
    snapshot: IntroSnapshot,
    pending_cmds: VecDeque<PendingIntroCmd>,
}

impl Default for SharedIntroBridge {
    fn default() -> Self {
        Self {
            snapshot: IntroSnapshot::default(),
            pending_cmds: VecDeque::new(),
        }
    }
}

static INTRO_BRIDGE: Mutex<Option<SharedIntroBridge>> = Mutex::new(None);
static LANG_OVERLAY_CLAIMING: AtomicBool = AtomicBool::new(false);
static STARTER_OVERLAY_CLAIMING: AtomicBool = AtomicBool::new(false);

pub fn is_lang_overlay_claiming_screen() -> bool {
    LANG_OVERLAY_CLAIMING.load(Ordering::Acquire)
}

pub fn is_starter_overlay_claiming_screen() -> bool {
    STARTER_OVERLAY_CLAIMING.load(Ordering::Acquire)
}

#[cfg(test)]
pub fn set_overlay_claiming_for_test(lang: bool, starter: bool) {
    LANG_OVERLAY_CLAIMING.store(lang, Ordering::Release);
    STARTER_OVERLAY_CLAIMING.store(starter, Ordering::Release);
}

fn publish_snapshot(snap: IntroSnapshot) {
    if let Ok(mut guard) = INTRO_BRIDGE.lock() {
        let state = guard.get_or_insert_with(SharedIntroBridge::default);
        state.snapshot = snap;
    }
}

fn push_cmd(cmd: PendingIntroCmd) {
    if let Ok(mut guard) = INTRO_BRIDGE.lock() {
        let state = guard.get_or_insert_with(SharedIntroBridge::default);
        if state.pending_cmds.len() < 8 {
            state.pending_cmds.push_back(cmd);
        }
    }
}

fn pop_cmd() -> Option<PendingIntroCmd> {
    INTRO_BRIDGE
        .lock()
        .ok()
        .and_then(|mut g| g.as_mut().and_then(|s| s.pending_cmds.pop_front()))
}

pub fn reset_intro_state() {
    LANG_OVERLAY_CLAIMING.store(false, Ordering::Release);
    STARTER_OVERLAY_CLAIMING.store(false, Ordering::Release);
    if let Ok(mut guard) = INTRO_BRIDGE.lock() {
        if let Some(state) = guard.as_mut() {
            state.snapshot = IntroSnapshot::default();
            state.pending_cmds.clear();
        }
    }
}

pub fn intro_step_code() -> u8 {
    INTRO_BRIDGE
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|s| {
                if !s.snapshot.intro_active {
                    0
                } else {
                    (s.snapshot.intro_state.min(254) as u8).saturating_add(1)
                }
            })
        })
        .unwrap_or(0)
}

pub fn intro_state_json() -> String {
    let snap = INTRO_BRIDGE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.snapshot.clone()))
        .unwrap_or_default();
    serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_owned())
}

pub fn request_lang_select(lang_id: u32) {
    push_cmd(PendingIntroCmd::LangSelect(lang_id));
}

pub fn request_intro_gender(gender: u32, confirm: bool) {
    push_cmd(PendingIntroCmd::IntroGender {
        gender: gender & 1,
        confirm,
    });
}

pub fn request_intro_skin(skin: u32, confirm: bool) {
    push_cmd(PendingIntroCmd::IntroSkin {
        skin: skin.min(2),
        confirm,
    });
}

pub fn request_intro_back() {
    push_cmd(PendingIntroCmd::IntroBack);
}

pub fn request_starter_select(idx: u32) {
    push_cmd(PendingIntroCmd::StarterSelect(idx.min(2)));
}

// ── Binary helpers ──────────────────────────────────────────────────────────

const fn align_up(v: usize, align: usize) -> usize {
    (v + (align - 1)) & !(align - 1)
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let b = buf.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_u32_mem(mem: &mut Memory, addr: u32) -> Option<u32> {
    if !mem.is_readable(addr, 4) {
        return None;
    }
    let mut b = [0u8; 4];
    mem.read_bytes(addr, &mut b);
    Some(u32::from_le_bytes(b))
}

fn find_masked_sig(buf: &[u8], start: usize, end: usize, sig: &[(u32, u32)]) -> Option<usize> {
    let byte_len = sig.len() * 4;
    if start > end || end > buf.len() || end - start < byte_len {
        return None;
    }
    let last = end - byte_len;
    for off in (start..=last).step_by(4) {
        let mut matched = true;
        for (i, &(expected, mask)) in sig.iter().enumerate() {
            let Some(word) = read_u32_le(buf, off + i * 4) else {
                matched = false;
                break;
            };
            if (word & mask) != (expected & mask) {
                matched = false;
                break;
            }
        }
        if matched {
            return Some(off);
        }
    }
    None
}

fn cro_text_and_cave(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
    total_cave_bytes: usize,
) -> Result<(usize, usize, usize), &'static str> {
    if cro_buf.len() < 0x180 || read_u32_le(cro_buf, 0x80) != Some(CRO_MAGIC) {
        return Err("bad-cro");
    }
    let code_field = read_u32_le(cro_buf, 0xB0).ok_or("bad-cro")?;
    let code_size = read_u32_le(cro_buf, 0xB4).ok_or("bad-cro")? as usize;
    let code_rel = code_field.checked_sub(cro_base).unwrap_or(code_field) as usize;
    let code_end = code_rel.checked_add(code_size).ok_or("bad-cro")?;
    if code_size < 0x100 || code_end > cro_buf.len() {
        return Err("bad-cro");
    }

    let mut text_limit = seg1_addr
        .and_then(|a| a.checked_sub(cro_base))
        .map(|d| d as usize)
        .filter(|&d| d > code_rel && d <= cro_buf.len());

    if text_limit.is_none() {
        if let (Some(seg_tbl_field), Some(seg_num)) =
            (read_u32_le(cro_buf, 0xC8), read_u32_le(cro_buf, 0xCC))
        {
            if seg_num >= 2 {
                let seg_tbl_rel = seg_tbl_field
                    .checked_sub(cro_base)
                    .unwrap_or(seg_tbl_field) as usize;
                if let Some(seg1_field) = seg_tbl_rel
                    .checked_add(12)
                    .and_then(|o| read_u32_le(cro_buf, o))
                {
                    let seg1_rel = seg1_field.checked_sub(cro_base).unwrap_or(seg1_field) as usize;
                    if seg1_rel > code_rel && seg1_rel <= cro_buf.len() {
                        text_limit = Some(seg1_rel);
                    }
                }
            }
        }
    }

    let text_limit = text_limit.unwrap_or(code_end).min(cro_buf.len());
    if text_limit <= code_rel {
        return Err("bad-cro");
    }

    let scan_floor = text_limit.saturating_sub(0x1000).max(code_rel);
    let mut last_nz = scan_floor.saturating_sub(1);
    let mut idx = text_limit;
    while idx > scan_floor {
        idx -= 1;
        if cro_buf[idx] != 0 {
            last_nz = idx;
            break;
        }
    }
    let cave_rel = align_up(last_nz + 1, 0x20);
    if cave_rel + total_cave_bytes > text_limit
        || !cro_buf[cave_rel..cave_rel + total_cave_bytes]
            .iter()
            .all(|&b| b == 0)
    {
        return Err("no-cave");
    }

    Ok((code_rel, text_limit, cave_rel))
}

fn encode_ldr_pc(rd: u32, cur_addr: u32, lit_addr: u32) -> Option<u32> {
    let pc = cur_addr.wrapping_add(8);
    let diff = lit_addr as i64 - pc as i64;
    if diff < 0 || diff >= 4096 || (diff & 3) != 0 {
        return None;
    }
    Some(0xE59F_0000 | ((rd & 0xF) << 12) | (diff as u32))
}

fn write_u32_slice(mem: &mut Memory, base_addr: u32, words: &[u32]) -> bool {
    let mut ok = true;
    for (i, &w) in words.iter().enumerate() {
        ok &= mem.write32_privileged(base_addr.wrapping_add((i * 4) as u32), w);
    }
    ok
}

fn zero_range(mem: &mut Memory, base_addr: u32, bytes: usize) -> bool {
    let mut ok = true;
    for off in (0..bytes).step_by(4) {
        ok &= mem.write32_privileged(base_addr.wrapping_add(off as u32), 0);
    }
    ok
}

// ── 1. DllLangSelect.cro Scanner & Trampoline (Screen 29) ───────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LangHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

pub fn scan_dlllangselect_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<LangHookSites, &'static str> {
    let (code_rel, text_limit, cave_rel) =
        cro_text_and_cave(cro_base, cro_buf, seg1_addr, LANG_TOTAL_CAVE)?;
    let upd_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &LANG_UPDATE_SIG).ok_or("sig-lang")?;
    let hook_addr = cro_base.wrapping_add((upd_rel + LANG_HOOK_OFFSET) as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    Ok(LangHookSites {
        hook_addr,
        resume_addr: hook_addr.wrapping_add(4),
        cave_addr,
        mailbox_addr: cave_addr.wrapping_add(LANG_CAVE_CODE_SIZE as u32),
    })
}

pub fn build_lang_trampoline(sites: &LangHookSites) -> Option<Vec<u32>> {
    let mut w = Vec::<u32>::new();
    let emit = |w: &mut Vec<u32>, insn: u32| -> usize {
        let idx = w.len();
        w.push(insn);
        idx
    };
    let addr_at = |idx: usize| sites.cave_addr.wrapping_add((idx * 4) as u32);

    // Registers live on entry: r0 = state_table, r1 = cur_state, r4 = MainWork*.
    emit(&mut w, 0xE92D_000F); // push {r0, r1, r2, r3}
    let ldr_mb = emit(&mut w, 0xE1A0_0000); // ldr r2, [pc, #lit_mb]
    emit(&mut w, 0xE592_3000); // ldr r3, [r2, #0]
    emit(&mut w, 0xE283_3001); // add r3, r3, #1
    emit(&mut w, 0xE582_3000); // str r3, [r2, #0]
    emit(&mut w, 0xE582_4010); // str r4, [r2, #0x10] (work_ptr)
    emit(&mut w, 0xE582_1014); // str r1, [r2, #0x14] (cur_state)
    emit(&mut w, 0xE594_0000); // ldr r0, [r4, #0] (param_ptr)
    emit(&mut w, 0xE582_0018); // str r0, [r2, #0x18]

    emit(&mut w, 0xE592_3004); // ldr r3, [r2, #0x04] (cmd)
    emit(&mut w, 0xE353_0001); // cmp r3, #1
    let bne_norm1 = emit(&mut w, 0x1A00_0000); // bne normal

    emit(&mut w, 0xE351_0009); // cmp r1, #9
    emit(&mut w, 0x1351_000A); // cmpne r1, #10
    let bne_norm2 = emit(&mut w, 0x1A00_0000); // bne normal

    emit(&mut w, 0xE350_0000); // cmp r0, #0 (param != null)
    let beq_norm3 = emit(&mut w, 0x0A00_0000); // beq normal

    emit(&mut w, 0xE592_3008); // ldr r3, [r2, #0x08] (lang_id)
    emit(&mut w, 0xE353_0000); // cmp r3, #0
    let beq_norm4 = emit(&mut w, 0x0A00_0000); // beq normal

    // param->selected_lang = lang_id;
    // work->after_cleanup_state ([r4, #0x10]) = 11 (PROC_RES_FINISH after state[1]);
    // work->cur_state ([r4, #0x0c]) = 1 (state[1] = full 2D/heap teardown);
    // overwrite saved r1 on stack ([sp, #4]) = 1 so pop at normal_idx dispatches state[1]!
    emit(&mut w, 0xE5C0_3003); // strb r3, [r0, #3]
    emit(&mut w, 0xE3A0_300B); // mov r3, #11
    emit(&mut w, 0xE584_3010); // str r3, [r4, #0x10]
    emit(&mut w, 0xE3A0_3001); // mov r3, #1
    emit(&mut w, 0xE584_300C); // str r3, [r4, #0x0c]
    emit(&mut w, 0xE58D_3004); // str r3, [sp, #4]
    emit(&mut w, 0xE3A0_3000); // mov r3, #0
    emit(&mut w, 0xE582_3004); // str r3, [r2, #0x04]
    emit(&mut w, 0xE592_300C); // ldr r3, [r2, #0x0c]
    emit(&mut w, 0xE283_3001); // add r3, r3, #1
    emit(&mut w, 0xE582_300C); // str r3, [r2, #0x0c]
    // Fall through to normal_idx: pop {r0..r3} (r1 == 1), ldr r5, [r4, #0x18], b resume_addr

    let normal_idx = w.len();
    emit(&mut w, 0xE8BD_000F); // pop {r0, r1, r2, r3}
    emit(&mut w, LANG_DISPLACED_INSN); // ldr r5, [r4, #0x18]
    let b_ret = emit(&mut w, 0xEA00_0000); // b resume_addr

    let lit_mb = w.len();
    emit(&mut w, sites.mailbox_addr);

    w[ldr_mb] = encode_ldr_pc(2, addr_at(ldr_mb), addr_at(lit_mb))?;
    w[bne_norm1] = encode_arm_cond_branch(0x1, addr_at(bne_norm1), addr_at(normal_idx))?;
    w[bne_norm2] = encode_arm_cond_branch(0x1, addr_at(bne_norm2), addr_at(normal_idx))?;
    w[beq_norm3] = encode_arm_cond_branch(0x0, addr_at(beq_norm3), addr_at(normal_idx))?;
    w[beq_norm4] = encode_arm_cond_branch(0x0, addr_at(beq_norm4), addr_at(normal_idx))?;
    w[b_ret] = encode_arm_branch(addr_at(b_ret), sites.resume_addr, false)?;

    if w.len() * 4 > LANG_CAVE_CODE_SIZE {
        return None;
    }
    Some(w)
}

// ── 2. DllIntro.cro Scanner & Trampoline (Screen 30) ────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntroHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub set_anim_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

pub fn scan_dllintro_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<IntroHookSites, &'static str> {
    let (code_rel, text_limit, cave_rel) =
        cro_text_and_cave(cro_base, cro_buf, seg1_addr, INTRO_TOTAL_CAVE)?;
    let upd_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &INTRO_UPDATE_SIG).ok_or("sig-intro-upd")?;
    let anim_rel = find_masked_sig(cro_buf, code_rel, text_limit, &INTRO_2D_SET_ANIM_SIG)
        .ok_or("sig-intro-anim")?;
    let hook_addr = cro_base.wrapping_add((upd_rel + INTRO_HOOK_OFFSET) as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    Ok(IntroHookSites {
        hook_addr,
        resume_addr: hook_addr.wrapping_add(4),
        set_anim_addr: cro_base.wrapping_add(anim_rel as u32),
        cave_addr,
        mailbox_addr: cave_addr.wrapping_add(INTRO_CAVE_CODE_SIZE as u32),
    })
}

pub fn build_intro_trampoline(sites: &IntroHookSites) -> Option<Vec<u32>> {
    let mut w = Vec::<u32>::new();
    let emit = |w: &mut Vec<u32>, insn: u32| -> usize {
        let idx = w.len();
        w.push(insn);
        idx
    };
    let addr_at = |idx: usize| sites.cave_addr.wrapping_add((idx * 4) as u32);

    // 6-reg push preserves 8-byte SP alignment across BL Intro2d_SetAnim.
    emit(&mut w, 0xE92D_502E); // push {r1, r2, r3, r5, r12, lr}
    let ldr_mb = emit(&mut w, 0xE1A0_0000); // ldr r5, [pc, #lit_mb]
    emit(&mut w, 0xE595_1000); // ldr r1, [r5, #0]
    emit(&mut w, 0xE281_1001); // add r1, r1, #1
    emit(&mut w, 0xE585_1000); // str r1, [r5, #0]
    emit(&mut w, 0xE585_4010); // str r4, [r5, #0x10] (work_ptr)
    emit(&mut w, INTRO_DISPLACED_INSN); // ldr r0, [r4, #0x24] (cur_state)
    emit(&mut w, 0xE585_0014); // str r0, [r5, #0x14]
    emit(&mut w, 0xE5D4_103D); // ldrb r1, [r4, #0x3d] (gender)
    emit(&mut w, 0xE594_2040); // ldr r2, [r4, #0x40] (skin)
    emit(&mut w, 0xE202_20FF); // and r2, r2, #0xff
    emit(&mut w, 0xE181_1402); // orr r1, r1, r2, lsl #8
    emit(&mut w, 0xE585_1018); // str r1, [r5, #0x18]

    emit(&mut w, 0xE595_3004); // ldr r3, [r5, #0x04] (cmd)
    emit(&mut w, 0xE353_0000); // cmp r3, #0
    let beq_done = emit(&mut w, 0x0A00_0000); // beq done

    emit(&mut w, 0xE353_0001); // cmp r3, #1 (preview gender)
    let beq_c1 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE353_0002); // cmp r3, #2 (confirm gender)
    let beq_c2 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE353_0003); // cmp r3, #3 (preview skin)
    let beq_c3 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE353_0004); // cmp r3, #4 (confirm skin)
    let beq_c4 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE353_0005); // cmp r3, #5 (back to gender)
    let beq_c5 = emit(&mut w, 0x0A00_0000);
    let b_ack_unk = emit(&mut w, 0xEA00_0000); // b ack

    // cmd 1: preview gender (only when cur_state == 13)
    let c1_idx = w.len();
    emit(&mut w, 0xE350_000D); // cmp r0, #13
    let bne_ack1 = emit(&mut w, 0x1A00_0000);
    emit(&mut w, 0xE595_1008); // ldr r1, [r5, #0x08]
    emit(&mut w, 0xE201_1001); // and r1, r1, #1
    emit(&mut w, 0xE5C4_103D); // strb r1, [r4, #0x3d]
    emit(&mut w, 0xE594_0020); // ldr r0, [r4, #0x20]
    emit(&mut w, 0xE281_100D); // add r1, r1, #13
    let bl_anim_c1 = emit(&mut w, 0xEB00_0000); // bl set_anim
    let b_ack1 = emit(&mut w, 0xEA00_0000);

    // cmd 2: confirm gender (only when cur_state == 13)
    let c2_idx = w.len();
    emit(&mut w, 0xE350_000D); // cmp r0, #13
    let bne_ack2 = emit(&mut w, 0x1A00_0000);
    emit(&mut w, 0xE595_1008); // ldr r1, [r5, #0x08]
    emit(&mut w, 0xE201_1001); // and r1, r1, #1
    emit(&mut w, 0xE5C4_103D); // strb r1, [r4, #0x3d]
    emit(&mut w, 0xE594_0020); // ldr r0, [r4, #0x20]
    emit(&mut w, 0xE281_100D); // add r1, r1, #13
    let bl_anim_c2 = emit(&mut w, 0xEB00_0000); // bl set_anim
    emit(&mut w, 0xE3A0_0000); // mov r0, #0
    emit(&mut w, 0xE5C4_0034); // strb r0, [r4, #0x34]
    emit(&mut w, 0xE584_002C); // str r0, [r4, #0x2c] (0.0f)
    emit(&mut w, 0xE584_0030); // str r0, [r4, #0x30] (0.0f)
    emit(&mut w, 0xE3A0_000E); // mov r0, #14
    emit(&mut w, 0xE584_0024); // str r0, [r4, #0x24]
    let b_ack2 = emit(&mut w, 0xEA00_0000);

    // cmd 3: preview skin (only when cur_state == 16)
    let c3_idx = w.len();
    emit(&mut w, 0xE350_0010); // cmp r0, #16
    let bne_ack3 = emit(&mut w, 0x1A00_0000);
    emit(&mut w, 0xE595_1008); // ldr r1, [r5, #0x08]
    emit(&mut w, 0xE351_0002); // cmp r1, #2
    emit(&mut w, 0x83A0_1002); // movhi r1, #2
    emit(&mut w, 0xE584_1040); // str r1, [r4, #0x40]
    emit(&mut w, 0xE594_0020); // ldr r0, [r4, #0x20]
    emit(&mut w, 0xE281_1011); // add r1, r1, #17
    let bl_anim_c3 = emit(&mut w, 0xEB00_0000); // bl set_anim
    let b_ack3 = emit(&mut w, 0xEA00_0000);

    // cmd 4: confirm skin (only when cur_state == 16)
    let c4_idx = w.len();
    emit(&mut w, 0xE350_0010); // cmp r0, #16
    let bne_ack4 = emit(&mut w, 0x1A00_0000);
    emit(&mut w, 0xE595_1008); // ldr r1, [r5, #0x08]
    emit(&mut w, 0xE351_0002); // cmp r1, #2
    emit(&mut w, 0x83A0_1002); // movhi r1, #2
    emit(&mut w, 0xE584_1040); // str r1, [r4, #0x40]
    emit(&mut w, 0xE594_0020); // ldr r0, [r4, #0x20]
    emit(&mut w, 0xE281_1011); // add r1, r1, #17
    let bl_anim_c4a = emit(&mut w, 0xEB00_0000); // bl set_anim
    emit(&mut w, 0xE594_0020); // ldr r0, [r4, #0x20]
    emit(&mut w, 0xE3A0_1014); // mov r1, #20
    let bl_anim_c4b = emit(&mut w, 0xEB00_0000); // bl set_anim
    emit(&mut w, 0xE3A0_0000); // mov r0, #0
    emit(&mut w, 0xE5C4_0034); // strb r0, [r4, #0x34]
    emit(&mut w, 0xE584_002C); // str r0, [r4, #0x2c]
    emit(&mut w, 0xE584_0030); // str r0, [r4, #0x30]
    emit(&mut w, 0xE3A0_0011); // mov r0, #17
    emit(&mut w, 0xE584_0024); // str r0, [r4, #0x24]
    let b_ack4 = emit(&mut w, 0xEA00_0000);

    // cmd 5: back to gender select (only when cur_state == 16)
    let c5_idx = w.len();
    emit(&mut w, 0xE350_0010); // cmp r0, #16
    let bne_ack5 = emit(&mut w, 0x1A00_0000);
    emit(&mut w, 0xE594_0020); // ldr r0, [r4, #0x20]
    emit(&mut w, 0xE3A0_1010); // mov r1, #16
    let bl_anim_c5a = emit(&mut w, 0xEB00_0000); // bl set_anim
    emit(&mut w, 0xE594_0020); // ldr r0, [r4, #0x20]
    emit(&mut w, 0xE3A0_1015); // mov r1, #21
    let bl_anim_c5b = emit(&mut w, 0xEB00_0000); // bl set_anim
    emit(&mut w, 0xE3A0_0000); // mov r0, #0
    emit(&mut w, 0xE5C4_0034); // strb r0, [r4, #0x34]
    emit(&mut w, 0xE584_002C); // str r0, [r4, #0x2c]
    emit(&mut w, 0xE584_0030); // str r0, [r4, #0x30]
    emit(&mut w, 0xE3A0_0012); // mov r0, #18
    emit(&mut w, 0xE584_0024); // str r0, [r4, #0x24]

    let ack_idx = w.len();
    emit(&mut w, 0xE3A0_0000); // mov r0, #0
    emit(&mut w, 0xE585_0004); // str r0, [r5, #0x04] (cmd = 0)
    emit(&mut w, 0xE595_100C); // ldr r1, [r5, #0x0c]
    emit(&mut w, 0xE281_1001); // add r1, r1, #1
    emit(&mut w, 0xE585_100C); // str r1, [r5, #0x0c]

    let done_idx = w.len();
    emit(&mut w, 0xE8BD_502E); // pop {r1, r2, r3, r5, r12, lr}
    emit(&mut w, INTRO_DISPLACED_INSN); // ldr r0, [r4, #0x24] (reload possibly-updated cur_state)
    let b_ret = emit(&mut w, 0xEA00_0000); // b resume_addr

    let lit_mb = w.len();
    emit(&mut w, sites.mailbox_addr);

    w[ldr_mb] = encode_ldr_pc(5, addr_at(ldr_mb), addr_at(lit_mb))?;
    w[beq_done] = encode_arm_cond_branch(0x0, addr_at(beq_done), addr_at(done_idx))?;
    w[beq_c1] = encode_arm_cond_branch(0x0, addr_at(beq_c1), addr_at(c1_idx))?;
    w[beq_c2] = encode_arm_cond_branch(0x0, addr_at(beq_c2), addr_at(c2_idx))?;
    w[beq_c3] = encode_arm_cond_branch(0x0, addr_at(beq_c3), addr_at(c3_idx))?;
    w[beq_c4] = encode_arm_cond_branch(0x0, addr_at(beq_c4), addr_at(c4_idx))?;
    w[beq_c5] = encode_arm_cond_branch(0x0, addr_at(beq_c5), addr_at(c5_idx))?;
    w[b_ack_unk] = encode_arm_branch(addr_at(b_ack_unk), addr_at(ack_idx), false)?;

    for idx in [bne_ack1, bne_ack2, bne_ack3, bne_ack4, bne_ack5] {
        w[idx] = encode_arm_cond_branch(0x1, addr_at(idx), addr_at(ack_idx))?;
    }
    for idx in [b_ack1, b_ack2, b_ack3, b_ack4] {
        w[idx] = encode_arm_branch(addr_at(idx), addr_at(ack_idx), false)?;
    }
    for idx in [
        bl_anim_c1,
        bl_anim_c2,
        bl_anim_c3,
        bl_anim_c4a,
        bl_anim_c4b,
        bl_anim_c5a,
        bl_anim_c5b,
    ] {
        w[idx] = encode_arm_branch(addr_at(idx), sites.set_anim_addr, true)?;
    }
    w[b_ret] = encode_arm_branch(addr_at(b_ret), sites.resume_addr, false)?;

    if w.len() * 4 > INTRO_CAVE_CODE_SIZE {
        return None;
    }
    Some(w)
}

// ── 3. DllPoke3Select.cro Scanner & Trampoline (Screen 31) ──────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarterHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub on_select_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

pub fn scan_dllpoke3select_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<StarterHookSites, &'static str> {
    let (code_rel, text_limit, cave_rel) =
        cro_text_and_cave(cro_base, cro_buf, seg1_addr, POKE3_TOTAL_CAVE)?;
    let upd_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &POKE3_UPDATE_SIG).ok_or("sig-p3-upd")?;
    let sel_rel = find_masked_sig(cro_buf, code_rel, text_limit, &POKE3_ON_SELECT_SIG)
        .ok_or("sig-p3-sel")?;
    let hook_addr = cro_base.wrapping_add((upd_rel + POKE3_HOOK_OFFSET) as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    Ok(StarterHookSites {
        hook_addr,
        resume_addr: hook_addr.wrapping_add(4),
        on_select_addr: cro_base.wrapping_add(sel_rel as u32),
        cave_addr,
        mailbox_addr: cave_addr.wrapping_add(POKE3_CAVE_CODE_SIZE as u32),
    })
}

pub fn build_starter_trampoline(sites: &StarterHookSites) -> Option<Vec<u32>> {
    let mut w = Vec::<u32>::new();
    let emit = |w: &mut Vec<u32>, insn: u32| -> usize {
        let idx = w.len();
        w.push(insn);
        idx
    };
    let addr_at = |idx: usize| sites.cave_addr.wrapping_add((idx * 4) as u32);

    // On entry: r0 = cur_state, r4 = Work*. SP is 8-byte aligned; 6-reg push preserves alignment.
    emit(&mut w, 0xE92D_500F); // push {r0, r1, r2, r3, r12, lr}
    let ldr_mb = emit(&mut w, 0xE1A0_0000); // ldr r5, [pc, #lit_mb]
    emit(&mut w, 0xE595_1000); // ldr r1, [r5, #0]
    emit(&mut w, 0xE281_1001); // add r1, r1, #1
    emit(&mut w, 0xE585_1000); // str r1, [r5, #0]
    emit(&mut w, 0xE585_4010); // str r4, [r5, #0x10]
    emit(&mut w, 0xE585_0014); // str r0, [r5, #0x14] (cur_state)

    emit(&mut w, 0xE594_2040); // ldr r2, [r4, #0x40] (param)
    emit(&mut w, 0xE352_0000); // cmp r2, #0
    emit(&mut w, 0x15D2_2004); // ldrneb r2, [r2, #0x04] (trio_kind: 0=Kalos, 1=Kanto)
    emit(&mut w, 0xE585_2018); // str r2, [r5, #0x18]

    emit(&mut w, 0xE595_3004); // ldr r3, [r5, #0x04] (cmd)
    emit(&mut w, 0xE353_0001); // cmp r3, #1
    let bne_done = emit(&mut w, 0x1A00_0000); // bne done

    emit(&mut w, 0xE350_0006); // cmp r0, #6 (interactive starter pick state)
    let bne_done_st = emit(&mut w, 0x1A00_0000); // bne done

    emit(&mut w, 0xE595_1008); // ldr r1, [r5, #0x08] (starter idx)
    emit(&mut w, 0xE351_0003); // cmp r1, #3
    let bcs_done = emit(&mut w, 0x2A00_0000); // bcs done

    // Ack command and dispatch OnSelectStarter(work=r4, idx=r1)
    emit(&mut w, 0xE3A0_3000); // mov r3, #0
    emit(&mut w, 0xE585_3004); // str r3, [r5, #0x04]
    emit(&mut w, 0xE595_300C); // ldr r3, [r5, #0x0c]
    emit(&mut w, 0xE283_3001); // add r3, r3, #1
    emit(&mut w, 0xE585_300C); // str r3, [r5, #0x0c]
    emit(&mut w, 0xE1A0_0004); // mov r0, r4
    let bl_sel = emit(&mut w, 0xEB00_0000); // bl on_select_addr

    let done_idx = w.len();
    emit(&mut w, 0xE8BD_500F); // pop {r0, r1, r2, r3, r12, lr}
    emit(&mut w, POKE3_DISPLACED_INSN); // mov r5, #0
    let b_ret = emit(&mut w, 0xEA00_0000); // b resume_addr

    let lit_mb = w.len();
    emit(&mut w, sites.mailbox_addr);

    w[ldr_mb] = encode_ldr_pc(5, addr_at(ldr_mb), addr_at(lit_mb))?;
    w[bne_done] = encode_arm_cond_branch(0x1, addr_at(bne_done), addr_at(done_idx))?;
    w[bne_done_st] = encode_arm_cond_branch(0x1, addr_at(bne_done_st), addr_at(done_idx))?;
    w[bcs_done] = encode_arm_cond_branch(0x2, addr_at(bcs_done), addr_at(done_idx))?;
    w[bl_sel] = encode_arm_branch(addr_at(bl_sel), sites.on_select_addr, true)?;
    w[b_ret] = encode_arm_branch(addr_at(b_ret), sites.resume_addr, false)?;

    if w.len() * 4 > POKE3_CAVE_CODE_SIZE {
        return None;
    }
    Some(w)
}

// ── Per-CRO state managers ──────────────────────────────────────────────────

#[derive(Default)]
struct LangHookState {
    cro_base: Option<u32>,
    installed: bool,
    sites: Option<LangHookSites>,
    session_id: u32,
    last_hb: u32,
    stale_frames: u8,
    last_work_ptr: u32,
    last_state: u32,
    last_logged_state: Option<u32>,
    confirm_dispatched: bool,
}

#[derive(Default)]
struct IntroHookState {
    cro_base: Option<u32>,
    installed: bool,
    sites: Option<IntroHookSites>,
    session_id: u32,
    last_hb: u32,
    stale_frames: u8,
    last_work_ptr: u32,
    last_state: u32,
    last_gender: u32,
    last_skin: u32,
}

#[derive(Default)]
struct StarterHookState {
    cro_base: Option<u32>,
    installed: bool,
    sites: Option<StarterHookSites>,
    session_id: u32,
    last_hb: u32,
    stale_frames: u8,
    last_work_ptr: u32,
    last_state: u32,
    last_trio: u32,
}

#[derive(Default)]
pub struct IntroHookSuite {
    lang: LangHookState,
    intro: IntroHookState,
    starter: StarterHookState,
}

impl IntroHookSuite {
    pub fn reset(&mut self) {
        *self = Self::default();
        reset_intro_state();
    }

    pub fn sync_before_frame(&mut self, system: &mut System) -> (Vec<(String, u32)>, Vec<String>) {
        let mut dirty = Vec::new();
        let mut toasts = Vec::new();

        // 1. DllLangSelect.cro
        let dll_lang = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllLangSelect"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        match dll_lang {
            None => {
                if self.lang.cro_base.is_some() {
                    self.lang = LangHookState::default();
                }
            }
            Some((cro_base, cro_size, seg1_addr)) => {
                if self.lang.cro_base != Some(cro_base) {
                    self.lang.cro_base = Some(cro_base);
                    self.lang.installed = false;
                    self.lang.sites = None;
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if let Ok(sites) = scan_dlllangselect_hook(cro_base, &cro_buf, seg1_addr) {
                        if let Some(code) = build_lang_trampoline(&sites) {
                            if let Some(branch) =
                                encode_arm_branch(sites.hook_addr, sites.cave_addr, false)
                            {
                                if system.memory.is_readable(sites.hook_addr, 4)
                                    && system
                                        .memory
                                        .is_readable(sites.cave_addr, LANG_TOTAL_CAVE as u32)
                                    && zero_range(
                                        &mut system.memory,
                                        sites.mailbox_addr,
                                        MAILBOX_SIZE,
                                    )
                                    && write_u32_slice(&mut system.memory, sites.cave_addr, &code)
                                    && system.memory.write32_privileged(sites.hook_addr, branch)
                                {
                                    self.lang.installed = true;
                                    self.lang.sites = Some(sites);
                                    dirty.push(("DllLangSelect".to_owned(), cro_base));
                                }
                            }
                        }
                    }
                }
                if self.lang.installed {
                    if let Some(sites) = self.lang.sites {
                        let hb = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_HEARTBEAT)
                            .unwrap_or(0);
                        let work = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_WORK_PTR)
                            .unwrap_or(0);
                        let st = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_CUR_STATE)
                            .unwrap_or(0);
                        if hb != self.lang.last_hb && work != 0 {
                            if work != self.lang.last_work_ptr {
                                self.lang.session_id = self.lang.session_id.wrapping_add(1).max(1);
                                self.lang.last_work_ptr = work;
                            }
                            self.lang.last_hb = hb;
                            self.lang.stale_frames = 0;
                            self.lang.last_state = st;
                            if self.lang.last_logged_state != Some(st) {
                                self.lang.last_logged_state = Some(st);
                                log::info!("IntroHook: DllLangSelect state -> {st}");
                            }
                        } else {
                            self.lang.stale_frames = self.lang.stale_frames.saturating_add(1);
                        }
                    }
                }
            }
        }

        // 2. DllIntro.cro
        let dll_intro = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllIntro"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        match dll_intro {
            None => {
                if self.intro.cro_base.is_some() {
                    self.intro = IntroHookState::default();
                }
            }
            Some((cro_base, cro_size, seg1_addr)) => {
                if self.intro.cro_base != Some(cro_base) {
                    self.intro.cro_base = Some(cro_base);
                    self.intro.installed = false;
                    self.intro.sites = None;
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if let Ok(sites) = scan_dllintro_hook(cro_base, &cro_buf, seg1_addr) {
                        if let Some(code) = build_intro_trampoline(&sites) {
                            if let Some(branch) =
                                encode_arm_branch(sites.hook_addr, sites.cave_addr, false)
                            {
                                if system.memory.is_readable(sites.hook_addr, 4)
                                    && system
                                        .memory
                                        .is_readable(sites.cave_addr, INTRO_TOTAL_CAVE as u32)
                                    && zero_range(
                                        &mut system.memory,
                                        sites.mailbox_addr,
                                        MAILBOX_SIZE,
                                    )
                                    && write_u32_slice(&mut system.memory, sites.cave_addr, &code)
                                    && system.memory.write32_privileged(sites.hook_addr, branch)
                                {
                                    self.intro.installed = true;
                                    self.intro.sites = Some(sites);
                                    dirty.push(("DllIntro".to_owned(), cro_base));
                                }
                            }
                        }
                    }
                }
                if self.intro.installed {
                    if let Some(sites) = self.intro.sites {
                        let hb = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_HEARTBEAT)
                            .unwrap_or(0);
                        let work = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_WORK_PTR)
                            .unwrap_or(0);
                        let st = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_CUR_STATE)
                            .unwrap_or(0);
                        let extra = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_EXTRA)
                            .unwrap_or(0);
                        if hb != self.intro.last_hb && work != 0 {
                            if work != self.intro.last_work_ptr || st != self.intro.last_state {
                                self.intro.session_id =
                                    self.intro.session_id.wrapping_add(1).max(1);
                                self.intro.last_work_ptr = work;
                            }
                            self.intro.last_hb = hb;
                            self.intro.stale_frames = 0;
                            self.intro.last_state = st;
                            self.intro.last_gender = extra & 1;
                            self.intro.last_skin = ((extra >> 8) & 0xFF).min(2);
                        } else {
                            self.intro.stale_frames = self.intro.stale_frames.saturating_add(1);
                        }
                    }
                }
            }
        }

        // 3. DllPoke3Select.cro
        let dll_poke3 = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllPoke3Select"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        match dll_poke3 {
            None => {
                if self.starter.cro_base.is_some() {
                    self.starter = StarterHookState::default();
                }
            }
            Some((cro_base, cro_size, seg1_addr)) => {
                if self.starter.cro_base != Some(cro_base) {
                    self.starter.cro_base = Some(cro_base);
                    self.starter.installed = false;
                    self.starter.sites = None;
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if let Ok(sites) = scan_dllpoke3select_hook(cro_base, &cro_buf, seg1_addr) {
                        if let Some(code) = build_starter_trampoline(&sites) {
                            if let Some(branch) =
                                encode_arm_branch(sites.hook_addr, sites.cave_addr, false)
                            {
                                if system.memory.is_readable(sites.hook_addr, 4)
                                    && system
                                        .memory
                                        .is_readable(sites.cave_addr, POKE3_TOTAL_CAVE as u32)
                                    && zero_range(
                                        &mut system.memory,
                                        sites.mailbox_addr,
                                        MAILBOX_SIZE,
                                    )
                                    && write_u32_slice(&mut system.memory, sites.cave_addr, &code)
                                    && system.memory.write32_privileged(sites.hook_addr, branch)
                                {
                                    self.starter.installed = true;
                                    self.starter.sites = Some(sites);
                                    dirty.push(("DllPoke3Select".to_owned(), cro_base));
                                }
                            }
                        }
                    }
                }
                if self.starter.installed {
                    if let Some(sites) = self.starter.sites {
                        let hb = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_HEARTBEAT)
                            .unwrap_or(0);
                        let work = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_WORK_PTR)
                            .unwrap_or(0);
                        let st = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_CUR_STATE)
                            .unwrap_or(0);
                        let trio = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_EXTRA)
                            .unwrap_or(0);
                        if hb != self.starter.last_hb && work != 0 {
                            if work != self.starter.last_work_ptr {
                                self.starter.session_id =
                                    self.starter.session_id.wrapping_add(1).max(1);
                                self.starter.last_work_ptr = work;
                            }
                            self.starter.last_hb = hb;
                            self.starter.stale_frames = 0;
                            self.starter.last_state = st;
                            self.starter.last_trio = if trio == 0 { 0 } else { 1 };
                        } else {
                            self.starter.stale_frames = self.starter.stale_frames.saturating_add(1);
                        }
                    }
                }
            }
        }

        // Dispatch pending commands onto live mailboxes
        while let Some(cmd) = pop_cmd() {
            match cmd {
                PendingIntroCmd::LangSelect(lang_id) => {
                    if self.lang.installed
                        && self.lang.stale_frames < STALE_HB_THRESHOLD
                        && (self.lang.last_state == 9 || self.lang.last_state == 10)
                    {
                        if let Some(sites) = self.lang.sites {
                            let ok = system
                                .memory
                                .write32_privileged(sites.mailbox_addr + MB_ARG0, lang_id)
                                && system
                                    .memory
                                    .write32_privileged(sites.mailbox_addr + MB_CMD, LANG_CMD_SELECT);
                            if ok {
                                self.lang.confirm_dispatched = true;
                                toasts.push("[HOOK] Direct Language Select".to_owned());
                            }
                        }
                    }
                }
                PendingIntroCmd::IntroGender { gender, confirm } => {
                    if self.intro.installed
                        && self.intro.stale_frames < STALE_HB_THRESHOLD
                        && self.intro.last_state == 13
                    {
                        if let Some(sites) = self.intro.sites {
                            let opcode = if confirm {
                                INTRO_CMD_CONFIRM_GENDER
                            } else {
                                INTRO_CMD_PREVIEW_GENDER
                            };
                            let ok = system
                                .memory
                                .write32_privileged(sites.mailbox_addr + MB_ARG0, gender & 1)
                                && system
                                    .memory
                                    .write32_privileged(sites.mailbox_addr + MB_CMD, opcode);
                            if ok {
                                toasts.push("[HOOK] Direct Trainer Gender".to_owned());
                            }
                        }
                    }
                }
                PendingIntroCmd::IntroSkin { skin, confirm } => {
                    if self.intro.installed
                        && self.intro.stale_frames < STALE_HB_THRESHOLD
                        && self.intro.last_state == 16
                    {
                        if let Some(sites) = self.intro.sites {
                            let opcode = if confirm {
                                INTRO_CMD_CONFIRM_SKIN
                            } else {
                                INTRO_CMD_PREVIEW_SKIN
                            };
                            let ok = system
                                .memory
                                .write32_privileged(sites.mailbox_addr + MB_ARG0, skin.min(2))
                                && system
                                    .memory
                                    .write32_privileged(sites.mailbox_addr + MB_CMD, opcode);
                            if ok {
                                toasts.push("[HOOK] Direct Trainer Appearance".to_owned());
                            }
                        }
                    }
                }
                PendingIntroCmd::IntroBack => {
                    if self.intro.installed
                        && self.intro.stale_frames < STALE_HB_THRESHOLD
                        && self.intro.last_state == 16
                    {
                        if let Some(sites) = self.intro.sites {
                            if system
                                .memory
                                .write32_privileged(sites.mailbox_addr + MB_CMD, INTRO_CMD_BACK_TO_GENDER)
                            {
                                toasts.push("[HOOK] Direct Appearance Back".to_owned());
                            }
                        }
                    }
                }
                PendingIntroCmd::StarterSelect(idx) => {
                    if self.starter.installed
                        && self.starter.stale_frames < STALE_HB_THRESHOLD
                        && self.starter.last_state == 6
                    {
                        if let Some(sites) = self.starter.sites {
                            let ok = system
                                .memory
                                .write32_privileged(sites.mailbox_addr + MB_ARG0, idx.min(2))
                                && system
                                    .memory
                                    .write32_privileged(sites.mailbox_addr + MB_CMD, POKE3_CMD_SELECT);
                            if ok {
                                toasts.push("[HOOK] Direct Starter Select".to_owned());
                            }
                        }
                    }
                }
            }
        }

        // Publish snapshot for Android overlays (Screens 29, 30, 31)
        let lang_active = self.lang.installed
            && self.lang.stale_frames < STALE_HB_THRESHOLD
            && (self.lang.last_state == 9 || self.lang.last_state == 10);
        let intro_active = self.intro.installed
            && self.intro.stale_frames < STALE_HB_THRESHOLD
            && (self.intro.last_state == 13 || self.intro.last_state == 16);
        let starter_active = self.starter.installed
            && self.starter.stale_frames < STALE_HB_THRESHOLD
            && self.starter.last_state == 6;

        let lang_claiming =
            lang_active || (self.lang.cro_base.is_some() && self.lang.confirm_dispatched);
        LANG_OVERLAY_CLAIMING.store(lang_claiming, Ordering::Release);
        STARTER_OVERLAY_CLAIMING.store(starter_active, Ordering::Release);

        publish_snapshot(IntroSnapshot {
            lang_cro_loaded: self.lang.cro_base.is_some(),
            lang_active,
            lang_session_id: self.lang.session_id,
            lang_state: self.lang.last_state,
            intro_active,
            intro_session_id: self.intro.session_id,
            intro_state: self.intro.last_state,
            gender: self.intro.last_gender,
            skin: self.intro.last_skin,
            starter_active,
            starter_session_id: self.starter.session_id,
            starter_trio: self.starter.last_trio,
        });

        (dirty, toasts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokexy_battle_hook::decode_arm_branch_target;

    fn write_u32_le(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn make_synthetic_cro(
        base: u32,
        text_size: usize,
        seg1_off: usize,
        total_size: usize,
    ) -> Vec<u8> {
        let mut buf = vec![0u8; total_size];
        write_u32_le(&mut buf, 0x80, CRO_MAGIC);
        write_u32_le(&mut buf, 0xB0, base + 0x180);
        write_u32_le(&mut buf, 0xB4, text_size as u32);
        write_u32_le(&mut buf, seg1_off, 0x1122_3344);
        write_u32_le(&mut buf, seg1_off - 0x400, 0xE12F_FF1E);
        buf
    }

    fn assert_armv6k_only(words: &[u32]) {
        for &w in words {
            // Disallow ARMv7 movw/movt (`xx03_xxxx` / `xx03_4xxx`), ubfx/sbfx (`xx07_exx5`), bfc/bfi (`xx07_cxx1`)
            assert_ne!(w & 0x0FF0_0000, 0x0300_0000, "unexpected movw: 0x{w:08X}");
            assert_ne!(w & 0x0FF0_0000, 0x0340_0000, "unexpected movt: 0x{w:08X}");
            assert_ne!(w & 0x0FE0_0070, 0x07A0_0050, "unexpected ubfx/sbfx: 0x{w:08X}");
            assert_ne!(w & 0x0FE0_0070, 0x07C0_0010, "unexpected bfc/bfi: 0x{w:08X}");
        }
    }

    #[test]
    fn scans_and_builds_dlllangselect_trampoline() {
        let base = 0x0060_0000u32;
        let mut buf = make_synthetic_cro(base, 0x2E80, 0x2000, 0x4000);
        let upd_off = 0x180 + 0x177C;
        for (i, &(w, _)) in LANG_UPDATE_SIG.iter().enumerate() {
            write_u32_le(&mut buf, upd_off + i * 4, w);
        }
        let sites = scan_dlllangselect_hook(base, &buf, Some(base + 0x2000))
            .expect("DllLangSelect scan should succeed");
        assert_eq!(sites.hook_addr, base + (upd_off + LANG_HOOK_OFFSET) as u32);
        let words = build_lang_trampoline(&sites).expect("trampoline builds");
        assert!(words.len() * 4 <= LANG_CAVE_CODE_SIZE);
        assert_eq!(words[words.len() - 1], sites.mailbox_addr);
        assert!(
            !words.contains(&0xE8BD_8070),
            "must transition through state[1] teardown instead of early-returning PROC_RES_FINISH"
        );
        assert!(words.contains(&0xE584_3010), "must set after_cleanup_state = 11");
        assert!(words.contains(&0xE584_300C), "must set cur_state = 1");
        assert!(words.contains(&0xE58D_3004), "must overwrite saved r1 on stack = 1");
        assert_eq!(
            decode_arm_branch_target(
                sites.cave_addr + ((words.len() - 2) as u32) * 4,
                words[words.len() - 2]
            ),
            sites.resume_addr
        );
        assert_armv6k_only(&words[..words.len() - 1]);
    }

    #[test]
    fn scans_and_builds_dllintro_trampoline() {
        let base = 0x0064_0000u32;
        let mut buf = make_synthetic_cro(base, 0xBE80, 0xB000, 0xF000);
        let upd_off = 0x180 + 0x6FC0;
        let anim_off = 0x180 + 0x55B8;
        for (i, &(w, _)) in INTRO_UPDATE_SIG.iter().enumerate() {
            write_u32_le(&mut buf, upd_off + i * 4, w);
        }
        for (i, &(w, _)) in INTRO_2D_SET_ANIM_SIG.iter().enumerate() {
            write_u32_le(&mut buf, anim_off + i * 4, w);
        }
        let sites = scan_dllintro_hook(base, &buf, Some(base + 0xB000))
            .expect("DllIntro scan should succeed");
        assert_eq!(sites.hook_addr, base + (upd_off + INTRO_HOOK_OFFSET) as u32);
        assert_eq!(sites.set_anim_addr, base + anim_off as u32);
        let words = build_intro_trampoline(&sites).expect("trampoline builds");
        assert!(words.len() * 4 <= INTRO_CAVE_CODE_SIZE);
        assert_eq!(words[words.len() - 1], sites.mailbox_addr);
        let bl_count = words[..words.len() - 1]
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .inspect(|&(i, &w)| {
                assert_eq!(
                    decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w),
                    sites.set_anim_addr
                );
            })
            .count();
        assert_eq!(bl_count, 7);
        assert_armv6k_only(&words[..words.len() - 1]);
    }

    #[test]
    fn scans_and_builds_dllpoke3select_trampoline() {
        let base = 0x0068_0000u32;
        let mut buf = make_synthetic_cro(base, 0x6E80, 0x6000, 0xA000);
        let upd_off = 0x180 + 0x0604;
        let sel_off = 0x180 + 0x0794;
        for (i, &(w, _)) in POKE3_UPDATE_SIG.iter().enumerate() {
            write_u32_le(&mut buf, upd_off + i * 4, w);
        }
        for (i, &(w, _)) in POKE3_ON_SELECT_SIG.iter().enumerate() {
            write_u32_le(&mut buf, sel_off + i * 4, w);
        }
        let sites = scan_dllpoke3select_hook(base, &buf, Some(base + 0x6000))
            .expect("DllPoke3Select scan should succeed");
        assert_eq!(sites.hook_addr, base + (upd_off + POKE3_HOOK_OFFSET) as u32);
        assert_eq!(sites.on_select_addr, base + sel_off as u32);
        let words = build_starter_trampoline(&sites).expect("trampoline builds");
        assert!(words.len() * 4 <= POKE3_CAVE_CODE_SIZE);
        assert_eq!(words[words.len() - 1], sites.mailbox_addr);
        let bl_targets: Vec<u32> = words[..words.len() - 1]
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w))
            .collect();
        assert_eq!(bl_targets, vec![sites.on_select_addr]);
        assert_armv6k_only(&words[..words.len() - 1]);
    }
}
