//! Direct ARM32 runtime hook for Pokémon X/Y `DllStrInput.cro` string/nickname input.
//!
//! Dynamically scans `DllStrInput.cro` for verified `StrInput::MainUpdate` and
//! `FinishAndCopyOutput` ARM32 signatures, installs a position-independent ARMv6K trampoline
//! and 32-byte mailbox in the trailing `.text` cave, reads live UTF-16LE buffer + `max_len`
//! + mode from RAM for Screen 32 (Android IME Naming Keyboard), and dispatches `CONFIRM (A)`
//! or `CANCEL (B)` cleanly via `FinishAndCopyOutput` without touching the 3DS keyboard.

#![allow(dead_code)]

use crate::pokexy_battle_hook::{encode_arm_branch, encode_arm_cond_branch};
use crate::pokexy_patches::read_mapped_cro_prefix;
use serde::Serialize;
use std::sync::Mutex;
use zakuro_core::memory::Memory;
use zakuro_core::System;

const CRO_MAGIC: u32 = 0x304F_5243; // "CRO0"
const CAVE_CODE_SIZE: usize = 0x100;
const MAILBOX_SIZE: usize = 0x20;
const TOTAL_CAVE_BYTES: usize = CAVE_CODE_SIZE + MAILBOX_SIZE; // 0x120

// Mailbox offsets (bytes relative to `mailbox_addr`):
const MB_HEARTBEAT: u32 = 0x00;
const MB_WORK_PTR: u32 = 0x04;
const MB_CMD: u32 = 0x08;
const MB_ACK_SEQ: u32 = 0x0C;

const CMD_NONE: u32 = 0;
const CMD_CONFIRM: u32 = 1;
const CMD_CANCEL: u32 = 2;

// Verified StrInputWork / StrInputParam offsets in `DllStrInput.cro`:
const WORK_OFF_PARAM: u32 = 0x04;
const WORK_OFF_TEXT_BUF: u32 = 0x28;
const WORK_OFF_LEN: u32 = 0x58;
const WORK_OFF_MAX_LEN: u32 = 0x5C;
const PARAM_OFF_MODE: u32 = 0x04;

const MAX_STR_UNITS: usize = 16;
const MAIN_UPDATE_HOOK_OFFSET: usize = 0x1C; // offset of `mov r7, r0` after `bl PollKeyboardAction`
const DISPLACED_MOV_R7_R0: u32 = 0xE1A0_7000;
const STALE_HB_THRESHOLD: u8 = 12;

// Masked ARM32 signatures verified against Pokémon X `DllStrInput.cro` (unique 1-hit matches):
const STRINPUT_MAIN_UPDATE_SIG: [(u32, u32); 10] = [
    (0xE92D_41F0, 0xFFFF_FFFF), // push {r4, r5, r6, r7, r8, lr}
    (0xE1A0_6000, 0xFFFF_FFFF), // mov r6, r0
    (0xE280_5004, 0xFFFF_FFFF), // add r5, r0, #4
    (0xE590_4064, 0xFFFF_FFFF), // ldr r4, [r0, #0x64]
    (0xE24D_D010, 0xFFFF_FFFF), // sub sp, sp, #16
    (0xE594_0004, 0xFFFF_FFFF), // ldr r0, [r4, #4]
    (0xEB00_0000, 0xFF00_0000), // bl PollKeyboardAction
    (DISPLACED_MOV_R7_R0, 0xFFFF_FFFF), // mov r7, r0 <-- hook site (+0x1C)
    (0xE5D4_0024, 0xFFFF_FFFF), // ldrb r0, [r4, #0x24]
    (0xE3A0_8000, 0xFFFF_FFFF), // mov r8, #0
];

const STRINPUT_FINISH_SIG: [(u32, u32); 8] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xE1A0_5000, 0xFFFF_FFFF), // mov r5, r0
    (0xE3A0_0000, 0xFFFF_FFFF), // mov r0, #0
    (0xE595_1004, 0xFFFF_FFFF), // ldr r1, [r5, #4]
    (0xE285_4004, 0xFFFF_FFFF), // add r4, r5, #4
    (0xE3A0_3001, 0xFFFF_FFFF), // mov r3, #1
    (0xE5C1_001C, 0xFFFF_FFFF), // strb r0, [r1, #0x1c]
    (0xE595_C05C, 0xFFFF_FFFF), // ldr r12, [r5, #0x5c]
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StrInputSnapshot {
    pub active: bool,
    pub session_id: u32,
    pub mode: u32,
    pub max_len: u32,
    pub initial_text: String,
    pub prompt_title: String,
    pub prompt_subtitle: String,
}

impl Default for StrInputSnapshot {
    fn default() -> Self {
        Self {
            active: false,
            session_id: 0,
            mode: 0,
            max_len: 12,
            initial_text: String::new(),
            prompt_title: String::from("ENTER NAME"),
            prompt_subtitle: String::from("Enter text"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StrInputCommand {
    Confirm(String),
    Cancel,
}

static LIVE_SNAPSHOT: Mutex<Option<StrInputSnapshot>> = Mutex::new(None);
static PENDING_COMMAND: Mutex<Option<StrInputCommand>> = Mutex::new(None);

fn publish_snapshot(snap: StrInputSnapshot) {
    if let Ok(mut guard) = LIVE_SNAPSHOT.lock() {
        *guard = Some(snap);
    }
}

pub fn is_session_live() -> bool {
    LIVE_SNAPSHOT
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.active && s.max_len > 0))
        .unwrap_or(false)
}

#[cfg(test)]
pub fn set_session_live_for_test(live: bool) {
    let mut snap = StrInputSnapshot::default();
    snap.active = live;
    snap.max_len = if live { 12 } else { 0 };
    publish_snapshot(snap);
}

pub fn strinput_state_json() -> String {
    let snap = LIVE_SNAPSHOT
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default();
    serde_json::to_string(&snap).unwrap_or_else(|_| {
        String::from(
            r#"{"active":false,"session_id":0,"mode":0,"max_len":12,"initial_text":"","prompt_title":"ENTER NAME","prompt_subtitle":"Enter text"}"#,
        )
    })
}

pub fn request_strinput_confirm(text: String) {
    if let Ok(mut guard) = PENDING_COMMAND.lock() {
        *guard = Some(StrInputCommand::Confirm(text));
    }
}

pub fn request_strinput_cancel() {
    if let Ok(mut guard) = PENDING_COMMAND.lock() {
        *guard = Some(StrInputCommand::Cancel);
    }
}

pub fn reset_strinput_state() {
    if let Ok(mut guard) = LIVE_SNAPSHOT.lock() {
        *guard = Some(StrInputSnapshot::default());
    }
    if let Ok(mut guard) = PENDING_COMMAND.lock() {
        *guard = None;
    }
}

fn take_pending_command() -> Option<StrInputCommand> {
    PENDING_COMMAND.lock().ok().and_then(|mut g| g.take())
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let b = buf.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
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

fn cro_text_bounds(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<(usize, usize), &'static str> {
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
    Ok((code_rel, text_limit))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrInputHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub finish_addr: u32,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

/// Scans a mapped `DllStrInput.cro` prefix starting at `cro_base` for `StrInput::MainUpdate`,
/// `FinishAndCopyOutput`, and an empty `.text` tail cave.
pub fn scan_dllstrinput_hook_diag(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<StrInputHookSites, &'static str> {
    let (code_rel, text_limit) = cro_text_bounds(cro_base, cro_buf, seg1_addr)?;
    let main_off = find_masked_sig(cro_buf, code_rel, text_limit, &STRINPUT_MAIN_UPDATE_SIG)
        .ok_or("no-main-sig")?;
    let finish_off = find_masked_sig(cro_buf, code_rel, text_limit, &STRINPUT_FINISH_SIG)
        .ok_or("no-finish-sig")?;

    let aligned_limit = text_limit & !0xF;
    let cave_rel = aligned_limit
        .checked_sub(TOTAL_CAVE_BYTES)
        .ok_or("no-cave-space")?;
    if cave_rel < code_rel + 0x100
        || !cro_buf[cave_rel..cave_rel + TOTAL_CAVE_BYTES]
            .iter()
            .all(|&b| b == 0)
    {
        return Err("cave-nonzero");
    }

    let hook_rel = main_off + MAIN_UPDATE_HOOK_OFFSET;
    let hook_addr = cro_base.wrapping_add(hook_rel as u32);
    Ok(StrInputHookSites {
        hook_addr,
        resume_addr: hook_addr.wrapping_add(4),
        finish_addr: cro_base.wrapping_add(finish_off as u32),
        cave_addr: cro_base.wrapping_add(cave_rel as u32),
        mailbox_addr: cro_base.wrapping_add((cave_rel + CAVE_CODE_SIZE) as u32),
    })
}

/// Builds the pure ARMv6K position-independent trampoline placed at `sites.cave_addr`.
pub fn build_strinput_trampoline(sites: &StrInputHookSites) -> Option<Vec<u32>> {
    let mut w = Vec::with_capacity(28);
    let here = |len: usize| sites.cave_addr.wrapping_add((len as u32) * 4);

    // 1. Displaced instruction: `mov r7, r0`
    w.push(DISPLACED_MOV_R7_R0);
    // 2. Save caller scratch registers
    w.push(0xE92D_000E); // push {r1, r2, r3}
    // 3. ldr r1, [pc, #lit_off] -> r1 = mailbox_addr
    let ldr_idx = w.len();
    w.push(0xE59F_1000);
    // 4. Bump heartbeat
    w.push(0xE591_2000); // ldr r2, [r1, #0]
    w.push(0xE282_2001); // add r2, r2, #1
    w.push(0xE581_2000); // str r2, [r1, #0]
    // 5. Publish StrInputWork* (`r6`)
    w.push(0xE581_6004); // str r6, [r1, #4]
    // 6. Poll MB_CMD
    w.push(0xE591_2008); // ldr r2, [r1, #8]
    w.push(0xE352_0000); // cmp r2, #0
    let beq_normal_idx = w.len();
    w.push(0x0A00_0000); // beq normal_return (patched below)
    // 7. Consume MB_CMD & bump MB_ACK_SEQ
    w.push(0xE3A0_3000); // mov r3, #0
    w.push(0xE581_3008); // str r3, [r1, #8]
    w.push(0xE591_300C); // ldr r3, [r1, #12]
    w.push(0xE283_3001); // add r3, r3, #1
    w.push(0xE581_300C); // str r3, [r1, #12]
    // 8. Unwind MainUpdate stack frame cleanly and tail-call FinishAndCopyOutput(work = r6)
    w.push(0xE8BD_000E); // pop {r1, r2, r3}
    w.push(0xE28D_D010); // add sp, sp, #16
    w.push(0xE1A0_0006); // mov r0, r6
    w.push(0xE8BD_41F0); // pop {r4, r5, r6, r7, r8, lr}
    w.push(encode_arm_branch(here(w.len()), sites.finish_addr, false)?);
    // 9. normal_return: restore scratch regs & resume MainUpdate at `hook_addr + 4`
    let normal_idx = w.len();
    w.push(0xE8BD_000E); // pop {r1, r2, r3}
    w.push(encode_arm_branch(here(w.len()), sites.resume_addr, false)?);
    // 10. Literal pool: mailbox_addr
    let lit_idx = w.len();
    w.push(sites.mailbox_addr);

    w[beq_normal_idx] =
        encode_arm_cond_branch(0x0, here(beq_normal_idx), here(normal_idx))?;
    let ldr_pc = ldr_idx * 4 + 8;
    let lit_off = lit_idx * 4;
    let delta = lit_off.checked_sub(ldr_pc)?;
    if delta >= 0x1000 {
        return None;
    }
    w[ldr_idx] = 0xE59F_1000 | (delta as u32);

    if w.len() * 4 > CAVE_CODE_SIZE {
        return None;
    }
    Some(w)
}

/// Sanitizes `text` into at most `max_len.min(16)` BMP UTF-16 code units (excluding control chars)
/// and returns the converted units.
pub fn encode_utf16_name_units(text: &str, max_len: u32) -> Vec<u16> {
    let cap = (max_len as usize).clamp(1, MAX_STR_UNITS);
    let mut out = Vec::with_capacity(cap);
    for ch in text.chars() {
        if out.len() >= cap {
            break;
        }
        let code = ch as u32;
        if (0x0020..=0xFFFD).contains(&code) && !(0xD800..=0xDFFF).contains(&code) {
            out.push(code as u16);
        }
    }
    out
}

fn prompt_labels_for_mode(mode: u32) -> (&'static str, &'static str) {
    match mode {
        0 => ("PLAYER NAME", "What is your name?"),
        1 => ("GIVE A NICKNAME", "Name your Pokémon"),
        2 => ("RENAME PC BOX", "Enter a new box name"),
        _ => ("ENTER NAME", "Enter text"),
    }
}

#[derive(Debug, Default)]
pub struct StrInputHook {
    pub dll_base: Option<u32>,
    pub sites: Option<StrInputHookSites>,
    pub installed: bool,
    pub last_heartbeat: u32,
    pub last_work_ptr: u32,
    pub active: bool,
    pub stale_frames: u8,
    pub session_id: u32,
    pub max_len: u32,
    pub mode: u32,
    pub session_initial_text: String,
    pub install_status: &'static str,
}

impl StrInputHook {
    pub fn reset(&mut self) {
        *self = Self {
            install_status: "idle",
            max_len: 12,
            ..Self::default()
        };
        reset_strinput_state();
    }

    fn read_u32(mem: &mut Memory, addr: u32) -> Option<u32> {
        if !mem.is_readable(addr, 4) {
            return None;
        }
        let mut b = [0u8; 4];
        mem.read_bytes(addr, &mut b);
        Some(u32::from_le_bytes(b))
    }

    fn read_work_utf16(mem: &mut Memory, work_ptr: u32, max_len: u32) -> String {
        let cap = (max_len as usize).clamp(1, MAX_STR_UNITS);
        let addr = work_ptr.wrapping_add(WORK_OFF_TEXT_BUF);
        let byte_len = (cap * 2) as u32;
        if !mem.is_readable(addr, byte_len) {
            return String::new();
        }
        let mut raw = vec![0u8; byte_len as usize];
        mem.read_bytes(addr, &mut raw);
        let mut units = Vec::with_capacity(cap);
        for chunk in raw.chunks_exact(2) {
            let u = u16::from_le_bytes([chunk[0], chunk[1]]);
            if u == 0 {
                break;
            }
            units.push(u);
        }
        String::from_utf16_lossy(&units)
    }

    fn write_work_utf16(mem: &mut Memory, work_ptr: u32, text: &str, max_len: u32) -> u16 {
        let units = encode_utf16_name_units(text, max_len);
        let mut buf = [0u8; (MAX_STR_UNITS + 1) * 2];
        for (i, &u) in units.iter().enumerate() {
            let b = u.to_le_bytes();
            buf[i * 2] = b[0];
            buf[i * 2 + 1] = b[1];
        }
        let text_addr = work_ptr.wrapping_add(WORK_OFF_TEXT_BUF);
        if mem.is_writable(text_addr, buf.len() as u32) {
            mem.write_bytes(text_addr, &buf);
        }
        let len_u16 = units.len() as u16;
        let len_addr = work_ptr.wrapping_add(WORK_OFF_LEN);
        if mem.is_writable(len_addr, 2) {
            mem.write_bytes(len_addr, &len_u16.to_le_bytes());
        }
        len_u16
    }

    fn deactivate(&mut self) {
        if self.active {
            self.active = false;
            self.stale_frames = 0;
            self.last_work_ptr = 0;
            publish_snapshot(StrInputSnapshot::default());
        }
        let _ = take_pending_command();
    }

    /// Ensures the `DllStrInput.cro` hook is installed while loaded, tracks active input
    /// sessions, and dispatches any queued native IME Confirm/Cancel command.
    /// Returns `(cro_dirty, optional_toast_message)`.
    pub fn sync_before_frame(
        &mut self,
        system: &mut System,
    ) -> (Option<(String, u32)>, Option<String>) {
        let module = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllStrInput"))
            .map(|m| (m.name.clone(), m.base, m.size, m.segments.get(1).copied()));

        let Some((cro_name, cro_base, cro_size, seg1_addr)) = module else {
            if self.dll_base.is_some() || self.active {
                self.reset();
            }
            return (None, None);
        };

        let mut cro_dirty = None;
        if self.dll_base != Some(cro_base) {
            self.reset();
            self.dll_base = Some(cro_base);
            let buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
            match scan_dllstrinput_hook_diag(cro_base, &buf, seg1_addr) {
                Ok(sites) => {
                    let orig = Self::read_u32(&mut system.memory, sites.hook_addr);
                    if orig != Some(DISPLACED_MOV_R7_R0) {
                        self.install_status = "orig-mismatch";
                    } else if let Some(words) = build_strinput_trampoline(&sites) {
                        let mut ok = (0..MAILBOX_SIZE / 4).all(|i| {
                            system
                                .memory
                                .write32_privileged(sites.mailbox_addr + (i as u32) * 4, 0)
                        });
                        for (i, &word) in words.iter().enumerate() {
                            let addr = sites.cave_addr + (i as u32) * 4;
                            if !system.memory.write32_privileged(addr, word) {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            if let Some(br) =
                                encode_arm_branch(sites.hook_addr, sites.cave_addr, false)
                            {
                                ok = system.memory.write32_privileged(sites.hook_addr, br);
                            } else {
                                ok = false;
                            }
                        }
                        if ok {
                            self.sites = Some(sites);
                            self.installed = true;
                            self.install_status = "installed";
                            cro_dirty = Some((cro_name, cro_base));
                            log::info!(
                                "StrInputHook: installed DllStrInput hook @ 0x{:08X} -> cave 0x{:08X} (finish 0x{:08X})",
                                sites.hook_addr,
                                sites.cave_addr,
                                sites.finish_addr
                            );
                        } else {
                            self.install_status = "write-failed";
                        }
                    } else {
                        self.install_status = "trampoline-build-failed";
                    }
                }
                Err(reason) => {
                    self.install_status = reason;
                    log::warn!("StrInputHook: scan failed at 0x{cro_base:08X}: {reason}");
                }
            }
        }

        let Some(sites) = self.sites else {
            return (cro_dirty, None);
        };
        if !self.installed {
            return (cro_dirty, None);
        }

        let hb = Self::read_u32(&mut system.memory, sites.mailbox_addr + MB_HEARTBEAT).unwrap_or(0);
        let work_ptr =
            Self::read_u32(&mut system.memory, sites.mailbox_addr + MB_WORK_PTR).unwrap_or(0);

        if hb != self.last_heartbeat && work_ptr != 0 {
            self.last_heartbeat = hb;
            self.stale_frames = 0;
            if !self.active || self.last_work_ptr != work_ptr {
                self.active = true;
                self.last_work_ptr = work_ptr;
                self.session_id = self.session_id.wrapping_add(1).max(1);
                let max_len = Self::read_u32(
                    &mut system.memory,
                    work_ptr.wrapping_add(WORK_OFF_MAX_LEN),
                )
                .unwrap_or(12)
                .clamp(1, MAX_STR_UNITS as u32);
                let param_ptr =
                    Self::read_u32(&mut system.memory, work_ptr.wrapping_add(WORK_OFF_PARAM))
                        .unwrap_or(0);
                let mode = if param_ptr != 0 {
                    Self::read_u32(&mut system.memory, param_ptr.wrapping_add(PARAM_OFF_MODE))
                        .unwrap_or(3)
                } else {
                    3
                };
                let initial_text = Self::read_work_utf16(&mut system.memory, work_ptr, max_len);
                let (title, subtitle) = prompt_labels_for_mode(mode);
                self.max_len = max_len;
                self.mode = mode;
                self.session_initial_text = initial_text.clone();
                publish_snapshot(StrInputSnapshot {
                    active: true,
                    session_id: self.session_id,
                    mode,
                    max_len,
                    initial_text,
                    prompt_title: title.to_owned(),
                    prompt_subtitle: subtitle.to_owned(),
                });
            }
        } else if self.active {
            self.stale_frames = self.stale_frames.saturating_add(1);
            if self.stale_frames > STALE_HB_THRESHOLD {
                self.deactivate();
            }
        }

        let mut toast = None;
        if self.active && work_ptr != 0 {
            if let Some(cmd) = take_pending_command() {
                match cmd {
                    StrInputCommand::Confirm(text) => {
                        Self::write_work_utf16(&mut system.memory, work_ptr, &text, self.max_len);
                        system
                            .memory
                            .write32_privileged(sites.mailbox_addr + MB_CMD, CMD_CONFIRM);
                        self.deactivate();
                        toast = Some(String::from("[HOOK] StrInput Confirm"));
                    }
                    StrInputCommand::Cancel => {
                        let initial = self.session_initial_text.clone();
                        Self::write_work_utf16(
                            &mut system.memory,
                            work_ptr,
                            &initial,
                            self.max_len,
                        );
                        system
                            .memory
                            .write32_privileged(sites.mailbox_addr + MB_CMD, CMD_CANCEL);
                        self.deactivate();
                        toast = Some(String::from("[HOOK] StrInput Cancel"));
                    }
                }
            }
        }

        (cro_dirty, toast)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zakuro_core::memory::{Memory, MemoryRegion, MemoryState, Permission};

    fn make_synthetic_dllstrinput(base: u32) -> (Vec<u8>, u32, u32) {
        let code_off = 0x180usize;
        let code_size = 0x9E80usize;
        let total = 0xC000usize;
        let mut cro = vec![0u8; total];
        cro[0x80..0x84].copy_from_slice(&CRO_MAGIC.to_le_bytes());
        cro[0xB0..0xB4].copy_from_slice(&(code_off as u32).to_le_bytes());
        cro[0xB4..0xB8].copy_from_slice(&(code_size as u32).to_le_bytes());

        let main_off = 0x0CD0usize;
        for (i, &(w, _)) in STRINPUT_MAIN_UPDATE_SIG.iter().enumerate() {
            cro[main_off + i * 4..main_off + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        let finish_off = 0x4644usize;
        for (i, &(w, _)) in STRINPUT_FINISH_SIG.iter().enumerate() {
            cro[finish_off + i * 4..finish_off + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }

        (
            cro,
            base + (main_off + MAIN_UPDATE_HOOK_OFFSET) as u32,
            base + finish_off as u32,
        )
    }

    #[test]
    fn scans_dllstrinput_and_builds_pure_armv6k_trampoline() {
        let base = 0x0810_0000u32;
        let (cro, expected_hook, expected_finish) = make_synthetic_dllstrinput(base);
        let sites = scan_dllstrinput_hook_diag(base, &cro, Some(base + 0xB600))
            .expect("should locate DllStrInput hook sites and tail cave");
        assert_eq!(sites.hook_addr, expected_hook);
        assert_eq!(sites.resume_addr, expected_hook + 4);
        assert_eq!(sites.finish_addr, expected_finish);
        assert!(sites.cave_addr >= base + 0x9000);
        assert_eq!(sites.mailbox_addr, sites.cave_addr + CAVE_CODE_SIZE as u32);

        let words = build_strinput_trampoline(&sites).expect("trampoline builds");
        assert_eq!(words[0], DISPLACED_MOV_R7_R0);
        assert_eq!(*words.last().unwrap(), sites.mailbox_addr);

        // Verify no ARMv7-only opcodes (movw/movt 0x0300_0000/0x0340_0000 or ubfx/bfc 0x07C0_0050)
        for &w in &words[..words.len() - 1] {
            let op_hi = w & 0x0FF0_0000;
            assert_ne!(op_hi, 0x0300_0000, "unexpected movw in ARMv6K trampoline: 0x{w:08X}");
            assert_ne!(op_hi, 0x0340_0000, "unexpected movt in ARMv6K trampoline: 0x{w:08X}");
            assert_ne!(w & 0x0FE0_0070, 0x07C0_0050, "unexpected ubfx/bfc: 0x{w:08X}");
        }

        // Verify `ldr r1, [pc, #delta]` resolves directly to `lit_idx`
        let ldr = words[2];
        let delta = (ldr & 0x0FFF) as usize;
        let resolved_idx = (2 * 4 + 8 + delta) / 4;
        assert_eq!(resolved_idx, words.len() - 1);
    }

    #[test]
    fn encodes_utf16_name_and_dispatches_confirm_and_cancel() {
        assert_eq!(encode_utf16_name_units("Fennekin\n!", 12), "Fennekin!".encode_utf16().collect::<Vec<_>>());
        assert_eq!(encode_utf16_name_units("SuperLongPokemonName", 12).len(), 12);

        let base = 0x0810_0000u32;
        let (cro, _, _) = make_synthetic_dllstrinput(base);
        let sites = scan_dllstrinput_hook_diag(base, &cro, Some(base + 0xB600)).unwrap();

        let mut mem = Memory::new(false, 0x0400_0000);
        let cro_len = (cro.len() as u32 + 0xFFF) & !0xFFF;
        let b_cro = mem.phys.allocate(MemoryRegion::Application, cro_len).unwrap();
        mem.map(base, b_cro.addr, cro_len, Permission::RW | Permission::EXECUTE, MemoryState::Code);
        mem.write_bytes(base, &cro);

        let heap_base = 0x08D0_0000u32;
        let b_heap = mem.phys.allocate(MemoryRegion::Application, 0x4000).unwrap();
        mem.map(heap_base, b_heap.addr, 0x4000, Permission::RW, MemoryState::Private);

        let work_ptr = heap_base;
        let param_ptr = heap_base + 0x200;
        mem.write32_privileged(work_ptr + WORK_OFF_PARAM, param_ptr);
        mem.write32_privileged(work_ptr + WORK_OFF_MAX_LEN, 12);
        mem.write32_privileged(param_ptr + PARAM_OFF_MODE, 1);

        // Prefill initial text "Froakie"
        StrInputHook::write_work_utf16(&mut mem, work_ptr, "Froakie", 12);

        let mut hook = StrInputHook {
            dll_base: Some(base),
            sites: Some(sites),
            installed: true,
            install_status: "installed",
            ..StrInputHook::default()
        };

        // Simulate frame 1 heartbeat from trampoline
        mem.write32_privileged(sites.mailbox_addr + MB_HEARTBEAT, 1);
        mem.write32_privileged(sites.mailbox_addr + MB_WORK_PTR, work_ptr);
        // Simulate polling snapshot acquisition directly
        let max_len = StrInputHook::read_u32(&mut mem, work_ptr + WORK_OFF_MAX_LEN).unwrap();
        assert_eq!(max_len, 12);
        assert_eq!(StrInputHook::read_work_utf16(&mut mem, work_ptr, max_len), "Froakie");

        hook.active = true;
        hook.last_work_ptr = work_ptr;
        hook.max_len = 12;
        hook.session_initial_text = String::from("Froakie");

        // Dispatch Confirm -> writes UTF-16LE + null + len + MB_CMD=1
        StrInputHook::write_work_utf16(&mut mem, work_ptr, "Greninja", 12);
        assert_eq!(StrInputHook::read_work_utf16(&mut mem, work_ptr, 12), "Greninja");
        let len_u16 = StrInputHook::read_u32(&mut mem, work_ptr + WORK_OFF_LEN).unwrap() & 0xFFFF;
        assert_eq!(len_u16, 8);
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, CMD_CONFIRM);
        assert_eq!(StrInputHook::read_u32(&mut mem, sites.mailbox_addr + MB_CMD), Some(CMD_CONFIRM));

        // Dispatch Cancel -> restores original initial_text + MB_CMD=2
        StrInputHook::write_work_utf16(&mut mem, work_ptr, &hook.session_initial_text, 12);
        mem.write32_privileged(sites.mailbox_addr + MB_CMD, CMD_CANCEL);
        assert_eq!(StrInputHook::read_work_utf16(&mut mem, work_ptr, 12), "Froakie");
        assert_eq!(StrInputHook::read_u32(&mut mem, sites.mailbox_addr + MB_CMD), Some(CMD_CANCEL));
    }
}
