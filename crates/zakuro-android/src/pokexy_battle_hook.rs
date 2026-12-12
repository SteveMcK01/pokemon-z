//! Direct ARM32 runtime hook for Pokémon X/Y `DllBattle.cro` action selection.
//!
//! Dynamically scans the loaded `DllBattle.cro` module for verified `SelAct_Root_WaitActionSelect`,
//! `SelAct_NextPoke`, and `BtlClient::CheckMoveLegal` ARM32 instruction signatures, plants a small
//! position-independent ARM32 trampoline and 32-byte mailbox in the page-aligned zero tail of
//! `DllBattle.cro` `.text`, and dispatches Moves, Mega Evolution, Poké Balls, Party Switches, and
//! Run directly in 1 frame with zero touch macros. Whenever the signature is unavailable or native
//! target selection is needed (e.g. Double/Triple/Horde), every entry point returns
//! `DirectResult::Fallback` so existing touch macros handle the action safely.

#![allow(dead_code)]

use crate::pokexy_live::{
    addr_with_delta, count_item_in_items_pouch, is_pokeball_item, live_ram_delta, PARTY_BASE_ADDR,
    STRIDE_PARTY_RAM,
};
use crate::pokexy_patches::read_mapped_cro_prefix;
use crate::pokexy_save::{parse_live_ram_party_slot, LIVE_PARTY_SLOT_LEN};
use zakuro_core::memory::Memory;
use zakuro_core::System;

const CRO_MAGIC: u32 = 0x304F_5243; // "CRO0"
const MISC_BADGES_ADDR: u32 = 0x08C6_A6B0;

const CAVE_SIZE: usize = 0x1C0;
const MAILBOX_SIZE: usize = 0x20;
const TOTAL_CAVE_BYTES: usize = CAVE_SIZE + MAILBOX_SIZE; // 0x1E0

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

// Mailbox word offsets (bytes relative to `mailbox_addr`):
const MB_HEARTBEAT: u32 = 0x00;
const MB_CLIENT_PTR: u32 = 0x04;
const MB_CMD: u32 = 0x08;
const MB_WORD0: u32 = 0x0C;
const MB_FLAGS: u32 = 0x10;
const MB_WAZA_ID: u32 = 0x14;
const MB_ACK_SEQ: u32 = 0x18;
const MB_LAST_STATUS: u32 = 0x1C;

const CMD_NONE: u32 = 0;
const CMD_ACTION: u32 = 1;
const FLAG_CHECK_LEGAL: u32 = 1;
const FLAG_MEGA_EVO: u32 = 2;
const FLAG_BALL_THROWN: u32 = 4;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BattleHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub next_poke_addr: u32,
    pub check_legal_addr: u32,
    pub cancel_act_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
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
    if cancel_act_addr < cro_base.wrapping_add(code_rel as u32)
        || cancel_act_addr >= cro_base.wrapping_add(text_limit as u32)
    {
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
    let mailbox_addr = cave_addr.wrapping_add(CAVE_SIZE as u32);

    encode_arm_branch(hook_addr, cave_addr, false).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, check_legal_addr, true).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, cancel_act_addr, true).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, resume_addr, false).ok_or("branch-range")?;

    Ok(BattleHookSites {
        hook_addr,
        resume_addr,
        next_poke_addr,
        check_legal_addr,
        cancel_act_addr,
        cave_addr,
        mailbox_addr,
    })
}

/// Scans a mapped `DllBattle.cro` prefix starting at `cro_base` for the direct battle command
/// hook sites and an empty `.text` tail cave before `seg[1]` for the ARM32 trampoline and mailbox.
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

/// Assembles the ARM32 trampoline placed at `sites.cave_addr`.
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

    let mut insns: Vec<u32> = Vec::with_capacity(112);
    let mut labels = [0usize; 9];
    let mut fixups: Vec<(usize, FixupKind)> = Vec::with_capacity(16);

    let emit_b_lbl = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, cond, lbl| {
        fixups.push((insns.len(), FixupKind::CondBranch(cond, lbl)));
        insns.push(0);
    };
    let emit_ldr_lit = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, rd, lbl| {
        fixups.push((insns.len(), FixupKind::LdrLiteral(rd, lbl)));
        insns.push(0);
    };

    // r1 = mailbox_addr
    emit_ldr_lit(&mut insns, &mut fixups, 1, L_LIT_MAILBOX);
    // heartbeat++ and client_ptr = r4
    insns.push(0xE591_2000); // ldr r2, [r1, #0]
    insns.push(0xE282_2001); // add r2, r2, #1
    insns.push(0xE581_2000); // str r2, [r1, #0]
    insns.push(0xE581_4004); // str r4, [r1, #4]
    // WaitActionSelect only while r0 == 0
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_PASSTHROUGH); // bne passthrough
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

    labels[L_SKIP_MEGA] = insns.len();
    insns.push(0xE591_200C); // ldr r2, [r1, #0x0c] (word0)
    insns.push(0xE58C_2000); // str r2, [r12]
    insns.push(0xE313_0004); // tst r3, #4 (FLAG_BALL_THROWN)
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SKIP_BALL);
    insns.push(0xE5D4_209F); // ldrb r2, [r4, #0x9f]
    insns.push(0xE382_2004); // orr r2, r2, #4
    insns.push(0xE5C4_209F); // strb r2, [r4, #0x9f]

    labels[L_SKIP_BALL] = insns.len();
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

    if insns.len() * 4 > CAVE_SIZE {
        return None;
    }

    for (idx, kind) in fixups {
        let src = sites.cave_addr.wrapping_add((idx * 4) as u32);
        match kind {
            FixupKind::CondBranch(cond, lbl) => {
                let dst = sites.cave_addr.wrapping_add((labels[lbl] * 4) as u32);
                insns[idx] = encode_arm_cond_branch(cond, src, dst)?;
            }
            FixupKind::AbsBranch(dst, link) => {
                insns[idx] = encode_arm_branch(src, dst, link)?;
            }
            FixupKind::LdrLiteral(rd, lbl) => {
                let dst = sites.cave_addr.wrapping_add((labels[lbl] * 4) as u32);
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
    mega_used_in_battle: bool,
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
            frames_since_heartbeat: 0,
            last_client_ptr: 0,
            last_ack_seq: 0,
            mega_used_in_battle: false,
        }
    }
}

impl BattleHook {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_installed(&self) -> bool {
        self.installed
    }

    pub fn last_fallback_reason(&self) -> &'static str {
        self.last_fallback_reason
    }

    pub fn is_root_menu_live(&self) -> bool {
        self.installed
            && self.frames_since_heartbeat <= 6
            && (0x0010_0000..0x4000_0000).contains(&self.last_client_ptr)
    }

    fn clear_module(&mut self) {
        self.dllbattle_base = None;
        self.sites = None;
        self.installed = false;
        self.install_status = "no-cro";
        self.last_heartbeat = 0;
        self.frames_since_heartbeat = 0;
        self.last_client_ptr = 0;
        self.last_ack_seq = 0;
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
        let ok = mem.write32_privileged(mb + MB_WORD0, word0)
            && mem.write32_privileged(mb + MB_FLAGS, flags)
            && mem.write32_privileged(mb + MB_WAZA_ID, waza_id)
            && mem.write32_privileged(mb + MB_LAST_STATUS, 0)
            && mem.write32_privileged(mb + MB_CMD, cmd);
        ok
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

    fn has_at_least_3_badges(mem: &mut Memory) -> bool {
        let addr = addr_with_delta(MISC_BADGES_ADDR, live_ram_delta());
        if !mem.is_readable(addr, 1) {
            return false;
        }
        let mut b = [0u8; 1];
        mem.read_bytes(addr, &mut b);
        b[0].count_ones() >= 3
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

    /// Installs the `DllBattle.cro` direct command hook once when `DllBattle` loads.
    /// Returns `Some(("DllBattle", cro_base))` when code memory changed and AOT needs re-checking.
    pub fn sync_before_frame(&mut self, system: &mut System, in_battle: bool) -> Option<(String, u32)> {
        if !in_battle {
            self.mega_used_in_battle = false;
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
        let sites = match scan_dllbattle_hook_diag(cro_base, &cro_buf, seg1_addr) {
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

        let mut ok = true;
        for (i, &w) in trampoline.iter().enumerate() {
            ok &= system
                .memory
                .write32_privileged(sites.cave_addr.wrapping_add((i * 4) as u32), w);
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
            "PokeZPatcher: installed DllBattle direct command hook at 0x{:08X} (cave=0x{:08X}, mailbox=0x{:08X})",
            sites.hook_addr,
            sites.cave_addr,
            sites.mailbox_addr
        );
        Some(("DllBattle".to_owned(), cro_base))
    }

    /// Reads the trampoline heartbeat and async status (e.g., move blocked by Taunt/Choice/Disable).
    pub fn sync_after_frame(&mut self, mem: &mut Memory) -> Option<String> {
        if !self.installed {
            return None;
        }
        let sites = self.sites?;
        if !mem.is_readable(sites.mailbox_addr, MAILBOX_SIZE as u32) {
            return None;
        }
        let mut raw = [0u8; MAILBOX_SIZE];
        mem.read_bytes(sites.mailbox_addr, &mut raw);
        let heartbeat = u32::from_le_bytes(raw[0..4].try_into().unwrap());
        let client_ptr = u32::from_le_bytes(raw[4..8].try_into().unwrap());
        let ack_seq = u32::from_le_bytes(raw[0x18..0x1C].try_into().unwrap());
        let last_status = u32::from_le_bytes(raw[0x1C..0x20].try_into().unwrap());

        if heartbeat != self.last_heartbeat {
            self.last_heartbeat = heartbeat;
            self.frames_since_heartbeat = 0;
            self.last_client_ptr = client_ptr;
        } else {
            self.frames_since_heartbeat = self.frames_since_heartbeat.saturating_add(1);
        }

        if ack_seq != self.last_ack_seq {
            self.last_ack_seq = ack_seq;
            if last_status == 2 {
                return Some("That move can't be used right now!".to_owned());
            }
        }
        None
    }

    pub fn try_battle_move(&mut self, mem: &mut Memory, slot: u8, want_mega: bool) -> DirectResult {
        if slot >= 4 {
            self.last_fallback_reason = "slot-oob";
            return DirectResult::Fallback;
        }
        if !self.check_ready(mem) {
            return DirectResult::Fallback;
        }
        let client = self.last_client_ptr;
        let Some((_btl_type, btl_rule)) = self.read_btl_setup(mem, client) else {
            self.last_fallback_reason = "setup-read";
            return DirectResult::Fallback;
        };
        // Only Single (0) and Rotation (3) auto-target without a 3DS target picker; let Double/Triple/Horde fall back.
        if btl_rule != 0 && btl_rule != 3 {
            self.last_fallback_reason = "rule-multi";
            return DirectResult::Fallback;
        }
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

        let mut allow_mega = false;
        if want_mega && !self.mega_used_in_battle && Self::has_at_least_3_badges(mem) {
            if let Some(orig_slot) = Self::read_u8(mem, bpp.wrapping_add(0x19)) {
                if let Some(mon) = Self::read_live_party_mon(mem, orig_slot) {
                    if is_xy_mega_stone(mon.held_item) {
                        allow_mega = true;
                        self.mega_used_in_battle = true;
                    }
                }
            }
        }

        let word0 = pack_act_fight(waza_id, 10); // 10 = BTL_POS_NULL auto-target in Single/Rotation
        let flags = FLAG_CHECK_LEGAL | if allow_mega { FLAG_MEGA_EVO } else { 0 };
        if self.write_mailbox(mem, word0, flags, waza_id as u32, CMD_ACTION) {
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
        if btl_rule != 0 {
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
        let qty = count_item_in_items_pouch(mem, ball_id);
        if qty == 0 {
            return DirectResult::Handled(Some("Selected Poké Ball not in Bag"));
        }

        let word0 = pack_act_item(ball_id, 0, 0);
        if self.write_mailbox(mem, word0, FLAG_BALL_THROWN, 0, CMD_ACTION) {
            DirectResult::HandledMsg(format!("[HOOK] Direct Poké Ball (×{qty})"))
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
                let Some(mon) = Self::read_live_party_mon(mem, target_orig_slot) else {
                    self.last_fallback_reason = "mon-read";
                    return DirectResult::Fallback;
                };
                if mon.is_egg || mon.hp == 0 {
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

    fn write_u32_le(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn make_synthetic_cro(base: u32, with_sigs: bool) -> (Vec<u8>, u32, u32, u32, u32) {
        // Match real CRO0 layout: CODE_SIZE spans seg[0] (.text) + seg[1] (.rodata),
        // with zero RWX alignment gap immediately before seg[1] (0xCD364..0xCE000).
        let code_rel = 0x180usize;
        let seg1_rel = 0xCE000usize;
        let code_size = 0xDBE80usize; // 0x180 + 0xDBE80 = 0xDC000 (0x1000-aligned)
        let total = align_up(code_rel + code_size, 0x1000) + 0x1000;
        let mut buf = vec![0u8; total];
        write_u32_le(&mut buf, 0x80, CRO_MAGIC);
        write_u32_le(&mut buf, 0xB0, base.wrapping_add(code_rel as u32));
        write_u32_le(&mut buf, 0xB4, code_size as u32);
        write_u32_le(&mut buf, seg1_rel, 0x1234_5678); // non-zero .rodata sentinel
        write_u32_le(&mut buf, 0xCD360, 0xE12F_FF1E); // last non-zero word in .text (0xCD360..0xCD364)

        let hook_off = code_rel + 0x00B148;
        let next_off = code_rel + 0x008C64;
        let legal_off = code_rel + 0x0734C0;
        let cancel_addr = base + (code_rel + 0x043E24) as u32;
        if with_sigs {
            write_u32_le(&mut buf, hook_off - 0x18, 0xE594_00C8);
            let cancel_bl =
                encode_arm_branch(base + (hook_off - 0x10) as u32, cancel_addr, true).unwrap();
            write_u32_le(&mut buf, hook_off - 0x10, cancel_bl);
            for (i, &(w, _)) in BTL_WAIT_ACT_SIG.iter().enumerate() {
                // Slightly perturb a branch immediate on i==2 to test mask tolerance
                let val = if i == 2 { (w & 0xFF00_0000) | 0x2A } else { w };
                write_u32_le(&mut buf, hook_off + i * 4, val);
            }
            for (i, &(w, _)) in BTL_NEXT_POKE_SIG.iter().enumerate() {
                write_u32_le(&mut buf, next_off + i * 4, w);
            }
            for (i, &(w, _)) in BTL_CHECK_LEGAL_SIG.iter().enumerate() {
                write_u32_le(&mut buf, legal_off + i * 4, w);
            }
        }
        (
            buf,
            base + hook_off as u32,
            base + next_off as u32,
            base + legal_off as u32,
            cancel_addr,
        )
    }

    #[test]
    fn action_param_packers_match_dllbattle_bitfields() {
        // ACT_FIGHT: cmd=1 (bits 0..3), target=10 (bits 4..7), waza_id=33 (bits 8..23)
        let fight = pack_act_fight(33, 10);
        assert_eq!(fight & 0xF, 1);
        assert_eq!((fight >> 4) & 0xF, 10);
        assert_eq!((fight >> 8) & 0xFFFF, 33);

        // ACT_ITEM: cmd=2 (bits 0..3), member=0 (bits 4..6), item_id=15 Quick Ball (bits 7..22), sub=0
        let item = pack_act_item(15, 0, 0);
        assert_eq!(item & 0xF, 2);
        assert_eq!((item >> 4) & 0x7, 0);
        assert_eq!((item >> 7) & 0xFFFF, 15);
        assert_eq!(item >> 23, 0);

        // ACT_CHANGE: cmd=3 (bits 0..3), pos=1 (bits 4..6), btl_party_idx=4 (bits 7..9)
        let chg = pack_act_change(1, 4);
        assert_eq!(chg & 0xF, 3);
        assert_eq!((chg >> 4) & 0x7, 1);
        assert_eq!((chg >> 7) & 0x7, 4);
    }

    #[test]
    fn scans_synthetic_cro_and_builds_verified_trampoline() {
        let base = 0x0800_0000u32;
        let (buf, hook, next, legal, cancel) = make_synthetic_cro(base, true);
        let sites = scan_dllbattle_hook(base, &buf, Some(base + 0x000C_E000))
            .expect("should match all 3 masked signatures and seg[1] cave");
        assert_eq!(sites.hook_addr, hook);
        assert_eq!(sites.resume_addr, hook + 4);
        assert_eq!(sites.next_poke_addr, next);
        assert_eq!(sites.check_legal_addr, legal);
        assert_eq!(sites.cancel_act_addr, cancel);
        assert_eq!(sites.cave_addr, base + 0x000C_D380);
        assert_eq!(sites.mailbox_addr, base + 0x000C_D540);

        let words = build_battle_trampoline(&sites).expect("trampoline builds cleanly");
        assert_eq!(words.len(), 106);
        assert!(words.len() * 4 <= CAVE_SIZE);

        // Literal pool contains mailbox_addr and next_poke_addr
        assert_eq!(words[words.len() - 2], sites.mailbox_addr);
        assert_eq!(words[words.len() - 1], sites.next_poke_addr);

        // Verify passthrough restored cmp r0, #1 and branch back to resume_addr
        assert_eq!(words[words.len() - 4], 0xE350_0001);
        let pass_b_idx = words.len() - 3;
        assert_eq!(
            decode_arm_branch_target(sites.cave_addr + (pass_b_idx as u32) * 4, words[pass_b_idx]),
            sites.resume_addr
        );

        // Verify early return pops {r4-r8, pc} and BLs target CheckMoveLegal and CancelActionSelect
        assert!(words.contains(&0xE8BD_81F0));
        let bl_targets: Vec<u32> = words
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w))
            .collect();
        assert_eq!(
            bl_targets,
            vec![sites.check_legal_addr, sites.cancel_act_addr, sites.cancel_act_addr]
        );
    }

    #[test]
    fn scanner_rejects_missing_sigs_or_dirty_cave() {
        let base = 0x0800_0000u32;
        let seg1 = Some(base + 0x000C_E000);
        let (buf_no_sig, _, _, _, _) = make_synthetic_cro(base, false);
        assert_eq!(scan_dllbattle_hook_diag(base, &buf_no_sig, seg1), Err("sig-wait"));
        assert_eq!(scan_dllbattle_hook(base, &buf_no_sig, seg1), None);

        let (mut buf_dirty, _, _, _, _) = make_synthetic_cro(base, true);
        buf_dirty[0xCDF00] = 0xFF;
        assert_eq!(scan_dllbattle_hook_diag(base, &buf_dirty, seg1), Err("no-cave"));
        assert_eq!(scan_dllbattle_hook(base, &buf_dirty, seg1), None);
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
        assert_eq!(hook.try_battle_move(&mut mem, 0, false), DirectResult::Fallback);
        assert_eq!(hook.last_fallback_reason(), "no-cro");
        assert_eq!(hook.try_throw_pokeball(&mut mem, 4), DirectResult::Fallback);
        assert_eq!(hook.last_fallback_reason(), "no-cro");
        assert_eq!(hook.try_battle_switch(&mut mem, 1), DirectResult::Fallback);
        assert_eq!(hook.try_battle_menu_action(&mut mem, 2), DirectResult::Fallback);
    }

    #[test]
    fn scans_low_base_cro_and_accepts_hook_check() {
        use zakuro_core::memory::{MemoryRegion, MemoryState, Permission};

        let base = 0x0070_0000u32;
        let (buf, hook, _next, _legal, _cancel) = make_synthetic_cro(base, true);
        let sites = scan_dllbattle_hook(base, &buf, Some(base + 0x000C_E000))
            .expect("should match low-base CRO signatures and cave");
        assert_eq!(sites.hook_addr, hook);
        assert_eq!(sites.cave_addr, base + 0x000C_D380);
        let words = build_battle_trampoline(&sites).expect("trampoline builds at low base");
        assert_eq!(words[words.len() - 2], sites.mailbox_addr);

        let map_len = (buf.len() as u32 + 0xFFF) & !0xFFF;
        let mut mem = Memory::new(false, 0x0400_0000);
        let block = mem.phys.allocate(MemoryRegion::Application, map_len).unwrap();
        mem.map(base, block.addr, map_len, Permission::RW | Permission::EXECUTE, MemoryState::Code);
        mem.write_bytes(base, &buf);
        assert_eq!(
            BattleHook::read_u32(&mut mem, sites.hook_addr),
            Some(BTL_WAIT_ACT_SIG[0].0)
        );
    }
}
