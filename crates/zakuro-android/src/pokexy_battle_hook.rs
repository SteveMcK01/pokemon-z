//! Direct ARM32 runtime hook for Pokémon X/Y `DllBattle.cro` action selection.
//!
//! Dynamically scans the loaded `DllBattle.cro` module for verified ARM32 instruction signatures
//! across root action selection (`SelAct_Root_WaitActionSelect`), Yes/No prompts (`WaitYesNo`),
//! and Party Switch screens (`WaitPokeList`), plants position-independent ARM32 trampolines and
//! an 80-byte mailbox in the page-aligned zero tail of `DllBattle.cro` `.text`, and dispatches
//! Moves (including explicit Multi-Battle targets), Mega Evolution, Poké Balls, In-Battle Bag
//! items (with native `BagSave::SubItem`), Voluntary/Forced/Shift Party Switches, Yes/No prompts,
//! and Run directly in 1 frame with zero touch macros. Whenever a site is unavailable, entry
//! points return `DirectResult::Fallback` so existing touch macros handle the action safely.

#![allow(dead_code)]

use crate::pokexy_live::{
    addr_with_delta, count_item_in_items_pouch, is_pokeball_item, live_bag_has_item,
    live_ram_delta, LiveBattleMove, PARTY_BASE_ADDR, STRIDE_PARTY_RAM,
};
use crate::pokexy_patches::read_mapped_cro_prefix;
use crate::pokexy_save::{parse_live_ram_party_slot, LIVE_PARTY_SLOT_LEN};
use std::sync::atomic::{AtomicU16, AtomicU8, Ordering};
use std::sync::RwLock;
use zakuro_core::memory::Memory;
use zakuro_core::System;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LiveLearnMon {
    pub species: u16,
    pub form: u8,
    pub level: u8,
    pub gender: u8,
    pub is_shiny: bool,
    pub moves: Vec<LiveBattleMove>,
}

static PENDING_LEARN_MOVE_ID: AtomicU16 = AtomicU16::new(0);
static PENDING_LEARN_SLOT: AtomicU8 = AtomicU8::new(0xFF);
static PENDING_LEARN_MON: RwLock<Option<LiveLearnMon>> = RwLock::new(None);

/// Live pending move ID when `DllBattle` or `DllShinkaDemo` is asking a Move Learn / Give Up
/// Yes/No prompt or Move Forget selector (`0` otherwise).
pub fn pending_learn_move_id() -> u16 {
    PENDING_LEARN_MOVE_ID.load(Ordering::Acquire)
}

/// Live learning Pokémon party slot (`0..=5`) while Move Forget is active.
pub fn pending_learn_slot() -> Option<u8> {
    let s = PENDING_LEARN_SLOT.load(Ordering::Acquire);
    (s < 6).then_some(s)
}

/// Live learning Pokémon snapshot read directly from `BtlPoke*` while Move Forget is active.
pub fn pending_learn_mon() -> Option<LiveLearnMon> {
    PENDING_LEARN_MON
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn set_pending_learn_mon(val: Option<LiveLearnMon>) {
    *PENDING_LEARN_MON.write().unwrap_or_else(|e| e.into_inner()) = val;
}

const CRO_MAGIC: u32 = 0x304F_5243; // "CRO0"
const MISC_BADGES_ADDR: u32 = 0x08C6_A6B0;
const MY_STATUS_MEGA_RING_OFF: u32 = 0x152;

const CAVE_ROOT_OFF: usize = 0x000;
const CAVE_ROOT_SIZE: usize = 0x2C0;
const CAVE_YESNO_OFF: usize = CAVE_ROOT_OFF + CAVE_ROOT_SIZE;
const CAVE_YESNO_SIZE: usize = 0x080;
const CAVE_POKELIST_OFF: usize = CAVE_YESNO_OFF + CAVE_YESNO_SIZE;
const CAVE_POKELIST_SIZE: usize = 0x0A0;
const CAVE_WAZASEL_OFF: usize = CAVE_POKELIST_OFF + CAVE_POKELIST_SIZE;
const CAVE_WAZASEL_SIZE: usize = 0x080;
const MAILBOX_OFF: usize = CAVE_WAZASEL_OFF + CAVE_WAZASEL_SIZE;
const MAILBOX_SIZE: usize = 0x060;
const TOTAL_CAVE_BYTES: usize = MAILBOX_OFF + MAILBOX_SIZE; // 0x4C0

// Masked ARM32 instruction signatures `(word, mask)` inside `DllBattle.cro` `.text`:
const BTL_WAIT_ACT_SIG: [(u32, u32); 10] = [
    (0xE350_0001, 0xFFFF_FFFF), // cmp r0, #1
    (0xE3A0_6000, 0xFFFF_FFFF), // mov r6, #0
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE350_0002, 0xFFFF_FFFF), // cmp r0, #2
    (0xE3A0_7007, 0xFFFF_FFFF), // mov r7, #7
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE350_0003, 0xFFFF_FFFF), // cmp r0, #3
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE350_0004, 0xFFFF_FFFF), // cmp r0, #4
    (0x1A00_0000, 0xFF00_0000), // bne <any>
];

const BTL_NEXT_POKE_SIG: [(u32, u32); 10] = [
    (0xE92D_41F0, 0xFFFF_FFFF), // push {r4-r8, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (0xE1A0_5001, 0xFFFF_FFFF), // mov r5, r1
    (0xE591_0000, 0xFFFF_FFFF), // ldr r0, [r1]
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE350_0001, 0xFFFF_FFFF), // cmp r0, #1
    (0x1A00_0000, 0xFF00_0000), // bne <any>
    (0xEA00_0000, 0xFF00_0000), // b <any>
    (0xE594_00C8, 0xFFFF_FFFF), // ldr r0, [r4, #0xc8]
];

const BTL_CHECK_LEGAL_SIG: [(u32, u32); 6] = [
    (0xE92D_47F0, 0xFFFF_FFFF), // push {r4-r10, lr}
    (0xE352_00A5, 0xFFFF_FFFF), // cmp r2, #165 (Struggle)
    (0xE1A0_7000, 0xFFFF_FFFF), // mov r7, r0
    (0xE1A0_4001, 0xFFFF_FFFF), // mov r4, r1
    (0xE1A0_6002, 0xFFFF_FFFF), // mov r6, r2
    (0xE1A0_5003, 0xFFFF_FFFF), // mov r5, r3
];

const BTL_BAG_SUB_ITEM_SIG: [(u32, u32); 7] = [
    (0xE5D0_3815, 0xFFFF_FFFF), // ldrb r3, [r0, #0x815]
    (0xE153_0002, 0xFFFF_FFFF), // cmp  r3, r2
    (0x1A00_0003, 0xFF00_0000), // bne  <any>
    (0xE590_3000, 0xFFFF_FFFF), // ldr  r3, [r0]
    (0xE59C_0080, 0xFFFF_FFFF), // ldr  r0, [r12, #0x80]
    (0xE3A0_2001, 0xFFFF_FFFF), // mov  r2, #1
    (0xEB00_0000, 0xFF00_0000), // bl   BagSave::SubItem
];

const BTL_WAIT_YESNO_SIG: [(u32, u32); 12] = [
    (0xE595_0190, 0xFFFF_FFFF), // ldr  r0, [r5, #0x190]
    (0xEB00_0000, 0xFF00_0000), // bl   PollYesNo
    (0xE1B0_6000, 0xFFFF_FFFF), // movs r6, r0  <-- hook (+0x08)
    (0x0A00_0000, 0xFF00_0000), // beq  ...     <-- resume (+0x0C)
    (0xE595_5190, 0xFFFF_FFFF),
    (0xE595_0240, 0xFFFF_FFFF),
    (0xE350_0000, 0xFFFF_FFFF),
    (0x0A00_0000, 0xFF00_0000),
    (0xE590_1000, 0xFFFF_FFFF),
    (0xE591_1004, 0xFFFF_FFFF),
    (0xE12F_FF31, 0xFFFF_FFFF),
    (0xE585_7240, 0xFFFF_FFFF),
];

const BTL_SHIFT_YESNO_CALL_SIG: [(u32, u32); 10] = [
    (0xE594_00C8, 0xFFFF_FFFF),
    (0xE28D_1004, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000), // bl WaitYesNo
    (0xE350_0000, 0xFFFF_FFFF), // <-- return addr (+0x0C)
    (0xE320_F000, 0xFFFF_FFFF),
    (0x0A00_0000, 0xFF00_0000),
    (0xE594_00C8, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE5DD_0004, 0xFFFF_FFFF),
    (0xE350_0000, 0xFFFF_FFFF),
];

const BTL_LEARN_YESNO_CALL_SIG: [(u32, u32); 9] = [
    (0xE594_00C8, 0xFFFF_FFFF), // ldr r0, [r4, #0xc8]
    (0xE28D_100C, 0xFFFF_FFFF), // add r1, sp, #12
    (0xEB00_0000, 0xFF00_0000), // bl WaitYesNo
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0 <-- return addr (+0x0C)
    (0xE320_F000, 0xFFFF_FFFF), // nop
    (0x0A00_0000, 0xFF00_0000), // beq ...
    (0xE5DD_000C, 0xFFFF_FFFF), // ldrb r0, [sp, #0xc]
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0x13A0_000A, 0xFFFF_FFFF), // movne r0, #10
];

const BTL_GIVEUP_YESNO_CALL_SIG: [(u32, u32); 12] = [
    (0xE594_00C8, 0xFFFF_FFFF), // ldr r0, [r4, #0xc8]
    (0xE1A0_100D, 0xFFFF_FFFF), // mov r1, sp
    (0xEB00_0000, 0xFF00_0000), // bl WaitYesNo
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0 <-- return addr (+0x0C)
    (0xE320_F000, 0xFFFF_FFFF), // nop
    (0x0A00_0000, 0xFF00_0000), // beq ...
    (0xE5DD_0000, 0xFFFF_FFFF), // ldrb r0, [sp]
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0x0A00_0004, 0xFFFF_FFFF), // beq +0x18
    (0xE594_00C8, 0xFFFF_FFFF), // ldr r0, [r4, #0xc8]
    (0xEB00_0000, 0xFF00_0000), // bl ...
    (0xE3A0_0005, 0xFFFF_FFFF), // mov r0, #5
];

const BTL_WAIT_POKELIST_SIG: [(u32, u32); 10] = [
    (0xE594_0190, 0xFFFF_FFFF), // ldr r0, [r4, #0x190]
    (0xE594_1764, 0xFFFF_FFFF), // ldr r1, [r4, #0x764]
    (0xEB00_0000, 0xFF00_0000), // bl  PollPokeList
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0 <-- hook (+0x0C)
    (0x0A00_0000, 0xFF00_0000), // beq ...    <-- resume (+0x10)
    (0xE594_0190, 0xFFFF_FFFF),
    (0xE280_0D05, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE3A0_0001, 0xFFFF_FFFF),
    (0xE8BD_8010, 0xFFFF_FFFF),
];

const BTL_WAIT_END_POKELIST_SIG: [(u32, u32); 10] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xE1A0_5000, 0xFFFF_FFFF),
    (0xE590_1190, 0xFFFF_FFFF),
    (0xE3A0_0000, 0xFFFF_FFFF),
    (0xE281_4D05, 0xFFFF_FFFF),
    (0xE581_0190, 0xFFFF_FFFF),
    (0xE5C1_01B3, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE594_003C, 0xFFFF_FFFF),
    (0xE3A0_1001, 0xFFFF_FFFF),
];

const BTL_FORCED_SWITCH_CALL_SIG: [(u32, u32); 9] = [
    (0xE594_00C8, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000), // bl WaitPokeList
    (0xE350_0000, 0xFFFF_FFFF), // <-- return addr (+0x08)
    (0xE320_F000, 0xFFFF_FFFF),
    (0x0A00_0000, 0xFF00_0000),
    (0xE5D4_00A0, 0xFFFF_FFFF),
    (0xE1A0_5004, 0xFFFF_FFFF),
    (0xE284_4F93, 0xFFFF_FFFF),
    (0xE5D4_1019, 0xFFFF_FFFF),
];

const BTL_SHIFT_POKELIST_CALL_SIG: [(u32, u32); 9] = [
    (0xE594_00C8, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000), // bl WaitPokeList
    (0xE350_0000, 0xFFFF_FFFF), // <-- return addr (+0x08)
    (0xE320_F000, 0xFFFF_FFFF),
    (0x0A00_0000, 0xFF00_0000),
    (0xE5D4_0267, 0xFFFF_FFFF),
    (0xE350_0000, 0xFFFF_FFFF),
    (0x1A00_0000, 0xFF00_0000),
    (0xE5D4_1265, 0xFFFF_FFFF),
];

const BTL_WAIT_WAZASEL_SIG: [(u32, u32); 10] = [
    (0xE3A0_1000, 0xFFFF_FFFF), // mov   r1, #0
    (0xE5C4_1000, 0xFFFF_FFFF), // strb  r1, [r4]
    (0xE590_0190, 0xFFFF_FFFF), // ldr   r0, [r0, #0x190] <-- hook (+0x08)
    (0xEB00_0000, 0xFF00_0000), // bl    PollWazaSelect   <-- resume (+0x0C)
    (0xE350_000B, 0xFFFF_FFFF), // cmp   r0, #11
    (0x0A00_0000, 0xFF00_0000), // beq   ...
    (0xCA00_0000, 0xFF00_0000), // bgt   ...
    (0xE350_0002, 0xFFFF_FFFF), // cmp   r0, #2
    (0x0A00_0000, 0xFF00_0000), // beq   ...
    (0xE350_000A, 0xFFFF_FFFF), // cmp   r0, #10
];

// Mailbox word offsets (bytes relative to `mailbox_addr`):
const MB_HEARTBEAT: u32 = 0x00;
const MB_CLIENT_PTR: u32 = 0x04;
const MB_CMD: u32 = 0x08;
const MB_WORD0: u32 = 0x0C;
const MB_FLAGS: u32 = 0x10;
const MB_WAZA_ID: u32 = 0x14;
const MB_ACK_SEQ: u32 = 0x18;
const MB_LAST_STATUS: u32 = 0x1C;
const MB_YESNO_HB: u32 = 0x20;
const MB_YESNO_LR: u32 = 0x24;
const MB_YESNO_CMD: u32 = 0x28;
const MB_POKELIST_HB: u32 = 0x30;
const MB_POKELIST_BTLV: u32 = 0x34;
const MB_POKELIST_OUT: u32 = 0x38;
const MB_POKELIST_LR: u32 = 0x3C;
const MB_POKELIST_CMD: u32 = 0x40;
const MB_POKELIST_WORD: u32 = 0x44;
const MB_WAZA_HB: u32 = 0x48;
const MB_WAZA_UIMGR: u32 = 0x4C;
const MB_WAZA_CMD: u32 = 0x50;
const MB_WAZA_STATE: u32 = 0x54;

const CMD_NONE: u32 = 0;
const CMD_ACTION: u32 = 1;
const FLAG_CHECK_LEGAL: u32 = 1 << 0;
const FLAG_MEGA_EVO: u32 = 1 << 1;
const FLAG_BALL_THROWN: u32 = 1 << 2;
const FLAG_SUB_ITEM: u32 = 1 << 3;

const YESNO_REPLACED_WORD: u32 = 0xE1B0_6000; // movs r6, r0
const POKELIST_REPLACED_WORD: u32 = 0xE350_0000; // cmp r0, #0
const WAZASEL_REPLACED_WORD: u32 = 0xE590_0190; // ldr r0, [r0, #0x190]

// ── DllShinkaDemo.cro (Evolution Move-Learn Yes/No & 5-Move Forget) ──────────
const SHINKA_CAVE_YESNO_OFF: usize = 0x000;
const SHINKA_CAVE_YESNO_SIZE: usize = 0x080;
const SHINKA_CAVE_WAZA_OFF: usize = SHINKA_CAVE_YESNO_OFF + SHINKA_CAVE_YESNO_SIZE;
const SHINKA_CAVE_WAZA_SIZE: usize = 0x080;
const SHINKA_MAILBOX_OFF: usize = SHINKA_CAVE_WAZA_OFF + SHINKA_CAVE_WAZA_SIZE;
const SHINKA_MAILBOX_SIZE: usize = 0x040;
const SHINKA_TOTAL_CAVE_BYTES: usize = SHINKA_MAILBOX_OFF + SHINKA_MAILBOX_SIZE; // 0x140

const SHINKA_MB_YN_HB: u32 = 0x00;
const SHINKA_MB_YN_LR: u32 = 0x04;
const SHINKA_MB_NEW_MOVE: u32 = 0x08;
const SHINKA_MB_YN_CMD: u32 = 0x0C;
const SHINKA_MB_WAZA_HB: u32 = 0x10;
const SHINKA_MB_SHINKA_PTR: u32 = 0x14;
const SHINKA_MB_BTLPOKE_PTR: u32 = 0x18;
const SHINKA_MB_WAZA_CMD: u32 = 0x1C;
const SHINKA_MB_ACK_SEQ: u32 = 0x20;

const SHINKA_YESNO_REPLACED_WORD: u32 = 0xE1A0_5001; // mov r5, r1
const SHINKA_WAZA_REPLACED_WORD: u32 = 0xE350_0000; // cmp r0, #0

const SHINKA_POLL_YESNO_SIG: [(u32, u32); 9] = [
    (0xE92D_40F8, 0xFFFF_FFFF), // push {r3, r4, r5, r6, r7, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (SHINKA_YESNO_REPLACED_WORD, 0xFFFF_FFFF), // mov r5, r1 <-- hook (+0x08)
    (0xE591_0008, 0xFFFF_FFFF), // ldr r0, [r1, #0x8]
    (0xE590_6004, 0xFFFF_FFFF), // ldr r6, [r0, #0x4]
    (0xE596_0014, 0xFFFF_FFFF), // ldr r0, [r6, #0x14]
    (0xEB00_0000, 0xFF00_0000), // bl ...
    (0xE350_0005, 0xFFFF_FFFF), // cmp r0, #5
    (0x379F_F100, 0xFFFF_FFFF), // ldrlo pc, [pc, r0, lsl #2]
];

const SHINKA_LEARN_YESNO_CALL_SIG: [(u32, u32); 8] = [
    (0xE1A0_0005, 0xFFFF_FFFF), // mov r0, r5
    (0xEB00_0000, 0xFF00_0000), // bl PollYesNo
    (0xE350_0001, 0xFFFF_FFFF), // cmp r0, #1 <-- ret (+0x08)
    (0x03A0_0003, 0xFFFF_FFFF), // moveq r0, #3
    (0x0A00_0000, 0xFF00_0000), // beq ...
    (0xE350_0005, 0xFFFF_FFFF), // cmp r0, #5
    (0x0A00_0000, 0xFF00_0000), // beq ...
    (0xE8BD_83F8, 0xFFFF_FFFF), // pop {r3..r9, pc}
];

const SHINKA_GIVEUP_YESNO_CALL_SIG: [(u32, u32); 8] = [
    (0xE1A0_0005, 0xFFFF_FFFF), // mov r0, r5
    (0xEB00_0000, 0xFF00_0000), // bl PollYesNo
    (0xE350_0001, 0xFFFF_FFFF), // cmp r0, #1 <-- ret (+0x08)
    (0x03A0_0003, 0xFFFF_FFFF), // moveq r0, #3
    (0x0A00_0000, 0xFF00_0000), // beq ...
    (0xE350_0005, 0xFFFF_FFFF), // cmp r0, #5
    (0x0A00_0000, 0xFF00_0000), // beq ...
    (0xE8BD_8FF8, 0xFFFF_FFFF), // pop {r3..r11, pc}
];

const SHINKA_WAZASEL_SIG: [(u32, u32); 11] = [
    (0xE594_0048, 0xFFFF_FFFF), // ldr r0, [r4, #0x48]
    (0xE320_F000, 0xFFFF_FFFF), // nop
    (0xEB00_0000, 0xFF00_0000), // bl WazaWasure::IsDecided
    (SHINKA_WAZA_REPLACED_WORD, 0xFFFF_FFFF), // cmp r0, #0 <-- hook (+0x0C)
    (0xE320_F000, 0xFFFF_FFFF), // nop
    (0x0A00_0000, 0xFF00_0000), // beq ...
    (0xE594_0048, 0xFFFF_FFFF), // ldr r0, [r4, #0x48]
    (0xEB00_0000, 0xFF00_0000), // bl WazaWasure::GetResult
    (0xE350_0006, 0xFFFF_FFFF), // cmp r0, #6
    (0xE3A0_1004, 0xFFFF_FFFF), // mov r1, #4
    (0x379F_F100, 0xFFFF_FFFF), // ldrlo pc, [pc, r0, lsl #2]
];

const fn align_up(v: usize, align: usize) -> usize {
    (v + (align - 1)) & !(align - 1)
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let b = buf.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn find_masked_sig(
    buf: &[u8],
    start: usize,
    end: usize,
    sig: &[(u32, u32)],
) -> Option<usize> {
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

/// Encodes an unconditional ARM32 `B` or `BL` from `src` to `dst`.
pub fn encode_arm_branch(src: u32, dst: u32, link: bool) -> Option<u32> {
    if (src & 3) != 0 || (dst & 3) != 0 {
        return None;
    }
    let delta_bytes = (dst as i64).checked_sub((src as i64) + 8)?;
    let delta_words = delta_bytes >> 2;
    if !(-0x80_0000..=0x7F_FFFF).contains(&delta_words) {
        return None;
    }
    let base = if link { 0xEB00_0000 } else { 0xEA00_0000 };
    Some(base | ((delta_words as u32) & 0x00FF_FFFF))
}

/// Decodes the target virtual address of an ARM32 `B` or `BL` instruction at `src`.
pub fn decode_arm_branch_target(src: u32, insn: u32) -> u32 {
    let mut imm = (insn & 0x00FF_FFFF) as i32;
    if (imm & 0x0080_0000) != 0 {
        imm |= !0x00FF_FFFF;
    }
    src.wrapping_add(8).wrapping_add((imm << 2) as u32)
}

/// Encodes a conditional ARM32 `B<cond>` (e.g. `0x0` = EQ, `0x1` = NE, `0xE` = AL) from `src` to `dst`.
pub fn encode_arm_cond_branch(cond: u32, src: u32, dst: u32) -> Option<u32> {
    if cond > 0xF || (src & 3) != 0 || (dst & 3) != 0 {
        return None;
    }
    let delta_bytes = (dst as i64).checked_sub((src as i64) + 8)?;
    let delta_words = delta_bytes >> 2;
    if !(-0x80_0000..=0x7F_FFFF).contains(&delta_words) {
        return None;
    }
    Some((cond << 28) | 0x0A00_0000 | ((delta_words as u32) & 0x00FF_FFFF))
}

/// Packs a Gen 6 `ACT_FIGHT` (`cmd=1`) `BtlActionParam` word.
pub fn pack_act_fight(waza_id: u16, target_pos: u8) -> u32 {
    1u32 | (((target_pos & 0xF) as u32) << 4) | ((waza_id as u32) << 8)
}

/// Packs a Gen 6 `ACT_ITEM` (`cmd=2`) `BtlActionParam` word.
pub fn pack_act_item(item_id: u16, target_member: u8, sub_param: u8) -> u32 {
    2u32 | (((target_member & 7) as u32) << 4)
        | ((item_id as u32) << 7)
        | ((sub_param as u32) << 23)
}

/// Packs a Gen 6 `ACT_CHANGE` (`cmd=3`) `BtlActionParam` word.
pub fn pack_act_change(pos_idx: u8, btl_party_idx: u8) -> u32 {
    3u32 | (((pos_idx & 7) as u32) << 4) | (((btl_party_idx & 7) as u32) << 7)
}

/// Returns `true` if `item_id` is one of the Pokémon X/Y Mega Stones (`656..=683`).
pub fn is_xy_mega_stone(item_id: u16) -> bool {
    (656..=683).contains(&item_id)
}

/// Returns `true` if base-form `(species, form == 0)` can Mega Evolve holding `held_item` in Gen 6.
pub fn can_species_mega_evolve_with_item(species: u16, form: u8, held_item: u16) -> bool {
    if form != 0 {
        return false;
    }
    matches!(
        (species, held_item),
        (94, 656)    // Gengar / Gengarite
            | (282, 657) // Gardevoir / Gardevoirite
            | (181, 658) // Ampharos / Ampharosite
            | (3, 659)   // Venusaur / Venusaurite
            | (6, 660)   // Charizard / Charizardite X
            | (9, 661)   // Blastoise / Blastoisinite
            | (150, 662) // Mewtwo / Mewtwonite X
            | (150, 663) // Mewtwo / Mewtwonite Y
            | (257, 664) // Blaziken / Blazikenite
            | (308, 665) // Medicham / Medichamite
            | (229, 666) // Houndoom / Houndoominite
            | (306, 667) // Aggron / Aggronite
            | (354, 668) // Banette / Banettite
            | (248, 669) // Tyranitar / Tyranitarite
            | (212, 670) // Scizor / Scizorite
            | (127, 671) // Pinsir / Pinsirite
            | (142, 672) // Aerodactyl / Aerodactylite
            | (448, 673) // Lucario / Lucarionite
            | (460, 674) // Abomasnow / Abomasite
            | (115, 675) // Kangaskhan / Kangaskhanite
            | (130, 676) // Gyarados / Gyaradosite
            | (359, 677) // Absol / Absolite
            | (6, 678)   // Charizard / Charizardite Y
            | (65, 679)  // Alakazam / Alakazite
            | (214, 680) // Heracross / Heracronite
            | (303, 681) // Mawile / Mawilite
            | (310, 682) // Manectric / Manectite
            | (445, 683) // Garchomp / Garchompite
            | (380, 684) // Latias / Latiasite
            | (381, 685) // Latios / Latiosite
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BattleHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub next_poke_addr: u32,
    pub check_legal_addr: u32,
    pub cancel_act_addr: u32,
    pub bag_sub_item_addr: Option<u32>,
    pub yesno_hook_addr: Option<u32>,
    pub yesno_resume_addr: Option<u32>,
    pub shift_yesno_ret_addr: Option<u32>,
    pub learn_yesno_ret_addr: Option<u32>,
    pub giveup_yesno_ret_addr: Option<u32>,
    pub learn_rec_lit_addr: Option<u32>,
    pub pokelist_hook_addr: Option<u32>,
    pub pokelist_resume_addr: Option<u32>,
    pub wait_end_pokelist_addr: Option<u32>,
    pub forced_switch_ret_addr: Option<u32>,
    pub shift_pokelist_ret_addr: Option<u32>,
    pub wazasel_hook_addr: Option<u32>,
    pub wazasel_resume_addr: Option<u32>,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

impl BattleHookSites {
    pub fn yesno_cave_addr(&self) -> u32 {
        self.cave_addr.wrapping_add(CAVE_YESNO_OFF as u32)
    }

    pub fn pokelist_cave_addr(&self) -> u32 {
        self.cave_addr.wrapping_add(CAVE_POKELIST_OFF as u32)
    }

    pub fn wazasel_cave_addr(&self) -> u32 {
        self.cave_addr.wrapping_add(CAVE_WAZASEL_OFF as u32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShinkaDemoHookSites {
    pub yesno_hook_addr: u32,
    pub yesno_resume_addr: u32,
    pub learn_yesno_ret_addr: u32,
    pub giveup_yesno_ret_addr: u32,
    pub waza_hook_addr: u32,
    pub waza_resume_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

impl ShinkaDemoHookSites {
    pub fn yesno_cave_addr(&self) -> u32 {
        self.cave_addr.wrapping_add(SHINKA_CAVE_YESNO_OFF as u32)
    }

    pub fn waza_cave_addr(&self) -> u32 {
        self.cave_addr.wrapping_add(SHINKA_CAVE_WAZA_OFF as u32)
    }
}

/// Scans `DllShinkaDemo.cro` for its evolution move-learn Yes/No (`PollYesNo`) and
/// 5-move replacement (`WazaWasure::IsDecided`) hook sites plus `.text` trailing zero cave.
pub fn scan_shinkademo_hook_diag(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<ShinkaDemoHookSites, &'static str> {
    if read_u32_le(cro_buf, 0x80) != Some(CRO_MAGIC) {
        return Err("no-magic");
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

    let yesno_sig_rel = find_masked_sig(cro_buf, code_rel, text_limit, &SHINKA_POLL_YESNO_SIG)
        .ok_or("sig-yesno")?;
    let learn_ret_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &SHINKA_LEARN_YESNO_CALL_SIG)
            .ok_or("sig-learn-ret")?;
    let giveup_ret_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &SHINKA_GIVEUP_YESNO_CALL_SIG)
            .ok_or("sig-giveup-ret")?;
    let waza_sig_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &SHINKA_WAZASEL_SIG).ok_or("sig-waza")?;

    let scan_floor = text_limit.saturating_sub(0x800).max(code_rel);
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
    if cave_rel + SHINKA_TOTAL_CAVE_BYTES > text_limit
        || !cro_buf[cave_rel..cave_rel + SHINKA_TOTAL_CAVE_BYTES]
            .iter()
            .all(|&b| b == 0)
    {
        return Err("no-cave");
    }

    let yesno_hook_addr = cro_base.wrapping_add((yesno_sig_rel + 0x08) as u32);
    let yesno_resume_addr = yesno_hook_addr.wrapping_add(4);
    let learn_yesno_ret_addr = cro_base.wrapping_add((learn_ret_rel + 0x08) as u32);
    let giveup_yesno_ret_addr = cro_base.wrapping_add((giveup_ret_rel + 0x08) as u32);
    let waza_hook_addr = cro_base.wrapping_add((waza_sig_rel + 0x0C) as u32);
    let waza_resume_addr = waza_hook_addr.wrapping_add(4);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    let mailbox_addr = cave_addr.wrapping_add(SHINKA_MAILBOX_OFF as u32);

    encode_arm_branch(yesno_hook_addr, cave_addr.wrapping_add(SHINKA_CAVE_YESNO_OFF as u32), false)
        .ok_or("branch-range")?;
    encode_arm_branch(cave_addr.wrapping_add(SHINKA_CAVE_YESNO_OFF as u32), yesno_resume_addr, false)
        .ok_or("branch-range")?;
    encode_arm_branch(waza_hook_addr, cave_addr.wrapping_add(SHINKA_CAVE_WAZA_OFF as u32), false)
        .ok_or("branch-range")?;
    encode_arm_branch(cave_addr.wrapping_add(SHINKA_CAVE_WAZA_OFF as u32), waza_resume_addr, false)
        .ok_or("branch-range")?;

    Ok(ShinkaDemoHookSites {
        yesno_hook_addr,
        yesno_resume_addr,
        learn_yesno_ret_addr,
        giveup_yesno_ret_addr,
        waza_hook_addr,
        waza_resume_addr,
        cave_addr,
        mailbox_addr,
    })
}

pub fn scan_shinkademo_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Option<ShinkaDemoHookSites> {
    scan_shinkademo_hook_diag(cro_base, cro_buf, seg1_addr).ok()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectResult {
    Handled(Option<&'static str>),
    HandledMsg(String),
    Fallback,
}

impl DirectResult {
    pub fn into_toast(self) -> Option<String> {
        match self {
            DirectResult::Handled(s) => s.map(str::to_owned),
            DirectResult::HandledMsg(s) => Some(s),
            DirectResult::Fallback => None,
        }
    }
}

/// Diagnostic variant of [`scan_dllbattle_hook`].
///
/// In real CRO0 binaries (`DllBattle.cro`), header `CODE_SIZE` (+0xB4) covers `.text` + `.rodata`
/// combined, so `.text` trailing zero padding sits immediately before `seg[1]` (`.rodata`).
pub fn scan_dllbattle_hook_diag(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<BattleHookSites, &'static str> {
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

    let hook_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_WAIT_ACT_SIG).ok_or("sig-wait")?;
    let next_poke_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_NEXT_POKE_SIG).ok_or("sig-next")?;
    let check_legal_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_CHECK_LEGAL_SIG).ok_or("sig-legal")?;

    if hook_rel < 0x18 || read_u32_le(cro_buf, hook_rel - 0x18) != Some(0xE594_00C8) {
        return Err("sig-cancel");
    }
    let cancel_bl_rel = hook_rel - 0x10;
    let cancel_bl_word = read_u32_le(cro_buf, cancel_bl_rel).ok_or("sig-cancel")?;
    if (cancel_bl_word & 0xFF00_0000) != 0xEB00_0000 {
        return Err("sig-cancel");
    }
    let cancel_act_addr =
        decode_arm_branch_target(cro_base.wrapping_add(cancel_bl_rel as u32), cancel_bl_word);
    let text_start_va = cro_base.wrapping_add(code_rel as u32);
    let text_end_va = cro_base.wrapping_add(text_limit as u32);
    if cancel_act_addr < text_start_va || cancel_act_addr >= text_end_va {
        return Err("sig-cancel");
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
    if cave_rel + TOTAL_CAVE_BYTES > text_limit
        || !cro_buf[cave_rel..cave_rel + TOTAL_CAVE_BYTES]
            .iter()
            .all(|&b| b == 0)
    {
        return Err("no-cave");
    }

    let hook_addr = cro_base.wrapping_add(hook_rel as u32);
    let resume_addr = hook_addr.wrapping_add(4);
    let next_poke_addr = cro_base.wrapping_add(next_poke_rel as u32);
    let check_legal_addr = cro_base.wrapping_add(check_legal_rel as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    let mailbox_addr = cave_addr.wrapping_add(MAILBOX_OFF as u32);

    encode_arm_branch(hook_addr, cave_addr, false).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, check_legal_addr, true).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, cancel_act_addr, true).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, resume_addr, false).ok_or("branch-range")?;

    let bag_sub_item_addr = find_masked_sig(cro_buf, code_rel, text_limit, &BTL_BAG_SUB_ITEM_SIG)
        .and_then(|rel| {
            let bl_rel = rel + 0x18;
            let bl_word = read_u32_le(cro_buf, bl_rel)?;
            let target = decode_arm_branch_target(cro_base.wrapping_add(bl_rel as u32), bl_word);
            if target >= text_start_va
                && target < text_end_va
                && encode_arm_branch(cave_addr, target, true).is_some()
            {
                Some(target)
            } else {
                None
            }
        });

    let (yesno_hook_addr, yesno_resume_addr) =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_WAIT_YESNO_SIG)
            .and_then(|rel| {
                let h = cro_base.wrapping_add((rel + 0x08) as u32);
                let r = h.wrapping_add(4);
                let yn_cave = cave_addr.wrapping_add(CAVE_YESNO_OFF as u32);
                if encode_arm_branch(h, yn_cave, false).is_some()
                    && encode_arm_branch(yn_cave, r, false).is_some()
                {
                    Some((Some(h), Some(r)))
                } else {
                    None
                }
            })
            .unwrap_or((None, None));

    let shift_yesno_ret_addr =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_SHIFT_YESNO_CALL_SIG)
            .map(|rel| cro_base.wrapping_add((rel + 0x0C) as u32));

    let learn_yesno_ret_addr =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_LEARN_YESNO_CALL_SIG)
            .map(|rel| cro_base.wrapping_add((rel + 0x0C) as u32));

    let giveup_sig_rel = find_masked_sig(cro_buf, code_rel, text_limit, &BTL_GIVEUP_YESNO_CALL_SIG);
    let giveup_yesno_ret_addr = giveup_sig_rel.map(|rel| cro_base.wrapping_add((rel + 0x0C) as u32));
    let learn_rec_lit_addr = giveup_sig_rel.and_then(|g_rel| {
        let mut delta = 0x30usize;
        while delta < 0x80 && g_rel + delta + 8 <= text_limit {
            let w0 = read_u32_le(cro_buf, g_rel + delta)?;
            let w1 = read_u32_le(cro_buf, g_rel + delta + 4)?;
            if (w0 & 0xFFFF_F000) == 0xE59F_0000 && w1 == 0xE1D0_10B2 {
                let imm = (w0 & 0xFFF) as usize;
                let lit_rel = g_rel + delta + 8 + imm;
                if lit_rel + 4 <= text_limit {
                    return Some(cro_base.wrapping_add(lit_rel as u32));
                }
            }
            delta += 4;
        }
        None
    });

    let wait_end_pokelist_addr =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_WAIT_END_POKELIST_SIG)
            .map(|rel| cro_base.wrapping_add(rel as u32));

    let (pokelist_hook_addr, pokelist_resume_addr) = wait_end_pokelist_addr
        .and_then(|end_addr| {
            let rel = find_masked_sig(cro_buf, code_rel, text_limit, &BTL_WAIT_POKELIST_SIG)?;
            let h = cro_base.wrapping_add((rel + 0x0C) as u32);
            let r = h.wrapping_add(4);
            let pl_cave = cave_addr.wrapping_add(CAVE_POKELIST_OFF as u32);
            if encode_arm_branch(h, pl_cave, false).is_some()
                && encode_arm_branch(pl_cave, end_addr, true).is_some()
                && encode_arm_branch(pl_cave, r, false).is_some()
            {
                Some((Some(h), Some(r)))
            } else {
                None
            }
        })
        .unwrap_or((None, None));

    let forced_switch_ret_addr =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_FORCED_SWITCH_CALL_SIG)
            .map(|rel| cro_base.wrapping_add((rel + 0x08) as u32));

    let shift_pokelist_ret_addr =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_SHIFT_POKELIST_CALL_SIG)
            .map(|rel| cro_base.wrapping_add((rel + 0x08) as u32));

    let (wazasel_hook_addr, wazasel_resume_addr) =
        find_masked_sig(cro_buf, code_rel, text_limit, &BTL_WAIT_WAZASEL_SIG)
            .and_then(|rel| {
                let h = cro_base.wrapping_add((rel + 0x08) as u32);
                let r = h.wrapping_add(4);
                let ws_cave = cave_addr.wrapping_add(CAVE_WAZASEL_OFF as u32);
                if encode_arm_branch(h, ws_cave, false).is_some()
                    && encode_arm_branch(ws_cave, r, false).is_some()
                {
                    Some((Some(h), Some(r)))
                } else {
                    None
                }
            })
            .unwrap_or((None, None));

    Ok(BattleHookSites {
        hook_addr,
        resume_addr,
        next_poke_addr,
        check_legal_addr,
        cancel_act_addr,
        bag_sub_item_addr,
        yesno_hook_addr,
        yesno_resume_addr,
        shift_yesno_ret_addr,
        learn_yesno_ret_addr,
        giveup_yesno_ret_addr,
        learn_rec_lit_addr,
        pokelist_hook_addr,
        pokelist_resume_addr,
        wait_end_pokelist_addr,
        forced_switch_ret_addr,
        shift_pokelist_ret_addr,
        wazasel_hook_addr,
        wazasel_resume_addr,
        cave_addr,
        mailbox_addr,
    })
}

/// Scans a mapped `DllBattle.cro` prefix starting at `cro_base` for the direct battle command
/// hook sites and an empty `.text` tail cave before `seg[1]` for the ARM32 trampolines and mailbox.
pub fn scan_dllbattle_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Option<BattleHookSites> {
    scan_dllbattle_hook_diag(cro_base, cro_buf, seg1_addr).ok()
}

#[derive(Clone, Copy)]
enum FixupKind {
    CondBranch(u32, usize), // cond, target label index
    AbsBranch(u32, bool),   // target vaddr, link
    LdrLiteral(u32, usize), // rd, target label index
}

fn finalize_trampoline(
    base_addr: u32,
    max_bytes: usize,
    mut insns: Vec<u32>,
    labels: &[usize],
    fixups: Vec<(usize, FixupKind)>,
) -> Option<Vec<u32>> {
    if insns.len() * 4 > max_bytes {
        return None;
    }
    for (idx, kind) in fixups {
        let src = base_addr.wrapping_add((idx * 4) as u32);
        match kind {
            FixupKind::CondBranch(cond, lbl) => {
                let dst = base_addr.wrapping_add((labels[lbl] * 4) as u32);
                insns[idx] = encode_arm_cond_branch(cond, src, dst)?;
            }
            FixupKind::AbsBranch(dst, link) => {
                insns[idx] = encode_arm_branch(src, dst, link)?;
            }
            FixupKind::LdrLiteral(rd, lbl) => {
                let dst = base_addr.wrapping_add((labels[lbl] * 4) as u32);
                let off = dst.checked_sub(src.wrapping_add(8))?;
                if off >= 4096 || rd > 15 {
                    return None;
                }
                insns[idx] = 0xE59F_0000 | (rd << 12) | off;
            }
        }
    }
    Some(insns)
}

/// Assembles the root action ARM32 trampoline placed at `sites.cave_addr`.
pub fn build_battle_trampoline(sites: &BattleHookSites) -> Option<Vec<u32>> {
    const L_PASSTHROUGH: usize = 0;
    const L_MARK_OK_PASS: usize = 1;
    const L_SKIP_LEGAL: usize = 2;
    const L_SKIP_MEGA: usize = 3;
    const L_SKIP_BALL: usize = 4;
    const L_LIT_MAILBOX: usize = 5;
    const L_LIT_NEXT_POKE: usize = 6;
    const L_SKIP_CANCEL_ACT: usize = 7;
    const L_SKIP_CANCEL_MENU: usize = 8;
    const L_DONE_SUB_ITEM: usize = 9;
    const L_SKIP_SUB_ITEM: usize = 10;

    let mut insns: Vec<u32> = Vec::with_capacity(136);
    let mut labels = [0usize; 11];
    let mut fixups: Vec<(usize, FixupKind)> = Vec::with_capacity(24);

    let emit_b_lbl = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, cond, lbl| {
        fixups.push((insns.len(), FixupKind::CondBranch(cond, lbl)));
        insns.push(0);
    };
    let emit_ldr_lit = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, rd, lbl| {
        fixups.push((insns.len(), FixupKind::LdrLiteral(rd, lbl)));
        insns.push(0);
    };

    // 1. WaitActionSelect is only awaiting UI input while PollBtlvActionSelect returns r0 == 0.
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_PASSTHROUGH); // bne passthrough

    // 2. Verify r4 is the human player's local BtlClient (never wild/AI enemy BtlClient[1]).
    insns.push(0xE594_20C8); // ldr r2, [r4, #0xc8] (this->btlv != NULL)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASSTHROUGH); // beq passthrough
    insns.push(0xE5D4_2094); // ldrb r2, [r4, #0x94] (is_remote == 0)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_PASSTHROUGH); // bne passthrough
    insns.push(0xE594_2000); // ldr r2, [r4, #0x00] (btl_main != NULL)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASSTHROUGH); // beq passthrough
    insns.push(0xE5D4_3090); // ldrb r3, [r4, #0x90] (my_client_id)
    insns.push(0xE5D2_C815); // ldrb r12, [r2, #0x815] (primary_player_client_id)
    insns.push(0xE153_000C); // cmp r3, r12
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_PASSTHROUGH); // bne passthrough

    // 3. r1 = mailbox_addr; record heartbeat++ and authoritative player client_ptr = r4.
    emit_ldr_lit(&mut insns, &mut fixups, 1, L_LIT_MAILBOX);
    insns.push(0xE591_2000); // ldr r2, [r1, #0]
    insns.push(0xE282_2001); // add r2, r2, #1
    insns.push(0xE581_2000); // str r2, [r1, #0]
    insns.push(0xE581_4004); // str r4, [r1, #4]
    // r2 = mailbox.cmd; if == 0 -> passthrough
    insns.push(0xE591_2008); // ldr r2, [r1, #8]
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASSTHROUGH); // beq passthrough
    // Consume mailbox.cmd = 0 and increment ack_seq ([r1, #0x18])
    insns.push(0xE3A0_3000); // mov r3, #0
    insns.push(0xE581_3008); // str r3, [r1, #8]
    insns.push(0xE591_3018); // ldr r3, [r1, #0x18]
    insns.push(0xE283_3001); // add r3, r3, #1
    insns.push(0xE581_3018); // str r3, [r1, #0x18]

    // Menu shortcut commands (set r0 and resume vanilla SelAct_Root_WaitActionSelect switch)
    insns.push(0xE352_0002); // cmp r2, #2 (Run)
    insns.push(0x03A0_0004); // moveq r0, #4
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_MARK_OK_PASS);

    insns.push(0xE352_0003); // cmp r2, #3 (Fight)
    insns.push(0x03A0_0001); // moveq r0, #1
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_MARK_OK_PASS);

    insns.push(0xE352_0004); // cmp r2, #4 (Bag)
    insns.push(0x03A0_0002); // moveq r0, #2
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_MARK_OK_PASS);

    insns.push(0xE352_0005); // cmp r2, #5 (Pokemon)
    insns.push(0x03A0_0003); // moveq r0, #3
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_MARK_OK_PASS);

    // cmd == 1? Else ignore safely
    insns.push(0xE352_0001); // cmp r2, #1
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_PASSTHROUGH);

    // r3 = mailbox.flags ([r1, #0x10])
    insns.push(0xE591_3010); // ldr r3, [r1, #0x10]
    insns.push(0xE313_0001); // tst r3, #1 (FLAG_CHECK_LEGAL)
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_LEGAL);

    // Call BtlClient::CheckMoveLegal(r0=r4, r1=[r4+0x0C], r2=[r1+0x14], r3=0)
    insns.push(0xE92D_000A); // push {r1, r3} (8-byte aligned)
    insns.push(0xE1A0_0004); // mov r0, r4
    insns.push(0xE591_2014); // ldr r2, [r1, #0x14]
    insns.push(0xE594_100C); // ldr r1, [r4, #0x0c]
    insns.push(0xE3A0_3000); // mov r3, #0
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.check_legal_addr, true)));
    insns.push(0);
    insns.push(0xE8BD_000A); // pop {r1, r3}
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_LEGAL);

    // Blocked by native move rule -> last_status = 2, keep r0 = 0, continue waiting
    insns.push(0xE3A0_2002); // mov r2, #2
    insns.push(0xE581_201C); // str r2, [r1, #0x1c]
    insns.push(0xE3A0_0000); // mov r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0xE, L_PASSTHROUGH);

    labels[L_SKIP_LEGAL] = insns.len();
    insns.push(0xE594_C010); // ldr r12, [r4, #0x10] (cur_action_param*)
    insns.push(0xE35C_0000); // cmp r12, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASSTHROUGH); // null guard

    insns.push(0xE313_0002); // tst r3, #2 (FLAG_MEGA_EVO)
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_MEGA);
    insns.push(0xE5D4_20BD); // ldrb r2, [r4, #0xbd] (pos_idx)
    insns.push(0xE1A0_2202); // lsl r2, r2, #4
    insns.push(0xE202_20F0); // and r2, r2, #0xf0
    insns.push(0xE382_2008); // orr r2, r2, #8 (ACT_MEGA_EVO)
    insns.push(0xE48C_2004); // str r2, [r12], #4
    insns.push(0xE584_C010); // str r12, [r4, #0x10]
    insns.push(0xE594_2014); // ldr r2, [r4, #0x14] (extra_action_count*)
    insns.push(0xE5D2_0000); // ldrb r0, [r2]
    insns.push(0xE280_0001); // add r0, r0, #1
    insns.push(0xE5C2_0000); // strb r0, [r2]
    insns.push(0xE5D4_009F); // ldrb r0, [r4, #0x9f]
    insns.push(0xE380_0040); // orr r0, r0, #0x40 (turn mega queued flag)
    insns.push(0xE5C4_009F); // strb r0, [r4, #0x9f]

    labels[L_SKIP_MEGA] = insns.len();
    insns.push(0xE591_200C); // ldr r2, [r1, #0x0c] (word0)
    insns.push(0xE58C_2000); // str r2, [r12]
    insns.push(0xE313_0004); // tst r3, #4 (FLAG_BALL_THROWN)
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_BALL);
    insns.push(0xE5D4_209F); // ldrb r2, [r4, #0x9f]
    insns.push(0xE382_2004); // orr r2, r2, #4
    insns.push(0xE5C4_209F); // strb r2, [r4, #0x9f]

    labels[L_SKIP_BALL] = insns.len();
    if let Some(sub_item_addr) = sites.bag_sub_item_addr {
        // Consume 1 item cleanly via BagSave::SubItem(bag_save*, item_id, 1, btl_main) when FLAG_SUB_ITEM is set
        insns.push(0xE313_0008); // tst r3, #8 (FLAG_SUB_ITEM)
        emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_SUB_ITEM);
        insns.push(0xE92D_000A); // push {r1, r3} (8-byte aligned)
        insns.push(0xE591_100C); // ldr r1, [r1, #0x0c] (word0)
        insns.push(0xE1A0_13A1); // lsr r1, r1, #7
        insns.push(0xE1A0_1801); // lsl r1, r1, #16 (ARMv6-safe u16 mask)
        insns.push(0xE1A0_1821); // lsr r1, r1, #16
        insns.push(0xE5D4_2094); // ldrb r2, [r4, #0x94]
        insns.push(0xE352_0000); // cmp r2, #0
        emit_b_lbl(&mut insns, &mut fixups, 0x1, L_DONE_SUB_ITEM);
        insns.push(0xE594_0000); // ldr r0, [r4] (btl_main)
        insns.push(0xE350_0000); // cmp r0, #0
        emit_b_lbl(&mut insns, &mut fixups, 0x0, L_DONE_SUB_ITEM);
        insns.push(0xE5D4_2090); // ldrb r2, [r4, #0x90] (my_client_id)
        insns.push(0xE5D0_C815); // ldrb r12, [r0, #0x815] (primary_client_id)
        insns.push(0xE152_000C); // cmp r2, r12
        emit_b_lbl(&mut insns, &mut fixups, 0x1, L_DONE_SUB_ITEM);
        insns.push(0xE5D4_20BD); // ldrb r2, [r4, #0xbd] (pos_idx)
        insns.push(0xE084_2102); // add r2, r4, r2, lsl #2
        insns.push(0xE1C2_17BC); // strh r1, [r2, #0x7c] (reserved item_id)
        insns.push(0xE3A0_3000); // mov r3, #0
        insns.push(0xE5C2_307E); // strb r3, [r2, #0x7e] (sub_param=0)
        insns.push(0xE590_C010); // ldr r12, [r0, #0x10] (setup)
        insns.push(0xE35C_0000); // cmp r12, #0
        emit_b_lbl(&mut insns, &mut fixups, 0x0, L_DONE_SUB_ITEM);
        insns.push(0xE5DC_304B); // ldrb r3, [r12, #0x4b] (comm_mode)
        insns.push(0xE353_0001); // cmp r3, #1
        emit_b_lbl(&mut insns, &mut fixups, 0x0, L_DONE_SUB_ITEM);
        insns.push(0xE590_3000); // ldr r3, [r0] (btl_main field preserved by vanilla)
        insns.push(0xE59C_0080); // ldr r0, [r12, #0x80] (bag_save*)
        insns.push(0xE350_0000); // cmp r0, #0
        emit_b_lbl(&mut insns, &mut fixups, 0x0, L_DONE_SUB_ITEM);
        insns.push(0xE3A0_2001); // mov r2, #1
        fixups.push((insns.len(), FixupKind::AbsBranch(sub_item_addr, true)));
        insns.push(0);
        labels[L_DONE_SUB_ITEM] = insns.len();
        insns.push(0xE8BD_000A); // pop {r1, r3}
    } else {
        labels[L_DONE_SUB_ITEM] = insns.len();
    }
    labels[L_SKIP_SUB_ITEM] = insns.len();

    // Cleanly close active ActionSelect so SelAct_NextPoke's WaitEndActionSelect sees ui_state == 0.
    insns.push(0xE594_00C8); // ldr r0, [r4, #0xc8] (btlv)
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_CANCEL_ACT);
    insns.push(0xE590_2190); // ldr r2, [r0, #0x190] (ui_mgr)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_CANCEL_ACT);
    insns.push(0xE592_2088); // ldr r2, [r2, #0x88] (active_ui)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_CANCEL_ACT);
    insns.push(0xE92D_000A); // push {r1, r3} (8-byte aligned)
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.cancel_act_addr, true)));
    insns.push(0);
    insns.push(0xE8BD_000A); // pop {r1, r3}
    labels[L_SKIP_CANCEL_ACT] = insns.len();

    insns.push(0xE3A0_2001); // mov r2, #1 (status = ok)
    insns.push(0xE581_201C); // str r2, [r1, #0x1c]
    emit_ldr_lit(&mut insns, &mut fixups, 2, L_LIT_NEXT_POKE);
    insns.push(0xE3A0_3000); // mov r3, #0
    insns.push(0xE584_21EC); // str r2, [r4, #0x1ec] (fn_ptr = SelAct_NextPoke)
    insns.push(0xE584_31F0); // str r3, [r4, #0x1f0] (adj = 0)
    insns.push(0xE584_31F4); // str r3, [r4, #0x1f4] (seq = 0)
    insns.push(0xE3A0_0000); // mov r0, #0
    insns.push(0xE8BD_81F0); // pop {r4, r5, r6, r7, r8, pc}

    labels[L_MARK_OK_PASS] = insns.len();
    insns.push(0xE3A0_2001); // mov r2, #1
    insns.push(0xE581_201C); // str r2, [r1, #0x1c]
    // Cleanly close active ActionSelect while preserving r0 (menu return code) and r1 (mailbox ptr).
    insns.push(0xE92D_0003); // push {r0, r1} (8-byte aligned)
    insns.push(0xE594_00C8); // ldr r0, [r4, #0xc8] (btlv)
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_CANCEL_MENU);
    insns.push(0xE590_2190); // ldr r2, [r0, #0x190] (ui_mgr)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_CANCEL_MENU);
    insns.push(0xE592_2088); // ldr r2, [r2, #0x88] (active_ui)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_CANCEL_MENU);
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.cancel_act_addr, true)));
    insns.push(0);
    labels[L_SKIP_CANCEL_MENU] = insns.len();
    insns.push(0xE8BD_0003); // pop {r0, r1}

    labels[L_PASSTHROUGH] = insns.len();
    insns.push(0xE350_0001); // cmp r0, #1 (replaced instruction at hook_addr)
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.resume_addr, false)));
    insns.push(0);

    labels[L_LIT_MAILBOX] = insns.len();
    insns.push(sites.mailbox_addr);
    labels[L_LIT_NEXT_POKE] = insns.len();
    insns.push(sites.next_poke_addr);

    finalize_trampoline(sites.cave_addr, CAVE_ROOT_SIZE, insns, &labels, fixups)
}

/// Assembles the `WaitYesNo` ARM32 trampoline placed at `sites.yesno_cave_addr()`.
pub fn build_yesno_trampoline(sites: &BattleHookSites) -> Option<Vec<u32>> {
    let resume_addr = sites.yesno_resume_addr?;
    let base = sites.yesno_cave_addr();

    const L_PASS: usize = 0;
    const L_LIT_MAILBOX: usize = 1;

    let mut insns: Vec<u32> = Vec::with_capacity(24);
    let mut labels = [0usize; 2];
    let mut fixups: Vec<(usize, FixupKind)> = Vec::with_capacity(6);

    let emit_b_lbl = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, cond, lbl| {
        fixups.push((insns.len(), FixupKind::CondBranch(cond, lbl)));
        insns.push(0);
    };

    fixups.push((insns.len(), FixupKind::LdrLiteral(1, L_LIT_MAILBOX)));
    insns.push(0); // ldr r1, [pc, #lit_mb]
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_PASS); // bne L_PASS
    // yesno_hb++ and caller LR ([sp, #20] from push {r4-r8, lr})
    insns.push(0xE591_2020); // ldr r2, [r1, #0x20]
    insns.push(0xE282_2001); // add r2, r2, #1
    insns.push(0xE581_2020); // str r2, [r1, #0x20]
    insns.push(0xE59D_2014); // ldr r2, [sp, #20]
    insns.push(0xE581_2024); // str r2, [r1, #0x24]
    // Check MB_YESNO_CMD ([r1, #0x28])
    insns.push(0xE591_2028); // ldr r2, [r1, #0x28]
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASS); // beq L_PASS
    insns.push(0xE3A0_3000); // mov r3, #0
    insns.push(0xE581_3028); // str r3, [r1, #0x28]
    insns.push(0xE591_3018); // ldr r3, [r1, #0x18]
    insns.push(0xE283_3001); // add r3, r3, #1
    insns.push(0xE581_3018); // str r3, [r1, #0x18]
    insns.push(0xE352_0001); // cmp r2, #1 (YES)
    insns.push(0x03A0_0010); // moveq r0, #16
    insns.push(0xE352_0002); // cmp r2, #2 (NO)
    insns.push(0x03A0_0011); // moveq r0, #17

    labels[L_PASS] = insns.len();
    insns.push(YESNO_REPLACED_WORD); // movs r6, r0
    fixups.push((insns.len(), FixupKind::AbsBranch(resume_addr, false)));
    insns.push(0);

    labels[L_LIT_MAILBOX] = insns.len();
    insns.push(sites.mailbox_addr);

    finalize_trampoline(base, CAVE_YESNO_SIZE, insns, &labels, fixups)
}

/// Assembles the `WaitPokeList` ARM32 trampoline placed at `sites.pokelist_cave_addr()`.
pub fn build_pokelist_trampoline(sites: &BattleHookSites) -> Option<Vec<u32>> {
    let resume_addr = sites.pokelist_resume_addr?;
    let wait_end_addr = sites.wait_end_pokelist_addr?;
    let base = sites.pokelist_cave_addr();

    const L_PASS: usize = 0;
    const L_LIT_MAILBOX: usize = 1;

    let mut insns: Vec<u32> = Vec::with_capacity(36);
    let mut labels = [0usize; 2];
    let mut fixups: Vec<(usize, FixupKind)> = Vec::with_capacity(8);

    let emit_b_lbl = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, cond, lbl| {
        fixups.push((insns.len(), FixupKind::CondBranch(cond, lbl)));
        insns.push(0);
    };

    fixups.push((insns.len(), FixupKind::LdrLiteral(1, L_LIT_MAILBOX)));
    insns.push(0); // ldr r1, [pc, #lit_mb]
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_PASS); // bne L_PASS
    // pokelist_hb++, btlv (r4), out_struct ([r4, #0x764]), caller LR ([sp, #4] from push {r4, lr})
    insns.push(0xE591_2030); // ldr r2, [r1, #0x30]
    insns.push(0xE282_2001); // add r2, r2, #1
    insns.push(0xE581_2030); // str r2, [r1, #0x30]
    insns.push(0xE581_4034); // str r4, [r1, #0x34]
    insns.push(0xE594_2764); // ldr r2, [r4, #0x764]
    insns.push(0xE581_2038); // str r2, [r1, #0x38]
    insns.push(0xE59D_3004); // ldr r3, [sp, #4]
    insns.push(0xE581_303C); // str r3, [r1, #0x3c]
    // Check MB_POKELIST_CMD ([r1, #0x40])
    insns.push(0xE591_3040); // ldr r3, [r1, #0x40]
    insns.push(0xE353_0000); // cmp r3, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASS); // beq L_PASS
    insns.push(0xE3A0_C000); // mov r12, #0
    insns.push(0xE581_C040); // str r12, [r1, #0x40]
    insns.push(0xE591_C018); // ldr r12, [r1, #0x18]
    insns.push(0xE28C_C001); // add r12, r12, #1
    insns.push(0xE581_C018); // str r12, [r1, #0x18]
    insns.push(0xE352_0000); // cmp r2, #0 (null guard on out_struct)
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASS);
    // Write out_struct: [0]=btl_party_idx, [5]=pos_idx, [0x19]=pick_count, [0x1b]=is_cancelled
    insns.push(0xE591_3044); // ldr r3, [r1, #0x44]
    insns.push(0xE203_C0FF); // and r12, r3, #0xff
    insns.push(0xE5C2_C000); // strb r12, [r2, #0]
    insns.push(0xE1A0_C423); // lsr r12, r3, #8
    insns.push(0xE5C2_C005); // strb r12, [r2, #5]
    insns.push(0xE1A0_C823); // lsr r12, r3, #16
    insns.push(0xE5C2_C019); // strb r12, [r2, #0x19]
    insns.push(0xE1A0_CC23); // lsr r12, r3, #24
    insns.push(0xE5C2_C01B); // strb r12, [r2, #0x1b]
    // Complete PokeList cleanly via WaitEndPokeList(btlv=r4) (SP is 8-byte aligned!) and return 1
    insns.push(0xE1A0_0004); // mov r0, r4
    fixups.push((insns.len(), FixupKind::AbsBranch(wait_end_addr, true)));
    insns.push(0);
    insns.push(0xE8BD_8010); // pop {r4, pc}

    labels[L_PASS] = insns.len();
    insns.push(POKELIST_REPLACED_WORD); // cmp r0, #0
    fixups.push((insns.len(), FixupKind::AbsBranch(resume_addr, false)));
    insns.push(0);

    labels[L_LIT_MAILBOX] = insns.len();
    insns.push(sites.mailbox_addr);

    finalize_trampoline(base, CAVE_POKELIST_SIZE, insns, &labels, fixups)
}

/// Assembles the `WaitWazaSelect` ARM32 trampoline placed at `sites.wazasel_cave_addr()`.
///
/// Hooks `WaitWazaSelect` at `0x3C964` (`ldr r0, [r0, #0x190]`) immediately before
/// `0x3C968: bl PollWazaSelect`. While `[ui_mgr + 0x3c] <= 1`, increments `MB_WAZA_HB`,
/// captures `ui_mgr`, and once `[ui_mgr + 0x3c] == 1` (State 1), writes `choice` (`[ui_mgr + 0x265]`)
/// and `is_decided = 1` (`[ui_mgr + 0x264]`) when `MB_WAZA_CMD != 0`, letting `PollWazaSelect`
/// drive its normal State 1 -> 2 -> 3 -> 4 cleanup and return cleanly.
pub fn build_wazasel_trampoline(sites: &BattleHookSites) -> Option<Vec<u32>> {
    let resume_addr = sites.wazasel_resume_addr?;
    let base = sites.wazasel_cave_addr();

    const L_PASS: usize = 0;
    const L_LIT_MAILBOX: usize = 1;

    let mut insns: Vec<u32> = Vec::with_capacity(32);
    let mut labels = [0usize; 2];
    let mut fixups: Vec<(usize, FixupKind)> = Vec::with_capacity(8);

    let emit_b_lbl = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, cond, lbl| {
        fixups.push((insns.len(), FixupKind::CondBranch(cond, lbl)));
        insns.push(0);
    };

    insns.push(WAZASEL_REPLACED_WORD); // ldr r0, [r0, #0x190] (ui_mgr)
    fixups.push((insns.len(), FixupKind::LdrLiteral(1, L_LIT_MAILBOX)));
    insns.push(0); // ldr r1, [pc, #lit_mb]
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASS); // beq L_PASS
    insns.push(0xE590_203C); // ldr r2, [r0, #0x3c] (waza_state)
    insns.push(0xE581_2054); // str r2, [r1, #0x54] (MB_WAZA_STATE)
    insns.push(0xE352_0001); // cmp r2, #1
    emit_b_lbl(&mut insns, &mut fixups, 0x8, L_PASS); // bhi L_PASS (skip states 2/3/4 teardown)
    // wazasel_hb++ and capture ui_mgr (r0)
    insns.push(0xE591_3048); // ldr r3, [r1, #0x48]
    insns.push(0xE283_3001); // add r3, r3, #1
    insns.push(0xE581_3048); // str r3, [r1, #0x48]
    insns.push(0xE581_004C); // str r0, [r1, #0x4c]
    // Inject decision only once PollWazaSelect has reached State 1 (after WazaWasureList init)
    insns.push(0xE352_0001); // cmp r2, #1
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_PASS); // bne L_PASS
    insns.push(0xE591_2050); // ldr r2, [r1, #0x50] (MB_WAZA_CMD)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASS); // beq L_PASS
    insns.push(0xE3A0_3000); // mov r3, #0
    insns.push(0xE581_3050); // str r3, [r1, #0x50]
    insns.push(0xE591_3018); // ldr r3, [r1, #0x18] (MB_ACK_SEQ)
    insns.push(0xE283_3001); // add r3, r3, #1
    insns.push(0xE581_3018); // str r3, [r1, #0x18]
    insns.push(0xE242_2001); // sub r2, r2, #1
    insns.push(0xE352_0004); // cmp r2, #4
    insns.push(0x83A0_2004); // movhi r2, #4
    insns.push(0xE5C0_2265); // strb r2, [r0, #0x265] (choice)
    insns.push(0xE3A0_3001); // mov r3, #1
    insns.push(0xE5C0_3264); // strb r3, [r0, #0x264] (is_decided = 1)

    labels[L_PASS] = insns.len();
    fixups.push((insns.len(), FixupKind::AbsBranch(resume_addr, false)));
    insns.push(0);

    labels[L_LIT_MAILBOX] = insns.len();
    insns.push(sites.mailbox_addr);

    finalize_trampoline(base, CAVE_WAZASEL_SIZE, insns, &labels, fixups)
}

/// Assembles the `DllShinkaDemo.cro` `PollYesNo` ARM32 trampoline placed at `sites.yesno_cave_addr()`.
///
/// Captures `lr`, pending `new_move_id` (`[r4, #0x38]`), and injects YES (`1` -> `[r4, #0x2c]=0`)
/// or NO (`2` -> `[r4, #0x2c]=1`) by returning `r0 = 5` directly from `PollYesNo`.
pub fn build_shinka_yesno_trampoline(sites: &ShinkaDemoHookSites) -> Option<Vec<u32>> {
    let base = sites.yesno_cave_addr();

    const L_PASS: usize = 0;
    const L_LIT_MAILBOX: usize = 1;

    let mut insns: Vec<u32> = Vec::with_capacity(28);
    let mut labels = [0usize; 2];
    let mut fixups: Vec<(usize, FixupKind)> = Vec::with_capacity(4);

    let emit_b_lbl = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, cond, lbl| {
        fixups.push((insns.len(), FixupKind::CondBranch(cond, lbl)));
        insns.push(0);
    };

    insns.push(SHINKA_YESNO_REPLACED_WORD); // mov r5, r1 (must preserve r0, r1, r4, r5!)
    fixups.push((insns.len(), FixupKind::LdrLiteral(12, L_LIT_MAILBOX)));
    insns.push(0); // ldr r12, [pc, #lit_mb]
    insns.push(0xE59C_2000); // ldr r2, [r12, #0x00] (SHINKA_MB_YN_HB)
    insns.push(0xE282_2001); // add r2, r2, #1
    insns.push(0xE58C_2000); // str r2, [r12, #0x00]
    insns.push(0xE59D_2014); // ldr r2, [sp, #20] (caller lr from push {r3..r7, lr})
    insns.push(0xE58C_2004); // str r2, [r12, #0x04] (SHINKA_MB_YN_LR)
    insns.push(0xE1D4_23B8); // ldrh r2, [r4, #0x38] (pending new move ID)
    insns.push(0xE58C_2008); // str r2, [r12, #0x08] (SHINKA_MB_NEW_MOVE)
    insns.push(0xE59C_200C); // ldr r2, [r12, #0x0c] (SHINKA_MB_YN_CMD)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASS); // beq L_PASS
    insns.push(0xE3A0_3000); // mov r3, #0
    insns.push(0xE58C_300C); // str r3, [r12, #0x0c]
    insns.push(0xE59C_3020); // ldr r3, [r12, #0x20] (SHINKA_MB_ACK_SEQ)
    insns.push(0xE283_3001); // add r3, r3, #1
    insns.push(0xE58C_3020); // str r3, [r12, #0x20]
    insns.push(0xE242_2001); // sub r2, r2, #1 (1->0 YES, 2->1 NO)
    insns.push(0xE352_0001); // cmp r2, #1
    insns.push(0x83A0_2001); // movhi r2, #1
    insns.push(0xE584_202C); // str r2, [r4, #0x2c] (ShinkaDemo yes/no choice)
    insns.push(0xE3A0_0005); // mov r0, #5
    insns.push(0xE8BD_80F8); // pop {r3, r4, r5, r6, r7, pc}

    labels[L_PASS] = insns.len();
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.yesno_resume_addr, false)));
    insns.push(0);

    labels[L_LIT_MAILBOX] = insns.len();
    insns.push(sites.mailbox_addr);

    finalize_trampoline(base, SHINKA_CAVE_YESNO_SIZE, insns, &labels, fixups)
}

/// Assembles the `DllShinkaDemo.cro` `WazaWasure::IsDecided` ARM32 trampoline at `sites.waza_cave_addr()`.
pub fn build_shinka_waza_trampoline(sites: &ShinkaDemoHookSites) -> Option<Vec<u32>> {
    let base = sites.waza_cave_addr();

    const L_PASS: usize = 0;
    const L_LIT_MAILBOX: usize = 1;

    let mut insns: Vec<u32> = Vec::with_capacity(32);
    let mut labels = [0usize; 2];
    let mut fixups: Vec<(usize, FixupKind)> = Vec::with_capacity(6);

    let emit_b_lbl = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, cond, lbl| {
        fixups.push((insns.len(), FixupKind::CondBranch(cond, lbl)));
        insns.push(0);
    };

    insns.push(SHINKA_WAZA_REPLACED_WORD); // cmp r0, #0 (IsDecided result)
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_PASS); // bne L_PASS
    fixups.push((insns.len(), FixupKind::LdrLiteral(12, L_LIT_MAILBOX)));
    insns.push(0); // ldr r12, [pc, #lit_mb]
    insns.push(0xE59C_2010); // ldr r2, [r12, #0x10] (SHINKA_MB_WAZA_HB)
    insns.push(0xE282_2001); // add r2, r2, #1
    insns.push(0xE58C_2010); // str r2, [r12, #0x10]
    insns.push(0xE58C_4014); // str r4, [r12, #0x14] (SHINKA_MB_SHINKA_PTR)
    insns.push(0xE594_2040); // ldr r2, [r4, #0x40] (BtlPoke*)
    insns.push(0xE58C_2018); // str r2, [r12, #0x18] (SHINKA_MB_BTLPOKE_PTR)
    insns.push(0xE1D4_23B8); // ldrh r2, [r4, #0x38] (new_move_id)
    insns.push(0xE58C_2008); // str r2, [r12, #0x08] (SHINKA_MB_NEW_MOVE)
    insns.push(0xE59C_201C); // ldr r2, [r12, #0x1c] (SHINKA_MB_WAZA_CMD)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASS); // beq L_PASS
    insns.push(0xE3A0_3000); // mov r3, #0
    insns.push(0xE58C_301C); // str r3, [r12, #0x1c]
    insns.push(0xE59C_3020); // ldr r3, [r12, #0x20] (SHINKA_MB_ACK_SEQ)
    insns.push(0xE283_3001); // add r3, r3, #1
    insns.push(0xE58C_3020); // str r3, [r12, #0x20]
    insns.push(0xE594_3048); // ldr r3, [r4, #0x48] (WazaWasure*)
    insns.push(0xE353_0000); // cmp r3, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_PASS); // beq L_PASS
    insns.push(0xE242_2001); // sub r2, r2, #1 (0..3 forget slot, 4 cancel)
    insns.push(0xE352_0004); // cmp r2, #4
    insns.push(0x83A0_2004); // movhi r2, #4
    insns.push(0xE5C3_2019); // strb r2, [r3, #0x19] (WazaWasure->result)
    insns.push(0xE3A0_0001); // mov r0, #1
    insns.push(0xE5C3_0018); // strb r0, [r3, #0x18] (WazaWasure->is_decided = 1)

    labels[L_PASS] = insns.len();
    insns.push(SHINKA_WAZA_REPLACED_WORD); // cmp r0, #0
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.waza_resume_addr, false)));
    insns.push(0);

    labels[L_LIT_MAILBOX] = insns.len();
    insns.push(sites.mailbox_addr);

    finalize_trampoline(base, SHINKA_CAVE_WAZA_SIZE, insns, &labels, fixups)
}

#[derive(Debug, Clone)]
pub struct ShinkaDemoHook {
    cro_base: Option<u32>,
    sites: Option<ShinkaDemoHookSites>,
    installed: bool,
    last_yn_hb: u32,
    frames_since_yn_hb: u8,
    last_yn_lr: u32,
    last_waza_hb: u32,
    frames_since_waza_hb: u8,
    last_btlpoke_ptr: u32,
    last_new_move: u16,
}

impl Default for ShinkaDemoHook {
    fn default() -> Self {
        Self {
            cro_base: None,
            sites: None,
            installed: false,
            last_yn_hb: 0,
            frames_since_yn_hb: 255,
            last_yn_lr: 0,
            last_waza_hb: 0,
            frames_since_waza_hb: 255,
            last_btlpoke_ptr: 0,
            last_new_move: 0,
        }
    }
}

impl ShinkaDemoHook {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_yesno_live(&self) -> bool {
        self.installed && self.frames_since_yn_hb <= 24
    }

    pub fn is_waza_live(&self) -> bool {
        self.installed
            && self.frames_since_waza_hb <= 24
            && (0x0010_0000..0x4000_0000).contains(&self.last_btlpoke_ptr)
    }

    pub fn sync_before_frame(&mut self, system: &mut System) -> Option<(String, u32)> {
        let shinka = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllShinkaDemo"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        let Some((cro_base, cro_size, seg1_addr)) = shinka else {
            self.clear();
            return None;
        };
        if self.cro_base == Some(cro_base) {
            return None;
        }
        self.clear();
        self.cro_base = Some(cro_base);

        let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
        let sites = match scan_shinkademo_hook_diag(cro_base, &cro_buf, seg1_addr) {
            Ok(s) => s,
            Err(reason) => {
                log::info!("PokeZPatcher: DllShinkaDemo scan failed ({reason})");
                return None;
            }
        };
        let Some(yn_code) = build_shinka_yesno_trampoline(&sites) else {
            return None;
        };
        let Some(wz_code) = build_shinka_waza_trampoline(&sites) else {
            return None;
        };
        let Some(yn_branch) =
            encode_arm_branch(sites.yesno_hook_addr, sites.yesno_cave_addr(), false)
        else {
            return None;
        };
        let Some(wz_branch) =
            encode_arm_branch(sites.waza_hook_addr, sites.waza_cave_addr(), false)
        else {
            return None;
        };
        if !system
            .memory
            .is_writable(sites.cave_addr, SHINKA_TOTAL_CAVE_BYTES as u32)
            || BattleHook::read_u32(&mut system.memory, sites.yesno_hook_addr)
                != Some(SHINKA_YESNO_REPLACED_WORD)
            || BattleHook::read_u32(&mut system.memory, sites.waza_hook_addr)
                != Some(SHINKA_WAZA_REPLACED_WORD)
        {
            return None;
        }
        let mut ok = true;
        for (i, &w) in yn_code.iter().enumerate() {
            ok &= system
                .memory
                .write32_privileged(sites.yesno_cave_addr().wrapping_add((i * 4) as u32), w);
        }
        for (i, &w) in wz_code.iter().enumerate() {
            ok &= system
                .memory
                .write32_privileged(sites.waza_cave_addr().wrapping_add((i * 4) as u32), w);
        }
        for i in 0..(SHINKA_MAILBOX_SIZE / 4) {
            ok &= system
                .memory
                .write32_privileged(sites.mailbox_addr.wrapping_add((i * 4) as u32), 0);
        }
        ok &= system
            .memory
            .write32_privileged(sites.yesno_hook_addr, yn_branch);
        ok &= system
            .memory
            .write32_privileged(sites.waza_hook_addr, wz_branch);
        if !ok {
            return None;
        }
        self.sites = Some(sites);
        self.installed = true;
        log::info!(
            "PokeZPatcher: installed DllShinkaDemo hooks at yesno=0x{:08X}, waza=0x{:08X} (cave=0x{:08X}, mb=0x{:08X})",
            sites.yesno_hook_addr,
            sites.waza_hook_addr,
            sites.cave_addr,
            sites.mailbox_addr
        );
        Some(("DllShinkaDemo".to_owned(), cro_base))
    }

    pub fn sync_after_frame(&mut self, mem: &mut Memory) {
        if !self.installed {
            return;
        }
        let Some(sites) = self.sites else {
            return;
        };
        if !mem.is_readable(sites.mailbox_addr, SHINKA_MAILBOX_SIZE as u32) {
            return;
        }
        let mut raw = [0u8; SHINKA_MAILBOX_SIZE];
        mem.read_bytes(sites.mailbox_addr, &mut raw);
        let rd = |off: u32| -> u32 {
            let o = off as usize;
            u32::from_le_bytes(raw[o..o + 4].try_into().unwrap())
        };

        let yn_hb = rd(SHINKA_MB_YN_HB);
        if yn_hb != self.last_yn_hb {
            self.last_yn_hb = yn_hb;
            self.frames_since_yn_hb = 0;
            self.last_yn_lr = rd(SHINKA_MB_YN_LR);
            self.frames_since_waza_hb = 255;
            let mv = rd(SHINKA_MB_NEW_MOVE) as u16;
            if (1..=621).contains(&mv) {
                self.last_new_move = mv;
            }
        } else {
            self.frames_since_yn_hb = self.frames_since_yn_hb.saturating_add(1);
        }

        let waza_hb = rd(SHINKA_MB_WAZA_HB);
        if waza_hb != self.last_waza_hb {
            self.last_waza_hb = waza_hb;
            self.frames_since_waza_hb = 0;
            self.frames_since_yn_hb = 255;
            self.last_btlpoke_ptr = rd(SHINKA_MB_BTLPOKE_PTR);
            let mv = rd(SHINKA_MB_NEW_MOVE) as u16;
            if (1..=621).contains(&mv) {
                self.last_new_move = mv;
            }
        } else {
            self.frames_since_waza_hb = self.frames_since_waza_hb.saturating_add(1);
        }
    }

    pub fn resolve_learn_slot(&self, mem: &mut Memory) -> Option<u8> {
        if !self.is_waza_live() {
            return None;
        }
        let bpp = self.last_btlpoke_ptr;
        let delta = live_ram_delta();
        if let Some(poke_param_ptr) = BattleHook::read_u32(mem, bpp) {
            if let Some(layout) =
                crate::pokexy_live::locate_live_poke_party_in_mem(mem, delta, false)
            {
                let count = (layout.member_count as usize).min(6);
                for (idx, slot) in layout.slots.iter().take(count).enumerate() {
                    if poke_param_ptr == slot.wrapper_addr
                        || poke_param_ptr == slot.core_addr
                        || poke_param_ptr == slot.calc_addr
                        || poke_param_ptr == slot.acc_addr
                    {
                        return Some(idx as u8);
                    }
                }
            }
            let party_base = addr_with_delta(PARTY_BASE_ADDR, delta);
            if poke_param_ptr >= party_base {
                let off = poke_param_ptr - party_base;
                if off < 6 * STRIDE_PARTY_RAM && (off % STRIDE_PARTY_RAM) == 0 {
                    return Some((off / STRIDE_PARTY_RAM) as u8);
                }
            }
        }
        let bpp_species = BattleHook::read_u16(mem, bpp.wrapping_add(0x0C)).unwrap_or(0);
        let mut bpp_moves = [0u16; 4];
        for (i, mv) in bpp_moves.iter_mut().enumerate() {
            *mv = BattleHook::read_u16(mem, bpp.wrapping_add(0x11C + (i as u32) * 14)).unwrap_or(0);
        }
        let has_moves = bpp_moves.iter().any(|&m| m != 0);
        if bpp_species == 0 && !has_moves {
            return None;
        }
        let party = crate::pokexy_live::read_live_overworld_party(mem, delta);
        if bpp_species != 0 {
            if let Some(mon) = party
                .iter()
                .find(|m| m.species == bpp_species && m.moves == bpp_moves)
            {
                return mon.slot.checked_sub(1).map(|s| s as u8);
            }
        }
        if has_moves {
            if let Some(mon) = party.iter().find(|m| m.moves == bpp_moves) {
                return mon.slot.checked_sub(1).map(|s| s as u8);
            }
        }
        if bpp_species != 0 {
            if let Some(mon) = party.iter().find(|m| m.species == bpp_species) {
                return mon.slot.checked_sub(1).map(|s| s as u8);
            }
        }
        None
    }
}

pub struct BattleHook {
    dllbattle_base: Option<u32>,
    sites: Option<BattleHookSites>,
    installed: bool,
    install_status: &'static str,
    last_fallback_reason: &'static str,
    last_heartbeat: u32,
    frames_since_heartbeat: u8,
    last_client_ptr: u32,
    last_ack_seq: u32,
    last_yesno_hb: u32,
    frames_since_yesno_hb: u8,
    last_yesno_lr: u32,
    last_pokelist_hb: u32,
    frames_since_pokelist_hb: u8,
    last_pokelist_out_ptr: u32,
    last_pokelist_lr: u32,
    last_pokelist_is_forced: bool,
    last_wazasel_hb: u32,
    frames_since_wazasel_hb: u8,
    last_wazasel_uimgr: u32,
    mega_used_in_battle: bool,
    pending_mega_in_flight: bool,
    last_move_was_multi_target: bool,
    shinka: ShinkaDemoHook,
}

impl Default for BattleHook {
    fn default() -> Self {
        Self {
            dllbattle_base: None,
            sites: None,
            installed: false,
            install_status: "no-cro",
            last_fallback_reason: "no-cro",
            last_heartbeat: 0,
            frames_since_heartbeat: 255,
            last_client_ptr: 0,
            last_ack_seq: 0,
            last_yesno_hb: 0,
            frames_since_yesno_hb: 255,
            last_yesno_lr: 0,
            last_pokelist_hb: 0,
            frames_since_pokelist_hb: 255,
            last_pokelist_out_ptr: 0,
            last_pokelist_lr: 0,
            last_pokelist_is_forced: false,
            last_wazasel_hb: 0,
            frames_since_wazasel_hb: 255,
            last_wazasel_uimgr: 0,
            mega_used_in_battle: false,
            pending_mega_in_flight: false,
            last_move_was_multi_target: false,
            shinka: ShinkaDemoHook::default(),
        }
    }
}

impl BattleHook {
    pub fn reset(&mut self) {
        PENDING_LEARN_MOVE_ID.store(0, Ordering::Release);
        PENDING_LEARN_SLOT.store(0xFF, Ordering::Release);
        set_pending_learn_mon(None);
        *self = Self::default();
    }

    pub fn is_installed(&self) -> bool {
        self.installed
    }

    pub fn last_fallback_reason(&self) -> &'static str {
        self.last_fallback_reason
    }

    pub fn last_move_was_multi_target(&self) -> bool {
        self.last_move_was_multi_target
    }

    pub fn is_root_menu_live(&self) -> bool {
        self.installed
            && self.frames_since_heartbeat <= 6
            && (0x0010_0000..0x4000_0000).contains(&self.last_client_ptr)
    }

    /// Resets per-battle transient state so stale `BtlClient*` pointers never leak across battles.
    pub fn clear_battle_session(&mut self) {
        self.mega_used_in_battle = false;
        self.pending_mega_in_flight = false;
        self.last_client_ptr = 0;
        self.last_pokelist_out_ptr = 0;
        self.last_pokelist_is_forced = false;
        self.last_wazasel_uimgr = 0;
        self.frames_since_heartbeat = 255;
        self.frames_since_yesno_hb = 255;
        self.frames_since_pokelist_hb = 255;
        self.frames_since_wazasel_hb = 255;
    }

    /// Maps `BtlPoke + 0x19` (`btl_poke_id`) to its owning `client_id`, matching `DllBattle.cro` (`0x740DC`):
    /// `0..=5 => 0` (Local Player 1), `12..=17 => 1` (Enemy 1 / Wild), `6..=11 => 2` (Multi Ally),
    /// `18..=23 => 3` (Multi Enemy 2).
    pub fn btl_poke_id_to_client(btl_poke_id: u8) -> Option<u8> {
        match btl_poke_id {
            0..=5 => Some(0),
            12..=17 => Some(1),
            6..=11 => Some(2),
            18..=23 => Some(3),
            _ => None,
        }
    }

    /// Verifies that `client` is the local human player's `BtlClient` (`btlv != NULL`,
    /// `is_remote == 0`, and `my_client_id == btl_main->primary_player_client_id`).
    pub(crate) fn is_player_btl_client(mem: &mut Memory, client: u32) -> bool {
        if !(0x0010_0000..0x4000_0000).contains(&client) || !mem.is_readable(client, 0xD0) {
            return false;
        }
        let Some(btlv) = Self::read_u32(mem, client.wrapping_add(0xC8)) else {
            return false;
        };
        if !(0x0010_0000..0x4000_0000).contains(&btlv) {
            return false;
        }
        if Self::read_u8(mem, client.wrapping_add(0x94)) != Some(0) {
            return false;
        }
        let Some(btl_main) = Self::read_u32(mem, client) else {
            return false;
        };
        if !(0x0010_0000..0x4000_0000).contains(&btl_main) || !mem.is_readable(btl_main, 0x820) {
            return false;
        }
        let my_id = Self::read_u8(mem, client.wrapping_add(0x90));
        let primary_id = Self::read_u8(mem, btl_main.wrapping_add(0x815));
        my_id.is_some() && my_id == primary_id
    }

    /// Returns the live active player `BtlPoke*` captured from `BtlClient` during battle,
    /// enforcing `[bpp + 0x19]` client ownership via `DllBattle.cro`'s `0x740DC` mapping.
    pub fn active_player_btlpoke_ptr(&self, mem: &mut Memory) -> Option<u32> {
        if !self.installed || !Self::is_player_btl_client(mem, self.last_client_ptr) {
            return None;
        }
        let my_id = Self::read_u8(mem, self.last_client_ptr.wrapping_add(0x90))?;
        let is_owned_btlpoke = |mem: &mut Memory, bpp: u32| -> bool {
            (0x0010_0000..0x4000_0000).contains(&bpp)
                && mem.is_readable(bpp, 0x160)
                && Self::read_u8(mem, bpp.wrapping_add(0x19))
                    .and_then(Self::btl_poke_id_to_client)
                    == Some(my_id)
        };
        let bpp_hp = |mem: &mut Memory, bpp: u32| -> u16 {
            Self::read_u16(mem, bpp.wrapping_add(0x10)).unwrap_or(0)
        };

        let mut client_active_owned: Option<u32> = None;
        if let Some(bpp) = Self::read_u32(mem, self.last_client_ptr.wrapping_add(0x0C)) {
            if is_owned_btlpoke(mem, bpp) {
                client_active_owned = Some(bpp);
                // Trust [client + 0x0C] only while WaitAct root menu is fresh AND the battler is
                // conscious (in Single Battle `[client + 0x0C]` can briefly lag after KO/switch).
                if self.frames_since_heartbeat <= 24 && bpp_hp(mem, bpp) > 0 {
                    return Some(bpp);
                }
            }
        }

        let party_ptr = Self::read_u32(mem, self.last_client_ptr.wrapping_add(0xB8));
        if let Some(party_ptr) = party_ptr {
            let count = Self::read_u8(mem, party_ptr.wrapping_add(0x18))
                .unwrap_or(0)
                .min(6);
            if count > 0 {
                let active_count = Self::read_u8(mem, self.last_client_ptr.wrapping_add(0xBC))
                    .unwrap_or(1)
                    .clamp(1, 3)
                    .min(count);
                let pos_idx = Self::read_u8(mem, self.last_client_ptr.wrapping_add(0xBD))
                    .unwrap_or(0);
                // `SelAct_NextPoke` increments `+0xBD` to `active_count` after selecting the last
                // active battler's move; reading `party_ptr[active_count]` during turn animations
                // would read benched party slot 1 instead of active `BtlParty[0]`.
                let field_idx = if pos_idx < active_count { pos_idx } else { 0 };
                if let Some(bpp_pos) =
                    Self::read_u32(mem, party_ptr.wrapping_add((field_idx as u32) * 4))
                {
                    if is_owned_btlpoke(mem, bpp_pos) && bpp_hp(mem, bpp_pos) > 0 {
                        return Some(bpp_pos);
                    }
                }
                let mut first_owned: Option<u32> = None;
                for i in 0..(active_count as u32) {
                    let Some(bpp_i) = Self::read_u32(mem, party_ptr.wrapping_add(i * 4)) else {
                        continue;
                    };
                    if !is_owned_btlpoke(mem, bpp_i) {
                        continue;
                    }
                    if first_owned.is_none() {
                        first_owned = Some(bpp_i);
                    }
                    if bpp_hp(mem, bpp_i) > 0 {
                        return Some(bpp_i);
                    }
                }
                return client_active_owned.or(first_owned);
            }
        }
        client_active_owned
    }

    /// Returns the live active enemy `BtlPoke*` from `PokeCon` (`[BtlClient + 0x08]`),
    /// scanning enemy `BtlParty` slots `enemy_cid0 = (my_id & 1) ^ 1` and multi-battle partner
    /// `enemy_cid1 = enemy_cid0 | 2` (`poke_con + 4 + cid * 0x1C` per `DllBattle.cro:0x70F8`).
    pub fn active_enemy_btlpoke_ptr(&self, mem: &mut Memory) -> Option<u32> {
        if !self.installed || !Self::is_player_btl_client(mem, self.last_client_ptr) {
            return None;
        }
        let my_id = Self::read_u8(mem, self.last_client_ptr.wrapping_add(0x90))?;
        let poke_con = Self::read_u32(mem, self.last_client_ptr.wrapping_add(0x08))?;
        if !(0x0010_0000..0x4000_0000).contains(&poke_con) {
            return None;
        }
        let enemy_cid0 = (my_id & 1) ^ 1;
        let enemy_cid1 = enemy_cid0 | 2;
        let mut first_valid: Option<u32> = None;

        for cid in [enemy_cid0, enemy_cid1] {
            let party_ptr = poke_con.wrapping_add(4 + (cid as u32) * 0x1C);
            if !mem.is_readable(party_ptr, 0x1C) {
                continue;
            }
            let count = Self::read_u8(mem, party_ptr.wrapping_add(0x18))
                .unwrap_or(0)
                .min(6);
            for i in 0..(count as u32) {
                let Some(bpp) = Self::read_u32(mem, party_ptr.wrapping_add(i * 4)) else {
                    continue;
                };
                if !(0x0010_0000..0x4000_0000).contains(&bpp) || !mem.is_readable(bpp, 0x160) {
                    continue;
                }
                if Self::read_u8(mem, bpp.wrapping_add(0x19)).and_then(Self::btl_poke_id_to_client)
                    != Some(cid)
                {
                    continue;
                }
                let species = Self::read_u16(mem, bpp.wrapping_add(0x0C)).unwrap_or(0);
                let hp_max = Self::read_u16(mem, bpp.wrapping_add(0x0E)).unwrap_or(0);
                let hp = Self::read_u16(mem, bpp.wrapping_add(0x10)).unwrap_or(u16::MAX);
                if !(1..=721).contains(&species) || !(1..=999).contains(&hp_max) || hp > hp_max {
                    continue;
                }
                if first_valid.is_none() {
                    first_valid = Some(bpp);
                }
                if hp > 0 {
                    return Some(bpp);
                }
            }
        }
        first_valid
    }

    /// Reads live in-battle `(species, hp, hp_max)` per original `0..5` party slot plus the
    /// active battler's original party slot and a bitmask of currently conscious on-field slots
    /// (`0..active_count`) from `BtlParty` (`[BtlClient + 0xB8]`).
    pub fn live_battle_party_overlay_with_species(
        &self,
        mem: &mut Memory,
    ) -> Option<([Option<(u16, u16, u16)>; 6], Option<u8>, u8)> {
        if !self.installed || !Self::is_player_btl_client(mem, self.last_client_ptr) {
            return None;
        }
        let my_id = Self::read_u8(mem, self.last_client_ptr.wrapping_add(0x90))?;
        let party_ptr = Self::read_u32(mem, self.last_client_ptr.wrapping_add(0xB8))?;
        let count = Self::read_u8(mem, party_ptr.wrapping_add(0x18))?.min(6);
        let active_count = Self::read_u8(mem, self.last_client_ptr.wrapping_add(0xBC))
            .unwrap_or(1)
            .clamp(1, 3)
            .min(count);
        let mut hp_map: [Option<(u16, u16, u16)>; 6] = [None; 6];
        let mut active_mask: u8 = 0;
        for i in 0..(count as u32) {
            let Some(bpp_i) = Self::read_u32(mem, party_ptr.wrapping_add(i * 4)) else {
                continue;
            };
            if !(0x0010_0000..0x4000_0000).contains(&bpp_i) || !mem.is_readable(bpp_i, 0x160) {
                continue;
            }
            let Some(orig_slot) = Self::read_u8(mem, bpp_i.wrapping_add(0x19)) else {
                continue;
            };
            if Self::btl_poke_id_to_client(orig_slot) != Some(my_id) || orig_slot >= 6 {
                continue;
            }
            let species = Self::read_u16(mem, bpp_i.wrapping_add(0x0C)).unwrap_or(0);
            let hp_max = Self::read_u16(mem, bpp_i.wrapping_add(0x0E)).unwrap_or(0);
            let hp = Self::read_u16(mem, bpp_i.wrapping_add(0x10)).unwrap_or(0);
            if hp_max > 0 && hp <= hp_max {
                hp_map[orig_slot as usize] = Some((species, hp, hp_max));
                if i < (active_count as u32) && hp > 0 {
                    active_mask |= 1u8 << orig_slot;
                }
            }
        }
        let active_slot = self.active_player_btlpoke_ptr(mem).and_then(|bpp| {
            let orig = Self::read_u8(mem, bpp.wrapping_add(0x19))?;
            let hp = Self::read_u16(mem, bpp.wrapping_add(0x10)).unwrap_or(0);
            if orig < 6 && hp > 0 && (active_mask & (1u8 << orig)) != 0 {
                Some(orig)
            } else {
                None
            }
        });
        Some((hp_map, active_slot, active_mask))
    }

    /// Reads live in-battle `(hp, hp_max)` per original 0..5 party slot plus the active battler's
    /// original party slot and a bitmask of currently conscious on-field slots (`0..active_count`)
    /// from `BtlParty` (`[BtlClient + 0xB8]`).
    pub fn live_battle_party_overlay(
        &self,
        mem: &mut Memory,
    ) -> Option<([Option<(u16, u16)>; 6], Option<u8>, u8)> {
        self.live_battle_party_overlay_with_species(mem)
            .map(|(hm, slot, mask)| (hm.map(|o| o.map(|(_, hp, max)| (hp, max))), slot, mask))
    }

    /// Reads the live active field layout (`BtlMain + 0x7EC pos_to_client[10]`, verified in
    /// `DllBattle.cro:0x73204`): returns `(btl_rule, active_player_pos, active_slot_idx, slots)`
    /// where each slot entry is `(btl_pos, is_enemy, is_self, bpp)`.
    pub fn live_battle_field_snapshot(
        &self,
        mem: &mut Memory,
    ) -> Option<(u8, u8, u8, Vec<(u8, bool, bool, u32)>)> {
        if !self.installed || !Self::is_player_btl_client(mem, self.last_client_ptr) {
            return None;
        }
        let client = self.last_client_ptr;
        let btl_main = Self::read_u32(mem, client)?;
        let poke_con = Self::read_u32(mem, client.wrapping_add(0x08))?;
        if !(0x0010_0000..0x4000_0000).contains(&poke_con) {
            return None;
        }
        let my_id = Self::read_u8(mem, client.wrapping_add(0x90))?;
        let (_btl_type, btl_rule) = self.read_btl_setup(mem, client)?;
        let pos_arr_addr = btl_main.wrapping_add(0x7EC);
        if !mem.is_readable(pos_arr_addr, 10) {
            return None;
        }
        let mut pos_to_client = [0xFFu8; 10];
        mem.read_bytes(pos_arr_addr, &mut pos_to_client);

        let active_player_bpp = self.active_player_btlpoke_ptr(mem);
        let active_count = Self::read_u8(mem, client.wrapping_add(0xBC))
            .unwrap_or(1)
            .clamp(1, 3);
        let pos_idx = Self::read_u8(mem, client.wrapping_add(0xBD)).unwrap_or(0);
        let active_slot_idx = if pos_idx < active_count { pos_idx } else { 0 };

        let mut cid_seen = [0u8; 4];
        let mut slots = Vec::with_capacity(6);
        for (pos_u, &cid) in pos_to_client.iter().enumerate() {
            if cid >= 4 {
                continue;
            }
            let k = cid_seen[cid as usize];
            cid_seen[cid as usize] = cid_seen[cid as usize].saturating_add(1);
            let party_ptr = poke_con.wrapping_add(4 + (cid as u32) * 0x1C);
            if !mem.is_readable(party_ptr, 0x1C) {
                continue;
            }
            let count = Self::read_u8(mem, party_ptr.wrapping_add(0x18))
                .unwrap_or(0)
                .min(6);
            if k >= count {
                continue;
            }
            let Some(bpp) = Self::read_u32(mem, party_ptr.wrapping_add((k as u32) * 4)) else {
                continue;
            };
            if !(0x0010_0000..0x4000_0000).contains(&bpp) || !mem.is_readable(bpp, 0x160) {
                continue;
            }
            let species = Self::read_u16(mem, bpp.wrapping_add(0x0C)).unwrap_or(0);
            let hp_max = Self::read_u16(mem, bpp.wrapping_add(0x0E)).unwrap_or(0);
            let hp = Self::read_u16(mem, bpp.wrapping_add(0x10)).unwrap_or(u16::MAX);
            if !(1..=721).contains(&species) || !(1..=999).contains(&hp_max) || hp > hp_max {
                continue;
            }
            let is_enemy = (cid & 1) != (my_id & 1);
            let is_self = Some(bpp) == active_player_bpp;
            slots.push((pos_u as u8, is_enemy, is_self, bpp));
        }
        let active_player_pos = slots.iter().find(|s| s.2).map(|s| s.0).unwrap_or(0);
        Some((btl_rule, active_player_pos, active_slot_idx, slots))
    }

    /// Returns `true` when the player's live `BtlClient` holds a valid client-0 rental party
    /// (such as Korrina's Mega Lucario or Battle Maison rentals) where none of the battlers match
    /// the player's overworld party.
    pub fn is_rental_player_party(
        &self,
        mem: &mut Memory,
        overworld_party: &[crate::pokexy_save::PartyMonSummary],
    ) -> bool {
        if !self.installed
            || overworld_party.is_empty()
            || !Self::is_player_btl_client(mem, self.last_client_ptr)
        {
            return false;
        }
        let Some(party_ptr) = Self::read_u32(mem, self.last_client_ptr.wrapping_add(0xB8)) else {
            return false;
        };
        if !(0x0010_0000..0x4000_0000).contains(&party_ptr) || !mem.is_readable(party_ptr, 0x1C) {
            return false;
        }
        let Some(count) = Self::read_u8(mem, party_ptr.wrapping_add(0x18)) else {
            return false;
        };
        if !(1..=6).contains(&count) {
            return false;
        }
        for i in 0..(count as u32) {
            let Some(bpp_i) = Self::read_u32(mem, party_ptr.wrapping_add(i * 4)) else {
                return false;
            };
            if !(0x0010_0000..0x4000_0000).contains(&bpp_i) || !mem.is_readable(bpp_i, 0x160) {
                return false;
            }
            let Some(orig_slot) = Self::read_u8(mem, bpp_i.wrapping_add(0x19)) else {
                return false;
            };
            if Self::btl_poke_id_to_client(orig_slot) != Some(0) {
                return false;
            }
            let species = Self::read_u16(mem, bpp_i.wrapping_add(0x0C)).unwrap_or(0);
            let hp_max = Self::read_u16(mem, bpp_i.wrapping_add(0x0E)).unwrap_or(0);
            if !(1..=721).contains(&species) || !(1..=999).contains(&hp_max) {
                return false;
            }
            if overworld_party.iter().any(|mon| {
                if mon.is_egg {
                    return false;
                }
                let can_replace = mon.species == 132
                    || mon
                        .moves
                        .iter()
                        .any(|&m| matches!(m, 102 | 118 | 144 | 166));
                mon.species == species || can_replace
            }) {
                return false;
            }
        }
        true
    }

    pub fn is_forced_switch_context(&self, mem: &mut Memory) -> bool {
        let client = self.last_pokelist_out_ptr.wrapping_sub(0x24C);
        if !Self::is_player_btl_client(mem, client) {
            return false;
        }
        if Self::read_u8(mem, client.wrapping_add(0xA0)) != Some(1) {
            return false;
        }
        let Some(party_ptr) = Self::read_u32(mem, client.wrapping_add(0xB8)) else {
            return false;
        };
        let Some(count) = Self::read_u8(mem, party_ptr.wrapping_add(0x18)) else {
            return false;
        };
        if count == 0 {
            return false;
        }
        let Some(bpp0) = Self::read_u32(mem, party_ptr) else {
            return false;
        };
        if !(0x0010_0000..0x4000_0000).contains(&bpp0) || !mem.is_readable(bpp0, 0x20) {
            return false;
        }
        Self::read_u16(mem, bpp0.wrapping_add(0x10)) == Some(0)
    }

    pub fn is_shinka_prompt_live(&self) -> bool {
        self.shinka.is_yesno_live() || self.shinka.is_waza_live()
    }

    pub fn is_yesno_live(&self) -> bool {
        self.shinka.is_yesno_live()
            || (self.installed
                && self.sites.and_then(|s| s.yesno_hook_addr).is_some()
                && self.frames_since_yesno_hb <= 24)
    }

    pub fn is_pokelist_live(&self) -> bool {
        self.installed
            && self.sites.and_then(|s| s.pokelist_hook_addr).is_some()
            && self.frames_since_pokelist_hb <= 24
            && (0x0010_0000..0x4000_0000).contains(&self.last_pokelist_out_ptr)
    }

    pub fn is_waza_forget_live(&self) -> bool {
        self.shinka.is_waza_live()
            || (self.installed
                && self.sites.and_then(|s| s.wazasel_hook_addr).is_some()
                && self.frames_since_wazasel_hb <= 24
                && (0x0010_0000..0x4000_0000).contains(&self.last_wazasel_uimgr))
    }

    /// Current live sub-prompt state exposed in `ui_state_bits` bits `16..=18`:
    /// `0=none, 1=Shift Yes/No, 2=Other Yes/No, 3=Forced Switch, 4=Shift Switch, 5=Voluntary PokeList, 6=Move Learn Yes/No, 7=Give Up Learn Yes/No`.
    pub fn prompt_state_code(&self) -> u8 {
        if self.shinka.is_waza_live() {
            return 0;
        }
        if self.shinka.is_yesno_live() {
            if let Some(s_sites) = self.shinka.sites {
                if self.shinka.last_yn_lr == s_sites.giveup_yesno_ret_addr {
                    return 7;
                }
            }
            return 6;
        }
        let Some(sites) = self.sites else {
            return 0;
        };
        if self.is_yesno_live()
            && (!self.is_pokelist_live()
                || self.frames_since_yesno_hb < self.frames_since_pokelist_hb)
        {
            if Some(self.last_yesno_lr) == sites.shift_yesno_ret_addr {
                1
            } else if Some(self.last_yesno_lr) == sites.learn_yesno_ret_addr {
                6
            } else if Some(self.last_yesno_lr) == sites.giveup_yesno_ret_addr {
                7
            } else {
                2
            }
        } else if self.is_pokelist_live() {
            if Some(self.last_pokelist_lr) == sites.forced_switch_ret_addr
                || self.last_pokelist_is_forced
            {
                3
            } else if Some(self.last_pokelist_lr) == sites.shift_pokelist_ret_addr {
                4
            } else {
                5
            }
        } else {
            0
        }
    }

    pub fn sync_shinka_before_frame(&mut self, system: &mut System) -> Option<(String, u32)> {
        self.shinka.sync_before_frame(system)
    }

    fn clear_module(&mut self) {
        if !self.is_shinka_prompt_live() {
            PENDING_LEARN_MOVE_ID.store(0, Ordering::Release);
            PENDING_LEARN_SLOT.store(0xFF, Ordering::Release);
        }
        self.dllbattle_base = None;
        self.sites = None;
        self.installed = false;
        self.install_status = "no-cro";
        self.last_heartbeat = 0;
        self.frames_since_heartbeat = 255;
        self.last_client_ptr = 0;
        self.last_ack_seq = 0;
        self.last_yesno_hb = 0;
        self.frames_since_yesno_hb = 255;
        self.last_yesno_lr = 0;
        self.last_pokelist_hb = 0;
        self.frames_since_pokelist_hb = 255;
        self.last_pokelist_out_ptr = 0;
        self.last_pokelist_lr = 0;
        self.last_pokelist_is_forced = false;
        self.last_wazasel_hb = 0;
        self.frames_since_wazasel_hb = 255;
        self.last_wazasel_uimgr = 0;
        self.mega_used_in_battle = false;
    }

    fn check_ready(&mut self, mem: &mut Memory) -> bool {
        if !self.installed {
            self.last_fallback_reason = self.install_status;
            return false;
        }
        if !self.is_root_menu_live() {
            self.last_fallback_reason = if self.frames_since_heartbeat > 6 {
                "menu-idle"
            } else {
                "no-client"
            };
            return false;
        }
        if !self.mailbox_cmd_idle(mem) {
            self.last_fallback_reason = "cmd-busy";
            return false;
        }
        true
    }

    fn read_u32(mem: &mut Memory, addr: u32) -> Option<u32> {
        if !(0x0010_0000..0x4000_0000).contains(&addr) || !mem.is_readable(addr, 4) {
            return None;
        }
        let mut b = [0u8; 4];
        mem.read_bytes(addr, &mut b);
        Some(u32::from_le_bytes(b))
    }

    fn read_u16(mem: &mut Memory, addr: u32) -> Option<u16> {
        if !(0x0010_0000..0x4000_0000).contains(&addr) || !mem.is_readable(addr, 2) {
            return None;
        }
        let mut b = [0u8; 2];
        mem.read_bytes(addr, &mut b);
        Some(u16::from_le_bytes(b))
    }

    fn read_u8(mem: &mut Memory, addr: u32) -> Option<u8> {
        if !(0x0010_0000..0x4000_0000).contains(&addr) || !mem.is_readable(addr, 1) {
            return None;
        }
        let mut b = [0u8; 1];
        mem.read_bytes(addr, &mut b);
        Some(b[0])
    }

    fn write_mailbox(&self, mem: &mut Memory, word0: u32, flags: u32, waza_id: u32, cmd: u32) -> bool {
        let Some(sites) = self.sites else {
            return false;
        };
        let mb = sites.mailbox_addr;
        mem.write32_privileged(mb + MB_WORD0, word0)
            && mem.write32_privileged(mb + MB_FLAGS, flags)
            && mem.write32_privileged(mb + MB_WAZA_ID, waza_id)
            && mem.write32_privileged(mb + MB_LAST_STATUS, 0)
            && mem.write32_privileged(mb + MB_CMD, cmd)
    }

    fn mailbox_cmd_idle(&self, mem: &mut Memory) -> bool {
        let Some(sites) = self.sites else {
            return false;
        };
        if !mem.is_readable(sites.mailbox_addr, MAILBOX_SIZE as u32) {
            return false;
        }
        let mut b = [0u8; 4];
        mem.read_bytes(sites.mailbox_addr + MB_CMD, &mut b);
        u32::from_le_bytes(b) == CMD_NONE
    }

    fn read_btl_setup(&self, mem: &mut Memory, client: u32) -> Option<(u8, u8)> {
        let btl_main = Self::read_u32(mem, client)?;
        let setup = Self::read_u32(mem, btl_main.wrapping_add(0x10))?;
        let btl_type = Self::read_u8(mem, setup)?;
        let btl_rule = Self::read_u8(mem, setup.wrapping_add(1))?;
        Some((btl_type, btl_rule))
    }

    fn count_alive_enemies(&self, mem: &mut Memory, client: u32) -> Option<u8> {
        let party_mgr = Self::read_u32(mem, client.wrapping_add(0x08))?;
        let enemy_party = party_mgr.wrapping_add(32);
        let cnt = Self::read_u8(mem, enemy_party.wrapping_add(0x18))?.min(6);
        let mut alive = 0u8;
        for i in 0..cnt {
            let Some(ebpp) = Self::read_u32(mem, enemy_party.wrapping_add((i as u32) * 4)) else {
                continue;
            };
            if Self::read_u16(mem, ebpp.wrapping_add(0x10)).unwrap_or(0) > 0 {
                alive = alive.saturating_add(1);
            }
        }
        Some(alive)
    }

    fn has_at_least_3_badges(mem: &mut Memory) -> bool {
        let addr = addr_with_delta(MISC_BADGES_ADDR, live_ram_delta());
        if !mem.is_readable(addr, 1) {
            return false;
        }
        let mut b = [0u8; 1];
        mem.read_bytes(addr, &mut b);
        b[0].count_ones() >= 3
    }

    fn has_mega_ring_unlocked(mem: &mut Memory) -> bool {
        let addr = addr_with_delta(crate::pokexy_fashion::MY_STATUS_RAM_V15, live_ram_delta())
            .wrapping_add(MY_STATUS_MEGA_RING_OFF);
        Self::read_u16(mem, addr)
            .map(|val| (val & 1) != 0)
            .unwrap_or(false)
    }

    fn btlpoke_can_mega_evolve(mem: &mut Memory, bpp: u32) -> bool {
        let Some(species) = Self::read_u16(mem, bpp.wrapping_add(0x0C)) else {
            return false;
        };
        let Some(held_item) = Self::read_u16(mem, bpp.wrapping_add(0x12)) else {
            return false;
        };
        let Some(form_byte) = Self::read_u8(mem, bpp.wrapping_add(0x153)) else {
            return false;
        };
        can_species_mega_evolve_with_item(species, form_byte & 0x1F, held_item)
    }

    fn read_btlpoke_learn_mon(
        mem: &mut Memory,
        bpp: u32,
        slot_hint: Option<u8>,
    ) -> Option<LiveLearnMon> {
        if !(0x0010_0000..0x4000_0000).contains(&bpp) || !mem.is_readable(bpp, 0x160) {
            return None;
        }
        let mut buf = [0u8; 0x160];
        mem.read_bytes(bpp, &mut buf);
        let species = u16::from_le_bytes([buf[0x0C], buf[0x0D]]);
        if species == 0 || species > 721 {
            return None;
        }
        let raw_level = buf[0x18];
        let raw_form = buf[0x153] & 0x1F;
        let move_count = buf[0x152];
        let max_slots = if (1..=4).contains(&move_count) {
            move_count as usize
        } else {
            4
        };
        let mut moves = Vec::with_capacity(4);
        for slot in 0..max_slots {
            let off = 0x11C + slot * 0x0E;
            let id = u16::from_le_bytes([buf[off], buf[off + 1]]);
            let pp = buf[off + 2];
            let pp_max = buf[off + 3];
            if (1..=621).contains(&id) && pp_max <= 80 && pp <= pp_max {
                moves.push(LiveBattleMove { id, pp, pp_max });
            }
        }
        let matched_mon = slot_hint.and_then(|s| {
            crate::pokexy_live::read_live_overworld_party(mem, live_ram_delta())
                .into_iter()
                .find(|m| m.slot == (s as usize) + 1)
        });
        if moves.is_empty() {
            if let Some(ref mon) = matched_mon {
                for &id in &mon.moves {
                    if (1..=621).contains(&id) {
                        moves.push(LiveBattleMove {
                            id,
                            pp: 0,
                            pp_max: 0,
                        });
                    }
                }
            }
        }
        let level = if (1..=100).contains(&raw_level) {
            raw_level
        } else {
            matched_mon
                .as_ref()
                .map(|m| m.level)
                .filter(|&l| (1..=100).contains(&l))
                .unwrap_or(1)
        };
        let form = if raw_form != 0 {
            raw_form
        } else {
            matched_mon
                .as_ref()
                .filter(|m| m.species == species)
                .map(|m| m.form)
                .unwrap_or(raw_form)
        };
        let gender = matched_mon.as_ref().map(|m| m.gender).unwrap_or(2);
        let is_shiny = matched_mon.as_ref().map(|m| m.is_shiny).unwrap_or(false);
        Some(LiveLearnMon {
            species,
            form,
            level,
            gender,
            is_shiny,
            moves,
        })
    }

    fn read_live_party_mon(mem: &mut Memory, slot0: u8) -> Option<crate::pokexy_save::PartyMonSummary> {
        if slot0 >= 6 {
            return None;
        }
        let addr = addr_with_delta(PARTY_BASE_ADDR, live_ram_delta())
            .wrapping_add((slot0 as u32) * STRIDE_PARTY_RAM);
        if !mem.is_readable(addr, LIVE_PARTY_SLOT_LEN as u32) {
            return None;
        }
        let mut buf = [0u8; LIVE_PARTY_SLOT_LEN];
        mem.read_bytes(addr, &mut buf);
        parse_live_ram_party_slot((slot0 as usize) + 1, &buf)
    }

    /// Installs the `DllBattle.cro` direct command hooks once when `DllBattle` loads.
    /// Returns `Some(("DllBattle", cro_base))` when code memory changed and AOT needs re-checking.
    pub fn sync_before_frame(&mut self, system: &mut System, in_battle: bool) -> Option<(String, u32)> {
        if !in_battle {
            self.clear_battle_session();
        }
        let dllbattle = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllBattle"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));

        let Some((cro_base, cro_size, seg1_addr)) = dllbattle else {
            self.clear_module();
            return None;
        };

        if self.dllbattle_base == Some(cro_base) {
            return None;
        }

        self.clear_module();
        self.dllbattle_base = Some(cro_base);

        let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
        let mut sites = match scan_dllbattle_hook_diag(cro_base, &cro_buf, seg1_addr) {
            Ok(s) => s,
            Err(reason) => {
                self.install_status = reason;
                log::info!(
                    "PokeZPatcher: DllBattle.cro at 0x{cro_base:08X}+0x{cro_size:X} (mapped=0x{:X}, seg1={seg1_addr:?}) scan failed ({reason}); using macro fallback",
                    cro_buf.len()
                );
                return None;
            }
        };
        let Some(trampoline) = build_battle_trampoline(&sites) else {
            self.install_status = "bad-trampoline";
            return None;
        };
        let Some(branch_word) = encode_arm_branch(sites.hook_addr, sites.cave_addr, false) else {
            self.install_status = "bad-branch";
            return None;
        };
        if !system.memory.is_writable(sites.cave_addr, TOTAL_CAVE_BYTES as u32) {
            self.install_status = "not-writable";
            log::warn!("PokeZPatcher: DllBattle cave 0x{:08X} not writable", sites.cave_addr);
            return None;
        }
        if Self::read_u32(&mut system.memory, sites.hook_addr) != Some(BTL_WAIT_ACT_SIG[0].0) {
            self.install_status = "hook-mismatch";
            return None;
        }

        let yesno_patch = sites.yesno_hook_addr.and_then(|hook| {
            if Self::read_u32(&mut system.memory, hook) != Some(YESNO_REPLACED_WORD) {
                return None;
            }
            let words = build_yesno_trampoline(&sites)?;
            let branch = encode_arm_branch(hook, sites.yesno_cave_addr(), false)?;
            Some((hook, words, branch))
        });
        if yesno_patch.is_none() {
            sites.yesno_hook_addr = None;
            sites.yesno_resume_addr = None;
        }

        let pokelist_patch = sites.pokelist_hook_addr.and_then(|hook| {
            if Self::read_u32(&mut system.memory, hook) != Some(POKELIST_REPLACED_WORD) {
                return None;
            }
            let words = build_pokelist_trampoline(&sites)?;
            let branch = encode_arm_branch(hook, sites.pokelist_cave_addr(), false)?;
            Some((hook, words, branch))
        });
        if pokelist_patch.is_none() {
            sites.pokelist_hook_addr = None;
            sites.pokelist_resume_addr = None;
        }

        let wazasel_patch = sites.wazasel_hook_addr.and_then(|hook| {
            if Self::read_u32(&mut system.memory, hook) != Some(WAZASEL_REPLACED_WORD) {
                return None;
            }
            let words = build_wazasel_trampoline(&sites)?;
            let branch = encode_arm_branch(hook, sites.wazasel_cave_addr(), false)?;
            Some((hook, words, branch))
        });
        if wazasel_patch.is_none() {
            sites.wazasel_hook_addr = None;
            sites.wazasel_resume_addr = None;
        }

        let mut ok = true;
        for (i, &w) in trampoline.iter().enumerate() {
            ok &= system
                .memory
                .write32_privileged(sites.cave_addr.wrapping_add((i * 4) as u32), w);
        }
        if let Some((hook, ref words, branch)) = yesno_patch {
            let cave = sites.yesno_cave_addr();
            for (i, &w) in words.iter().enumerate() {
                ok &= system
                    .memory
                    .write32_privileged(cave.wrapping_add((i * 4) as u32), w);
            }
            ok &= system.memory.write32_privileged(hook, branch);
        }
        if let Some((hook, ref words, branch)) = pokelist_patch {
            let cave = sites.pokelist_cave_addr();
            for (i, &w) in words.iter().enumerate() {
                ok &= system
                    .memory
                    .write32_privileged(cave.wrapping_add((i * 4) as u32), w);
            }
            ok &= system.memory.write32_privileged(hook, branch);
        }
        if let Some((hook, ref words, branch)) = wazasel_patch {
            let cave = sites.wazasel_cave_addr();
            for (i, &w) in words.iter().enumerate() {
                ok &= system
                    .memory
                    .write32_privileged(cave.wrapping_add((i * 4) as u32), w);
            }
            ok &= system.memory.write32_privileged(hook, branch);
        }
        for i in 0..(MAILBOX_SIZE / 4) {
            ok &= system
                .memory
                .write32_privileged(sites.mailbox_addr.wrapping_add((i * 4) as u32), 0);
        }
        ok &= system.memory.write32_privileged(sites.hook_addr, branch_word);

        if !ok {
            self.install_status = "write-fail";
            log::warn!("PokeZPatcher: failed to write DllBattle direct hook at 0x{:08X}", sites.hook_addr);
            return None;
        }

        self.sites = Some(sites);
        self.installed = true;
        self.install_status = "installed";
        log::info!(
            "PokeZPatcher: installed DllBattle hooks at root=0x{:08X}, yesno={:?}, pokelist={:?}, wazasel={:?}, subitem={:?} (cave=0x{:08X}, mb=0x{:08X})",
            sites.hook_addr,
            sites.yesno_hook_addr,
            sites.pokelist_hook_addr,
            sites.wazasel_hook_addr,
            sites.bag_sub_item_addr,
            sites.cave_addr,
            sites.mailbox_addr
        );
        Some(("DllBattle".to_owned(), cro_base))
    }

    /// Reads the trampoline heartbeats and async status (e.g., move blocked by Taunt/Choice/Disable).
    pub fn sync_after_frame(&mut self, mem: &mut Memory) -> Option<String> {
        self.shinka.sync_after_frame(mem);
        let shinka_waza_live = self.shinka.is_waza_live();
        let shinka_yn_live = self.shinka.is_yesno_live();
        if shinka_waza_live {
            let mv = if (1..=621).contains(&self.shinka.last_new_move) {
                self.shinka.last_new_move
            } else {
                0
            };
            let slot_opt = self.shinka.resolve_learn_slot(mem);
            let learn_mon = Self::read_btlpoke_learn_mon(mem, self.shinka.last_btlpoke_ptr, slot_opt);
            PENDING_LEARN_MOVE_ID.store(mv, Ordering::Release);
            PENDING_LEARN_SLOT.store(slot_opt.unwrap_or(0xFF), Ordering::Release);
            set_pending_learn_mon(learn_mon);
        } else if shinka_yn_live {
            let mv = if (1..=621).contains(&self.shinka.last_new_move) {
                self.shinka.last_new_move
            } else {
                0
            };
            PENDING_LEARN_MOVE_ID.store(mv, Ordering::Release);
            PENDING_LEARN_SLOT.store(0xFF, Ordering::Release);
            set_pending_learn_mon(None);
        }

        if !self.installed {
            if !shinka_waza_live && !shinka_yn_live {
                PENDING_LEARN_MOVE_ID.store(0, Ordering::Release);
                PENDING_LEARN_SLOT.store(0xFF, Ordering::Release);
                set_pending_learn_mon(None);
            }
            return None;
        }
        let Some(sites) = self.sites else {
            return None;
        };
        if !mem.is_readable(sites.mailbox_addr, MAILBOX_SIZE as u32) {
            return None;
        }
        let mut raw = [0u8; MAILBOX_SIZE];
        mem.read_bytes(sites.mailbox_addr, &mut raw);
        let rd = |off: u32| -> u32 {
            let o = off as usize;
            u32::from_le_bytes(raw[o..o + 4].try_into().unwrap())
        };

        let heartbeat = rd(MB_HEARTBEAT);
        let client_ptr = rd(MB_CLIENT_PTR);
        let ack_seq = rd(MB_ACK_SEQ);
        let last_status = rd(MB_LAST_STATUS);

        if heartbeat != self.last_heartbeat {
            self.last_heartbeat = heartbeat;
            if Self::is_player_btl_client(mem, client_ptr) {
                self.frames_since_heartbeat = 0;
                self.last_client_ptr = client_ptr;
            } else {
                self.frames_since_heartbeat = self.frames_since_heartbeat.saturating_add(1);
            }
        } else {
            self.frames_since_heartbeat = self.frames_since_heartbeat.saturating_add(1);
        }

        let yn_hb = rd(MB_YESNO_HB);
        if yn_hb != self.last_yesno_hb {
            self.last_yesno_hb = yn_hb;
            self.frames_since_yesno_hb = 0;
            self.last_yesno_lr = rd(MB_YESNO_LR);
            self.frames_since_pokelist_hb = 255;
            self.frames_since_wazasel_hb = 255;
            self.last_pokelist_is_forced = false;
        } else {
            self.frames_since_yesno_hb = self.frames_since_yesno_hb.saturating_add(1);
        }

        let pl_hb = rd(MB_POKELIST_HB);
        if pl_hb != self.last_pokelist_hb {
            self.last_pokelist_hb = pl_hb;
            self.frames_since_pokelist_hb = 0;
            self.frames_since_yesno_hb = 255;
            self.frames_since_wazasel_hb = 255;
            self.last_pokelist_out_ptr = rd(MB_POKELIST_OUT);
            self.last_pokelist_lr = rd(MB_POKELIST_LR);
            let cand_client = self.last_pokelist_out_ptr.wrapping_sub(0x24C);
            if Self::is_player_btl_client(mem, cand_client) {
                self.last_client_ptr = cand_client;
            }
            self.last_pokelist_is_forced =
                Some(self.last_pokelist_lr) == sites.forced_switch_ret_addr
                    || self.is_forced_switch_context(mem);
        } else {
            self.frames_since_pokelist_hb = self.frames_since_pokelist_hb.saturating_add(1);
            if self.frames_since_pokelist_hb > 24 {
                self.last_pokelist_is_forced = false;
            }
        }

        let ws_hb = rd(MB_WAZA_HB);
        if ws_hb != self.last_wazasel_hb {
            self.last_wazasel_hb = ws_hb;
            self.frames_since_wazasel_hb = 0;
            self.last_wazasel_uimgr = rd(MB_WAZA_UIMGR);
            self.frames_since_yesno_hb = 255;
            self.frames_since_pokelist_hb = 255;
        } else {
            self.frames_since_wazasel_hb = self.frames_since_wazasel_hb.saturating_add(1);
        }

        if !shinka_waza_live && !shinka_yn_live {
            let is_learn_yn = self.is_yesno_live()
                && (Some(self.last_yesno_lr) == sites.learn_yesno_ret_addr
                    || Some(self.last_yesno_lr) == sites.giveup_yesno_ret_addr);
            let (live_learn_mv, live_learn_slot, live_learn_mon) = if self.is_waza_forget_live() {
                let mv = Self::read_u16(mem, self.last_wazasel_uimgr.wrapping_add(0x27C))
                    .filter(|&m| m > 0 && m <= 621)
                    .or_else(|| {
                        sites
                            .learn_rec_lit_addr
                            .and_then(|lit| Self::read_u32(mem, lit))
                            .and_then(|rec_ptr| Self::read_u16(mem, rec_ptr.wrapping_add(2)))
                            .filter(|&m| m > 0 && m <= 621)
                    })
                    .unwrap_or(0);
                let learn_bpp = Self::read_u32(mem, self.last_wazasel_uimgr.wrapping_add(0x278));
                let slot_opt = learn_bpp
                    .and_then(|bpp| Self::read_u8(mem, bpp.wrapping_add(0x19)))
                    .filter(|&s| s < 6);
                let learn_mon = learn_bpp
                    .and_then(|bpp| Self::read_btlpoke_learn_mon(mem, bpp, slot_opt));
                (mv, slot_opt.unwrap_or(0xFF), learn_mon)
            } else if is_learn_yn {
                let mv = sites
                    .learn_rec_lit_addr
                    .and_then(|lit| Self::read_u32(mem, lit))
                    .and_then(|rec_ptr| Self::read_u16(mem, rec_ptr.wrapping_add(2)))
                    .filter(|&mv| mv <= 621)
                    .unwrap_or(0);
                (mv, 0xFF, None)
            } else {
                (0, 0xFF, None)
            };
            PENDING_LEARN_MOVE_ID.store(live_learn_mv, Ordering::Release);
            PENDING_LEARN_SLOT.store(live_learn_slot, Ordering::Release);
            set_pending_learn_mon(live_learn_mon);
        }

        if ack_seq != self.last_ack_seq {
            self.last_ack_seq = ack_seq;
            if last_status == 1 && self.pending_mega_in_flight {
                self.mega_used_in_battle = true;
            }
            self.pending_mega_in_flight = false;
            if last_status == 2 {
                return Some("That move can't be used right now!".to_owned());
            }
        }
        None
    }

    pub fn try_battle_move(
        &mut self,
        mem: &mut Memory,
        slot: u8,
        want_mega: bool,
        target_pos: Option<u8>,
    ) -> DirectResult {
        if slot >= 4 {
            self.last_fallback_reason = "slot-oob";
            return DirectResult::Fallback;
        }
        if let Some(pos) = target_pos {
            if pos > 10 {
                self.last_fallback_reason = "target-oob";
                return DirectResult::Fallback;
            }
        }
        if !self.check_ready(mem) {
            return DirectResult::Fallback;
        }
        let client = self.last_client_ptr;
        let Some((_btl_type, btl_rule)) = self.read_btl_setup(mem, client) else {
            self.last_fallback_reason = "setup-read";
            return DirectResult::Fallback;
        };
        let resolved_target = if btl_rule == 0 || btl_rule == 3 {
            target_pos.unwrap_or(10) // 10 = BTL_POS_NULL auto-target in Single/Rotation
        } else if let Some(pos) = target_pos {
            pos
        } else {
            self.last_fallback_reason = "rule-multi";
            return DirectResult::Fallback;
        };
        let Some(bpp) = Self::read_u32(mem, client.wrapping_add(0x0C)) else {
            self.last_fallback_reason = "bpp-read";
            return DirectResult::Fallback;
        };
        let Some(move_count) = Self::read_u8(mem, bpp.wrapping_add(0x152)) else {
            self.last_fallback_reason = "mcnt-read";
            return DirectResult::Fallback;
        };
        if slot >= move_count {
            self.last_fallback_reason = "slot-oob";
            return DirectResult::Fallback;
        }
        let mv_base = bpp.wrapping_add(0x11C + (slot as u32) * 14);
        let Some(waza_id) = Self::read_u16(mem, mv_base) else {
            self.last_fallback_reason = "waza-read";
            return DirectResult::Fallback;
        };
        let Some(pp) = Self::read_u8(mem, mv_base.wrapping_add(2)) else {
            self.last_fallback_reason = "pp-read";
            return DirectResult::Fallback;
        };
        if waza_id == 0 {
            self.last_fallback_reason = "waza-zero";
            return DirectResult::Fallback;
        }
        if pp == 0 {
            return DirectResult::Handled(Some("No PP left for that move!"));
        }

        let allow_mega = want_mega
            && !self.mega_used_in_battle
            && !self.pending_mega_in_flight
            && (Self::has_mega_ring_unlocked(mem) || Self::has_at_least_3_badges(mem))
            && Self::btlpoke_can_mega_evolve(mem, bpp);

        let word0 = pack_act_fight(waza_id, resolved_target);
        let flags = FLAG_CHECK_LEGAL | if allow_mega { FLAG_MEGA_EVO } else { 0 };
        self.last_move_was_multi_target = target_pos.is_some();
        if self.write_mailbox(mem, word0, flags, waza_id as u32, CMD_ACTION) {
            self.pending_mega_in_flight = allow_mega;
            DirectResult::HandledMsg(format!(
                "[HOOK] Direct {}Move #{}",
                if allow_mega { "Mega " } else { "" },
                slot + 1
            ))
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }

    pub fn try_throw_pokeball(&mut self, mem: &mut Memory, ball_id: u16) -> DirectResult {
        if !is_pokeball_item(ball_id) {
            self.last_fallback_reason = "bad-ball";
            return DirectResult::Fallback;
        }
        if !self.check_ready(mem) {
            return DirectResult::Fallback;
        }
        let client = self.last_client_ptr;
        let Some((btl_type, btl_rule)) = self.read_btl_setup(mem, client) else {
            self.last_fallback_reason = "setup-read";
            return DirectResult::Fallback;
        };
        if btl_type != 0 {
            return DirectResult::Handled(Some("Can't throw Poké Balls in Trainer battles!"));
        }
        if btl_rule == 4 {
            if self.count_alive_enemies(mem, client).unwrap_or(2) > 1 {
                return DirectResult::Handled(Some(
                    "Can't throw a Poké Ball with multiple wild Pokémon!",
                ));
            }
        } else if btl_rule != 0 {
            self.last_fallback_reason = "rule-multi";
            return DirectResult::Fallback;
        }
        let Some(client_flags) = Self::read_u8(mem, client.wrapping_add(0x9F)) else {
            self.last_fallback_reason = "flag-read";
            return DirectResult::Fallback;
        };
        if (client_flags & 0x04) != 0 {
            return DirectResult::Handled(Some("Already threw a Poké Ball this turn!"));
        }
        if !live_bag_has_item(mem, ball_id) {
            return DirectResult::Handled(Some("Selected Poké Ball not in Bag"));
        }
        let qty = count_item_in_items_pouch(mem, ball_id);

        let sub_flag = if self.sites.and_then(|s| s.bag_sub_item_addr).is_some() {
            FLAG_SUB_ITEM
        } else {
            0
        };
        let word0 = pack_act_item(ball_id, 0, 0);
        if self.write_mailbox(mem, word0, FLAG_BALL_THROWN | sub_flag, 0, CMD_ACTION) {
            DirectResult::HandledMsg(if qty > 0 {
                format!("[HOOK] Direct Poké Ball (×{qty})")
            } else {
                format!("[HOOK] Direct Poké Ball #{ball_id}")
            })
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }

    pub fn try_battle_item(
        &mut self,
        mem: &mut Memory,
        item_id: u16,
        target_orig_slot: u8,
        move_slot: u8,
    ) -> DirectResult {
        if is_pokeball_item(item_id) {
            return self.try_throw_pokeball(mem, item_id);
        }
        if item_id == 0 || target_orig_slot >= 6 || move_slot >= 4 {
            self.last_fallback_reason = "bad-item-arg";
            return DirectResult::Fallback;
        }
        if !self.check_ready(mem) {
            return DirectResult::Fallback;
        }
        if !live_bag_has_item(mem, item_id) {
            return DirectResult::Handled(Some("Item not in Bag"));
        }
        let client = self.last_client_ptr;
        let Some((btl_type, _btl_rule)) = self.read_btl_setup(mem, client) else {
            self.last_fallback_reason = "setup-read";
            return DirectResult::Fallback;
        };
        if (63..=65).contains(&item_id) && btl_type != 0 {
            return DirectResult::Handled(Some("Can't use escape items in Trainer battles!"));
        }
        let sub_flag = if self.sites.and_then(|s| s.bag_sub_item_addr).is_some() {
            FLAG_SUB_ITEM
        } else {
            0
        };
        let word0 = pack_act_item(item_id, target_orig_slot, move_slot);
        if self.write_mailbox(mem, word0, sub_flag, 0, CMD_ACTION) {
            DirectResult::HandledMsg(format!(
                "[HOOK] Direct Item #{item_id} → Slot {}",
                target_orig_slot + 1
            ))
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }

    fn try_pokelist_switch(&mut self, mem: &mut Memory, target_orig_slot: u8) -> DirectResult {
        let Some(sites) = self.sites else {
            self.last_fallback_reason = "no-cro";
            return DirectResult::Fallback;
        };
        if !mem.is_readable(sites.mailbox_addr, MAILBOX_SIZE as u32) {
            self.last_fallback_reason = "mb-read";
            return DirectResult::Fallback;
        }
        let mut cmd_b = [0u8; 4];
        mem.read_bytes(sites.mailbox_addr + MB_POKELIST_CMD, &mut cmd_b);
        if u32::from_le_bytes(cmd_b) != 0 {
            self.last_fallback_reason = "cmd-busy";
            return DirectResult::Fallback;
        }

        let client = self.last_pokelist_out_ptr.wrapping_sub(0x24C);
        let Some(party_ptr) = Self::read_u32(mem, client.wrapping_add(0xB8)) else {
            self.last_fallback_reason = "party-read";
            return DirectResult::Fallback;
        };
        let Some(count) = Self::read_u8(mem, party_ptr.wrapping_add(0x18)) else {
            self.last_fallback_reason = "pcnt-read";
            return DirectResult::Fallback;
        };
        let count = count.min(6);
        let Some(active_count) = Self::read_u8(mem, client.wrapping_add(0xBC)) else {
            self.last_fallback_reason = "acnt-read";
            return DirectResult::Fallback;
        };

        let mut mapped_btl_idx: Option<u8> = None;
        for btl_idx in 0..count {
            let Some(bpp_i) = Self::read_u32(mem, party_ptr.wrapping_add((btl_idx as u32) * 4)) else {
                continue;
            };
            if Self::read_u8(mem, bpp_i.wrapping_add(0x19)) == Some(target_orig_slot) {
                if Self::read_u16(mem, bpp_i.wrapping_add(0x10)).unwrap_or(0) == 0 {
                    return DirectResult::Handled(Some("That Pokémon can't battle!"));
                }
                mapped_btl_idx = Some(btl_idx);
                break;
            }
        }
        let Some(btl_idx) = mapped_btl_idx else {
            self.last_fallback_reason = "slot-unmapped";
            return DirectResult::Fallback;
        };

        if Some(self.last_pokelist_lr) == sites.forced_switch_ret_addr
            || self.last_pokelist_is_forced
        {
            let req_cnt = Self::read_u8(mem, client.wrapping_add(0xA0)).unwrap_or(0);
            if req_cnt != 1 {
                self.last_fallback_reason = "multi-ko";
                return DirectResult::Fallback;
            }
            if btl_idx < active_count {
                return DirectResult::Handled(Some("That Pokémon is already in battle!"));
            }
            let Some(fainted_pos) = Self::read_u8(mem, client.wrapping_add(0xA2)) else {
                self.last_fallback_reason = "pos-read";
                return DirectResult::Fallback;
            };
            let pos_idx = fainted_pos >> 1;
            let word = (btl_idx as u32) | ((pos_idx as u32) << 8) | (1u32 << 16);
            let mb = sites.mailbox_addr;
            if mem.write32_privileged(mb + MB_POKELIST_WORD, word)
                && mem.write32_privileged(mb + MB_POKELIST_CMD, 1)
            {
                self.frames_since_pokelist_hb = 255;
                self.last_pokelist_is_forced = false;
                return DirectResult::HandledMsg(format!(
                    "[HOOK] Forced Switch → Slot {}",
                    target_orig_slot + 1
                ));
            }
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        } else if Some(self.last_pokelist_lr) == sites.shift_pokelist_ret_addr {
            if btl_idx == 0 || btl_idx < active_count {
                return DirectResult::Handled(Some("That Pokémon is already in battle!"));
            }
            let word = (btl_idx as u32) | (1u32 << 16);
            let mb = sites.mailbox_addr;
            if mem.write32_privileged(mb + MB_POKELIST_WORD, word)
                && mem.write32_privileged(mb + MB_POKELIST_CMD, 1)
            {
                self.frames_since_pokelist_hb = 255;
                return DirectResult::HandledMsg(format!(
                    "[HOOK] Shift Switch → Slot {}",
                    target_orig_slot + 1
                ));
            }
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        } else {
            self.last_fallback_reason = "pokelist-caller";
            DirectResult::Fallback
        }
    }

    pub fn try_cancel_pokelist(&mut self, mem: &mut Memory) -> DirectResult {
        if !self.is_pokelist_live() {
            self.last_fallback_reason = "pokelist-idle";
            return DirectResult::Fallback;
        }
        let Some(sites) = self.sites else {
            self.last_fallback_reason = "no-cro";
            return DirectResult::Fallback;
        };
        if Some(self.last_pokelist_lr) != sites.shift_pokelist_ret_addr {
            return DirectResult::Handled(Some("You must choose a Pokémon to send out!"));
        }
        if !mem.is_readable(sites.mailbox_addr, MAILBOX_SIZE as u32) {
            self.last_fallback_reason = "mb-read";
            return DirectResult::Fallback;
        }
        let mut cmd_b = [0u8; 4];
        mem.read_bytes(sites.mailbox_addr + MB_POKELIST_CMD, &mut cmd_b);
        if u32::from_le_bytes(cmd_b) != 0 {
            self.last_fallback_reason = "cmd-busy";
            return DirectResult::Fallback;
        }
        let mb = sites.mailbox_addr;
        if mem.write32_privileged(mb + MB_POKELIST_WORD, 1u32 << 24)
            && mem.write32_privileged(mb + MB_POKELIST_CMD, 1)
        {
            self.frames_since_pokelist_hb = 255;
            DirectResult::Handled(Some("[HOOK] Shift Switch Cancelled"))
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }

    pub fn try_battle_yesno(&mut self, mem: &mut Memory, yes: bool) -> DirectResult {
        if self.shinka.is_yesno_live() {
            let Some(sites) = self.shinka.sites else {
                self.last_fallback_reason = "no-cro";
                return DirectResult::Fallback;
            };
            if !mem.is_readable(sites.mailbox_addr, SHINKA_MAILBOX_SIZE as u32) {
                self.last_fallback_reason = "mb-read";
                return DirectResult::Fallback;
            }
            if Self::read_u32(mem, sites.mailbox_addr + SHINKA_MB_YN_CMD) != Some(0) {
                self.last_fallback_reason = "cmd-busy";
                return DirectResult::Fallback;
            }
            if mem.write32_privileged(sites.mailbox_addr + SHINKA_MB_YN_CMD, if yes { 1 } else { 2 })
            {
                self.shinka.frames_since_yn_hb = 255;
                return DirectResult::Handled(Some(if yes {
                    "[HOOK] Battle Prompt → YES"
                } else {
                    "[HOOK] Battle Prompt → NO"
                }));
            }
            self.last_fallback_reason = "mb-write";
            return DirectResult::Fallback;
        }
        if !self.is_yesno_live() {
            self.last_fallback_reason = "yesno-idle";
            return DirectResult::Fallback;
        }
        let Some(sites) = self.sites else {
            self.last_fallback_reason = "no-cro";
            return DirectResult::Fallback;
        };
        if !mem.is_readable(sites.mailbox_addr, MAILBOX_SIZE as u32) {
            self.last_fallback_reason = "mb-read";
            return DirectResult::Fallback;
        }
        let mut cmd_b = [0u8; 4];
        mem.read_bytes(sites.mailbox_addr + MB_YESNO_CMD, &mut cmd_b);
        if u32::from_le_bytes(cmd_b) != 0 {
            self.last_fallback_reason = "cmd-busy";
            return DirectResult::Fallback;
        }
        if mem.write32_privileged(sites.mailbox_addr + MB_YESNO_CMD, if yes { 1 } else { 2 }) {
            self.frames_since_yesno_hb = 255;
            DirectResult::Handled(Some(if yes {
                "[HOOK] Battle Prompt → YES"
            } else {
                "[HOOK] Battle Prompt → NO"
            }))
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }

    pub fn try_waza_forget(&mut self, mem: &mut Memory, forget_slot: Option<u8>) -> DirectResult {
        let cmd = match forget_slot {
            Some(s) if s < 4 => (s as u32) + 1,
            Some(_) => {
                self.last_fallback_reason = "slot-oob";
                return DirectResult::Fallback;
            }
            None => 5,
        };
        if self.shinka.is_waza_live() {
            let Some(sites) = self.shinka.sites else {
                self.last_fallback_reason = "no-cro";
                return DirectResult::Fallback;
            };
            if !mem.is_readable(sites.mailbox_addr, SHINKA_MAILBOX_SIZE as u32) {
                self.last_fallback_reason = "mb-read";
                return DirectResult::Fallback;
            }
            if Self::read_u32(mem, sites.mailbox_addr + SHINKA_MB_WAZA_CMD) != Some(0) {
                self.last_fallback_reason = "cmd-busy";
                return DirectResult::Fallback;
            }
            if mem.write32_privileged(sites.mailbox_addr + SHINKA_MB_WAZA_CMD, cmd) {
                self.shinka.frames_since_waza_hb = 255;
                return match forget_slot {
                    Some(s) => {
                        DirectResult::HandledMsg(format!("[HOOK] Forget Move Slot #{}", s + 1))
                    }
                    None => DirectResult::Handled(Some("[HOOK] Cancel Move Learn")),
                };
            }
            self.last_fallback_reason = "mb-write";
            return DirectResult::Fallback;
        }
        if !self.is_waza_forget_live() {
            self.last_fallback_reason = "waza-idle";
            return DirectResult::Fallback;
        }
        let Some(sites) = self.sites else {
            self.last_fallback_reason = "no-cro";
            return DirectResult::Fallback;
        };
        if !mem.is_readable(sites.mailbox_addr, MAILBOX_SIZE as u32) {
            self.last_fallback_reason = "mb-read";
            return DirectResult::Fallback;
        }
        let mut cmd_b = [0u8; 4];
        mem.read_bytes(sites.mailbox_addr + MB_WAZA_CMD, &mut cmd_b);
        if u32::from_le_bytes(cmd_b) != 0 {
            self.last_fallback_reason = "cmd-busy";
            return DirectResult::Fallback;
        }
        if mem.write32_privileged(sites.mailbox_addr + MB_WAZA_CMD, cmd) {
            self.frames_since_wazasel_hb = 255;
            match forget_slot {
                Some(s) => DirectResult::HandledMsg(format!("[HOOK] Forget Move Slot #{}", s + 1)),
                None => DirectResult::Handled(Some("[HOOK] Cancel Move Learn")),
            }
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }

    pub fn try_battle_switch(&mut self, mem: &mut Memory, target_orig_slot: u8) -> DirectResult {
        if target_orig_slot >= 6 {
            self.last_fallback_reason = "slot-oob";
            return DirectResult::Fallback;
        }
        if self.is_pokelist_live() {
            return self.try_pokelist_switch(mem, target_orig_slot);
        }
        if !self.check_ready(mem) {
            return DirectResult::Fallback;
        }
        let client = self.last_client_ptr;
        let Some(bpp) = Self::read_u32(mem, client.wrapping_add(0x0C)) else {
            self.last_fallback_reason = "bpp-read";
            return DirectResult::Fallback;
        };
        let Some(trapped) = Self::read_u32(mem, bpp.wrapping_add(0xA0)) else {
            self.last_fallback_reason = "trap-read";
            return DirectResult::Fallback;
        };
        if (trapped & 7) != 0 {
            return DirectResult::Handled(Some("Can't switch out right now!"));
        }

        let Some(party_ptr) = Self::read_u32(mem, client.wrapping_add(0xB8)) else {
            self.last_fallback_reason = "party-read";
            return DirectResult::Fallback;
        };
        let Some(count) = Self::read_u8(mem, party_ptr.wrapping_add(0x18)) else {
            self.last_fallback_reason = "pcnt-read";
            return DirectResult::Fallback;
        };
        let count = count.min(6);
        let Some(active_count) = Self::read_u8(mem, client.wrapping_add(0xBC)) else {
            self.last_fallback_reason = "acnt-read";
            return DirectResult::Fallback;
        };
        let Some(pos_idx) = Self::read_u8(mem, client.wrapping_add(0xBD)) else {
            self.last_fallback_reason = "pos-read";
            return DirectResult::Fallback;
        };

        for btl_idx in 0..count {
            let Some(bpp_i) = Self::read_u32(mem, party_ptr.wrapping_add((btl_idx as u32) * 4)) else {
                continue;
            };
            let Some(orig_id) = Self::read_u8(mem, bpp_i.wrapping_add(0x19)) else {
                continue;
            };
            if orig_id == target_orig_slot {
                if btl_idx < active_count {
                    return DirectResult::Handled(Some("That Pokémon is already in battle!"));
                }
                let live_hp = Self::read_u16(mem, bpp_i.wrapping_add(0x10));
                let mon_opt = Self::read_live_party_mon(mem, target_orig_slot);
                let is_egg = mon_opt.as_ref().is_some_and(|m| m.is_egg);
                let hp_val = live_hp.or_else(|| mon_opt.map(|m| m.hp));
                let Some(hp) = hp_val else {
                    self.last_fallback_reason = "mon-read";
                    return DirectResult::Fallback;
                };
                if is_egg || hp == 0 {
                    return DirectResult::Handled(Some("That Pokémon can't battle!"));
                }
                let word0 = pack_act_change(pos_idx, btl_idx);
                if self.write_mailbox(mem, word0, 0, 0, CMD_ACTION) {
                    return DirectResult::HandledMsg(format!(
                        "[HOOK] Direct Switch → Slot {}",
                        target_orig_slot + 1
                    ));
                }
                self.last_fallback_reason = "mb-write";
                return DirectResult::Fallback;
            }
        }
        self.last_fallback_reason = "slot-unmapped";
        DirectResult::Fallback
    }

    /// Triggers a native root menu button (`2=Run, 3=Fight, 4=Bag, 5=Pokémon`) in 1 frame.
    pub fn try_battle_menu_action(&mut self, mem: &mut Memory, cmd_code: u32) -> DirectResult {
        if !(2..=5).contains(&cmd_code) {
            self.last_fallback_reason = "bad-cmd";
            return DirectResult::Fallback;
        }
        if !self.check_ready(mem) {
            return DirectResult::Fallback;
        }
        if self.write_mailbox(mem, 0, 0, 0, cmd_code) {
            DirectResult::Handled(Some(match cmd_code {
                2 => "[HOOK] Direct Run",
                3 => "[HOOK] Direct Fight",
                4 => "[HOOK] Direct Bag",
                _ => "[HOOK] Direct Pokémon",
            }))
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokexy_live::ITEMS_POUCH_ADDR;
    use std::sync::Mutex;
    use zakuro_core::memory::{MemoryRegion, MemoryState, Permission};

    static PENDING_LEARN_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn write_u32_le(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    struct SyntheticCroInfo {
        buf: Vec<u8>,
        hook: u32,
        next: u32,
        legal: u32,
        cancel: u32,
        sub_item: u32,
        yesno_hook: u32,
        shift_yesno_ret: u32,
        learn_yesno_ret: u32,
        giveup_yesno_ret: u32,
        learn_rec_lit: u32,
        pokelist_hook: u32,
        wait_end_pokelist: u32,
        forced_switch_ret: u32,
        shift_pokelist_ret: u32,
        wazasel_hook: u32,
    }

    fn write_sig(buf: &mut [u8], off: usize, sig: &[(u32, u32)]) {
        for (i, &(w, _)) in sig.iter().enumerate() {
            write_u32_le(buf, off + i * 4, w);
        }
    }

    fn make_synthetic_cro(base: u32, with_sigs: bool) -> SyntheticCroInfo {
        let code_rel = 0x180usize;
        let seg1_rel = 0xCE000usize;
        let code_size = 0xDBE80usize;
        let total = align_up(code_rel + code_size, 0x1000) + 0x1000;
        let mut buf = vec![0u8; total];
        write_u32_le(&mut buf, 0x80, CRO_MAGIC);
        write_u32_le(&mut buf, 0xB0, base.wrapping_add(code_rel as u32));
        write_u32_le(&mut buf, 0xB4, code_size as u32);
        write_u32_le(&mut buf, seg1_rel, 0x1234_5678);
        write_u32_le(&mut buf, 0xCD360, 0xE12F_FF1E); // last non-zero word in .text (0xCD360..0xCD364)

        let hook_off = code_rel + 0x00B148;
        let next_off = code_rel + 0x008C64;
        let legal_off = code_rel + 0x0734C0;
        let cancel_addr = base + (code_rel + 0x043E24) as u32;
        let bag_sub_sig_off = code_rel + 0x004AD4;
        let sub_item_addr = base + (code_rel + 0x000234) as u32;
        let yesno_sig_off = code_rel + 0x073AB8;
        let shift_yn_sig_off = code_rel + 0x00E264;
        let learn_yn_sig_off = code_rel + 0x004F9C;
        let giveup_yn_sig_off = code_rel + 0x0051B0;
        let learn_rec_lit_off = code_rel + 0x00524C;
        let pokelist_sig_off = code_rel + 0x0710A0;
        let wait_end_pl_off = code_rel + 0x0439C0;
        let forced_sw_off = code_rel + 0x06F334;
        let shift_pl_off = code_rel + 0x00E2D4;
        let wazasel_sig_off = code_rel + 0x03C95C;

        if with_sigs {
            write_u32_le(&mut buf, hook_off - 0x18, 0xE594_00C8);
            let cancel_bl =
                encode_arm_branch(base + (hook_off - 0x10) as u32, cancel_addr, true).unwrap();
            write_u32_le(&mut buf, hook_off - 0x10, cancel_bl);
            for (i, &(w, _)) in BTL_WAIT_ACT_SIG.iter().enumerate() {
                let val = if i == 2 { (w & 0xFF00_0000) | 0x2A } else { w };
                write_u32_le(&mut buf, hook_off + i * 4, val);
            }
            write_sig(&mut buf, next_off, &BTL_NEXT_POKE_SIG);
            write_sig(&mut buf, legal_off, &BTL_CHECK_LEGAL_SIG);

            write_sig(&mut buf, bag_sub_sig_off, &BTL_BAG_SUB_ITEM_SIG);
            let sub_bl =
                encode_arm_branch(base + (bag_sub_sig_off + 0x18) as u32, sub_item_addr, true)
                    .unwrap();
            write_u32_le(&mut buf, bag_sub_sig_off + 0x18, sub_bl);

            write_sig(&mut buf, yesno_sig_off, &BTL_WAIT_YESNO_SIG);
            write_sig(&mut buf, shift_yn_sig_off, &BTL_SHIFT_YESNO_CALL_SIG);
            write_sig(&mut buf, learn_yn_sig_off, &BTL_LEARN_YESNO_CALL_SIG);
            write_sig(&mut buf, giveup_yn_sig_off, &BTL_GIVEUP_YESNO_CALL_SIG);
            write_u32_le(&mut buf, giveup_yn_sig_off + 0x54, 0xE59F_0040);
            write_u32_le(&mut buf, giveup_yn_sig_off + 0x58, 0xE1D0_10B2);
            write_sig(&mut buf, pokelist_sig_off, &BTL_WAIT_POKELIST_SIG);
            write_sig(&mut buf, wait_end_pl_off, &BTL_WAIT_END_POKELIST_SIG);
            write_sig(&mut buf, forced_sw_off, &BTL_FORCED_SWITCH_CALL_SIG);
            write_sig(&mut buf, shift_pl_off, &BTL_SHIFT_POKELIST_CALL_SIG);
            write_sig(&mut buf, wazasel_sig_off, &BTL_WAIT_WAZASEL_SIG);
        }

        SyntheticCroInfo {
            buf,
            hook: base + hook_off as u32,
            next: base + next_off as u32,
            legal: base + legal_off as u32,
            cancel: cancel_addr,
            sub_item: sub_item_addr,
            yesno_hook: base + (yesno_sig_off + 0x08) as u32,
            shift_yesno_ret: base + (shift_yn_sig_off + 0x0C) as u32,
            learn_yesno_ret: base + (learn_yn_sig_off + 0x0C) as u32,
            giveup_yesno_ret: base + (giveup_yn_sig_off + 0x0C) as u32,
            learn_rec_lit: base + learn_rec_lit_off as u32,
            pokelist_hook: base + (pokelist_sig_off + 0x0C) as u32,
            wait_end_pokelist: base + wait_end_pl_off as u32,
            forced_switch_ret: base + (forced_sw_off + 0x08) as u32,
            shift_pokelist_ret: base + (shift_pl_off + 0x08) as u32,
            wazasel_hook: base + (wazasel_sig_off + 0x08) as u32,
        }
    }

    fn contains_armv7_only(words: &[u32]) -> bool {
        words.iter().any(|&w| {
            // ubfx/sbfx (0x07A0..0x07FF with bits 4..6==5), movw/movt (0x0300/0x0340)
            let is_movwt = (w & 0x0FB0_0000) == 0x0300_0000;
            let is_bfx = (w & 0x0F80_0070) == 0x0780_0050;
            is_movwt || is_bfx
        })
    }

    #[test]
    fn action_param_packers_match_dllbattle_bitfields() {
        let fight = pack_act_fight(33, 10);
        assert_eq!(fight & 0xF, 1);
        assert_eq!((fight >> 4) & 0xF, 10);
        assert_eq!((fight >> 8) & 0xFFFF, 33);

        let item = pack_act_item(15, 3, 2);
        assert_eq!(item & 0xF, 2);
        assert_eq!((item >> 4) & 0x7, 3);
        assert_eq!((item >> 7) & 0xFFFF, 15);
        assert_eq!(item >> 23, 2);

        let chg = pack_act_change(1, 4);
        assert_eq!(chg & 0xF, 3);
        assert_eq!((chg >> 4) & 0x7, 1);
        assert_eq!((chg >> 7) & 0x7, 4);
    }

    #[test]
    fn scans_all_seven_sigs_and_builds_all_three_trampolines() {
        let base = 0x0800_0000u32;
        let info = make_synthetic_cro(base, true);
        let sites = scan_dllbattle_hook(base, &info.buf, Some(base + 0x000C_E000))
            .expect("should match all signatures and seg[1] cave");
        assert_eq!(sites.hook_addr, info.hook);
        assert_eq!(sites.resume_addr, info.hook + 4);
        assert_eq!(sites.next_poke_addr, info.next);
        assert_eq!(sites.check_legal_addr, info.legal);
        assert_eq!(sites.cancel_act_addr, info.cancel);
        assert_eq!(sites.bag_sub_item_addr, Some(info.sub_item));
        assert_eq!(sites.yesno_hook_addr, Some(info.yesno_hook));
        assert_eq!(sites.yesno_resume_addr, Some(info.yesno_hook + 4));
        assert_eq!(sites.shift_yesno_ret_addr, Some(info.shift_yesno_ret));
        assert_eq!(sites.pokelist_hook_addr, Some(info.pokelist_hook));
        assert_eq!(sites.pokelist_resume_addr, Some(info.pokelist_hook + 4));
        assert_eq!(sites.wait_end_pokelist_addr, Some(info.wait_end_pokelist));
        assert_eq!(sites.forced_switch_ret_addr, Some(info.forced_switch_ret));
        assert_eq!(sites.shift_pokelist_ret_addr, Some(info.shift_pokelist_ret));
        assert_eq!(sites.wazasel_hook_addr, Some(info.wazasel_hook));
        assert_eq!(sites.wazasel_resume_addr, Some(info.wazasel_hook + 4));
        assert_eq!(sites.cave_addr, base + 0x000C_D380);
        assert_eq!(sites.mailbox_addr, base + 0x000C_D380 + MAILBOX_OFF as u32);

        let root = build_battle_trampoline(&sites).expect("root trampoline builds cleanly");
        assert!(root.len() * 4 <= CAVE_ROOT_SIZE);
        assert!(!contains_armv7_only(&root));
        assert_eq!(root[root.len() - 2], sites.mailbox_addr);
        assert_eq!(root[root.len() - 1], sites.next_poke_addr);
        assert_eq!(root[root.len() - 4], 0xE350_0001);
        let pass_b_idx = root.len() - 3;
        assert_eq!(
            decode_arm_branch_target(sites.cave_addr + (pass_b_idx as u32) * 4, root[pass_b_idx]),
            sites.resume_addr
        );
        assert!(root.contains(&0xE8BD_81F0));
        let root_bls: Vec<u32> = root
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w))
            .collect();
        assert_eq!(
            root_bls,
            vec![
                sites.check_legal_addr,
                info.sub_item,
                sites.cancel_act_addr,
                sites.cancel_act_addr
            ]
        );

        let yn = build_yesno_trampoline(&sites).expect("yesno trampoline builds cleanly");
        assert!(yn.len() * 4 <= CAVE_YESNO_SIZE);
        assert!(!contains_armv7_only(&yn));
        assert_eq!(yn[yn.len() - 3], YESNO_REPLACED_WORD);
        assert_eq!(yn[yn.len() - 1], sites.mailbox_addr);
        assert_eq!(
            decode_arm_branch_target(
                sites.yesno_cave_addr() + ((yn.len() - 2) as u32) * 4,
                yn[yn.len() - 2]
            ),
            sites.yesno_resume_addr.unwrap()
        );

        let pl = build_pokelist_trampoline(&sites).expect("pokelist trampoline builds cleanly");
        assert!(pl.len() * 4 <= CAVE_POKELIST_SIZE);
        assert!(!contains_armv7_only(&pl));
        assert_eq!(pl[pl.len() - 3], POKELIST_REPLACED_WORD);
        assert_eq!(pl[pl.len() - 1], sites.mailbox_addr);
        assert_eq!(
            decode_arm_branch_target(
                sites.pokelist_cave_addr() + ((pl.len() - 2) as u32) * 4,
                pl[pl.len() - 2]
            ),
            sites.pokelist_resume_addr.unwrap()
        );
        let pl_bls: Vec<u32> = pl
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.pokelist_cave_addr() + (i as u32) * 4, w))
            .collect();
        assert_eq!(pl_bls, vec![info.wait_end_pokelist]);

        let ws = build_wazasel_trampoline(&sites).expect("wazasel trampoline builds cleanly");
        assert!(ws.len() * 4 <= CAVE_WAZASEL_SIZE);
        assert!(!contains_armv7_only(&ws));
        assert_eq!(ws[0], WAZASEL_REPLACED_WORD);
        assert_eq!(ws[ws.len() - 1], sites.mailbox_addr);
        assert_eq!(
            decode_arm_branch_target(
                sites.wazasel_cave_addr() + ((ws.len() - 2) as u32) * 4,
                ws[ws.len() - 2]
            ),
            sites.wazasel_resume_addr.unwrap()
        );
    }

    #[test]
    fn scanner_rejects_missing_sigs_or_dirty_cave() {
        let base = 0x0800_0000u32;
        let seg1 = Some(base + 0x000C_E000);
        let no_sig = make_synthetic_cro(base, false);
        assert_eq!(scan_dllbattle_hook_diag(base, &no_sig.buf, seg1), Err("sig-wait"));
        assert_eq!(scan_dllbattle_hook(base, &no_sig.buf, seg1), None);

        let mut dirty = make_synthetic_cro(base, true);
        dirty.buf[0xCDF00] = 0xFF;
        assert_eq!(scan_dllbattle_hook_diag(base, &dirty.buf, seg1), Err("no-cave"));
        assert_eq!(scan_dllbattle_hook(base, &dirty.buf, seg1), None);
    }

    #[test]
    fn mega_stone_bounds_and_unhooked_fallback() {
        assert!(!is_xy_mega_stone(655));
        assert!(is_xy_mega_stone(656));
        assert!(is_xy_mega_stone(683));
        assert!(!is_xy_mega_stone(684));

        let mut hook = BattleHook::default();
        let mut mem = Memory::new(false, 0);
        assert!(!hook.is_root_menu_live());
        assert_eq!(hook.prompt_state_code(), 0);
        assert_eq!(hook.try_battle_move(&mut mem, 0, false, None), DirectResult::Fallback);
        assert_eq!(hook.last_fallback_reason(), "no-cro");
        assert_eq!(hook.try_throw_pokeball(&mut mem, 4), DirectResult::Fallback);
        assert_eq!(hook.try_battle_item(&mut mem, 17, 0, 0), DirectResult::Fallback);
        assert_eq!(hook.try_battle_switch(&mut mem, 1), DirectResult::Fallback);
        assert_eq!(hook.try_battle_yesno(&mut mem, true), DirectResult::Fallback);
        assert_eq!(hook.try_cancel_pokelist(&mut mem), DirectResult::Fallback);
        assert_eq!(hook.try_battle_menu_action(&mut mem, 2), DirectResult::Fallback);
    }

    #[test]
    fn item_yesno_switch_and_multi_move_write_expected_mailboxes() {
        let _guard = PENDING_LEARN_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let base = 0x0800_0000u32;
        let info = make_synthetic_cro(base, true);
        let sites = scan_dllbattle_hook(base, &info.buf, Some(base + 0x000C_E000)).unwrap();

        let mut mem = Memory::new(false, 0x0400_0000);
        let cro_len = (info.buf.len() as u32 + 0xFFF) & !0xFFF;
        let b_cro = mem.phys.allocate(MemoryRegion::Application, cro_len).unwrap();
        mem.map(base, b_cro.addr, cro_len, Permission::RW | Permission::EXECUTE, MemoryState::Code);
        mem.write_bytes(base, &info.buf);

        // Map live heap area (0x08C0_0000..0x0900_0000) for Items pouch + client/btl_main/party structs
        let heap_base = 0x08C0_0000u32;
        let heap_len = 0x0040_0000u32;
        let b_heap = mem.phys.allocate(MemoryRegion::Application, heap_len).unwrap();
        mem.map(heap_base, b_heap.addr, heap_len, Permission::RW, MemoryState::Private);

        // Put Potion (id=17, qty=2) in Medicine pouch? Put it in Items pouch (0x08C6_7564) and Ultra Ball (2) too
        mem.write32_privileged(ITEMS_POUCH_ADDR, (2u32) | (5u32 << 16)); // Ultra Ball x5
        mem.write32_privileged(ITEMS_POUCH_ADDR + 4, (17u32) | (3u32 << 16)); // Potion x3

        let btl_main = 0x08E0_0000u32;
        let setup = 0x08E0_1000u32;
        let client = 0x08E0_2000u32;
        let party_mgr = 0x08E0_3000u32;
        let bpp0 = 0x08E0_4000u32;
        let bpp1 = 0x08E0_5000u32;
        let enemy0 = 0x08E0_6000u32;
        let out_struct = client.wrapping_add(0x24C);

        mem.write32_privileged(btl_main + 0x10, setup);
        mem.write32_privileged(setup, 0x0000_0100); // btl_type=0 (wild), btl_rule=1 (Double)
        mem.write32_privileged(client, btl_main);
        mem.write32_privileged(client + 0x08, party_mgr);
        mem.write32_privileged(client + 0x0C, bpp0);
        mem.write32_privileged(client + 0xB8, party_mgr);
        mem.write32_privileged(client + 0xC8, 0x08E0_7000); // non-null Btlv* for player client
        mem.write32_privileged(party_mgr + 0x00, bpp0);
        mem.write32_privileged(party_mgr + 0x04, bpp1);
        mem.write32_privileged(party_mgr + 0x18, 2); // party count
        mem.write32_privileged(client + 0xBC, 1); // active count = 1
        mem.write32_privileged(party_mgr + 32, enemy0);
        mem.write32_privileged(party_mgr + 32 + 0x18, 1); // 1 wild enemy
        // +0x0E = max_hp, +0x10 = current hp per DllBattle.cro
        mem.write32_privileged(enemy0 + 0x0E, 20u32 | (15u32 << 16));
        mem.write32_privileged(bpp0 + 0x19 - 3, 0);
        mem.write32_privileged(bpp0 + 0x0E, 30u32 | (30u32 << 16));
        mem.write_bytes(bpp0 + 0x19, &[0]);
        mem.write_bytes(bpp0 + 0x152, &[1]); // move count = 1
        mem.write_bytes(bpp0 + 0x11C, &[33, 0, 35, 35]); // Tackle PP 35/35
        mem.write32_privileged(bpp1 + 0x0E, 25u32 | (25u32 << 16));
        mem.write_bytes(bpp1 + 0x19, &[1]); // orig_slot 1

        let mut hook = BattleHook {
            dllbattle_base: Some(base),
            sites: Some(sites),
            installed: true,
            install_status: "installed",
            last_client_ptr: client,
            frames_since_heartbeat: 0,
            ..Default::default()
        };

        // 1. Multi-battle without target_pos falls back; with explicit target_pos=2 dispatches!
        assert_eq!(hook.try_battle_move(&mut mem, 0, false, None), DirectResult::Fallback);
        assert_eq!(hook.last_fallback_reason(), "rule-multi");
        assert!(matches!(
            hook.try_battle_move(&mut mem, 0, false, Some(2)),
            DirectResult::HandledMsg(_)
        ));
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_WORD0),
            Some(pack_act_fight(33, 2))
        );
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, 0);

        // 2. General Bag Item -> packs orig_slot & FLAG_SUB_ITEM
        assert!(matches!(
            hook.try_battle_item(&mut mem, 17, 1, 0),
            DirectResult::HandledMsg(_)
        ));
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_WORD0),
            Some(pack_act_item(17, 1, 0))
        );
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_FLAGS),
            Some(FLAG_SUB_ITEM)
        );
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, 0);

        // 3. Horde rule=4 with 1 alive wild Pokémon allows Poké Ball throw + FLAG_SUB_ITEM
        mem.write32_privileged(setup, 0x0000_0400); // btl_type=0, btl_rule=4
        assert!(matches!(
            hook.try_throw_pokeball(&mut mem, 2),
            DirectResult::HandledMsg(_)
        ));
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_FLAGS),
            Some(FLAG_BALL_THROWN | FLAG_SUB_ITEM)
        );
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, 0);

        // 4. Shift Yes/No prompt detection & answer
        mem.write32_privileged(sites.mailbox_addr + MB_YESNO_HB, 5);
        mem.write32_privileged(sites.mailbox_addr + MB_YESNO_LR, info.shift_yesno_ret);
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.prompt_state_code(), 1);
        assert_eq!(pending_learn_move_id(), 0);
        assert!(matches!(hook.try_battle_yesno(&mut mem, true), DirectResult::Handled(_)));
        assert_eq!(BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_YESNO_CMD), Some(1));

        // 4b. Move Learn & Give Up Learning Move Yes/No detection + pending move ID read
        assert_eq!(sites.learn_yesno_ret_addr, Some(info.learn_yesno_ret));
        assert_eq!(sites.giveup_yesno_ret_addr, Some(info.giveup_yesno_ret));
        assert_eq!(sites.learn_rec_lit_addr, Some(info.learn_rec_lit));
        let learn_rec_ptr = base + 0x000D_1000;
        mem.write32_privileged(info.learn_rec_lit, learn_rec_ptr);
        mem.write32_privileged(learn_rec_ptr, (52u32 << 16) | 1u32); // move ID = 52 (Ember) at +2
        mem.write32_privileged(sites.mailbox_addr + MB_YESNO_HB, 6);
        mem.write32_privileged(sites.mailbox_addr + MB_YESNO_LR, info.learn_yesno_ret);
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.prompt_state_code(), 6);
        assert_eq!(pending_learn_move_id(), 52);

        mem.write32_privileged(sites.mailbox_addr + MB_YESNO_HB, 7);
        mem.write32_privileged(sites.mailbox_addr + MB_YESNO_LR, info.giveup_yesno_ret);
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.prompt_state_code(), 7);
        assert_eq!(pending_learn_move_id(), 52);

        // 5. Forced switch & Shift switch + cancel via WaitPokeList
        mem.write32_privileged(sites.mailbox_addr + MB_YESNO_HB, 7);
        hook.frames_since_yesno_hb = 10;
        mem.write32_privileged(sites.mailbox_addr + MB_POKELIST_HB, 3);
        mem.write32_privileged(sites.mailbox_addr + MB_POKELIST_OUT, out_struct);
        mem.write32_privileged(sites.mailbox_addr + MB_POKELIST_LR, info.forced_switch_ret);
        mem.write_bytes(client + 0xA0, &[1, 0, 0]); // req_cnt = 1, fainted_pos = 0
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.prompt_state_code(), 3);

        // Verify fainted switch guard checks +0x10 current HP (max_hp=30, hp=0 rejects switch)
        mem.write32_privileged(bpp0 + 0x0E, 30u32 | (0u32 << 16));
        assert_eq!(
            hook.try_battle_switch(&mut mem, 0),
            DirectResult::Handled(Some("That Pokémon can't battle!"))
        );
        mem.write32_privileged(bpp0 + 0x0E, 30u32 | (30u32 << 16));

        assert!(matches!(hook.try_battle_switch(&mut mem, 1), DirectResult::HandledMsg(_)));
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_POKELIST_WORD),
            Some(1u32 | (1u32 << 16))
        );
        mem.write32_privileged(sites.mailbox_addr + MB_POKELIST_CMD, 0);

        // Forced switch after lead KO (BtlParty[0] hp=0, BtlParty[1] hp=25 in Single Battle):
        // live_battle_party_overlay must NOT auto-slot BtlParty[1] as IN BATTLE, and switching
        // into slot 1 must succeed.
        mem.write_bytes(client + 0xBC, &[1]);
        mem.write32_privileged(bpp0 + 0x0E, 30u32 | (0u32 << 16));
        let (hp_forced, slot_forced, mask_forced) = hook
            .live_battle_party_overlay(&mut mem)
            .expect("forced switch overlay");
        assert_eq!(hp_forced[0], Some((0, 30)));
        assert_eq!(hp_forced[1], Some((25, 25)));
        assert_eq!(slot_forced, None);
        assert_eq!(mask_forced, 0);
        assert!(matches!(hook.try_battle_switch(&mut mem, 1), DirectResult::HandledMsg(_)));
        mem.write32_privileged(sites.mailbox_addr + MB_POKELIST_CMD, 0);
        mem.write32_privileged(bpp0 + 0x0E, 30u32 | (30u32 << 16));

        // Switch LR to Shift PokeList -> supports cancel!
        mem.write32_privileged(sites.mailbox_addr + MB_POKELIST_HB, 4);
        mem.write32_privileged(sites.mailbox_addr + MB_POKELIST_LR, info.shift_pokelist_ret);
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.prompt_state_code(), 4);
        assert!(matches!(hook.try_cancel_pokelist(&mut mem), DirectResult::Handled(_)));
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_POKELIST_WORD),
            Some(1u32 << 24)
        );
        mem.write32_privileged(sites.mailbox_addr + MB_POKELIST_CMD, 0);

        // 6. PollWazaSelect (Move Forget) heartbeat, Exp. Share bench learner slot, and forget/cancel dispatch
        let ui_mgr = 0x08E0_8000u32;
        let bench_bpp = 0x08E0_9000u32;
        mem.write_bytes(bench_bpp + 0x19, &[3]); // benched slot 3 learning a move via Exp. Share
        mem.write32_privileged(ui_mgr + 0x278, bench_bpp);
        mem.write32_privileged(ui_mgr + 0x27C, 122); // Lick (122)
        mem.write32_privileged(sites.mailbox_addr + MB_WAZA_HB, 1);
        mem.write32_privileged(sites.mailbox_addr + MB_WAZA_UIMGR, ui_mgr);
        hook.sync_after_frame(&mut mem);
        assert!(hook.is_waza_forget_live());
        assert!(!hook.is_yesno_live());
        assert!(!hook.is_pokelist_live());
        assert_eq!(pending_learn_move_id(), 122);
        assert_eq!(pending_learn_slot(), Some(3));

        assert_eq!(hook.try_waza_forget(&mut mem, Some(4)), DirectResult::Fallback);
        assert!(matches!(hook.try_waza_forget(&mut mem, Some(2)), DirectResult::HandledMsg(_)));
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_WAZA_CMD),
            Some(3)
        );
        assert!(!hook.is_waza_forget_live());

        // Cancel Move Learn writes cmd=5 (WaitWazaSelect out_slot = 4)
        mem.write32_privileged(sites.mailbox_addr + MB_WAZA_CMD, 0);
        mem.write32_privileged(sites.mailbox_addr + MB_WAZA_HB, 2);
        hook.sync_after_frame(&mut mem);
        assert!(hook.is_waza_forget_live());
        assert!(matches!(hook.try_waza_forget(&mut mem, None), DirectResult::Handled(_)));
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_WAZA_CMD),
            Some(5)
        );
    }

    #[test]
    fn active_player_btlpoke_ptr_uses_client_active_or_party0_and_rejects_enemy_client() {
        let mut mem = Memory::new(false, 0x0400_0000);
        let heap = mem.phys.allocate(MemoryRegion::Application, 0x10_000).unwrap();
        mem.map(
            0x08E0_0000,
            heap.addr,
            0x10_000,
            Permission::RW,
            MemoryState::Static,
        );
        let btl_main = 0x08E0_1000u32;
        let client = 0x08E0_2000u32;
        let bpp_active = 0x08E0_3000u32;
        let bpp_party0 = 0x08E0_3200u32;
        let party_mgr = 0x08E0_4000u32;
        let btlv = 0x08E0_5000u32;

        mem.write32_privileged(client, btl_main);
        mem.write_bytes(btl_main + 0x815, &[0]); // primary_player_client_id = 0
        mem.write_bytes(client + 0x90, &[0]); // my_client_id = 0
        mem.write_bytes(client + 0x94, &[0]); // local player
        mem.write32_privileged(client + 0xC8, btlv);
        mem.write32_privileged(client + 0x0C, bpp_active);
        mem.write32_privileged(client + 0xB8, party_mgr);
        mem.write32_privileged(party_mgr + 0x18, 2);
        mem.write32_privileged(party_mgr, bpp_party0);

        let mut hook = BattleHook {
            installed: true,
            frames_since_heartbeat: 0,
            last_client_ptr: client,
            ..BattleHook::default()
        };
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), Some(bpp_active));

        // Enemy BtlPoke (+0x19 = 12 => client 1) is rejected even if [client + 0x0C] points to it!
        // In Single Battle (`active_count = 1`), if BtlParty[0] is fainted and BtlParty[1] is alive
        // on the bench, `active_player_btlpoke_ptr` must NOT spill into benched BtlParty[1], and
        // `live_battle_party_overlay` must report `active_slot = None` and `active_mask = 0`.
        // In Double Battle (`active_count = 2`), BtlParty[1] is on-field so it IS selected (`mask = 1 << 1`),
        // while benched BtlParty[2] is never included in `active_mask`.
        let bpp_party1 = 0x08E0_3400u32;
        let bpp_party2 = 0x08E0_3600u32;
        mem.write32_privileged(party_mgr + 4, bpp_party1);
        mem.write32_privileged(party_mgr + 8, bpp_party2);
        mem.write_bytes(bpp_active + 0x19, &[12]);
        mem.write_bytes(bpp_party0 + 0x19, &[0]);
        mem.write32_privileged(bpp_party0 + 0x0E, 30u32 | (0u32 << 16)); // fainted: max=30, cur=0
        mem.write_bytes(bpp_party1 + 0x19, &[1]);
        mem.write32_privileged(bpp_party1 + 0x0E, 25u32 | (10u32 << 16)); // alive: max=25, cur=10
        mem.write_bytes(bpp_party2 + 0x19, &[2]);
        mem.write32_privileged(bpp_party2 + 0x0E, 22u32 | (15u32 << 16)); // alive bench: max=22, cur=15

        mem.write32_privileged(party_mgr + 0x18, 3);
        mem.write_bytes(client + 0xBC, &[1]); // Single Battle
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), Some(bpp_party0));
        let (_hm, s_single, m_single) = hook.live_battle_party_overlay(&mut mem).unwrap();
        assert_eq!(s_single, None);
        assert_eq!(m_single, 0);

        mem.write_bytes(client + 0xBC, &[2]); // Double Battle
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), Some(bpp_party1));
        let (_hm, s_double, m_double) = hook.live_battle_party_overlay(&mut mem).unwrap();
        assert_eq!(s_double, Some(1));
        assert_eq!(m_double, 1 << 1);

        mem.write_bytes(client + 0xBC, &[1]);
        mem.write32_privileged(party_mgr + 0x18, 2);
        mem.write32_privileged(bpp_party0 + 0x0E, 30u32 | (10u32 << 16)); // alive: max=30, cur=10
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), Some(bpp_party0));
        mem.write_bytes(bpp_active + 0x19, &[0]);

        // Clearing [client + 0x0C] falls back to player BtlParty[0]
        mem.write32_privileged(client + 0x0C, 0);
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), Some(bpp_party0));

        // clear_battle_session drops stale client pointer across battles
        let mut stale_hook = BattleHook {
            installed: true,
            frames_since_heartbeat: 0,
            last_client_ptr: client,
            ..BattleHook::default()
        };
        stale_hook.clear_battle_session();
        assert_eq!(stale_hook.active_player_btlpoke_ptr(&mut mem), None);

        // btl_poke_id_to_client matches DllBattle.cro 0x740DC
        assert_eq!(BattleHook::btl_poke_id_to_client(0), Some(0));
        assert_eq!(BattleHook::btl_poke_id_to_client(5), Some(0));
        assert_eq!(BattleHook::btl_poke_id_to_client(6), Some(2));
        assert_eq!(BattleHook::btl_poke_id_to_client(12), Some(1));
        assert_eq!(BattleHook::btl_poke_id_to_client(17), Some(1));
        assert_eq!(BattleHook::btl_poke_id_to_client(18), Some(3));
        assert_eq!(BattleHook::btl_poke_id_to_client(24), None);

        // AI / wild enemy BtlClient (my_client_id = 1 != primary_player_client_id = 0) -> rejected!
        mem.write32_privileged(client + 0x0C, bpp_active);
        mem.write_bytes(client + 0x90, &[1]);
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), None);

        // Headless AI BtlClient (btlv == NULL) -> rejected even if my_client_id == 0!
        mem.write_bytes(client + 0x90, &[0]);
        mem.write32_privileged(client + 0xC8, 0);
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), None);

        // Remote communication client (is_remote == 1) -> rejected!
        mem.write32_privileged(client + 0xC8, btlv);
        mem.write_bytes(client + 0x94, &[1]);
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), None);

        // sync_after_frame refuses to overwrite last_client_ptr with an enemy BtlClient
        mem.write_bytes(client + 0x94, &[0]);
        let enemy_client = 0x08E0_6000u32;
        mem.write32_privileged(enemy_client, btl_main);
        mem.write_bytes(enemy_client + 0x90, &[1]);
        mem.write32_privileged(enemy_client + 0xC8, 0);
        let mb = 0x08E0_7000u32;
        let out_struct = client + 0x24C;
        let mut sites = BattleHookSites {
            hook_addr: 0x0800_1000,
            resume_addr: 0x0800_1004,
            next_poke_addr: 0x0800_2000,
            check_legal_addr: 0x0800_3000,
            cancel_act_addr: 0x0800_4000,
            bag_sub_item_addr: None,
            yesno_hook_addr: None,
            yesno_resume_addr: None,
            shift_yesno_ret_addr: None,
            learn_yesno_ret_addr: None,
            giveup_yesno_ret_addr: None,
            learn_rec_lit_addr: None,
            pokelist_hook_addr: Some(0x0800_5000),
            pokelist_resume_addr: Some(0x0800_5004),
            wait_end_pokelist_addr: Some(0x0800_6000),
            forced_switch_ret_addr: Some(0x0800_7000),
            shift_pokelist_ret_addr: Some(0x0800_8000),
            wazasel_hook_addr: None,
            wazasel_resume_addr: None,
            cave_addr: 0x08E0_6A00,
            mailbox_addr: mb,
        };
        let _ = &mut sites;
        hook.sites = Some(sites);
        hook.frames_since_heartbeat = 0;
        mem.write32_privileged(mb + MB_HEARTBEAT, 1);
        mem.write32_privileged(mb + MB_CLIENT_PTR, enemy_client);
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.last_client_ptr, client);
        assert_eq!(hook.frames_since_heartbeat, 1);

        // Switching cleanly in Single Battle (`active_count=1`): once `SelAct_NextPoke` advances
        // `+0xBD` (`pos_idx`) to `1` during turn execution, `active_player_btlpoke_ptr` MUST still
        // return active `BtlParty[0]` (Scatterbug), NOT benched `BtlParty[1]` (alive Froakie),
        // even when `[client + 0x0C]` is stale (`bpp_party0`) and `frames_since_heartbeat > 24`.
        mem.write_bytes(client + 0xBC, &[1]); // Single Battle (active_count = 1)
        mem.write_bytes(client + 0xBD, &[1]); // pos_idx incremented to 1 after action select
        mem.write32_privileged(bpp_party0 + 0x0E, 28u32 | (28u32 << 16)); // Froakie (benched) still healthy!
        mem.write32_privileged(bpp_party1 + 0x0E, 21u32 | (21u32 << 16)); // Scatterbug (now active in BtlParty[0])
        mem.write32_privileged(party_mgr, bpp_party1);
        mem.write32_privileged(party_mgr + 4, bpp_party0);
        mem.write32_privileged(client + 0x0C, bpp_party0);
        hook.frames_since_heartbeat = 40;
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), Some(bpp_party1));

        // Double Battle (`active_count=2`, `pos_idx=1 < 2`) DOES select BtlParty[1] for slot 1's turn!
        mem.write_bytes(client + 0xBC, &[2]);
        mem.write_bytes(client + 0xBD, &[1]);
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), Some(bpp_party0));
        mem.write_bytes(client + 0xBC, &[1]);
        mem.write_bytes(client + 0xBD, &[0]);

        // Even after > 60 frames without WaitAct heartbeat (during KO/switch animations) and stale
        // [client + 0x0C] pointing at fainted slot 0, active_player_btlpoke_ptr returns switched-in
        // alive BtlParty[0] AND live_battle_party_overlay reflects updated HP + active_slot.
        mem.write32_privileged(client + 0x0C, bpp_party0);
        mem.write32_privileged(bpp_party0 + 0x0E, 30u32 | (0u32 << 16)); // Froakie fainted
        mem.write32_privileged(bpp_party1 + 0x0E, 25u32 | (22u32 << 16)); // Switched-in mon alive
        mem.write32_privileged(party_mgr, bpp_party1);
        mem.write32_privileged(party_mgr + 4, bpp_party0);
        hook.frames_since_heartbeat = 120;
        assert_eq!(hook.active_player_btlpoke_ptr(&mut mem), Some(bpp_party1));
        let (hp_map, active_slot, active_mask) = hook
            .live_battle_party_overlay(&mut mem)
            .expect("live battle party overlay");
        assert_eq!(hp_map[0], Some((0, 30)));
        assert_eq!(hp_map[1], Some((22, 25)));
        assert_eq!(active_slot, Some(1));
        assert_eq!(active_mask, 1 << 1);

        // Forced switch fallback detection (when LR wasn't matched directly): req_cnt=1 & BtlParty[0] fainted -> prompt 3, stays live up to 24 frames!
        mem.write32_privileged(party_mgr, bpp_party0);
        mem.write32_privileged(party_mgr + 4, bpp_party1);
        mem.write_bytes(client + 0xA0, &[1, 0, 0]);
        mem.write32_privileged(mb + MB_POKELIST_HB, 9);
        mem.write32_privileged(mb + MB_POKELIST_OUT, out_struct);
        mem.write32_privileged(mb + MB_POKELIST_LR, 0x0800_9999);
        hook.sync_after_frame(&mut mem);
        assert!(hook.is_pokelist_live());
        assert_eq!(hook.prompt_state_code(), 3);
        hook.frames_since_pokelist_hb = 20;
        assert!(hook.is_pokelist_live());
        assert_eq!(hook.prompt_state_code(), 3);
    }

    #[test]
    fn active_enemy_btlpoke_ptr_follows_poke_con_switches_and_multibattle() {
        let mut mem = Memory::new(false, 0x0400_0000);
        let heap = mem.phys.allocate(MemoryRegion::Application, 0x10_000).unwrap();
        mem.map(
            0x08E0_0000,
            heap.addr,
            0x10_000,
            Permission::RW,
            MemoryState::Static,
        );
        let btl_main = 0x08E0_1000u32;
        let client = 0x08E0_2000u32;
        let btlv = 0x08E0_3000u32;
        let poke_con = 0x08E0_4000u32;
        let bpp_psyduck = 0x08E0_5000u32;
        let bpp_litleo = 0x08E0_5200u32;
        let bpp_partner = 0x08E0_5400u32;
        let bpp_imposter_player = 0x08E0_5600u32;

        mem.write32_privileged(client, btl_main);
        mem.write_bytes(btl_main + 0x815, &[0]);
        mem.write_bytes(client + 0x90, &[0]); // my_id = 0
        mem.write_bytes(client + 0x94, &[0]);
        mem.write32_privileged(client + 0xC8, btlv);
        mem.write32_privileged(client + 0x08, poke_con);

        let write_mon = |mem: &mut Memory, bpp: u32, sp: u16, hp_max: u16, hp: u16, id: u8| {
            mem.write_bytes(bpp + 0x0C, &sp.to_le_bytes());
            mem.write_bytes(bpp + 0x0E, &hp_max.to_le_bytes());
            mem.write_bytes(bpp + 0x10, &hp.to_le_bytes());
            mem.write_bytes(bpp + 0x19, &[id]);
        };

        // Enemy cid=1 at poke_con + 4 + 1*0x1C = poke_con + 0x20
        let enemy_party = poke_con + 0x20;
        // Enemy partner cid=3 at poke_con + 4 + 3*0x1C = poke_con + 0x58
        let partner_party = poke_con + 0x58;

        write_mon(&mut mem, bpp_psyduck, 54, 30, 30, 12);
        write_mon(&mut mem, bpp_litleo, 667, 28, 28, 13);
        write_mon(&mut mem, bpp_partner, 650, 26, 26, 18);
        write_mon(&mut mem, bpp_imposter_player, 656, 24, 24, 0);

        mem.write32_privileged(enemy_party, bpp_litleo);
        mem.write32_privileged(enemy_party + 4, bpp_psyduck);
        mem.write_bytes(enemy_party + 0x18, &[2]);

        let hook = BattleHook {
            installed: true,
            frames_since_heartbeat: 0,
            last_client_ptr: client,
            ..BattleHook::default()
        };

        // After trainer switches Psyduck -> Litleo, enemy_party[0] is Litleo (even while Psyduck is still alive on bench!)
        assert_eq!(hook.active_enemy_btlpoke_ptr(&mut mem), Some(bpp_litleo));

        // Double / Horde battle: enemy_party[0] is fainted (hp=0), enemy_party[1] is alive -> picks alive slot 1
        write_mon(&mut mem, bpp_litleo, 667, 28, 0, 13);
        assert_eq!(hook.active_enemy_btlpoke_ptr(&mut mem), Some(bpp_psyduck));

        // Multi-battle: client 1 completely fainted -> falls through to partner enemy client 3
        write_mon(&mut mem, bpp_psyduck, 54, 30, 0, 12);
        mem.write32_privileged(partner_party, bpp_partner);
        mem.write_bytes(partner_party + 0x18, &[1]);
        assert_eq!(hook.active_enemy_btlpoke_ptr(&mut mem), Some(bpp_partner));

        // If client 3 also fainted, falls back to first valid BtlPoke (even at 0 HP) so HUD still displays last foe
        write_mon(&mut mem, bpp_partner, 650, 26, 0, 18);
        assert_eq!(hook.active_enemy_btlpoke_ptr(&mut mem), Some(bpp_litleo));

        // Player-owned btl_poke_id (0..=5) masquerading in enemy_party is rejected
        mem.write32_privileged(enemy_party, bpp_imposter_player);
        mem.write_bytes(enemy_party + 0x18, &[1]);
        mem.write_bytes(partner_party + 0x18, &[0]);
        assert_eq!(hook.active_enemy_btlpoke_ptr(&mut mem), None);
    }

    #[test]
    fn scans_low_base_cro_and_accepts_hook_check() {
        let base = 0x0070_0000u32;
        let info = make_synthetic_cro(base, true);
        let sites = scan_dllbattle_hook(base, &info.buf, Some(base + 0x000C_E000))
            .expect("should match low-base CRO signatures and cave");
        assert_eq!(sites.hook_addr, info.hook);
        assert_eq!(sites.cave_addr, base + 0x000C_D380);
        let words = build_battle_trampoline(&sites).expect("trampoline builds at low base");
        assert_eq!(words[words.len() - 2], sites.mailbox_addr);

        let map_len = (info.buf.len() as u32 + 0xFFF) & !0xFFF;
        let mut mem = Memory::new(false, 0x0400_0000);
        let block = mem.phys.allocate(MemoryRegion::Application, map_len).unwrap();
        mem.map(base, block.addr, map_len, Permission::RW | Permission::EXECUTE, MemoryState::Code);
        mem.write_bytes(base, &info.buf);
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.hook_addr),
            Some(BTL_WAIT_ACT_SIG[0].0)
        );
    }

    #[test]
    fn real_rom_dllbattle_cro_scans_and_builds_all_trampolines() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let cro = title
            .romfs_file_slice("DllBattle.cro")
            .or_else(|| title.romfs_file_slice("cro/DllBattle.cro"))
            .expect("DllBattle.cro in RomFS");
        let base = 0x0070_0000u32;
        // Patch CRO header seg[0] addr/size in a local copy as loader maps it in RAM
        let mut mapped = cro.to_vec();
        let seg_table_off = u32::from_le_bytes(mapped[0xC8..0xCC].try_into().unwrap()) as usize;
        let seg_count = u32::from_le_bytes(mapped[0xCC..0xD0].try_into().unwrap()) as usize;
        assert!(seg_count >= 2);
        let s0_off = u32::from_le_bytes(mapped[seg_table_off..seg_table_off + 4].try_into().unwrap());
        let s0_sz = u32::from_le_bytes(mapped[seg_table_off + 4..seg_table_off + 8].try_into().unwrap());
        let s1_off = u32::from_le_bytes(mapped[seg_table_off + 12..seg_table_off + 16].try_into().unwrap());
        write_u32_le(&mut mapped, 0xB0, base.wrapping_add(s0_off));
        write_u32_le(&mut mapped, 0xB4, s0_sz);
        let sites = scan_dllbattle_hook_diag(base, &mapped, Some(base.wrapping_add(s1_off)))
            .expect("real DllBattle.cro must scan cleanly with 0x4C0 cave");
        let root = build_battle_trampoline(&sites).expect("real DllBattle root trampoline");
        assert!(root.len() * 4 <= CAVE_ROOT_SIZE);
        assert!(!contains_armv7_only(&root));
        assert!(build_yesno_trampoline(&sites).is_some());
        assert!(build_pokelist_trampoline(&sites).is_some());
        let ws = build_wazasel_trampoline(&sites).expect("real DllBattle wazasel trampoline");
        assert!(ws.len() * 4 <= CAVE_WAZASEL_SIZE);
        assert!(!contains_armv7_only(&ws));
        assert_eq!(
            sites.wazasel_hook_addr,
            Some(base.wrapping_add(s0_off).wrapping_add(0x0003_C964))
        );
    }

    fn make_unencrypted_live_slot(
        species: u16,
        exp: u32,
        moves: [u16; 4],
        level: u8,
        hp: u16,
        hp_max: u16,
    ) -> [u8; LIVE_PARTY_SLOT_LEN] {
        let mut slot = [0u8; LIVE_PARTY_SLOT_LEN];
        slot[0x00..0x04].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        slot[0x08..0x0A].copy_from_slice(&species.to_le_bytes());
        slot[0x10..0x14].copy_from_slice(&exp.to_le_bytes());
        for (i, &mv) in moves.iter().enumerate() {
            let off = 0x5A + i * 2;
            slot[off..off + 2].copy_from_slice(&mv.to_le_bytes());
        }
        let mut chk: u16 = 0;
        for chunk in slot[0x08..0xE8].chunks_exact(2) {
            chk = chk.wrapping_add(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        slot[0x06..0x08].copy_from_slice(&chk.to_le_bytes());
        let tail = 0x158usize;
        slot[tail + 4] = level;
        slot[tail + 8..tail + 10].copy_from_slice(&hp.to_le_bytes());
        slot[tail + 10..tail + 12].copy_from_slice(&hp_max.to_le_bytes());
        slot
    }

    #[test]
    fn dllbattle_waza_forget_populates_and_clears_pending_learn_mon() {
        let _guard = PENDING_LEARN_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let base = 0x0800_0000u32;
        let info = make_synthetic_cro(base, true);
        let sites = scan_dllbattle_hook(base, &info.buf, Some(base + 0x000C_E000)).unwrap();

        let mut mem = Memory::new(false, 0x0400_0000);
        let cro_len = (info.buf.len() as u32 + 0xFFF) & !0xFFF;
        let b_cro = mem.phys.allocate(MemoryRegion::Application, cro_len).unwrap();
        mem.map(base, b_cro.addr, cro_len, Permission::RW | Permission::EXECUTE, MemoryState::Code);
        mem.write_bytes(base, &info.buf);

        let heap_base = 0x08C0_0000u32;
        let heap_len = 0x0040_0000u32;
        let b_heap = mem.phys.allocate(MemoryRegion::Application, heap_len).unwrap();
        mem.map(heap_base, b_heap.addr, heap_len, Permission::RW, MemoryState::Private);

        let ui_mgr = 0x08E0_8000u32;
        let bpp = 0x08E0_9000u32;
        mem.write_bytes(bpp + 0x0C, &657u16.to_le_bytes()); // Frogadier
        mem.write_bytes(bpp + 0x18, &[18]); // Lv.18
        mem.write_bytes(bpp + 0x19, &[0]); // slot 0
        mem.write_bytes(bpp + 0x152, &[4]); // 4 moves
        for (i, &mv) in [1u16, 122, 145, 352].iter().enumerate() {
            let off = bpp + 0x11C + (i as u32) * 14;
            mem.write_bytes(off, &mv.to_le_bytes());
            mem.write_bytes(off + 2, &[30, 35]);
        }
        mem.write32_privileged(ui_mgr + 0x278, bpp);
        mem.write32_privileged(ui_mgr + 0x27C, 52);
        mem.write32_privileged(sites.mailbox_addr + MB_WAZA_HB, 1);
        mem.write32_privileged(sites.mailbox_addr + MB_WAZA_UIMGR, ui_mgr);

        let mut hook = BattleHook::default();
        hook.dllbattle_base = Some(base);
        hook.sites = Some(sites);
        hook.installed = true;
        hook.sync_after_frame(&mut mem);

        assert!(hook.is_waza_forget_live());
        assert_eq!(pending_learn_slot(), Some(0));
        let learn_mon = pending_learn_mon().expect("pending_learn_mon populated during WazaWasure");
        assert_eq!(learn_mon.species, 657);
        assert_eq!(learn_mon.level, 18);
        assert_eq!(
            learn_mon.moves.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![1, 122, 145, 352]
        );

        hook.frames_since_wazasel_hb = 25;
        hook.sync_after_frame(&mut mem);
        assert!(!hook.is_waza_forget_live());
        assert!(pending_learn_mon().is_none());
    }

    #[test]
    fn scans_synthetic_shinkademo_and_dispatches_move_learn_and_forget() {
        let _guard = PENDING_LEARN_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let base = 0x0800_0000u32;
        let seg1 = 0x0000_4000usize;
        let mut buf = vec![0u8; 0x5000];
        write_u32_le(&mut buf, 0x80, CRO_MAGIC);
        write_u32_le(&mut buf, 0xB0, base + 0x180);
        write_u32_le(&mut buf, 0xB4, (seg1 - 0x180) as u32);

        let write_sig = |buf: &mut [u8], off: usize, sig: &[(u32, u32)]| {
            for (i, &(w, _)) in sig.iter().enumerate() {
                write_u32_le(buf, off + i * 4, w);
            }
        };
        write_sig(&mut buf, 0x19B0, &SHINKA_POLL_YESNO_SIG);
        write_sig(&mut buf, 0x2DC4, &SHINKA_LEARN_YESNO_CALL_SIG);
        write_sig(&mut buf, 0x30CC, &SHINKA_GIVEUP_YESNO_CALL_SIG);
        write_sig(&mut buf, 0x1E24, &SHINKA_WAZASEL_SIG);

        let sites = scan_shinkademo_hook_diag(base, &buf, Some(base + seg1 as u32))
            .expect("synthetic DllShinkaDemo must scan cleanly");
        assert_eq!(sites.yesno_hook_addr, base + 0x19B8);
        assert_eq!(sites.learn_yesno_ret_addr, base + 0x2DCC);
        assert_eq!(sites.giveup_yesno_ret_addr, base + 0x30D4);
        assert_eq!(sites.waza_hook_addr, base + 0x1E30);

        let yn = build_shinka_yesno_trampoline(&sites).expect("shinka yesno trampoline");
        assert!(yn.len() * 4 <= SHINKA_CAVE_YESNO_SIZE);
        assert!(!contains_armv7_only(&yn));
        assert_eq!(yn[0], SHINKA_YESNO_REPLACED_WORD);
        assert_eq!(yn[yn.len() - 1], sites.mailbox_addr);

        let wz = build_shinka_waza_trampoline(&sites).expect("shinka waza trampoline");
        assert!(wz.len() * 4 <= SHINKA_CAVE_WAZA_SIZE);
        assert!(!contains_armv7_only(&wz));
        assert_eq!(wz[0], SHINKA_WAZA_REPLACED_WORD);
        assert_eq!(wz[wz.len() - 1], sites.mailbox_addr);

        let mut mem = Memory::new(false, 0x0400_0000);
        let heap = mem.phys.allocate(MemoryRegion::Application, 0x10_000).unwrap();
        mem.map(
            0x08E0_0000,
            heap.addr,
            0x10_000,
            Permission::RW,
            MemoryState::Static,
        );
        let mb = 0x08E0_1000u32;
        let bpp = 0x08E0_2000u32;
        let poke_param = addr_with_delta(PARTY_BASE_ADDR, live_ram_delta()) + 2 * STRIDE_PARTY_RAM;
        mem.write32_privileged(bpp, poke_param);

        let mut hook = BattleHook::default();
        hook.shinka.sites = Some(ShinkaDemoHookSites {
            mailbox_addr: mb,
            ..sites
        });
        hook.shinka.installed = true;

        // Move Learn Yes/No -> prompt_state_code() == 6 and Ember (52)
        mem.write32_privileged(mb + SHINKA_MB_YN_HB, 1);
        mem.write32_privileged(mb + SHINKA_MB_YN_LR, sites.learn_yesno_ret_addr);
        mem.write32_privileged(mb + SHINKA_MB_NEW_MOVE, 52);
        hook.sync_after_frame(&mut mem);
        assert!(hook.is_yesno_live());
        assert!(hook.is_shinka_prompt_live());
        assert_eq!(hook.prompt_state_code(), 6);
        assert_eq!(pending_learn_move_id(), 52);
        assert!(matches!(
            hook.try_battle_yesno(&mut mem, true),
            DirectResult::Handled(_)
        ));
        assert_eq!(BattleHook::read_u32(&mut mem, mb + SHINKA_MB_YN_CMD), Some(1));

        // Give Up Yes/No -> prompt_state_code() == 7
        mem.write32_privileged(mb + SHINKA_MB_YN_CMD, 0);
        mem.write32_privileged(mb + SHINKA_MB_YN_HB, 2);
        mem.write32_privileged(mb + SHINKA_MB_YN_LR, sites.giveup_yesno_ret_addr);
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.prompt_state_code(), 7);
        assert!(matches!(
            hook.try_battle_yesno(&mut mem, false),
            DirectResult::Handled(_)
        ));
        assert_eq!(BattleHook::read_u32(&mut mem, mb + SHINKA_MB_YN_CMD), Some(2));

        // 5-Move Forget -> resolves PokeParam* party slot 2 & dispatches slot 1 / cancel
        mem.write32_privileged(mb + SHINKA_MB_WAZA_HB, 1);
        mem.write32_privileged(mb + SHINKA_MB_BTLPOKE_PTR, bpp);
        mem.write32_privileged(mb + SHINKA_MB_NEW_MOVE, 52);
        hook.sync_after_frame(&mut mem);
        assert!(hook.is_waza_forget_live());
        assert_eq!(hook.prompt_state_code(), 0);
        assert_eq!(pending_learn_move_id(), 52);
        assert_eq!(pending_learn_slot(), Some(2));
        assert!(matches!(
            hook.try_waza_forget(&mut mem, Some(1)),
            DirectResult::HandledMsg(_)
        ));
        assert_eq!(
            BattleHook::read_u32(&mut mem, mb + SHINKA_MB_WAZA_CMD),
            Some(2)
        );
        mem.write32_privileged(mb + SHINKA_MB_WAZA_CMD, 0);
        mem.write32_privileged(mb + SHINKA_MB_WAZA_HB, 2);
        hook.sync_after_frame(&mut mem);
        assert!(matches!(
            hook.try_waza_forget(&mut mem, None),
            DirectResult::Handled(_)
        ));
        assert_eq!(
            BattleHook::read_u32(&mut mem, mb + SHINKA_MB_WAZA_CMD),
            Some(5)
        );
    }

    #[test]
    fn shinkademo_resolves_evolved_fletchinder_slot_not_frogadier() {
        let _guard = PENDING_LEARN_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let base = 0x0800_0000u32;
        let seg1 = 0x0000_4000usize;
        let mut buf = vec![0u8; 0x5000];
        write_u32_le(&mut buf, 0x80, CRO_MAGIC);
        write_u32_le(&mut buf, 0xB0, base + 0x180);
        write_u32_le(&mut buf, 0xB4, (seg1 - 0x180) as u32);
        let write_sig = |buf: &mut [u8], off: usize, sig: &[(u32, u32)]| {
            for (i, &(w, _)) in sig.iter().enumerate() {
                write_u32_le(buf, off + i * 4, w);
            }
        };
        write_sig(&mut buf, 0x19B0, &SHINKA_POLL_YESNO_SIG);
        write_sig(&mut buf, 0x2DC4, &SHINKA_LEARN_YESNO_CALL_SIG);
        write_sig(&mut buf, 0x30CC, &SHINKA_GIVEUP_YESNO_CALL_SIG);
        write_sig(&mut buf, 0x1E24, &SHINKA_WAZASEL_SIG);
        let sites = scan_shinkademo_hook_diag(base, &buf, Some(base + seg1 as u32))
            .expect("synthetic DllShinkaDemo must scan cleanly");

        let mut mem = Memory::new(false, 0x0400_0000);
        let heap = mem.phys.allocate(MemoryRegion::Application, 0x0040_0000).unwrap();
        mem.map(
            0x08C0_0000,
            heap.addr,
            0x0040_0000,
            Permission::RW,
            MemoryState::Static,
        );

        let party_base = addr_with_delta(PARTY_BASE_ADDR, live_ram_delta());
        let frogadier = make_unencrypted_live_slot(657, 5000, [1, 122, 145, 352], 18, 48, 48);
        let pikachu = make_unencrypted_live_slot(25, 4000, [84, 45, 98, 86], 15, 35, 35);
        // Party mirror still holds pre-evolution Fletchling (661) at slot 2 while BtlPoke has Fletchinder (662)
        let fletchling = make_unencrypted_live_slot(661, 4500, [33, 45, 98, 64], 17, 45, 45);
        mem.write_bytes(party_base, &frogadier);
        mem.write_bytes(party_base + STRIDE_PARTY_RAM, &pikachu);
        mem.write_bytes(party_base + 2 * STRIDE_PARTY_RAM, &fletchling);

        let mb = 0x08E0_1000u32;
        let bpp = 0x08E0_2000u32;
        // BtlPoke->poke_param points to an independent heap clone outside PARTY_BASE_ADDR
        mem.write32_privileged(bpp, 0x08E0_5000);
        mem.write_bytes(bpp + 0x0C, &662u16.to_le_bytes()); // Evolved Fletchinder (662)
        mem.write_bytes(bpp + 0x18, &[17]); // Lv.17
        mem.write_bytes(bpp + 0x152, &[4]); // 4 moves
        for (i, &mv) in [33u16, 45, 98, 64].iter().enumerate() {
            let off = bpp + 0x11C + (i as u32) * 14;
            mem.write_bytes(off, &mv.to_le_bytes());
            mem.write_bytes(off + 2, &[30, 35]);
        }

        let mut hook = BattleHook::default();
        hook.shinka.sites = Some(ShinkaDemoHookSites {
            mailbox_addr: mb,
            ..sites
        });
        hook.shinka.installed = true;

        mem.write32_privileged(mb + SHINKA_MB_WAZA_HB, 1);
        mem.write32_privileged(mb + SHINKA_MB_BTLPOKE_PTR, bpp);
        mem.write32_privileged(mb + SHINKA_MB_NEW_MOVE, 52); // Ember
        hook.sync_after_frame(&mut mem);

        assert_eq!(pending_learn_move_id(), 52);
        assert_eq!(pending_learn_slot(), Some(2));
        let learn_mon = pending_learn_mon().expect("Fletchinder direct BtlPoke snapshot");
        assert_eq!(learn_mon.species, 662);
        assert_eq!(learn_mon.level, 17);
        assert_eq!(
            learn_mon.moves.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![33, 45, 98, 64]
        );
    }

    #[test]
    fn real_rom_dllshinkademo_cro_scans_and_builds_trampolines() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let cro = title
            .romfs_file_slice("DllShinkaDemo.cro")
            .or_else(|| title.romfs_file_slice("cro/DllShinkaDemo.cro"))
            .expect("DllShinkaDemo.cro in RomFS");
        let base = 0x0070_0000u32;
        let mut mapped = cro.to_vec();
        let seg_table_off = u32::from_le_bytes(mapped[0xC8..0xCC].try_into().unwrap()) as usize;
        let seg_count = u32::from_le_bytes(mapped[0xCC..0xD0].try_into().unwrap()) as usize;
        assert!(seg_count >= 2);
        let s0_off = u32::from_le_bytes(mapped[seg_table_off..seg_table_off + 4].try_into().unwrap());
        let s0_sz = u32::from_le_bytes(mapped[seg_table_off + 4..seg_table_off + 8].try_into().unwrap());
        let s1_off = u32::from_le_bytes(mapped[seg_table_off + 12..seg_table_off + 16].try_into().unwrap());
        write_u32_le(&mut mapped, 0xB0, base.wrapping_add(s0_off));
        write_u32_le(&mut mapped, 0xB4, s0_sz);
        let sites = scan_shinkademo_hook_diag(base, &mapped, Some(base.wrapping_add(s1_off)))
            .expect("real DllShinkaDemo.cro must scan cleanly with 0x140 cave");
        let yn = build_shinka_yesno_trampoline(&sites).expect("real ShinkaDemo yesno trampoline");
        assert!(yn.len() * 4 <= SHINKA_CAVE_YESNO_SIZE);
        assert!(!contains_armv7_only(&yn));
        let wz = build_shinka_waza_trampoline(&sites).expect("real ShinkaDemo waza trampoline");
        assert!(wz.len() * 4 <= SHINKA_CAVE_WAZA_SIZE);
        assert!(!contains_armv7_only(&wz));
    }

    #[test]
    fn live_battle_field_snapshot_maps_double_and_horde_btl_pos() {
        let mut mem = Memory::new(false, 0x0400_0000);
        let heap = mem.phys.allocate(MemoryRegion::Application, 0x2_0000).unwrap();
        mem.map(
            0x08E0_0000,
            heap.addr,
            0x2_0000,
            Permission::RW,
            MemoryState::Static,
        );
        let btl_main = 0x08E0_1000u32;
        let setup = 0x08E0_2000u32;
        let client = 0x08E0_3000u32;
        let poke_con = 0x08E0_4000u32;
        let bpp_base = 0x08E0_5000u32;

        let make_bpp = |m: &mut Memory, idx: u32, sp: u16, bid: u8| -> u32 {
            let bpp = bpp_base + idx * 0x200;
            m.write_bytes(bpp + 0x0C, &sp.to_le_bytes());
            m.write32_privileged(bpp + 0x0E, 40u32 | (40u32 << 16));
            m.write_bytes(bpp + 0x19, &[bid]);
            bpp
        };

        let litleo = make_bpp(&mut mem, 0, 667, 0);
        let bunnelby = make_bpp(&mut mem, 1, 659, 1);
        let plusle = make_bpp(&mut mem, 2, 311, 12);
        let minun = make_bpp(&mut mem, 3, 312, 13);

        mem.write32_privileged(btl_main + 0x10, setup);
        mem.write_bytes(btl_main + 0x815, &[0]); // primary_player_client_id = 0
        mem.write32_privileged(client, btl_main);
        mem.write32_privileged(client + 0x08, poke_con);
        mem.write32_privileged(client + 0xC8, 0x08E0_9000);
        mem.write_bytes(client + 0x90, &[0]);
        mem.write_bytes(client + 0x94, &[0]);
        mem.write32_privileged(client + 0xB8, poke_con + 4);
        mem.write_bytes(client + 0xBC, &[2]); // active_count = 2 (Double)
        mem.write_bytes(client + 0xBD, &[1]); // choosing for slot 1 (Bunnelby)
        mem.write32_privileged(client + 0x0C, bunnelby);

        // Double Battle setup + pos_to_client = [0, 1, 0, 1, 255..]
        mem.write_bytes(setup, &[0, 1]);
        mem.write_bytes(btl_main + 0x7EC, &[0, 1, 0, 1, 255, 255, 255, 255, 255, 255]);
        let cid0 = poke_con + 4;
        mem.write32_privileged(cid0, litleo);
        mem.write32_privileged(cid0 + 4, bunnelby);
        mem.write_bytes(cid0 + 0x18, &[2]);
        let cid1 = poke_con + 4 + 0x1C;
        mem.write32_privileged(cid1, plusle);
        mem.write32_privileged(cid1 + 4, minun);
        mem.write_bytes(cid1 + 0x18, &[2]);

        let hook = BattleHook {
            installed: true,
            last_client_ptr: client,
            frames_since_heartbeat: 0,
            ..Default::default()
        };

        let (rule, act_pos, act_idx, slots) = hook
            .live_battle_field_snapshot(&mut mem)
            .expect("double battle snapshot");
        assert_eq!(rule, 1);
        assert_eq!(act_pos, 2); // Bunnelby at BtlPos 2
        assert_eq!(act_idx, 1);
        assert_eq!(
            slots,
            vec![
                (0, false, false, litleo),
                (1, true, false, plusle),
                (2, false, true, bunnelby),
                (3, true, false, minun),
            ]
        );

        // Horde battle: player at pos 0, 5 wild foes at odd positions 1,3,5,7,9
        mem.write_bytes(setup, &[0, 4]);
        mem.write_bytes(client + 0xBC, &[1]);
        mem.write_bytes(client + 0xBD, &[0]);
        mem.write32_privileged(client + 0x0C, litleo);
        mem.write_bytes(btl_main + 0x7EC, &[0, 1, 255, 1, 255, 1, 255, 1, 255, 1]);
        let mut foes = Vec::new();
        for k in 0..5u32 {
            let bpp = make_bpp(&mut mem, 4 + k, 315, 12 + k as u8);
            mem.write32_privileged(cid1 + k * 4, bpp);
            foes.push(bpp);
        }
        mem.write_bytes(cid1 + 0x18, &[5]);
        let (h_rule, h_act_pos, h_act_idx, h_slots) = hook
            .live_battle_field_snapshot(&mut mem)
            .expect("horde battle snapshot");
        assert_eq!(h_rule, 4);
        assert_eq!(h_act_pos, 0);
        assert_eq!(h_act_idx, 0);
        assert_eq!(h_slots.len(), 6);
        assert_eq!(h_slots[0], (0, false, true, litleo));
        for k in 0..5 {
            assert_eq!(h_slots[1 + k], (1 + (k as u8) * 2, true, false, foes[k]));
        }
    }

    #[test]
    fn mega_evo_pairs_match_real_rom_items() {
        let pairs: [(u16, u16, &str); 30] = [
            (94, 656, "Gengarite"),
            (282, 657, "Gardevoirite"),
            (181, 658, "Ampharosite"),
            (3, 659, "Venusaurite"),
            (6, 660, "Charizardite X"),
            (9, 661, "Blastoisinite"),
            (150, 662, "Mewtwonite X"),
            (150, 663, "Mewtwonite Y"),
            (257, 664, "Blazikenite"),
            (308, 665, "Medichamite"),
            (229, 666, "Houndoominite"),
            (306, 667, "Aggronite"),
            (354, 668, "Banettite"),
            (248, 669, "Tyranitarite"),
            (212, 670, "Scizorite"),
            (127, 671, "Pinsirite"),
            (142, 672, "Aerodactylite"),
            (448, 673, "Lucarionite"),
            (460, 674, "Abomasite"),
            (115, 675, "Kangaskhanite"),
            (130, 676, "Gyaradosite"),
            (359, 677, "Absolite"),
            (6, 678, "Charizardite Y"),
            (65, 679, "Alakazite"),
            (214, 680, "Heracronite"),
            (303, 681, "Mawilite"),
            (310, 682, "Manectite"),
            (445, 683, "Garchompite"),
            (380, 684, "Latiasite"),
            (381, 685, "Latiosite"),
        ];
        for &(sp, item, _) in &pairs {
            assert!(
                can_species_mega_evolve_with_item(sp, 0, item),
                "expected ({sp}, {item}) to allow Mega Evolution"
            );
            assert!(
                !can_species_mega_evolve_with_item(sp, 1, item),
                "expected form != 0 for ({sp}, {item}) to reject"
            );
        }
        assert!(!can_species_mega_evolve_with_item(6, 0, 673));
        assert!(!can_species_mega_evolve_with_item(448, 0, 0));

        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let gt = title.romfs_file_slice("a/0/7/4").expect("English GameText GARC");
        let items = crate::pokexy_text::load_xy_text_table(gt, crate::pokexy_text::TEXT_ITEMS)
            .expect("TEXT_ITEMS");
        let species =
            crate::pokexy_text::load_xy_text_table(gt, crate::pokexy_text::TEXT_SPECIES)
                .expect("TEXT_SPECIES");
        for &(sp, item_id, expected_stone) in &pairs {
            let actual_item = items.get(item_id as usize).map(String::as_str).unwrap_or("");
            let actual_sp = species.get(sp as usize).map(String::as_str).unwrap_or("");
            assert_eq!(actual_item, expected_stone, "item {item_id} mismatch for {actual_sp}");
            let prefix = &actual_sp[..actual_sp.len().min(5)];
            assert!(
                actual_item.starts_with(prefix),
                "stone {actual_item} ({item_id}) does not match species {actual_sp} ({sp})"
            );
        }
    }

    #[test]
    fn mega_evo_rental_lucario_live_bpp_ack_and_rejection() {
        let _guard = PENDING_LEARN_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let base = 0x0800_0000u32;
        let info = make_synthetic_cro(base, true);
        let sites = scan_dllbattle_hook(base, &info.buf, Some(base + 0x000C_E000)).unwrap();

        let mut mem = Memory::new(false, 0x0400_0000);
        let cro_len = (info.buf.len() as u32 + 0xFFF) & !0xFFF;
        let b_cro = mem.phys.allocate(MemoryRegion::Application, cro_len).unwrap();
        mem.map(base, b_cro.addr, cro_len, Permission::RW | Permission::EXECUTE, MemoryState::Code);
        mem.write_bytes(base, &info.buf);

        let heap_base = 0x08C0_0000u32;
        let heap_len = 0x0040_0000u32;
        let b_heap = mem.phys.allocate(MemoryRegion::Application, heap_len).unwrap();
        mem.map(heap_base, b_heap.addr, heap_len, Permission::RW, MemoryState::Private);

        let btl_main = 0x08E0_0000u32;
        let setup = 0x08E0_1000u32;
        let client = 0x08E0_2000u32;
        let party_mgr = 0x08E0_3000u32;
        let bpp0 = 0x08E0_4000u32;

        mem.write32_privileged(btl_main + 0x10, setup);
        mem.write32_privileged(setup, 0x0000_0001); // trainer single battle
        mem.write32_privileged(client, btl_main);
        mem.write32_privileged(client + 0x08, party_mgr);
        mem.write32_privileged(client + 0x0C, bpp0);
        mem.write32_privileged(client + 0xB8, party_mgr);
        mem.write32_privileged(client + 0xC8, 0x08E0_7000);
        mem.write32_privileged(party_mgr + 0x00, bpp0);
        mem.write32_privileged(party_mgr + 0x18, 1);
        mem.write32_privileged(client + 0xBC, 1);

        // Rental Lucario in BtlPoke[0]: species=448, max_hp=88, hp=88, held_item=673 (Lucarionite), orig_slot=0
        mem.write_bytes(bpp0 + 0x0C, &448u16.to_le_bytes());
        mem.write_bytes(bpp0 + 0x0E, &88u16.to_le_bytes());
        mem.write_bytes(bpp0 + 0x10, &88u16.to_le_bytes());
        mem.write_bytes(bpp0 + 0x12, &673u16.to_le_bytes());
        mem.write_bytes(bpp0 + 0x19, &[0]);
        mem.write_bytes(bpp0 + 0x152, &[4]);
        mem.write_bytes(bpp0 + 0x153, &[0]);
        mem.write_bytes(bpp0 + 0x11C, &[211, 0, 10, 10]); // Power-Up Punch

        let mut hook = BattleHook {
            dllbattle_base: Some(base),
            sites: Some(sites),
            installed: true,
            install_status: "installed",
            last_client_ptr: client,
            frames_since_heartbeat: 0,
            ..Default::default()
        };

        let ow_fletchinder = vec![crate::pokexy_save::PartyMonSummary {
            slot: 1,
            species: 662, // Fletchinder in overworld party slot 0 (no stone)
            form: 0,
            gender: 0,
            friendship: 70,
            affection: 0,
            fullness: 0,
            enjoyment: 0,
            tid: 12345,
            ot_name: "Steve".to_owned(),
            ribbon_count: 0,
            nickname: "Fletchinder".to_owned(),
            level: 31,
            exp: 0,
            hp: 90,
            hp_max: 90,
            held_item: 0,
            ability: 49,
            nature: 0,
            moves: [52, 13, 45, 64],
            ivs: [31; 6],
            evs: [0; 6],
            is_shiny: false,
            is_egg: false,
            egg_cycles: 0,
            egg_steps: 0,
            egg_steps_flame: 0,
        }];
        assert!(hook.is_rental_player_party(&mut mem, &ow_fletchinder));

        let delta = live_ram_delta();
        let badges_addr = addr_with_delta(MISC_BADGES_ADDR, delta);
        let mega_ring_addr =
            addr_with_delta(crate::pokexy_fashion::MY_STATUS_RAM_V15, delta).wrapping_add(MY_STATUS_MEGA_RING_OFF);

        // Neither Mega Ring nor 3 badges -> FLAG_MEGA_EVO is NOT set
        mem.write_bytes(badges_addr, &[0x00]);
        mem.write_bytes(mega_ring_addr, &0u16.to_le_bytes());
        let res_no_ring = hook.try_battle_move(&mut mem, 0, true, None);
        assert_eq!(res_no_ring, DirectResult::HandledMsg("[HOOK] Direct Move #1".to_owned()));
        assert_eq!(BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_FLAGS), Some(FLAG_CHECK_LEGAL));

        // Mega Ring unlocked (even with 0 badges, e.g. Korrina gift fight) -> FLAG_MEGA_EVO IS set
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, 0);
        mem.write_bytes(mega_ring_addr, &1u16.to_le_bytes());
        let res_ring = hook.try_battle_move(&mut mem, 0, true, None);
        assert_eq!(res_ring, DirectResult::HandledMsg("[HOOK] Direct Mega Move #1".to_owned()));
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_FLAGS),
            Some(FLAG_CHECK_LEGAL | FLAG_MEGA_EVO)
        );

        // CheckMoveLegal rejected (ack_seq=1, last_status=2) -> must NOT burn Mega for the battle
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, 0);
        mem.write32_privileged(sites.mailbox_addr + MB_ACK_SEQ, 1);
        mem.write32_privileged(sites.mailbox_addr + MB_LAST_STATUS, 2);
        let toast = hook.sync_after_frame(&mut mem);
        assert_eq!(toast.as_deref(), Some("That move can't be used right now!"));
        let res_retry = hook.try_battle_move(&mut mem, 0, true, None);
        assert_eq!(res_retry, DirectResult::HandledMsg("[HOOK] Direct Mega Move #1".to_owned()));
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_FLAGS),
            Some(FLAG_CHECK_LEGAL | FLAG_MEGA_EVO)
        );

        // Accepted (ack_seq=2, last_status=1) -> marks Mega used for rest of battle
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, 0);
        mem.write32_privileged(sites.mailbox_addr + MB_ACK_SEQ, 2);
        mem.write32_privileged(sites.mailbox_addr + MB_LAST_STATUS, 1);
        assert_eq!(hook.sync_after_frame(&mut mem), None);
        let res_second = hook.try_battle_move(&mut mem, 0, true, None);
        assert_eq!(res_second, DirectResult::HandledMsg("[HOOK] Direct Move #1".to_owned()));
        assert_eq!(BattleHook::read_u32(&mut mem, sites.mailbox_addr + MB_FLAGS), Some(FLAG_CHECK_LEGAL));

        // Reset session & verify mismatching stone / already Mega Evolved form / 3-badge fallback
        hook.clear_battle_session();
        hook.last_client_ptr = client;
        hook.frames_since_heartbeat = 0;

        // Wrong stone: Charizard (6) holding Lucarionite (673)
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, 0);
        mem.write_bytes(bpp0 + 0x0C, &6u16.to_le_bytes());
        assert_eq!(
            hook.try_battle_move(&mut mem, 0, true, None),
            DirectResult::HandledMsg("[HOOK] Direct Move #1".to_owned())
        );

        // Already Mega Evolved: Lucario (448) with form=1
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, 0);
        mem.write_bytes(bpp0 + 0x0C, &448u16.to_le_bytes());
        mem.write_bytes(bpp0 + 0x153, &[1]);
        assert_eq!(
            hook.try_battle_move(&mut mem, 0, true, None),
            DirectResult::HandledMsg("[HOOK] Direct Move #1".to_owned())
        );

        // Base form Lucario (448), Mega Ring bit=0, 3 badges (0x07) -> allowed
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, 0);
        mem.write_bytes(bpp0 + 0x153, &[0]);
        mem.write_bytes(mega_ring_addr, &0u16.to_le_bytes());
        mem.write_bytes(badges_addr, &[0x07]);
        assert_eq!(
            hook.try_battle_move(&mut mem, 0, true, None),
            DirectResult::HandledMsg("[HOOK] Direct Mega Move #1".to_owned())
        );

        // If BtlPoke[0] matches overworld Fletchinder (662), is_rental_player_party is false
        mem.write_bytes(bpp0 + 0x0C, &662u16.to_le_bytes());
        assert!(!hook.is_rental_player_party(&mut mem, &ow_fletchinder));
    }
}
