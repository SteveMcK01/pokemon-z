//! Direct ARM32 runtime hooks for Pokémon X/Y Move Learning & Battle Facility screens:
//! - `DllWazaOboe.cro` (Screen 38: 5-Move Replacement)
//! - `DllWazaOmoidashi.cro` (Screen 39: Move Relearner)
//! - `DllBattlePartySelect.cro` (Screen 14: Battle Maison / Institute Team Registration)
//!
//! Each hook scans the live CRO `.text` segment for verified unique ARM32 signatures,
//! places a position-independent ARMv6K trampoline + mailbox in the trailing `.text` zero
//! cave before `seg[1]`, caches live move IDs, and dispatches native actions via JNI.

#![allow(dead_code)]

use crate::pokexy_battle_hook::{encode_arm_branch, encode_arm_cond_branch};
use crate::pokexy_patches::read_mapped_cro_prefix;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;
use zakuro_core::memory::Memory;
use zakuro_core::System;

const CRO_MAGIC: u32 = 0x304F_5243; // "CRO0"
const STALE_HB_THRESHOLD: u8 = 12;

// Shared mailbox offsets (first 0x20 bytes):
const MB_HEARTBEAT: u32 = 0x00;
const MB_CMD: u32 = 0x04;
const MB_ARG0: u32 = 0x08;
const MB_ACK_SEQ: u32 = 0x0C;
const MB_WORK_PTR: u32 = 0x10;
const MB_AUX0: u32 = 0x14;
const MB_AUX1: u32 = 0x18;

// ── DllWazaOboe.cro (Screen 38) ─────────────────────────────────────────────
const OBOE_CODE_SIZE: usize = 0x140;
const OBOE_MAILBOX_SIZE: usize = 0x40;
const OBOE_TOTAL_CAVE: usize = OBOE_CODE_SIZE + OBOE_MAILBOX_SIZE; // 0x180
const OBOE_HOOK_OFFSET: usize = 0x40; // `ldr r0, [r4, #0x44]`
const OBOE_DISPLACED_INSN: u32 = 0xE594_0044;
const OBOE_DATA_LIT_OFFSET: usize = 0x10;
const OBOE_GET_MOVE_BL_OFFSET: usize = 0x30;
const OBOE_CMD_FORGET: u32 = 1;
const OBOE_CMD_CANCEL: u32 = 2;

const WAZAOBOE_UPDATE_SIG: [(u32, u32); 18] = [
    (0xE594_0044, 0xFFFF_FFFF), // ldr r0, [r4, #0x44]
    (0xE5D0_1058, 0xFFFF_FFFF), // ldrb r1, [r0, #0x58]
    (0xE351_0001, 0xFFFF_FFFF), // cmp r1, #1
    (0x1A00_0000, 0xFF00_0000), // bne ...
    (0xE59F_6000, 0xFFFF_F000), // ldr r6, [pc, #imm] -> WazaOboeData** literal
    (0xE590_0054, 0xFFFF_FFFF), // ldr r0, [r0, #0x54]
    (0xE596_5010, 0xFFFF_FFFF), // ldr r5, [r6, #0x10] (PokeParam*)
    (0xEB00_0000, 0xFF00_0000), // bl ...
    (0xE200_10FF, 0xFFFF_FFFF), // and r1, r0, #0xff
    (0xE351_0004, 0xFFFF_FFFF), // cmp r1, #4
    (0x01D6_00B0, 0xFFFF_FFFF), // ldrheq r0, [r6] (new_move_id)
    (0x11A0_0005, 0xFFFF_FFFF), // movne r0, r5
    (0x1B00_0000, 0xFF00_0000), // blne PokeParam::GetMove(PokeParam*, slot)
    (0xE1A0_1000, 0xFFFF_FFFF), // mov r1, r0
    (0xE594_0040, 0xFFFF_FFFF), // ldr r0, [r4, #0x40]
    (0xEB00_0000, 0xFF00_0000), // bl ...
    (OBOE_DISPLACED_INSN, 0xFFFF_FFFF), // ldr r0, [r4, #0x44] <-- HOOK SITE (+0x40)
    (0xE5D0_1018, 0xFFFF_FFFF), // ldrb r1, [r0, #0x18]
];

// ── DllWazaOmoidashi.cro (Screen 39) ────────────────────────────────────────
const OMOIDASHI_CODE_SIZE: usize = 0x140;
const OMOIDASHI_MAILBOX_SIZE: usize = 0x120; // 0x20 header + up to 128 x u16 move IDs
const OMOIDASHI_TOTAL_CAVE: usize = OMOIDASHI_CODE_SIZE + OMOIDASHI_MAILBOX_SIZE; // 0x260
const OMOIDASHI_MAX_MOVES: usize = 128;
const OMOIDASHI_HOOK_OFFSET: usize = 0x10; // `ldr r4, [r5, #0x44]`
const OMOIDASHI_DISPLACED_INSN: u32 = 0xE595_4044;
const OMOIDASHI_GET_MOVE_BL_OFFSET: usize = 0x18;
const OMOIDASHI_GET_COUNT_BL_OFFSET: usize = 0x14;
const OMOIDASHI_CMD_SELECT: u32 = 1;
const OMOIDASHI_CMD_CANCEL: u32 = 2;

const OMOIDASHI_UPDATE_SIG: [(u32, u32); 10] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xE1A0_5000, 0xFFFF_FFFF), // mov r5, r0 (SelectWazaProc*)
    (0xE590_0040, 0xFFFF_FFFF), // ldr r0, [r0, #0x40] (ParentView*)
    (0xEB00_0000, 0xFF00_0000), // bl ParentView::Update
    (OMOIDASHI_DISPLACED_INSN, 0xFFFF_FFFF), // ldr r4, [r5, #0x44] <-- HOOK SITE
    (0xE594_0030, 0xFFFF_FFFF), // ldr r0, [r4, #0x30]
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0xD3A0_0001, 0xFFFF_FFFF), // movle r0, #1
    (0xDA00_0000, 0xFF00_0000), // ble <ret>
    (0xE080_0080, 0xFFFF_FFFF), // add r0, r0, r0, lsl #1
];

const OMOIDASHI_GET_MOVE_SIG: [(u32, u32); 11] = [
    (0xE594_0094, 0xFFFF_FFFF),
    (0xE594_508C, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE594_2088, 0xFFFF_FFFF),
    (0xE1A0_1000, 0xFFFF_FFFF),
    (0xE1A0_0002, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000), // +0x18: bl WazaOboeList::GetMove
    (0xE1A0_1000, 0xFFFF_FFFF),
    (0xE595_0000, 0xFFFF_FFFF),
    (0xE590_2004, 0xFFFF_FFFF),
    (0xE1A0_0005, 0xFFFF_FFFF),
];

const OMOIDASHI_GET_COUNT_SIG: [(u32, u32); 10] = [
    (0xE1A0_0004, 0xFFFF_FFFF),
    (0xE320_F000, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE594_0088, 0xFFFF_FFFF), // ldr r0, [r4, #0x88] (LowerView->list_obj*)
    (0xE320_F000, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000), // +0x14: bl WazaOboeList::GetCount
    (0xE1A0_2000, 0xFFFF_FFFF),
    (0xE1A0_1005, 0xFFFF_FFFF),
    (0xE1A0_0004, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
];

// ── DllBattlePartySelect.cro (Screen 14) ────────────────────────────────────
const BPS_CODE_SIZE: usize = 0xC0;
const BPS_MAILBOX_SIZE: usize = 0x20;
const BPS_TOTAL_CAVE: usize = BPS_CODE_SIZE + BPS_MAILBOX_SIZE; // 0xE0
const BPS_HOOK_OFFSET: usize = 0x08; // `ldrb r0, [r0, #0x28]`
const BPS_DISPLACED_INSN: u32 = 0xE5D0_0028;
const BPS_CMD_CHOOSE: u32 = 1;

const BPS_UPDATE_SIG: [(u32, u32); 6] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0 (MainSystem*)
    (BPS_DISPLACED_INSN, 0xFFFF_FFFF), // ldrb r0, [r0, #0x28] <-- HOOK SITE
    (0xE350_0005, 0xFFFF_FFFF), // cmp r0, #5
    (0x379F_F100, 0xFFFF_FFFF), // ldrlo pc, [pc, r0, lsl #2]
    (0xEA00_0000, 0xFF00_0000), // b <ret1>
];

// ── DllHologramMail.cro (Screens 43 & 44) ───────────────────────────────────
const HOLO_CODE_SIZE: usize = 0xC0;
const HOLO_MAILBOX_SIZE: usize = 0x20;
const HOLO_TOTAL_CAVE: usize = HOLO_CODE_SIZE + HOLO_MAILBOX_SIZE; // 0xE0
const HOLO_HOOK_OFFSET: usize = 0x08; // `ldr r0, [r0, #0x40]`
const HOLO_DISPLACED_INSN: u32 = 0xE590_0040;

const HOLO_UPDATE_SIG: [(u32, u32); 9] = [
    (0xE92D_4010, 0xFFFF_FFFF), // push {r4, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (HOLO_DISPLACED_INSN, 0xFFFF_FFFF), // ldr r0, [r0, #0x40] <-- HOOK SITE (+0x08)
    (0xEB00_0000, 0xFF00_0000), // bl ParentView::Update
    (0xE1A0_0004, 0xFFFF_FFFF), // mov r0, r4
    (0xEB00_0000, 0xFF00_0000), // bl Proc::UpdateState
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0x13A0_0001, 0xFFFF_FFFF), // movne r0, #1
    (0xE8BD_8010, 0xFFFF_FFFF), // pop {r4, pc}
];

static HOLO_PLAYBACK_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_hologram_playing() -> bool {
    HOLO_PLAYBACK_ACTIVE.load(Ordering::Acquire)
}

// ── DllPromotion.cro (Screens 47 & 48) ──────────────────────────────────────
const PROMO_CODE_SIZE: usize = 0x80;
const PROMO_MAILBOX_SIZE: usize = 0x20;
const PROMO_TOTAL_CAVE: usize = PROMO_CODE_SIZE + PROMO_MAILBOX_SIZE; // 0xA0
const PROMO_HOOK_OFFSET: usize = 0x1C; // `ldrb r0, [r0, #0x4c]`
const PROMO_DISPLACED_INSN: u32 = 0xE5D0_004C;

const PROMO_UPDATE_SIG: [(u32, u32); 12] = [
    (0xE92D_43F0, 0xFFFF_FFFF), // push {r4..r9, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (0xE3A0_8002, 0xFFFF_FFFF), // mov r8, #2
    (0xE3A0_7001, 0xFFFF_FFFF), // mov r7, #1
    (0xE3A0_6000, 0xFFFF_FFFF), // mov r6, #0
    (0xED2D_8B02, 0xFFFF_FFFF), // vpush {d8}
    (0xE24D_DF67, 0xFFFF_FFFF), // sub sp, sp, #412
    (PROMO_DISPLACED_INSN, 0xFFFF_FFFF), // ldrb r0, [r0, #0x4c] <-- HOOK SITE (+0x1C)
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE350_0001, 0xFFFF_FFFF), // cmp r0, #1
    (0x0A00_0000, 0xFF00_0000), // beq <any>
];

static PROMO_EDIT_STATE: AtomicU8 = AtomicU8::new(0);
static PROMO_EDIT_CATEGORY: AtomicU8 = AtomicU8::new(0);

/// Returns live PR Video Studio edit mode from `DllPromotion.cro`:
/// `0` = Timeline / default, `1` = Asset Editor, `2` = Playback.
pub fn promotion_edit_mode() -> u8 {
    PROMO_EDIT_STATE.load(Ordering::Acquire)
}

pub fn promotion_edit_category() -> u8 {
    PROMO_EDIT_CATEGORY.load(Ordering::Acquire)
}

// ── Shared state & command bridge ───────────────────────────────────────────

pub const FACILITY_NONE: u8 = 0;
pub const FACILITY_WAZA_OBOE: u8 = 1;
pub const FACILITY_WAZA_OMOIDASHI: u8 = 2;
pub const FACILITY_BATTLE_PARTY_SELECT: u8 = 3;

static ACTIVE_FACILITY_KIND: AtomicU8 = AtomicU8::new(FACILITY_NONE);

pub fn active_facility_kind() -> u8 {
    ACTIVE_FACILITY_KIND.load(Ordering::Acquire)
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct FacilitySnapshot {
    pub kind: u32,
    pub session_id: u32,
    pub oboe_moves: [u16; 4],
    pub oboe_new_move: u16,
    pub oboe_allow_hm: bool,
    pub omoidashi_moves: Vec<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingFacilityCmd {
    OboeForget(u32),
    OboeCancel,
    OmoidashiSelect(u32),
    OmoidashiCancel,
    BpsChoose(u32),
}

struct SharedFacilityBridge {
    snapshot: FacilitySnapshot,
    pending_cmds: VecDeque<PendingFacilityCmd>,
}

impl Default for SharedFacilityBridge {
    fn default() -> Self {
        Self {
            snapshot: FacilitySnapshot::default(),
            pending_cmds: VecDeque::new(),
        }
    }
}

static FACILITY_BRIDGE: Mutex<Option<SharedFacilityBridge>> = Mutex::new(None);

fn publish_snapshot(snap: FacilitySnapshot) {
    ACTIVE_FACILITY_KIND.store((snap.kind as u8).min(3), Ordering::Release);
    if let Ok(mut guard) = FACILITY_BRIDGE.lock() {
        let state = guard.get_or_insert_with(SharedFacilityBridge::default);
        state.snapshot = snap;
    }
}

fn push_cmd(cmd: PendingFacilityCmd) {
    if let Ok(mut guard) = FACILITY_BRIDGE.lock() {
        let state = guard.get_or_insert_with(SharedFacilityBridge::default);
        if state.pending_cmds.len() < 8 {
            state.pending_cmds.push_back(cmd);
        }
    }
}

fn pop_cmd() -> Option<PendingFacilityCmd> {
    FACILITY_BRIDGE
        .lock()
        .ok()
        .and_then(|mut g| g.as_mut().and_then(|s| s.pending_cmds.pop_front()))
}

pub fn reset_facility_state() {
    ACTIVE_FACILITY_KIND.store(FACILITY_NONE, Ordering::Release);
    HOLO_PLAYBACK_ACTIVE.store(false, Ordering::Release);
    PROMO_EDIT_STATE.store(0, Ordering::Release);
    PROMO_EDIT_CATEGORY.store(0, Ordering::Release);
    if let Ok(mut guard) = FACILITY_BRIDGE.lock() {
        if let Some(state) = guard.as_mut() {
            state.snapshot = FacilitySnapshot::default();
            state.pending_cmds.clear();
        }
    }
}

pub fn facility_state_json() -> String {
    let snap = FACILITY_BRIDGE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.snapshot.clone()))
        .unwrap_or_default();
    serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_owned())
}

pub fn request_waza_oboe_forget(slot: u32) {
    push_cmd(PendingFacilityCmd::OboeForget(slot.min(3)));
}

pub fn request_waza_oboe_cancel() {
    push_cmd(PendingFacilityCmd::OboeCancel);
}

pub fn request_waza_omoidashi_select(move_id: u32) {
    push_cmd(PendingFacilityCmd::OmoidashiSelect(move_id));
}

pub fn request_waza_omoidashi_cancel() {
    push_cmd(PendingFacilityCmd::OmoidashiCancel);
}

pub fn request_battle_party_select(choice: u32) {
    push_cmd(PendingFacilityCmd::BpsChoose(choice.min(3)));
}

// ── Binary helpers ──────────────────────────────────────────────────────────

const fn align_up(v: usize, align: usize) -> usize {
    (v + (align - 1)) & !(align - 1)
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let b = buf.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_u16_le(buf: &[u8], offset: usize) -> Option<u16> {
    let b = buf.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32_mem(mem: &mut Memory, addr: u32) -> Option<u32> {
    if !mem.is_readable(addr, 4) {
        return None;
    }
    let mut b = [0u8; 4];
    mem.read_bytes(addr, &mut b);
    Some(u32::from_le_bytes(b))
}

fn read_u16_mem(mem: &mut Memory, addr: u32) -> Option<u16> {
    if !mem.is_readable(addr, 2) {
        return None;
    }
    let mut b = [0u8; 2];
    mem.read_bytes(addr, &mut b);
    Some(u16::from_le_bytes(b))
}

fn decode_arm_branch_or_bl_target(insn_addr: u32, insn: u32) -> Option<u32> {
    if (insn & 0x0E00_0000) != 0x0A00_0000 {
        return None;
    }
    let imm24 = ((insn & 0x00FF_FFFF) as i32) << 8 >> 8;
    Some(insn_addr.wrapping_add(8).wrapping_add((imm24 << 2) as u32))
}

fn decode_ldr_pc_lit_addr(insn_addr: u32, insn: u32) -> Option<u32> {
    if (insn & 0x0F7F_0000) != 0x051F_0000 {
        return None;
    }
    let up = (insn & 0x0080_0000) != 0;
    let imm12 = insn & 0xFFF;
    let pc = insn_addr.wrapping_add(8);
    Some(if up {
        pc.wrapping_add(imm12)
    } else {
        pc.wrapping_sub(imm12)
    })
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

    let scan_floor = text_limit.saturating_sub(0x1400).max(code_rel);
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

// ── 1. DllWazaOboe.cro Scanner & Trampoline (Screen 38) ─────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WazaOboeHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub data_lit_addr: u32,
    pub get_move_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

pub fn scan_dllwazaoboe_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<WazaOboeHookSites, &'static str> {
    let (code_rel, text_limit, cave_rel) =
        cro_text_and_cave(cro_base, cro_buf, seg1_addr, OBOE_TOTAL_CAVE)?;
    let sig_rel = find_masked_sig(cro_buf, code_rel, text_limit, &WAZAOBOE_UPDATE_SIG)
        .ok_or("sig-oboe")?;
    let ldr_lit_addr = cro_base.wrapping_add((sig_rel + OBOE_DATA_LIT_OFFSET) as u32);
    let ldr_lit_insn = read_u32_le(cro_buf, sig_rel + OBOE_DATA_LIT_OFFSET).ok_or("bad-cro")?;
    let data_lit_addr = decode_ldr_pc_lit_addr(ldr_lit_addr, ldr_lit_insn).ok_or("sig-lit")?;
    let bl_addr = cro_base.wrapping_add((sig_rel + OBOE_GET_MOVE_BL_OFFSET) as u32);
    let bl_insn = read_u32_le(cro_buf, sig_rel + OBOE_GET_MOVE_BL_OFFSET).ok_or("bad-cro")?;
    let get_move_addr = decode_arm_branch_or_bl_target(bl_addr, bl_insn).ok_or("sig-bl")?;
    let hook_addr = cro_base.wrapping_add((sig_rel + OBOE_HOOK_OFFSET) as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    Ok(WazaOboeHookSites {
        hook_addr,
        resume_addr: hook_addr.wrapping_add(4),
        data_lit_addr,
        get_move_addr,
        cave_addr,
        mailbox_addr: cave_addr.wrapping_add(OBOE_CODE_SIZE as u32),
    })
}

pub fn build_wazaoboe_trampoline(sites: &WazaOboeHookSites) -> Option<Vec<u32>> {
    let mut w = Vec::<u32>::new();
    let emit = |w: &mut Vec<u32>, insn: u32| -> usize {
        let idx = w.len();
        w.push(insn);
        idx
    };
    let addr_at = |idx: usize| sites.cave_addr.wrapping_add((idx * 4) as u32);

    // 8-reg push preserves 8-byte SP alignment across BL PokeParam::GetMove.
    emit(&mut w, 0xE92D_40EF); // push {r0, r1, r2, r3, r5, r6, r7, lr}
    let ldr_mb = emit(&mut w, 0xE1A0_0000); // ldr r5, [pc, #lit_mb]
    let ldr_dl = emit(&mut w, 0xE1A0_0000); // ldr r6, [pc, #lit_data_lit]

    emit(&mut w, 0xE595_1000); // ldr r1, [r5, #0]
    emit(&mut w, 0xE281_1001); // add r1, r1, #1
    emit(&mut w, 0xE585_1000); // str r1, [r5, #0]
    emit(&mut w, 0xE585_4010); // str r4, [r5, #0x10] (work_ptr)

    // Flags from Lower ([r4, #0x44]): allow_forget_hm ([+0x90]) | finished ([+0x18] << 1)
    emit(&mut w, 0xE594_0044); // ldr r0, [r4, #0x44]
    emit(&mut w, 0xE350_0000); // cmp r0, #0
    let beq_no_flags = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE5D0_1090); // ldrb r1, [r0, #0x90]
    emit(&mut w, 0xE5D0_2018); // ldrb r2, [r0, #0x18]
    emit(&mut w, 0xE201_1001); // and r1, r1, #1
    emit(&mut w, 0xE181_1082); // orr r1, r1, r2, lsl #1
    emit(&mut w, 0xE585_1018); // str r1, [r5, #0x18]

    let skip_flags_idx = w.len();
    // Cache 4 current moves + new_move once per PokeParam*
    emit(&mut w, 0xE596_6000); // ldr r6, [r6] (WazaOboeData*)
    emit(&mut w, 0xE356_0000); // cmp r6, #0
    let beq_skip_cache1 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE596_7010); // ldr r7, [r6, #0x10] (PokeParam*)
    emit(&mut w, 0xE357_0000); // cmp r7, #0
    let beq_skip_cache2 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE595_1014); // ldr r1, [r5, #0x14] (cached_poke_ptr)
    emit(&mut w, 0xE157_0001); // cmp r7, r1
    let beq_skip_cache3 = emit(&mut w, 0x0A00_0000);

    emit(&mut w, 0xE1D6_00B0); // ldrh r0, [r6] (new_move_id)
    emit(&mut w, 0xE1C5_02B8); // strh r0, [r5, #0x28]
    let mut bl_slots = [0usize; 4];
    for slot in 0u32..4 {
        emit(&mut w, 0xE1A0_0007); // mov r0, r7
        emit(&mut w, 0xE3A0_1000 | slot); // mov r1, #slot
        bl_slots[slot as usize] = emit(&mut w, 0xEB00_0000); // bl get_move_addr
        emit(&mut w, 0xE1C5_02B0 | (slot * 2)); // strh r0, [r5, #(0x20 + slot*2)]
    }
    emit(&mut w, 0xE585_7014); // str r7, [r5, #0x14] (cached_poke_ptr = r7)

    let check_cmd_idx = w.len();
    emit(&mut w, 0xE594_0044); // ldr r0, [r4, #0x44] (Lower*)
    emit(&mut w, 0xE350_0000); // cmp r0, #0
    let beq_done1 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE595_3004); // ldr r3, [r5, #0x04] (cmd)
    emit(&mut w, 0xE353_0001); // cmp r3, #1 (forget slot)
    let beq_cmd1 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE353_0002); // cmp r3, #2 (cancel)
    let beq_cmd2 = emit(&mut w, 0x0A00_0000);
    let b_done_idle = emit(&mut w, 0xEA00_0000);

    // cmd 1: forget slot (0..=3)
    let cmd1_idx = w.len();
    emit(&mut w, 0xE595_1008); // ldr r1, [r5, #0x08]
    emit(&mut w, 0xE351_0004); // cmp r1, #4
    let bcs_done = emit(&mut w, 0x2A00_0000); // bcs done
    emit(&mut w, 0xE5C0_105A); // strb r1, [r0, #0x5a] (slot)
    emit(&mut w, 0xE3A0_1001); // mov r1, #1
    emit(&mut w, 0xE5C0_1059); // strb r1, [r0, #0x59] (learned = 1)
    emit(&mut w, 0xE5C0_1018); // strb r1, [r0, #0x18] (finished = 1)
    let b_ack1 = emit(&mut w, 0xEA00_0000);

    // cmd 2: cancel (slot = 4, learned = 0, finished = 1)
    let cmd2_idx = w.len();
    emit(&mut w, 0xE3A0_1004); // mov r1, #4
    emit(&mut w, 0xE5C0_105A); // strb r1, [r0, #0x5a]
    emit(&mut w, 0xE3A0_1000); // mov r1, #0
    emit(&mut w, 0xE5C0_1059); // strb r1, [r0, #0x59]
    emit(&mut w, 0xE3A0_1001); // mov r1, #1
    emit(&mut w, 0xE5C0_1018); // strb r1, [r0, #0x18]

    let ack_idx = w.len();
    emit(&mut w, 0xE3A0_1000); // mov r1, #0
    emit(&mut w, 0xE585_1004); // str r1, [r5, #0x04]
    emit(&mut w, 0xE595_100C); // ldr r1, [r5, #0x0c]
    emit(&mut w, 0xE281_1001); // add r1, r1, #1
    emit(&mut w, 0xE585_100C); // str r1, [r5, #0x0c]

    let done_idx = w.len();
    emit(&mut w, 0xE8BD_40EF); // pop {r0, r1, r2, r3, r5, r6, r7, lr}
    emit(&mut w, OBOE_DISPLACED_INSN); // ldr r0, [r4, #0x44]
    let b_ret = emit(&mut w, 0xEA00_0000);

    let lit_mb = w.len();
    emit(&mut w, sites.mailbox_addr);
    let lit_dl = w.len();
    emit(&mut w, sites.data_lit_addr);

    w[ldr_mb] = encode_ldr_pc(5, addr_at(ldr_mb), addr_at(lit_mb))?;
    w[ldr_dl] = encode_ldr_pc(6, addr_at(ldr_dl), addr_at(lit_dl))?;
    w[beq_no_flags] = encode_arm_cond_branch(0x0, addr_at(beq_no_flags), addr_at(skip_flags_idx))?;
    w[beq_skip_cache1] =
        encode_arm_cond_branch(0x0, addr_at(beq_skip_cache1), addr_at(check_cmd_idx))?;
    w[beq_skip_cache2] =
        encode_arm_cond_branch(0x0, addr_at(beq_skip_cache2), addr_at(check_cmd_idx))?;
    w[beq_skip_cache3] =
        encode_arm_cond_branch(0x0, addr_at(beq_skip_cache3), addr_at(check_cmd_idx))?;
    for idx in bl_slots {
        w[idx] = encode_arm_branch(addr_at(idx), sites.get_move_addr, true)?;
    }
    w[beq_done1] = encode_arm_cond_branch(0x0, addr_at(beq_done1), addr_at(done_idx))?;
    w[beq_cmd1] = encode_arm_cond_branch(0x0, addr_at(beq_cmd1), addr_at(cmd1_idx))?;
    w[beq_cmd2] = encode_arm_cond_branch(0x0, addr_at(beq_cmd2), addr_at(cmd2_idx))?;
    w[b_done_idle] = encode_arm_branch(addr_at(b_done_idle), addr_at(done_idx), false)?;
    w[bcs_done] = encode_arm_cond_branch(0x2, addr_at(bcs_done), addr_at(done_idx))?;
    w[b_ack1] = encode_arm_branch(addr_at(b_ack1), addr_at(ack_idx), false)?;
    w[b_ret] = encode_arm_branch(addr_at(b_ret), sites.resume_addr, false)?;

    if w.len() * 4 > OBOE_CODE_SIZE {
        return None;
    }
    Some(w)
}

// ── 2. DllWazaOmoidashi.cro Scanner & Trampoline (Screen 39) ────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WazaOmoidashiHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub get_move_addr: u32,
    pub get_count_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

pub fn scan_dllwazaomoidashi_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<WazaOmoidashiHookSites, &'static str> {
    let (code_rel, text_limit, cave_rel) =
        cro_text_and_cave(cro_base, cro_buf, seg1_addr, OMOIDASHI_TOTAL_CAVE)?;
    let upd_rel = find_masked_sig(cro_buf, code_rel, text_limit, &OMOIDASHI_UPDATE_SIG)
        .ok_or("sig-omoi-upd")?;
    let mv_rel = find_masked_sig(cro_buf, code_rel, text_limit, &OMOIDASHI_GET_MOVE_SIG)
        .ok_or("sig-omoi-mv")?;
    let cnt_rel = find_masked_sig(cro_buf, code_rel, text_limit, &OMOIDASHI_GET_COUNT_SIG)
        .ok_or("sig-omoi-cnt")?;
    let mv_bl_addr = cro_base.wrapping_add((mv_rel + OMOIDASHI_GET_MOVE_BL_OFFSET) as u32);
    let mv_bl_insn =
        read_u32_le(cro_buf, mv_rel + OMOIDASHI_GET_MOVE_BL_OFFSET).ok_or("bad-cro")?;
    let get_move_addr =
        decode_arm_branch_or_bl_target(mv_bl_addr, mv_bl_insn).ok_or("sig-omoi-mvbl")?;
    let cnt_bl_addr = cro_base.wrapping_add((cnt_rel + OMOIDASHI_GET_COUNT_BL_OFFSET) as u32);
    let cnt_bl_insn =
        read_u32_le(cro_buf, cnt_rel + OMOIDASHI_GET_COUNT_BL_OFFSET).ok_or("bad-cro")?;
    let get_count_addr =
        decode_arm_branch_or_bl_target(cnt_bl_addr, cnt_bl_insn).ok_or("sig-omoi-cntbl")?;

    let hook_addr = cro_base.wrapping_add((upd_rel + OMOIDASHI_HOOK_OFFSET) as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    Ok(WazaOmoidashiHookSites {
        hook_addr,
        resume_addr: hook_addr.wrapping_add(4),
        get_move_addr,
        get_count_addr,
        cave_addr,
        mailbox_addr: cave_addr.wrapping_add(OMOIDASHI_CODE_SIZE as u32),
    })
}

pub fn build_wazaomoidashi_trampoline(sites: &WazaOmoidashiHookSites) -> Option<Vec<u32>> {
    let mut w = Vec::<u32>::new();
    let emit = |w: &mut Vec<u32>, insn: u32| -> usize {
        let idx = w.len();
        w.push(insn);
        idx
    };
    let addr_at = |idx: usize| sites.cave_addr.wrapping_add((idx * 4) as u32);

    // 10-reg push preserves 8-byte SP alignment across BL calls (`r5` = SelectWazaProc*).
    emit(&mut w, 0xE92D_43DF); // push {r0, r1, r2, r3, r4, r6, r7, r8, r9, lr}
    let ldr_mb = emit(&mut w, 0xE1A0_0000); // ldr r6, [pc, #lit_mb]

    emit(&mut w, 0xE596_1000); // ldr r1, [r6, #0]
    emit(&mut w, 0xE281_1001); // add r1, r1, #1
    emit(&mut w, 0xE586_1000); // str r1, [r6, #0]
    emit(&mut w, 0xE586_5010); // str r5, [r6, #0x10] (work_ptr)

    // Pointer chain: ParentView = [r5, #0x40] -> LowerView = [+0x7c] -> list_obj = [+0x88]
    emit(&mut w, 0xE595_0040); // ldr r0, [r5, #0x40] (ParentView*)
    emit(&mut w, 0xE350_0000); // cmp r0, #0
    let beq_skip_cache1 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE590_007C); // ldr r0, [r0, #0x7c] (LowerView*)
    emit(&mut w, 0xE350_0000); // cmp r0, #0
    let beq_skip_cache2 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE590_7088); // ldr r7, [r0, #0x88] (WazaOboeList*)
    emit(&mut w, 0xE357_0000); // cmp r7, #0
    let beq_skip_cache3 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE596_1014); // ldr r1, [r6, #0x14] (cached_list_ptr)
    emit(&mut w, 0xE157_0001); // cmp r7, r1
    let beq_skip_cache4 = emit(&mut w, 0x0A00_0000);

    emit(&mut w, 0xE1A0_0007); // mov r0, r7
    let bl_cnt = emit(&mut w, 0xEB00_0000); // bl get_count_addr
    emit(&mut w, 0xE350_0080); // cmp r0, #128
    emit(&mut w, 0x83A0_0080); // movhi r0, #128
    emit(&mut w, 0xE1A0_8000); // mov r8, r0 (count)
    emit(&mut w, 0xE586_8018); // str r8, [r6, #0x18] (move_count)
    emit(&mut w, 0xE3A0_9000); // mov r9, #0 (i)

    let loop_idx = w.len();
    emit(&mut w, 0xE159_0008); // cmp r9, r8
    let bcs_loop_end = emit(&mut w, 0x2A00_0000);
    emit(&mut w, 0xE1A0_0007); // mov r0, r7
    emit(&mut w, 0xE1A0_1009); // mov r1, r9
    let bl_mv = emit(&mut w, 0xEB00_0000); // bl get_move_addr
    emit(&mut w, 0xE286_2020); // add r2, r6, #0x20
    emit(&mut w, 0xE082_2089); // add r2, r2, r9, lsl #1
    emit(&mut w, 0xE1C2_00B0); // strh r0, [r2]
    emit(&mut w, 0xE289_9001); // add r9, r9, #1
    let b_loop = emit(&mut w, 0xEA00_0000);

    let loop_end_idx = w.len();
    emit(&mut w, 0xE586_7014); // str r7, [r6, #0x14] (cached_list_ptr = r7)

    let check_cmd_idx = w.len();
    emit(&mut w, 0xE596_3004); // ldr r3, [r6, #0x04] (cmd)
    emit(&mut w, 0xE353_0000); // cmp r3, #0
    let beq_norm1 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE595_003C); // ldr r0, [r5, #0x3c] (SelectWazaParam*)
    emit(&mut w, 0xE350_0000); // cmp r0, #0
    let beq_norm2 = emit(&mut w, 0x0A00_0000);

    emit(&mut w, 0xE353_0001); // cmp r3, #1 (select move)
    let bne_chk_cancel = emit(&mut w, 0x1A00_0000);
    emit(&mut w, 0xE596_1008); // ldr r1, [r6, #0x08] (move_id)
    emit(&mut w, 0xE351_0000); // cmp r1, #0
    let beq_norm3 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE1C0_10BE); // strh r1, [r0, #14] (param->selected_move_id)
    emit(&mut w, 0xE3A0_1000); // mov r1, #0
    emit(&mut w, 0xE5C0_100C); // strb r1, [r0, #0x0c] (param->result = 0 = selected)
    let b_finish = emit(&mut w, 0xEA00_0000);

    let chk_cancel_idx = w.len();
    emit(&mut w, 0xE353_0002); // cmp r3, #2 (cancel)
    let bne_norm4 = emit(&mut w, 0x1A00_0000);
    emit(&mut w, 0xE3A0_1001); // mov r1, #1
    emit(&mut w, 0xE5C0_100C); // strb r1, [r0, #0x0c] (param->result = 1 = canceled)

    let finish_idx = w.len();
    emit(&mut w, 0xE3A0_1000); // mov r1, #0
    emit(&mut w, 0xE586_1004); // str r1, [r6, #0x04] (cmd = 0)
    emit(&mut w, 0xE596_100C); // ldr r1, [r6, #0x0c]
    emit(&mut w, 0xE281_1001); // add r1, r1, #1
    emit(&mut w, 0xE586_100C); // str r1, [r6, #0x0c]
    emit(&mut w, 0xE28D_D028); // add sp, sp, #40 (drop saved 10 regs)
    emit(&mut w, 0xE3A0_0001); // mov r0, #1 (PROC_RES_FINISH)
    emit(&mut w, 0xE8BD_8070); // pop {r4, r5, r6, pc} (SelectWazaProc::Update epilogue!)

    let norm_idx = w.len();
    emit(&mut w, 0xE8BD_43DF); // pop {r0, r1, r2, r3, r4, r6, r7, r8, r9, lr}
    emit(&mut w, OMOIDASHI_DISPLACED_INSN); // ldr r4, [r5, #0x44]
    let b_ret = emit(&mut w, 0xEA00_0000);

    let lit_mb = w.len();
    emit(&mut w, sites.mailbox_addr);

    w[ldr_mb] = encode_ldr_pc(6, addr_at(ldr_mb), addr_at(lit_mb))?;
    for idx in [
        beq_skip_cache1,
        beq_skip_cache2,
        beq_skip_cache3,
        beq_skip_cache4,
    ] {
        w[idx] = encode_arm_cond_branch(0x0, addr_at(idx), addr_at(check_cmd_idx))?;
    }
    w[bl_cnt] = encode_arm_branch(addr_at(bl_cnt), sites.get_count_addr, true)?;
    w[bcs_loop_end] = encode_arm_cond_branch(0x2, addr_at(bcs_loop_end), addr_at(loop_end_idx))?;
    w[bl_mv] = encode_arm_branch(addr_at(bl_mv), sites.get_move_addr, true)?;
    w[b_loop] = encode_arm_branch(addr_at(b_loop), addr_at(loop_idx), false)?;
    w[beq_norm1] = encode_arm_cond_branch(0x0, addr_at(beq_norm1), addr_at(norm_idx))?;
    w[beq_norm2] = encode_arm_cond_branch(0x0, addr_at(beq_norm2), addr_at(norm_idx))?;
    w[bne_chk_cancel] =
        encode_arm_cond_branch(0x1, addr_at(bne_chk_cancel), addr_at(chk_cancel_idx))?;
    w[beq_norm3] = encode_arm_cond_branch(0x0, addr_at(beq_norm3), addr_at(norm_idx))?;
    w[b_finish] = encode_arm_branch(addr_at(b_finish), addr_at(finish_idx), false)?;
    w[bne_norm4] = encode_arm_cond_branch(0x1, addr_at(bne_norm4), addr_at(norm_idx))?;
    w[b_ret] = encode_arm_branch(addr_at(b_ret), sites.resume_addr, false)?;

    if w.len() * 4 > OMOIDASHI_CODE_SIZE {
        return None;
    }
    Some(w)
}

// ── 3. DllBattlePartySelect.cro Scanner & Trampoline (Screen 14) ────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BpsHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

pub fn scan_dllbattlepartyselect_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<BpsHookSites, &'static str> {
    let (code_rel, text_limit, cave_rel) =
        cro_text_and_cave(cro_base, cro_buf, seg1_addr, BPS_TOTAL_CAVE)?;
    let upd_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &BPS_UPDATE_SIG).ok_or("sig-bps")?;
    let hook_addr = cro_base.wrapping_add((upd_rel + BPS_HOOK_OFFSET) as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    Ok(BpsHookSites {
        hook_addr,
        resume_addr: hook_addr.wrapping_add(4),
        cave_addr,
        mailbox_addr: cave_addr.wrapping_add(BPS_CODE_SIZE as u32),
    })
}

pub fn build_bps_trampoline(sites: &BpsHookSites) -> Option<Vec<u32>> {
    let mut w = Vec::<u32>::new();
    let emit = |w: &mut Vec<u32>, insn: u32| -> usize {
        let idx = w.len();
        w.push(insn);
        idx
    };
    let addr_at = |idx: usize| sites.cave_addr.wrapping_add((idx * 4) as u32);

    emit(&mut w, 0xE92D_400E); // push {r1, r2, r3, lr}
    let ldr_mb = emit(&mut w, 0xE1A0_0000); // ldr r2, [pc, #lit_mb]

    emit(&mut w, 0xE592_3000); // ldr r3, [r2, #0]
    emit(&mut w, 0xE283_3001); // add r3, r3, #1
    emit(&mut w, 0xE582_3000); // str r3, [r2, #0]
    emit(&mut w, 0xE582_4010); // str r4, [r2, #0x10] (MainSystem*)
    emit(&mut w, 0xE5D4_1028); // ldrb r1, [r4, #0x28] (cur_state)
    emit(&mut w, 0xE582_1014); // str r1, [r2, #0x14]
    emit(&mut w, 0xE5D4_3029); // ldrb r3, [r4, #0x29] (decided_flag)
    emit(&mut w, 0xE582_3018); // str r3, [r2, #0x18]

    emit(&mut w, 0xE592_3004); // ldr r3, [r2, #0x04] (cmd)
    emit(&mut w, 0xE353_0001); // cmp r3, #1
    let bne_norm1 = emit(&mut w, 0x1A00_0000);
    emit(&mut w, 0xE351_0001); // cmp r1, #1 (interactive state 1)
    let bne_norm2 = emit(&mut w, 0x1A00_0000);
    emit(&mut w, 0xE594_3024); // ldr r3, [r4, #0x24] (Param*)
    emit(&mut w, 0xE353_0000); // cmp r3, #0
    let beq_norm3 = emit(&mut w, 0x0A00_0000);
    emit(&mut w, 0xE592_1008); // ldr r1, [r2, #0x08] (choice)
    emit(&mut w, 0xE351_0004); // cmp r1, #4
    let bcs_norm4 = emit(&mut w, 0x2A00_0000);

    emit(&mut w, 0xE5C3_1001); // strb r1, [r3, #0x01] (param->choice)
    emit(&mut w, 0xE3A0_1001); // mov r1, #1
    emit(&mut w, 0xE5C4_1029); // strb r1, [r4, #0x29] (decided = 1)
    emit(&mut w, 0xE3A0_1000); // mov r1, #0
    emit(&mut w, 0xE582_1004); // str r1, [r2, #0x04] (cmd = 0)
    emit(&mut w, 0xE592_300C); // ldr r3, [r2, #0x0c]
    emit(&mut w, 0xE283_3001); // add r3, r3, #1
    emit(&mut w, 0xE582_300C); // str r3, [r2, #0x0c]

    let norm_idx = w.len();
    emit(&mut w, 0xE8BD_400E); // pop {r1, r2, r3, lr}
    emit(&mut w, 0xE5D4_0028); // ldrb r0, [r4, #0x28] (`r4 == r0` at entry)
    let b_ret = emit(&mut w, 0xEA00_0000);

    let lit_mb = w.len();
    emit(&mut w, sites.mailbox_addr);

    w[ldr_mb] = encode_ldr_pc(2, addr_at(ldr_mb), addr_at(lit_mb))?;
    w[bne_norm1] = encode_arm_cond_branch(0x1, addr_at(bne_norm1), addr_at(norm_idx))?;
    w[bne_norm2] = encode_arm_cond_branch(0x1, addr_at(bne_norm2), addr_at(norm_idx))?;
    w[beq_norm3] = encode_arm_cond_branch(0x0, addr_at(beq_norm3), addr_at(norm_idx))?;
    w[bcs_norm4] = encode_arm_cond_branch(0x2, addr_at(bcs_norm4), addr_at(norm_idx))?;
    w[b_ret] = encode_arm_branch(addr_at(b_ret), sites.resume_addr, false)?;

    if w.len() * 4 > BPS_CODE_SIZE {
        return None;
    }
    Some(w)
}

// ── 4. DllHologramMail.cro Scanner & Trampoline (Screens 43 & 44) ───────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HologramMailHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

pub fn scan_dllhologrammail_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<HologramMailHookSites, &'static str> {
    let (code_rel, text_limit, cave_rel) =
        cro_text_and_cave(cro_base, cro_buf, seg1_addr, HOLO_TOTAL_CAVE)?;
    let sig_rel = find_masked_sig(cro_buf, code_rel, text_limit, &HOLO_UPDATE_SIG)
        .ok_or("sig-holo")?;
    let hook_addr = cro_base.wrapping_add((sig_rel + HOLO_HOOK_OFFSET) as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    Ok(HologramMailHookSites {
        hook_addr,
        resume_addr: hook_addr.wrapping_add(4),
        cave_addr,
        mailbox_addr: cave_addr.wrapping_add(HOLO_CODE_SIZE as u32),
    })
}

pub fn build_hologrammail_trampoline(sites: &HologramMailHookSites) -> Option<Vec<u32>> {
    let mut w = Vec::<u32>::new();
    let emit = |w: &mut Vec<u32>, insn: u32| -> usize {
        let idx = w.len();
        w.push(insn);
        idx
    };
    let addr_at = |idx: usize| sites.cave_addr.wrapping_add((idx * 4) as u32);

    emit(&mut w, 0xE92D_0027); // push {r0, r1, r2, r5}
    let ldr_mb = emit(&mut w, 0xE1A0_0000); // ldr r5, [pc, #lit_mb]
    emit(&mut w, 0xE595_1000); // ldr r1, [r5, #0]
    emit(&mut w, 0xE281_1001); // add r1, r1, #1
    emit(&mut w, 0xE585_1000); // str r1, [r5, #0]

    // init_mode ([r4, #0x3C] -> byte at +0): 0 = direct playback, 1 = archive
    emit(&mut w, 0xE3A0_1001); // mov r1, #1
    emit(&mut w, 0xE594_003C); // ldr r0, [r4, #0x3c]
    emit(&mut w, 0xE350_0000); // cmp r0, #0
    emit(&mut w, 0x15D0_1000); // ldrbne r1, [r0]
    emit(&mut w, 0xE585_1004); // str r1, [r5, #4]

    // is_playing ([r4, #0x40] -> ParentView +0x90 -> LocalHologramView +0xCD)
    emit(&mut w, 0xE3A0_2000); // mov r2, #0
    emit(&mut w, 0xE594_0040); // ldr r0, [r4, #0x40]
    emit(&mut w, 0xE350_0000); // cmp r0, #0
    emit(&mut w, 0x1590_0090); // ldrne r0, [r0, #0x90]
    emit(&mut w, 0x1350_0000); // cmpne r0, #0
    emit(&mut w, 0x15D0_20CD); // ldrbne r2, [r0, #0xcd]
    emit(&mut w, 0xE585_2008); // str r2, [r5, #8]

    emit(&mut w, 0xE8BD_0027); // pop {r0, r1, r2, r5}
    emit(&mut w, HOLO_DISPLACED_INSN); // ldr r0, [r0, #0x40]
    let b_ret = emit(&mut w, 0xEA00_0000);

    let lit_mb = w.len();
    emit(&mut w, sites.mailbox_addr);

    w[ldr_mb] = encode_ldr_pc(5, addr_at(ldr_mb), addr_at(lit_mb))?;
    w[b_ret] = encode_arm_branch(addr_at(b_ret), sites.resume_addr, false)?;

    if w.len() * 4 > HOLO_CODE_SIZE {
        return None;
    }
    Some(w)
}

// ── 5. DllPromotion.cro Scanner & Trampoline (Screens 47 & 48) ──────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromotionHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

pub fn scan_dllpromotion_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<PromotionHookSites, &'static str> {
    let (code_rel, text_limit, cave_rel) =
        cro_text_and_cave(cro_base, cro_buf, seg1_addr, PROMO_TOTAL_CAVE)?;
    let sig_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &PROMO_UPDATE_SIG).ok_or("sig-promo")?;
    let hook_addr = cro_base.wrapping_add((sig_rel + PROMO_HOOK_OFFSET) as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    Ok(PromotionHookSites {
        hook_addr,
        resume_addr: hook_addr.wrapping_add(4),
        cave_addr,
        mailbox_addr: cave_addr.wrapping_add(PROMO_CODE_SIZE as u32),
    })
}

pub fn build_promotion_trampoline(sites: &PromotionHookSites) -> Option<Vec<u32>> {
    let mut w = Vec::<u32>::new();
    let emit = |w: &mut Vec<u32>, insn: u32| -> usize {
        let idx = w.len();
        w.push(insn);
        idx
    };
    let addr_at = |idx: usize| sites.cave_addr.wrapping_add((idx * 4) as u32);

    // Save {r1, r2, r3} so r0 (EditScene*) stays completely untouched for PROMO_DISPLACED_INSN.
    emit(&mut w, 0xE92D_000E); // push {r1, r2, r3}
    let ldr_mb = emit(&mut w, 0xE1A0_0000); // ldr r2, [pc, #lit_mb]
    emit(&mut w, 0xE592_1000); // ldr r1, [r2, #0]
    emit(&mut w, 0xE281_1001); // add r1, r1, #1
    emit(&mut w, 0xE582_1000); // str r1, [r2, #0]
    emit(&mut w, 0xE582_4010); // str r4, [r2, #0x10] (MB_WORK_PTR = EditScene*)

    // MB_AUX0 (+0x14) = substate ([r4, #0x36]) | (outer_state ([r4, #0x4c]) << 8)
    emit(&mut w, 0xE5D4_1036); // ldrb r1, [r4, #0x36]
    emit(&mut w, 0xE5D4_304C); // ldrb r3, [r4, #0x4c]
    emit(&mut w, 0xE181_1403); // orr r1, r1, r3, lsl #8
    emit(&mut w, 0xE582_1014); // str r1, [r2, #0x14]

    // MB_AUX1 (+0x18) = edit_category ([r4, #0x44])
    emit(&mut w, 0xE594_1044); // ldr r1, [r4, #0x44]
    emit(&mut w, 0xE582_1018); // str r1, [r2, #0x18]

    emit(&mut w, 0xE8BD_000E); // pop {r1, r2, r3}
    emit(&mut w, PROMO_DISPLACED_INSN); // ldrb r0, [r0, #0x4c]
    let b_ret = emit(&mut w, 0xEA00_0000);

    let lit_mb = w.len();
    emit(&mut w, sites.mailbox_addr);

    w[ldr_mb] = encode_ldr_pc(2, addr_at(ldr_mb), addr_at(lit_mb))?;
    w[b_ret] = encode_arm_branch(addr_at(b_ret), sites.resume_addr, false)?;

    if w.len() * 4 > PROMO_CODE_SIZE {
        return None;
    }
    Some(w)
}

// ── Per-CRO state managers ──────────────────────────────────────────────────

#[derive(Default)]
struct OboeHookState {
    cro_base: Option<u32>,
    installed: bool,
    sites: Option<WazaOboeHookSites>,
    session_id: u32,
    last_hb: u32,
    stale_frames: u8,
    last_work_ptr: u32,
    moves: [u16; 4],
    new_move: u16,
    allow_hm: bool,
    finished: bool,
}

#[derive(Default)]
struct OmoidashiHookState {
    cro_base: Option<u32>,
    installed: bool,
    sites: Option<WazaOmoidashiHookSites>,
    session_id: u32,
    last_hb: u32,
    stale_frames: u8,
    last_work_ptr: u32,
    moves: Vec<u16>,
}

#[derive(Default)]
struct BpsHookState {
    cro_base: Option<u32>,
    installed: bool,
    sites: Option<BpsHookSites>,
    session_id: u32,
    last_hb: u32,
    stale_frames: u8,
    last_work_ptr: u32,
    cur_state: u32,
    decided: bool,
}

#[derive(Default)]
struct HologramMailHookState {
    cro_base: Option<u32>,
    installed: bool,
    sites: Option<HologramMailHookSites>,
    last_hb: u32,
    stale_frames: u8,
    init_mode: u32,
    is_playing: bool,
}

#[derive(Default)]
struct PromotionHookState {
    cro_base: Option<u32>,
    installed: bool,
    sites: Option<PromotionHookSites>,
    last_hb: u32,
    stale_frames: u8,
    outer_state: u8,
    substate: u8,
    category: u8,
}

#[derive(Default)]
pub struct FacilityHookSuite {
    oboe: OboeHookState,
    omoidashi: OmoidashiHookState,
    bps: BpsHookState,
    holo: HologramMailHookState,
    promo: PromotionHookState,
}

impl FacilityHookSuite {
    pub fn reset(&mut self) {
        *self = Self::default();
        reset_facility_state();
    }

    pub fn sync_before_frame(&mut self, system: &mut System) -> (Vec<(String, u32)>, Vec<String>) {
        let mut dirty = Vec::new();
        let mut toasts = Vec::new();

        // 1. DllWazaOboe.cro
        let dll_oboe = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllWazaOboe"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        match dll_oboe {
            None => {
                if self.oboe.cro_base.is_some() {
                    self.oboe = OboeHookState::default();
                }
            }
            Some((cro_base, cro_size, seg1_addr)) => {
                if self.oboe.cro_base != Some(cro_base) {
                    self.oboe.cro_base = Some(cro_base);
                    self.oboe.installed = false;
                    self.oboe.sites = None;
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if let Ok(sites) = scan_dllwazaoboe_hook(cro_base, &cro_buf, seg1_addr) {
                        if let Some(code) = build_wazaoboe_trampoline(&sites) {
                            if let Some(branch) =
                                encode_arm_branch(sites.hook_addr, sites.cave_addr, false)
                            {
                                if system.memory.is_readable(sites.hook_addr, 4)
                                    && system
                                        .memory
                                        .is_readable(sites.cave_addr, OBOE_TOTAL_CAVE as u32)
                                    && zero_range(
                                        &mut system.memory,
                                        sites.mailbox_addr,
                                        OBOE_MAILBOX_SIZE,
                                    )
                                    && write_u32_slice(&mut system.memory, sites.cave_addr, &code)
                                    && system.memory.write32_privileged(sites.hook_addr, branch)
                                {
                                    self.oboe.installed = true;
                                    self.oboe.sites = Some(sites);
                                    dirty.push(("DllWazaOboe".to_owned(), cro_base));
                                }
                            }
                        }
                    }
                }
                if self.oboe.installed {
                    if let Some(sites) = self.oboe.sites {
                        let hb = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_HEARTBEAT)
                            .unwrap_or(0);
                        let work = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_WORK_PTR)
                            .unwrap_or(0);
                        let flags = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_AUX1)
                            .unwrap_or(0);
                        if hb != self.oboe.last_hb && work != 0 {
                            if work != self.oboe.last_work_ptr {
                                self.oboe.session_id = self.oboe.session_id.wrapping_add(1).max(1);
                                self.oboe.last_work_ptr = work;
                            }
                            self.oboe.last_hb = hb;
                            self.oboe.stale_frames = 0;
                            self.oboe.allow_hm = (flags & 1) != 0;
                            self.oboe.finished = (flags & 2) != 0;
                            for i in 0..4usize {
                                self.oboe.moves[i] = read_u16_mem(
                                    &mut system.memory,
                                    sites.mailbox_addr + 0x20 + (i as u32) * 2,
                                )
                                .unwrap_or(0);
                            }
                            self.oboe.new_move =
                                read_u16_mem(&mut system.memory, sites.mailbox_addr + 0x28)
                                    .unwrap_or(0);
                        } else {
                            self.oboe.stale_frames = self.oboe.stale_frames.saturating_add(1);
                        }
                    }
                }
            }
        }

        // 2. DllWazaOmoidashi.cro
        let dll_omoi = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllWazaOmoidashi"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        match dll_omoi {
            None => {
                if self.omoidashi.cro_base.is_some() {
                    self.omoidashi = OmoidashiHookState::default();
                }
            }
            Some((cro_base, cro_size, seg1_addr)) => {
                if self.omoidashi.cro_base != Some(cro_base) {
                    self.omoidashi.cro_base = Some(cro_base);
                    self.omoidashi.installed = false;
                    self.omoidashi.sites = None;
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if let Ok(sites) = scan_dllwazaomoidashi_hook(cro_base, &cro_buf, seg1_addr) {
                        if let Some(code) = build_wazaomoidashi_trampoline(&sites) {
                            if let Some(branch) =
                                encode_arm_branch(sites.hook_addr, sites.cave_addr, false)
                            {
                                if system.memory.is_readable(sites.hook_addr, 4)
                                    && system
                                        .memory
                                        .is_readable(sites.cave_addr, OMOIDASHI_TOTAL_CAVE as u32)
                                    && zero_range(
                                        &mut system.memory,
                                        sites.mailbox_addr,
                                        OMOIDASHI_MAILBOX_SIZE,
                                    )
                                    && write_u32_slice(&mut system.memory, sites.cave_addr, &code)
                                    && system.memory.write32_privileged(sites.hook_addr, branch)
                                {
                                    self.omoidashi.installed = true;
                                    self.omoidashi.sites = Some(sites);
                                    dirty.push(("DllWazaOmoidashi".to_owned(), cro_base));
                                }
                            }
                        }
                    }
                }
                if self.omoidashi.installed {
                    if let Some(sites) = self.omoidashi.sites {
                        let hb = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_HEARTBEAT)
                            .unwrap_or(0);
                        let work = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_WORK_PTR)
                            .unwrap_or(0);
                        let cnt = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_AUX1)
                            .unwrap_or(0)
                            .min(OMOIDASHI_MAX_MOVES as u32) as usize;
                        if hb != self.omoidashi.last_hb && work != 0 {
                            if work != self.omoidashi.last_work_ptr {
                                self.omoidashi.session_id =
                                    self.omoidashi.session_id.wrapping_add(1).max(1);
                                self.omoidashi.last_work_ptr = work;
                            }
                            self.omoidashi.last_hb = hb;
                            self.omoidashi.stale_frames = 0;
                            if self.omoidashi.moves.len() != cnt {
                                let mut mvs = Vec::with_capacity(cnt);
                                for i in 0..cnt {
                                    let mv = read_u16_mem(
                                        &mut system.memory,
                                        sites.mailbox_addr + 0x20 + (i as u32) * 2,
                                    )
                                    .unwrap_or(0);
                                    if mv > 0 {
                                        mvs.push(mv);
                                    }
                                }
                                self.omoidashi.moves = mvs;
                            }
                        } else {
                            self.omoidashi.stale_frames =
                                self.omoidashi.stale_frames.saturating_add(1);
                        }
                    }
                }
            }
        }

        // 3. DllBattlePartySelect.cro
        let dll_bps = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllBattlePartySelect"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        match dll_bps {
            None => {
                if self.bps.cro_base.is_some() {
                    self.bps = BpsHookState::default();
                }
            }
            Some((cro_base, cro_size, seg1_addr)) => {
                if self.bps.cro_base != Some(cro_base) {
                    self.bps.cro_base = Some(cro_base);
                    self.bps.installed = false;
                    self.bps.sites = None;
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if let Ok(sites) =
                        scan_dllbattlepartyselect_hook(cro_base, &cro_buf, seg1_addr)
                    {
                        if let Some(code) = build_bps_trampoline(&sites) {
                            if let Some(branch) =
                                encode_arm_branch(sites.hook_addr, sites.cave_addr, false)
                            {
                                if system.memory.is_readable(sites.hook_addr, 4)
                                    && system
                                        .memory
                                        .is_readable(sites.cave_addr, BPS_TOTAL_CAVE as u32)
                                    && zero_range(
                                        &mut system.memory,
                                        sites.mailbox_addr,
                                        BPS_MAILBOX_SIZE,
                                    )
                                    && write_u32_slice(&mut system.memory, sites.cave_addr, &code)
                                    && system.memory.write32_privileged(sites.hook_addr, branch)
                                {
                                    self.bps.installed = true;
                                    self.bps.sites = Some(sites);
                                    dirty.push(("DllBattlePartySelect".to_owned(), cro_base));
                                }
                            }
                        }
                    }
                }
                if self.bps.installed {
                    if let Some(sites) = self.bps.sites {
                        let hb = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_HEARTBEAT)
                            .unwrap_or(0);
                        let work = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_WORK_PTR)
                            .unwrap_or(0);
                        let st = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_AUX0)
                            .unwrap_or(0);
                        let dec = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_AUX1)
                            .unwrap_or(0);
                        if hb != self.bps.last_hb && work != 0 {
                            if work != self.bps.last_work_ptr {
                                self.bps.session_id = self.bps.session_id.wrapping_add(1).max(1);
                                self.bps.last_work_ptr = work;
                            }
                            self.bps.last_hb = hb;
                            self.bps.stale_frames = 0;
                            self.bps.cur_state = st;
                            self.bps.decided = dec != 0;
                        } else {
                            self.bps.stale_frames = self.bps.stale_frames.saturating_add(1);
                        }
                    }
                }
            }
        }

        // 4. DllHologramMail.cro (Screens 43 & 44: Archive vs Live Playback detection)
        let dll_holo = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllHologramMail"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        match dll_holo {
            None => {
                if self.holo.cro_base.is_some() {
                    self.holo = HologramMailHookState::default();
                }
                HOLO_PLAYBACK_ACTIVE.store(false, Ordering::Release);
            }
            Some((cro_base, cro_size, seg1_addr)) => {
                if self.holo.cro_base != Some(cro_base) {
                    self.holo.cro_base = Some(cro_base);
                    self.holo.installed = false;
                    self.holo.sites = None;
                    self.holo.init_mode = 1;
                    self.holo.is_playing = false;
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if let Ok(sites) = scan_dllhologrammail_hook(cro_base, &cro_buf, seg1_addr) {
                        if let Some(code) = build_hologrammail_trampoline(&sites) {
                            if let Some(branch) =
                                encode_arm_branch(sites.hook_addr, sites.cave_addr, false)
                            {
                                if system.memory.is_readable(sites.hook_addr, 4)
                                    && system
                                        .memory
                                        .is_readable(sites.cave_addr, HOLO_TOTAL_CAVE as u32)
                                    && zero_range(
                                        &mut system.memory,
                                        sites.mailbox_addr,
                                        HOLO_MAILBOX_SIZE,
                                    )
                                    && write_u32_slice(&mut system.memory, sites.cave_addr, &code)
                                    && system.memory.write32_privileged(sites.hook_addr, branch)
                                {
                                    self.holo.installed = true;
                                    self.holo.sites = Some(sites);
                                    dirty.push(("DllHologramMail".to_owned(), cro_base));
                                }
                            }
                        }
                    }
                }
                if self.holo.installed {
                    if let Some(sites) = self.holo.sites {
                        let hb = read_u32_mem(&mut system.memory, sites.mailbox_addr)
                            .unwrap_or(0);
                        let init_mode =
                            read_u32_mem(&mut system.memory, sites.mailbox_addr + 0x04)
                                .unwrap_or(1);
                        let playing = read_u32_mem(&mut system.memory, sites.mailbox_addr + 0x08)
                            .unwrap_or(0);
                        if hb != self.holo.last_hb {
                            self.holo.last_hb = hb;
                            self.holo.stale_frames = 0;
                            self.holo.init_mode = init_mode;
                            self.holo.is_playing = playing != 0;
                        } else {
                            self.holo.stale_frames = self.holo.stale_frames.saturating_add(1);
                        }
                    }
                }
                let live_playing = self.holo.installed
                    && self.holo.stale_frames < STALE_HB_THRESHOLD
                    && (self.holo.is_playing || self.holo.init_mode == 0);
                HOLO_PLAYBACK_ACTIVE.store(live_playing, Ordering::Release);
            }
        }

        // 5. DllPromotion.cro (Screens 47 & 48: Timeline vs Asset Editor vs Playback)
        let dll_promo = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllPromotion"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        match dll_promo {
            None => {
                if self.promo.cro_base.is_some() {
                    self.promo = PromotionHookState::default();
                }
                PROMO_EDIT_STATE.store(0, Ordering::Release);
                PROMO_EDIT_CATEGORY.store(0, Ordering::Release);
            }
            Some((cro_base, cro_size, seg1_addr)) => {
                if self.promo.cro_base != Some(cro_base) {
                    self.promo.cro_base = Some(cro_base);
                    self.promo.installed = false;
                    self.promo.sites = None;
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if let Ok(sites) = scan_dllpromotion_hook(cro_base, &cro_buf, seg1_addr) {
                        if let Some(code) = build_promotion_trampoline(&sites) {
                            if let Some(branch) =
                                encode_arm_branch(sites.hook_addr, sites.cave_addr, false)
                            {
                                if system.memory.is_readable(sites.hook_addr, 4)
                                    && system
                                        .memory
                                        .is_readable(sites.cave_addr, PROMO_TOTAL_CAVE as u32)
                                    && zero_range(
                                        &mut system.memory,
                                        sites.mailbox_addr,
                                        PROMO_MAILBOX_SIZE,
                                    )
                                    && write_u32_slice(&mut system.memory, sites.cave_addr, &code)
                                    && system.memory.write32_privileged(sites.hook_addr, branch)
                                {
                                    self.promo.installed = true;
                                    self.promo.sites = Some(sites);
                                    dirty.push(("DllPromotion".to_owned(), cro_base));
                                }
                            }
                        }
                    }
                }
                if self.promo.installed {
                    if let Some(sites) = self.promo.sites {
                        let hb = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_HEARTBEAT)
                            .unwrap_or(0);
                        let aux0 = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_AUX0)
                            .unwrap_or(0);
                        let aux1 = read_u32_mem(&mut system.memory, sites.mailbox_addr + MB_AUX1)
                            .unwrap_or(0);
                        if hb != self.promo.last_hb {
                            self.promo.last_hb = hb;
                            self.promo.stale_frames = 0;
                            self.promo.substate = (aux0 & 0xFF) as u8;
                            self.promo.outer_state = ((aux0 >> 8) & 0xFF) as u8;
                            self.promo.category = (aux1 & 0xFF) as u8;
                        } else {
                            self.promo.stale_frames = self.promo.stale_frames.saturating_add(1);
                        }
                    }
                }
                let edit_mode = if self.promo.installed
                    && self.promo.stale_frames < STALE_HB_THRESHOLD
                    && self.promo.outer_state == 0
                {
                    match self.promo.substate {
                        1 => 1,
                        2 => 2,
                        _ => 0,
                    }
                } else {
                    0
                };
                PROMO_EDIT_STATE.store(edit_mode, Ordering::Release);
                PROMO_EDIT_CATEGORY.store(self.promo.category, Ordering::Release);
            }
        }

        // Dispatch pending commands
        while let Some(cmd) = pop_cmd() {
            match cmd {
                PendingFacilityCmd::OboeForget(slot) => {
                    if self.oboe.installed
                        && self.oboe.stale_frames < STALE_HB_THRESHOLD
                        && !self.oboe.finished
                    {
                        if let Some(sites) = self.oboe.sites {
                            let ok = system
                                .memory
                                .write32_privileged(sites.mailbox_addr + MB_ARG0, slot.min(3))
                                && system
                                    .memory
                                    .write32_privileged(sites.mailbox_addr + MB_CMD, OBOE_CMD_FORGET);
                            if ok {
                                toasts.push(if self.oboe.new_move == 0 {
                                    "[HOOK] Direct Move Deleter".to_owned()
                                } else {
                                    "[HOOK] Direct 5-Move Replace".to_owned()
                                });
                            }
                        }
                    }
                }
                PendingFacilityCmd::OboeCancel => {
                    if self.oboe.installed
                        && self.oboe.stale_frames < STALE_HB_THRESHOLD
                        && !self.oboe.finished
                    {
                        if let Some(sites) = self.oboe.sites {
                            if system
                                .memory
                                .write32_privileged(sites.mailbox_addr + MB_CMD, OBOE_CMD_CANCEL)
                            {
                                toasts.push("[HOOK] Direct 5-Move Cancel".to_owned());
                            }
                        }
                    }
                }
                PendingFacilityCmd::OmoidashiSelect(move_id) => {
                    if self.omoidashi.installed
                        && self.omoidashi.stale_frames < STALE_HB_THRESHOLD
                        && move_id > 0
                    {
                        if let Some(sites) = self.omoidashi.sites {
                            let ok = system
                                .memory
                                .write32_privileged(sites.mailbox_addr + MB_ARG0, move_id)
                                && system.memory.write32_privileged(
                                    sites.mailbox_addr + MB_CMD,
                                    OMOIDASHI_CMD_SELECT,
                                );
                            if ok {
                                toasts.push("[HOOK] Direct Move Relearner".to_owned());
                            }
                        }
                    }
                }
                PendingFacilityCmd::OmoidashiCancel => {
                    if self.omoidashi.installed && self.omoidashi.stale_frames < STALE_HB_THRESHOLD
                    {
                        if let Some(sites) = self.omoidashi.sites {
                            if system.memory.write32_privileged(
                                sites.mailbox_addr + MB_CMD,
                                OMOIDASHI_CMD_CANCEL,
                            ) {
                                toasts.push("[HOOK] Direct Move Relearner Cancel".to_owned());
                            }
                        }
                    }
                }
                PendingFacilityCmd::BpsChoose(choice) => {
                    if self.bps.installed
                        && self.bps.stale_frames < STALE_HB_THRESHOLD
                        && self.bps.cur_state == 1
                        && !self.bps.decided
                    {
                        if let Some(sites) = self.bps.sites {
                            let ok = system
                                .memory
                                .write32_privileged(sites.mailbox_addr + MB_ARG0, choice.min(3))
                                && system
                                    .memory
                                    .write32_privileged(sites.mailbox_addr + MB_CMD, BPS_CMD_CHOOSE);
                            if ok {
                                toasts.push("[HOOK] Direct Battle Facility Select".to_owned());
                            }
                        }
                    }
                }
            }
        }

        // Priority: WazaOboe (child or Move Deleter) > WazaOmoidashi > BattlePartySelect
        let oboe_live = self.oboe.installed
            && self.oboe.stale_frames < STALE_HB_THRESHOLD
            && !self.oboe.finished
            && (self.oboe.new_move > 0 || self.oboe.moves.iter().any(|&m| m > 0));
        let omoi_live = self.omoidashi.installed
            && self.omoidashi.stale_frames < STALE_HB_THRESHOLD
            && !self.omoidashi.moves.is_empty();
        let bps_live = self.bps.installed
            && self.bps.stale_frames < STALE_HB_THRESHOLD
            && self.bps.cur_state == 1
            && !self.bps.decided;

        let snap = if oboe_live {
            FacilitySnapshot {
                kind: FACILITY_WAZA_OBOE as u32,
                session_id: self.oboe.session_id,
                oboe_moves: self.oboe.moves,
                oboe_new_move: self.oboe.new_move,
                oboe_allow_hm: self.oboe.allow_hm,
                omoidashi_moves: Vec::new(),
            }
        } else if omoi_live {
            FacilitySnapshot {
                kind: FACILITY_WAZA_OMOIDASHI as u32,
                session_id: self.omoidashi.session_id,
                oboe_moves: [0; 4],
                oboe_new_move: 0,
                oboe_allow_hm: false,
                omoidashi_moves: self.omoidashi.moves.clone(),
            }
        } else if bps_live {
            FacilitySnapshot {
                kind: FACILITY_BATTLE_PARTY_SELECT as u32,
                session_id: self.bps.session_id,
                oboe_moves: [0; 4],
                oboe_new_move: 0,
                oboe_allow_hm: false,
                omoidashi_moves: Vec::new(),
            }
        } else {
            FacilitySnapshot::default()
        };

        publish_snapshot(snap);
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

    fn make_synthetic_cro(base: u32, text_size: usize, seg1_off: usize, total: usize) -> Vec<u8> {
        let mut buf = vec![0u8; total];
        write_u32_le(&mut buf, 0x80, CRO_MAGIC);
        write_u32_le(&mut buf, 0xB0, base + 0x180);
        write_u32_le(&mut buf, 0xB4, text_size as u32);
        write_u32_le(&mut buf, seg1_off, 0x1122_3344);
        write_u32_le(&mut buf, seg1_off - 0x400, 0xE12F_FF1E);
        buf
    }

    fn assert_armv6k_only(words: &[u32]) {
        for &w in words {
            assert_ne!(w & 0x0FF0_0000, 0x0300_0000, "unexpected movw: 0x{w:08X}");
            assert_ne!(w & 0x0FF0_0000, 0x0340_0000, "unexpected movt: 0x{w:08X}");
            assert_ne!(w & 0x0FE0_0070, 0x07A0_0050, "unexpected ubfx/sbfx: 0x{w:08X}");
            assert_ne!(w & 0x0FE0_0070, 0x07C0_0010, "unexpected bfc/bfi: 0x{w:08X}");
        }
    }

    #[test]
    fn scans_and_builds_dllwazaoboe_trampoline() {
        let base = 0x0070_0000u32;
        let mut buf = make_synthetic_cro(base, 0x4E80, 0x5000, 0x7000);
        let sig_off = 0x180 + 0x3234;
        let get_move_off = 0x180 + 0x0284;
        for (i, &(w, _)) in WAZAOBOE_UPDATE_SIG.iter().enumerate() {
            let mut val = w;
            if i * 4 == OBOE_DATA_LIT_OFFSET {
                val = 0xE59F_6088;
            } else if i * 4 == OBOE_GET_MOVE_BL_OFFSET {
                let b = encode_arm_branch(
                    base + (sig_off + i * 4) as u32,
                    base + get_move_off as u32,
                    true,
                )
                .unwrap();
                val = (b & 0x0FFF_FFFF) | 0x1000_0000; // blne
            }
            write_u32_le(&mut buf, sig_off + i * 4, val);
        }
        let sites = scan_dllwazaoboe_hook(base, &buf, Some(base + 0x5000))
            .expect("DllWazaOboe scan should succeed");
        assert_eq!(sites.hook_addr, base + (sig_off + OBOE_HOOK_OFFSET) as u32);
        assert_eq!(sites.get_move_addr, base + get_move_off as u32);
        let words = build_wazaoboe_trampoline(&sites).expect("trampoline builds");
        assert!(words.len() * 4 <= OBOE_CODE_SIZE);
        assert_eq!(words[words.len() - 2], sites.mailbox_addr);
        assert_eq!(words[words.len() - 1], sites.data_lit_addr);
        let bl_targets: Vec<u32> = words[..words.len() - 2]
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w))
            .collect();
        assert_eq!(bl_targets, vec![sites.get_move_addr; 4]);
        assert_armv6k_only(&words[..words.len() - 2]);
    }

    #[test]
    fn scans_and_builds_dllwazaomoidashi_trampoline() {
        let base = 0x0074_0000u32;
        let mut buf = make_synthetic_cro(base, 0x3E80, 0x4000, 0x6000);
        let upd_off = 0x180 + 0x06E0;
        let mv_off = 0x180 + 0x28D8;
        let cnt_off = 0x180 + 0x2A9C;
        let get_move_off = 0x180 + 0x01D0;
        let get_count_off = 0x180 + 0x0390;

        for (i, &(w, _)) in OMOIDASHI_UPDATE_SIG.iter().enumerate() {
            write_u32_le(&mut buf, upd_off + i * 4, w);
        }
        for (i, &(w, _)) in OMOIDASHI_GET_MOVE_SIG.iter().enumerate() {
            let val = if i * 4 == OMOIDASHI_GET_MOVE_BL_OFFSET {
                encode_arm_branch(
                    base + (mv_off + i * 4) as u32,
                    base + get_move_off as u32,
                    true,
                )
                .unwrap()
            } else {
                w
            };
            write_u32_le(&mut buf, mv_off + i * 4, val);
        }
        for (i, &(w, _)) in OMOIDASHI_GET_COUNT_SIG.iter().enumerate() {
            let val = if i * 4 == OMOIDASHI_GET_COUNT_BL_OFFSET {
                encode_arm_branch(
                    base + (cnt_off + i * 4) as u32,
                    base + get_count_off as u32,
                    true,
                )
                .unwrap()
            } else {
                w
            };
            write_u32_le(&mut buf, cnt_off + i * 4, val);
        }

        let sites = scan_dllwazaomoidashi_hook(base, &buf, Some(base + 0x4000))
            .expect("DllWazaOmoidashi scan should succeed");
        assert_eq!(sites.get_move_addr, base + get_move_off as u32);
        assert_eq!(sites.get_count_addr, base + get_count_off as u32);
        let words = build_wazaomoidashi_trampoline(&sites).expect("trampoline builds");
        assert!(words.len() * 4 <= OMOIDASHI_CODE_SIZE);
        assert_eq!(words[words.len() - 1], sites.mailbox_addr);
        let bl_targets: Vec<u32> = words[..words.len() - 1]
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w))
            .collect();
        assert_eq!(bl_targets, vec![sites.get_count_addr, sites.get_move_addr]);
        assert_armv6k_only(&words[..words.len() - 1]);
    }

    #[test]
    fn scans_and_builds_dllbattlepartyselect_trampoline() {
        let base = 0x0078_0000u32;
        let mut buf = make_synthetic_cro(base, 0x1E80, 0x2000, 0x4000);
        let upd_off = 0x180 + 0x0250;
        for (i, &(w, _)) in BPS_UPDATE_SIG.iter().enumerate() {
            write_u32_le(&mut buf, upd_off + i * 4, w);
        }
        let sites = scan_dllbattlepartyselect_hook(base, &buf, Some(base + 0x2000))
            .expect("DllBattlePartySelect scan should succeed");
        assert_eq!(sites.hook_addr, base + (upd_off + BPS_HOOK_OFFSET) as u32);
        let words = build_bps_trampoline(&sites).expect("trampoline builds");
        assert!(words.len() * 4 <= BPS_CODE_SIZE);
        assert_eq!(words[words.len() - 1], sites.mailbox_addr);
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
    fn scans_and_builds_dllhologrammail_trampoline() {
        let base = 0x0080_0000u32;
        let mut buf = make_synthetic_cro(base, 0x4E80, 0x5000, 0x7000);
        let upd_off = 0x180 + 0x26E8;
        for (i, &(w, _)) in HOLO_UPDATE_SIG.iter().enumerate() {
            write_u32_le(&mut buf, upd_off + i * 4, w);
        }
        let sites = scan_dllhologrammail_hook(base, &buf, Some(base + 0x5000))
            .expect("DllHologramMail scan should succeed");
        assert_eq!(sites.hook_addr, base + (upd_off + HOLO_HOOK_OFFSET) as u32);
        let words = build_hologrammail_trampoline(&sites).expect("trampoline builds");
        assert!(words.len() * 4 <= HOLO_CODE_SIZE);
        assert_eq!(words[words.len() - 1], sites.mailbox_addr);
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
    fn scans_and_builds_dllpromotion_trampoline() {
        let base = 0x0084_0000u32;
        let mut buf = make_synthetic_cro(base, 0x132F8, 0x14000, 0x16000);
        let upd_off = 0x12130;
        for (i, &(w, _)) in PROMO_UPDATE_SIG.iter().enumerate() {
            write_u32_le(&mut buf, upd_off + i * 4, w);
        }
        let sites = scan_dllpromotion_hook(base, &buf, Some(base + 0x14000))
            .expect("DllPromotion scan should succeed");
        assert_eq!(sites.hook_addr, base + (upd_off + PROMO_HOOK_OFFSET) as u32);
        let words = build_promotion_trampoline(&sites).expect("trampoline builds");
        assert!(words.len() * 4 <= PROMO_CODE_SIZE);
        assert_eq!(words[words.len() - 1], sites.mailbox_addr);
        assert_eq!(
            decode_arm_branch_target(
                sites.cave_addr + ((words.len() - 2) as u32) * 4,
                words[words.len() - 2]
            ),
            sites.resume_addr
        );
        assert_armv6k_only(&words[..words.len() - 1]);
    }
}
