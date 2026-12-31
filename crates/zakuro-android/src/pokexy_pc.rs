//! Live Portable PC Box Access ("PC Anywhere") over XY RAM (`0x08C861C8` v1.5 / `ram_delta` v1.0).
//! Operates strictly on checksum-validated encrypted `PK6` records and recalculates `+0x158` live stats
//! when swapping a Box Pokémon into an active Party slot.

use crate::pokexy_dex::{species_base_stats, species_growth_rate};
use crate::pokexy_live::{
    addr_with_delta, live_ram_delta, locate_live_poke_party_in_mem, refresh_party_only,
    STRIDE_PARTY_RAM,
};
use crate::pokexy_save::{
    self, build_empty_live_party_buffers, build_live_party_slot_from_stored, LIVE_PARTY_SLOT_LEN,
    LIVE_STATS_LEN, LIVE_STATS_OFFSET, SIZE_6STORED,
};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, RwLock};
use zakuro_core::memory::Memory;

pub const PC_BOXES_BASE_V15: u32 = 0x08C8_61C8;
pub const PARTY_BASE_V15: u32 = 0x08CE_1CF8;
pub const BOX_COUNT: usize = 31;
pub const BOX_SLOTS: usize = 30;
pub const BOX_STRIDE: usize = BOX_SLOTS * SIZE_6STORED; // 6960 bytes

static LIVE_PC_BOX: RwLock<Option<PcBoxSnapshot>> = RwLock::new(None);
static PENDING_CMDS: Mutex<VecDeque<PcCommand>> = Mutex::new(VecDeque::new());
static LAST_TOAST_SEQ: AtomicU32 = AtomicU32::new(0);
static LAST_TOAST_MSG: RwLock<String> = RwLock::new(String::new());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PcCommand {
    RefreshBox(usize),
    SwapPartyWithBox {
        party_slot: usize,
        box_index: usize,
        box_slot: usize,
    },
    MoveBoxSlot {
        src_box: usize,
        src_slot: usize,
        dst_box: usize,
        dst_slot: usize,
    },
    ReleaseBoxSlot {
        box_index: usize,
        box_slot: usize,
    },
    ReleasePartySlot {
        party_slot: usize,
        active_box: usize,
    },
    SortBoxes {
        scope_box: Option<usize>,
        active_box: usize,
        mode: u8,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PcSlotSummary {
    pub slot: usize,
    pub species: u16,
    pub form: u8,
    pub gender: u8,
    pub nickname: String,
    pub level: u8,
    pub held_item: u16,
    pub ability: u8,
    pub is_shiny: bool,
    pub is_egg: bool,
    pub nature: u8,
    pub ivs: [u8; 6],
    pub moves: [u16; 4],
}

#[derive(Debug, Clone, Serialize)]
pub struct PcBoxSnapshot {
    pub box_index: usize,
    pub box_count: usize,
    pub in_battle: bool,
    pub safe_to_edit: bool,
    pub slots: Vec<Option<PcSlotSummary>>,
    pub occupied_counts: Vec<u8>,
    pub last_toast: String,
    pub last_toast_seq: u32,
}

pub fn clear() {
    PENDING_CMDS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *LIVE_PC_BOX.write().unwrap_or_else(|e| e.into_inner()) = None;
    LAST_TOAST_SEQ.store(0, Ordering::Release);
    LAST_TOAST_MSG.write().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn live_pc_box_json() -> String {
    let guard = LIVE_PC_BOX.read().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(snap) => serde_json::to_string(snap).unwrap_or_else(|_| "{}".to_owned()),
        None => serde_json::json!({
            "box_index": 0,
            "box_count": BOX_COUNT,
            "in_battle": false,
            "safe_to_edit": false,
            "slots": [],
            "occupied_counts": [],
            "last_toast": LAST_TOAST_MSG.read().unwrap_or_else(|e| e.into_inner()).as_str(),
            "last_toast_seq": LAST_TOAST_SEQ.load(Ordering::Acquire),
        })
        .to_string(),
    }
}

pub fn request_box(box_index: usize) {
    let clamped = box_index.min(BOX_COUNT - 1);
    let mut q = PENDING_CMDS.lock().unwrap_or_else(|e| e.into_inner());
    let req = PcCommand::RefreshBox(clamped);
    if q.back() != Some(&req) {
        q.push_back(req);
    }
}

pub fn request_swap_party(party_slot: usize, box_index: usize, box_slot: usize) {
    PENDING_CMDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(PcCommand::SwapPartyWithBox {
            party_slot,
            box_index,
            box_slot,
        });
}

pub fn request_move_slot(src_box: usize, src_slot: usize, dst_box: usize, dst_slot: usize) {
    PENDING_CMDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(PcCommand::MoveBoxSlot {
            src_box,
            src_slot,
            dst_box,
            dst_slot,
        });
}

pub fn request_release_box_slot(box_index: usize, box_slot: usize) {
    PENDING_CMDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(PcCommand::ReleaseBoxSlot {
            box_index,
            box_slot,
        });
}

pub fn request_release_party_slot(party_slot: usize, active_box: usize) {
    PENDING_CMDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(PcCommand::ReleasePartySlot {
            party_slot,
            active_box: active_box.min(BOX_COUNT - 1),
        });
}

pub fn request_sort_pc(scope_box: Option<usize>, active_box: usize, mode: u8) {
    let clamped_active = active_box.min(BOX_COUNT - 1);
    let clamped_scope = scope_box.map(|b| b.min(BOX_COUNT - 1));
    PENDING_CMDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(PcCommand::SortBoxes {
            scope_box: clamped_scope,
            active_box: clamped_active,
            mode,
        });
}

/// Losslessly compacts & sorts `slot_count` consecutive 232-byte `PK6` slots in RAM.
/// Aborts without mutating if any non-zero slot fails checksum/PK6 validation.
pub fn sort_box_slice(raw: &mut [u8], slot_count: usize, mode: u8) -> Result<usize, String> {
    let needed = slot_count * SIZE_6STORED;
    if raw.len() < needed {
        return Err("PC Box buffer truncated".to_owned());
    }
    #[derive(Clone)]
    struct SortEntry {
        raw_pk6: [u8; SIZE_6STORED],
        species: u16,
        form: u8,
        level: u8,
        exp: u32,
        is_shiny: bool,
        is_egg: bool,
        orig_idx: usize,
    }

    let mut entries = Vec::new();
    for idx in 0..slot_count {
        let start = idx * SIZE_6STORED;
        let slice = &raw[start..start + SIZE_6STORED];
        if box_slot_is_cleanly_empty(slice) {
            continue;
        }
        let parsed = pokexy_save::parse_live_ram_party_slot(idx + 1, slice)
            .ok_or_else(|| format!("aborted Box sort: slot {idx} failed PK6 integrity check"))?;
        let mut verbatim = [0u8; SIZE_6STORED];
        verbatim.copy_from_slice(slice);
        entries.push(SortEntry {
            raw_pk6: verbatim,
            species: parsed.species,
            form: parsed.form,
            level: parsed.level,
            exp: parsed.exp,
            is_shiny: parsed.is_shiny,
            is_egg: parsed.is_egg,
            orig_idx: idx,
        });
    }

    match mode {
        0 => entries.sort_by_key(|e| {
            (
                e.is_egg,
                e.species,
                e.form,
                std::cmp::Reverse(e.level),
                std::cmp::Reverse(e.exp),
                e.orig_idx,
            )
        }),
        1 => entries.sort_by_key(|e| {
            (
                e.is_egg,
                std::cmp::Reverse(e.level),
                std::cmp::Reverse(e.exp),
                e.species,
                e.orig_idx,
            )
        }),
        2 => entries.sort_by_key(|e| {
            (
                !e.is_shiny,
                e.is_egg,
                e.species,
                std::cmp::Reverse(e.level),
                e.orig_idx,
            )
        }),
        _ => {} // compact gaps only, preserve original order
    }

    let (empty_core, _) = build_empty_live_party_buffers();
    let total = entries.len();
    for i in 0..slot_count {
        let start = i * SIZE_6STORED;
        if let Some(entry) = entries.get(i) {
            raw[start..start + SIZE_6STORED].copy_from_slice(&entry.raw_pk6);
        } else {
            raw[start..start + SIZE_6STORED].copy_from_slice(&empty_core);
        }
    }
    Ok(total)
}

fn summarize_box_slot(slot: usize, raw: &[u8]) -> Option<PcSlotSummary> {
    let m = pokexy_save::parse_live_ram_party_slot(slot + 1, raw)?;
    Some(PcSlotSummary {
        slot,
        species: m.species,
        form: m.form,
        gender: m.gender,
        nickname: m.nickname,
        level: m.level,
        held_item: m.held_item,
        ability: m.ability,
        is_shiny: m.is_shiny,
        is_egg: m.is_egg,
        nature: m.nature,
        ivs: m.ivs,
        moves: m.moves,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartyBoxTransferResult {
    Swapped { outgoing: String, incoming: String },
    Deposited { name: String, new_party_count: usize },
    Withdrawn { name: String, new_party_count: usize },
}

fn parse_party_pair(
    idx: usize,
    pair: &([u8; SIZE_6STORED], [u8; LIVE_STATS_LEN]),
) -> Option<pokexy_save::PartyMonSummary> {
    let mut combined = [0u8; LIVE_PARTY_SLOT_LEN];
    combined[..SIZE_6STORED].copy_from_slice(&pair.0);
    combined[LIVE_STATS_OFFSET..LIVE_PARTY_SLOT_LEN].copy_from_slice(&pair.1);
    pokexy_save::parse_live_ram_party_slot(idx + 1, &combined)
}

fn build_pair_from_stored(
    stored: &[u8],
    species: u16,
) -> Result<([u8; SIZE_6STORED], [u8; LIVE_STATS_LEN]), String> {
    let base_stats = species_base_stats(species);
    let growth = species_growth_rate(species);
    let mut combined = [0u8; LIVE_PARTY_SLOT_LEN];
    build_live_party_slot_from_stored(stored, base_stats, growth, &mut combined)?;
    let mut core = [0u8; SIZE_6STORED];
    let mut calc = [0u8; LIVE_STATS_LEN];
    core.copy_from_slice(&combined[..SIZE_6STORED]);
    calc.copy_from_slice(&combined[LIVE_STATS_OFFSET..LIVE_PARTY_SLOT_LEN]);
    Ok((core, calc))
}

fn box_slot_is_cleanly_empty(box_slot_buf: &[u8]) -> bool {
    if box_slot_buf.len() != SIZE_6STORED {
        return false;
    }
    if box_slot_buf.iter().all(|&b| b == 0) || box_slot_buf.iter().all(|&b| b == 0xFF) {
        return true;
    }
    let (empty_core, _) = build_empty_live_party_buffers();
    if box_slot_buf == empty_core {
        return true;
    }
    let mut dec = [0u8; SIZE_6STORED];
    dec.copy_from_slice(box_slot_buf);
    pokexy_save::pk6_decrypt_if_needed(&mut dec);
    if u16::from_le_bytes([dec[0x08], dec[0x09]]) == 0 {
        return true;
    }
    if !pokexy_save::pk6_is_encrypted(box_slot_buf) {
        let mut forced = [0u8; SIZE_6STORED];
        forced.copy_from_slice(box_slot_buf);
        pokexy_save::pk6_force_decrypt(&mut forced);
        if u16::from_le_bytes([forced[0x08], forced[0x09]]) == 0 {
            return true;
        }
    }
    false
}

pub fn first_non_egg_party_idx(
    party_slots: &[([u8; SIZE_6STORED], [u8; LIVE_STATS_LEN]); 6],
    party_count: usize,
) -> u8 {
    for (i, pair) in party_slots.iter().take(party_count.min(6)).enumerate() {
        if parse_party_pair(i, pair).is_some_and(|m| !m.is_egg) {
            return i as u8;
        }
    }
    0
}

/// Pure buffer-level transfer supporting:
/// 1) Occupied Party <-> Occupied Box (Swap)
/// 2) Occupied Party -> Empty Box (Deposit, compacting remaining party slots left)
/// 3) Occupied Box -> Empty Party (Withdraw into `party_slots[party_count]`)
pub fn transfer_party_and_box_slot(
    party_slots: &mut [([u8; SIZE_6STORED], [u8; LIVE_STATS_LEN]); 6],
    party_count: &mut usize,
    party_idx: usize,
    box_slot_buf: &mut [u8],
) -> Result<PartyBoxTransferResult, String> {
    if party_idx >= 6 || *party_count > 6 || box_slot_buf.len() != SIZE_6STORED {
        return Err("Invalid party or box slot index".to_owned());
    }
    let outgoing = if party_idx < *party_count {
        Some(
            parse_party_pair(party_idx, &party_slots[party_idx])
                .ok_or_else(|| "Selected party slot is empty or invalid".to_owned())?,
        )
    } else {
        None
    };
    let incoming = if box_slot_is_cleanly_empty(box_slot_buf) {
        None
    } else {
        Some(
            pokexy_save::parse_live_ram_party_slot(1, box_slot_buf).ok_or_else(|| {
                log::warn!(
                    "PC transfer: rejected non-empty box slot head={:02X?}",
                    &box_slot_buf[..16]
                );
                "Selected PC slot is invalid or corrupted".to_owned()
            })?,
        )
    };

    let has_other_conscious = |slots: &[([u8; SIZE_6STORED], [u8; LIVE_STATS_LEN]); 6],
                               cnt: usize,
                               skip: usize|
     -> bool {
        (0..cnt).any(|i| {
            i != skip
                && parse_party_pair(i, &slots[i]).is_some_and(|m| !m.is_egg && m.hp > 0)
        })
    };

    match (outgoing, incoming) {
        (Some(out_mon), Some(in_mon)) => {
            if !out_mon.is_egg
                && out_mon.hp > 0
                && in_mon.is_egg
                && !has_other_conscious(party_slots, *party_count, party_idx)
            {
                return Err("Cannot swap out your last conscious Pokémon for an Egg".to_owned());
            }
            let out_stored = party_slots[party_idx].0;
            let in_pair = build_pair_from_stored(box_slot_buf, in_mon.species)?;
            party_slots[party_idx] = in_pair;
            box_slot_buf.copy_from_slice(&out_stored);
            Ok(PartyBoxTransferResult::Swapped {
                outgoing: out_mon.nickname,
                incoming: in_mon.nickname,
            })
        }
        (Some(out_mon), None) => {
            if *party_count <= 1 {
                return Err("Cannot deposit your last Pokémon".to_owned());
            }
            if !out_mon.is_egg
                && out_mon.hp > 0
                && !has_other_conscious(party_slots, *party_count, party_idx)
            {
                return Err("Cannot deposit your last conscious Pokémon".to_owned());
            }
            box_slot_buf.copy_from_slice(&party_slots[party_idx].0);
            for i in party_idx..(*party_count - 1) {
                party_slots[i] = party_slots[i + 1];
            }
            *party_count -= 1;
            party_slots[*party_count] = build_empty_live_party_buffers();
            Ok(PartyBoxTransferResult::Deposited {
                name: out_mon.nickname,
                new_party_count: *party_count,
            })
        }
        (None, Some(in_mon)) => {
            if *party_count >= 6 {
                return Err("Your Party is full (6/6)".to_owned());
            }
            let dst = *party_count;
            let in_pair = build_pair_from_stored(box_slot_buf, in_mon.species)?;
            party_slots[dst] = in_pair;
            let (empty_core, _) = build_empty_live_party_buffers();
            box_slot_buf.copy_from_slice(&empty_core);
            *party_count += 1;
            Ok(PartyBoxTransferResult::Withdrawn {
                name: in_mon.nickname,
                new_party_count: *party_count,
            })
        }
        (None, None) => Err("Select a Pokémon to move, swap, deposit, or withdraw".to_owned()),
    }
}

/// Pure buffer-level swap between a `0x174`-byte live party slot and a `232`-byte box slot.
pub fn swap_party_and_box_slot(
    party_slots: &mut [Vec<u8>],
    party_idx: usize,
    box_slot_buf: &mut [u8],
) -> Result<(String, String), String> {
    if party_idx >= party_slots.len() || box_slot_buf.len() != SIZE_6STORED {
        return Err("Invalid party or box slot index".to_owned());
    }
    let outgoing = pokexy_save::parse_live_ram_party_slot(party_idx + 1, &party_slots[party_idx])
        .ok_or_else(|| "Selected party slot is empty or invalid".to_owned())?;
    let incoming = pokexy_save::parse_live_ram_party_slot(1, box_slot_buf)
        .ok_or_else(|| "Selected PC slot is empty or invalid".to_owned())?;

    // Guardrail: never leave the active party without at least 1 conscious non-Egg Pokémon.
    if !outgoing.is_egg && outgoing.hp > 0 && incoming.is_egg {
        let mut other_conscious = 0usize;
        for (i, slot_bytes) in party_slots.iter().enumerate() {
            if i == party_idx {
                continue;
            }
            if let Some(m) = pokexy_save::parse_live_ram_party_slot(i + 1, slot_bytes) {
                if !m.is_egg && m.hp > 0 {
                    other_conscious += 1;
                }
            }
        }
        if other_conscious == 0 {
            return Err("Cannot swap out your last conscious Pokémon for an Egg".to_owned());
        }
    }

    let mut out_stored = [0u8; SIZE_6STORED];
    out_stored.copy_from_slice(&party_slots[party_idx][..SIZE_6STORED]);
    let in_stored = box_slot_buf.to_vec();

    let base_stats = species_base_stats(incoming.species);
    let growth = species_growth_rate(incoming.species);
    build_live_party_slot_from_stored(&in_stored, base_stats, growth, &mut party_slots[party_idx])?;
    box_slot_buf.copy_from_slice(&out_stored);

    Ok((outgoing.nickname, incoming.nickname))
}

/// Validates and releases a single occupied `232`-byte PC Box slot, returning its nickname.
pub fn release_box_slot_buf(box_slot_buf: &mut [u8]) -> Result<String, String> {
    if box_slot_buf.len() != SIZE_6STORED {
        return Err("Invalid PC Box slot buffer".to_owned());
    }
    if box_slot_is_cleanly_empty(box_slot_buf) {
        return Err("Selected PC slot is empty".to_owned());
    }
    let mon = pokexy_save::parse_live_ram_party_slot(1, box_slot_buf)
        .ok_or_else(|| "Selected PC slot is invalid or corrupted".to_owned())?;
    if mon.is_egg {
        return Err("Eggs cannot be released".to_owned());
    }
    let (empty_core, _) = build_empty_live_party_buffers();
    box_slot_buf.copy_from_slice(&empty_core);
    Ok(mon.nickname)
}

/// Validates and releases an active Party slot, compacting remaining members left.
pub fn release_party_slot_buf(
    party_slots: &mut [([u8; SIZE_6STORED], [u8; LIVE_STATS_LEN]); 6],
    party_count: &mut usize,
    party_idx: usize,
) -> Result<String, String> {
    if party_idx >= *party_count || *party_count > 6 {
        return Err("Selected party slot is empty or invalid".to_owned());
    }
    let out_mon = parse_party_pair(party_idx, &party_slots[party_idx])
        .ok_or_else(|| "Selected party slot is empty or invalid".to_owned())?;
    if out_mon.is_egg {
        return Err("Eggs cannot be released".to_owned());
    }
    if *party_count <= 1 {
        return Err("Cannot release your last Pokémon".to_owned());
    }
    let has_other_conscious = (0..*party_count).any(|i| {
        i != party_idx
            && parse_party_pair(i, &party_slots[i]).is_some_and(|m| !m.is_egg && m.hp > 0)
    });
    if !has_other_conscious {
        return Err("Cannot release your last conscious Pokémon".to_owned());
    }
    for i in party_idx..(*party_count - 1) {
        party_slots[i] = party_slots[i + 1];
    }
    *party_count -= 1;
    party_slots[*party_count] = build_empty_live_party_buffers();
    Ok(out_mon.nickname)
}

fn read_box_snapshot(
    mem: &mut Memory,
    box_index: usize,
    in_battle: bool,
    zone_id: i32,
) -> Option<PcBoxSnapshot> {
    let delta = live_ram_delta();
    let base = addr_with_delta(PC_BOXES_BASE_V15, delta);
    let total_bytes = (BOX_COUNT * BOX_STRIDE) as u32;
    if !mem.is_readable(base, total_bytes) {
        return None;
    }

    let mut occupied_counts = Vec::with_capacity(BOX_COUNT);
    let mut slot_buf = [0u8; SIZE_6STORED];
    let mut slots = Vec::with_capacity(BOX_SLOTS);

    for b in 0..BOX_COUNT {
        let mut cnt = 0u8;
        for s in 0..BOX_SLOTS {
            let addr = base.wrapping_add((b * BOX_STRIDE + s * SIZE_6STORED) as u32);
            mem.read_bytes(addr, &mut slot_buf);
            let parsed = summarize_box_slot(s, &slot_buf);
            if parsed.is_some() {
                cnt += 1;
            }
            if b == box_index {
                slots.push(parsed);
            }
        }
        occupied_counts.push(cnt);
    }

    Some(PcBoxSnapshot {
        box_index,
        box_count: BOX_COUNT,
        in_battle,
        safe_to_edit: !in_battle && zone_id >= 0,
        slots,
        occupied_counts,
        last_toast: LAST_TOAST_MSG.read().unwrap_or_else(|e| e.into_inner()).clone(),
        last_toast_seq: LAST_TOAST_SEQ.load(Ordering::Acquire),
    })
}

pub fn has_pending_command() -> bool {
    !PENDING_CMDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
}

/// Processes all queued PC Box inspections, party-box transfers, or box-slot moves in FIFO order.
pub fn process_pc_commands(mem: &mut Memory, in_battle: bool, zone_id: i32) -> Option<String> {
    let cmds: Vec<PcCommand> = PENDING_CMDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain(..)
        .collect();
    if cmds.is_empty() {
        return None;
    }
    let mut last_msg = None;
    for cmd in cmds {
        if let Some(msg) = execute_pc_command(mem, cmd, in_battle, zone_id) {
            let seq = LAST_TOAST_SEQ.fetch_add(1, Ordering::AcqRel) + 1;
            *LAST_TOAST_MSG.write().unwrap_or_else(|e| e.into_inner()) = msg.clone();
            if let Ok(mut guard) = LIVE_PC_BOX.write() {
                if let Some(snap) = guard.as_mut() {
                    snap.last_toast = msg.clone();
                    snap.last_toast_seq = seq;
                }
            }
            last_msg = Some(msg);
        }
    }
    last_msg
}

fn execute_pc_command(
    mem: &mut Memory,
    cmd: PcCommand,
    in_battle: bool,
    zone_id: i32,
) -> Option<String> {
    match cmd {
        PcCommand::RefreshBox(box_index) => {
            if let Some(snap) = read_box_snapshot(mem, box_index, in_battle, zone_id) {
                *LIVE_PC_BOX.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
            }
            None
        }
        PcCommand::SwapPartyWithBox {
            party_slot,
            box_index,
            box_slot,
        } => {
            if in_battle || zone_id < 0 {
                return Some("PC Anywhere is only available in the overworld".to_owned());
            }
            if party_slot >= 6 || box_index >= BOX_COUNT || box_slot >= BOX_SLOTS {
                return Some("Invalid Party or PC Box slot".to_owned());
            }
            let delta = live_ram_delta();
            let party_base = addr_with_delta(PARTY_BASE_V15, delta);
            let box_addr = addr_with_delta(PC_BOXES_BASE_V15, delta)
                .wrapping_add((box_index * BOX_STRIDE + box_slot * SIZE_6STORED) as u32);
            if !mem.is_readable(box_addr, SIZE_6STORED as u32)
                || !mem.is_writable(box_addr, SIZE_6STORED as u32)
            {
                return Some("PC Box RAM unavailable".to_owned());
            }
            let mut box_buf = vec![0u8; SIZE_6STORED];
            mem.read_bytes(box_addr, &mut box_buf);

            if let Some(layout) = locate_live_poke_party_in_mem(mem, delta, true) {
                if !mem.is_writable(layout.party_addr.wrapping_add(0x18), 2) {
                    return Some("Party RAM unavailable".to_owned());
                }
                let mut slots = [([0u8; SIZE_6STORED], [0u8; LIVE_STATS_LEN]); 6];
                for (i, sp) in layout.slots.iter().enumerate() {
                    if !mem.is_readable(sp.core_addr, SIZE_6STORED as u32)
                        || !mem.is_writable(sp.core_addr, SIZE_6STORED as u32)
                        || !mem.is_readable(sp.calc_addr, LIVE_STATS_LEN as u32)
                        || !mem.is_writable(sp.calc_addr, LIVE_STATS_LEN as u32)
                        || !mem.is_writable(sp.acc_addr.wrapping_add(0x0C), 2)
                    {
                        return Some("Party RAM unavailable".to_owned());
                    }
                    mem.read_bytes(sp.core_addr, &mut slots[i].0);
                    mem.read_bytes(sp.calc_addr, &mut slots[i].1);
                }
                let mut count = (layout.member_count as usize).min(6);
                return match transfer_party_and_box_slot(
                    &mut slots,
                    &mut count,
                    party_slot,
                    &mut box_buf,
                ) {
                    Ok(res) => {
                        for (i, sp) in layout.slots.iter().enumerate() {
                            mem.write_bytes(sp.core_addr, &slots[i].0);
                            mem.write_bytes(sp.calc_addr, &slots[i].1);
                            mem.write_bytes(sp.acc_addr.wrapping_add(0x0C), &[1, 0]);
                        }
                        let lead = first_non_egg_party_idx(&slots, count);
                        mem.write_bytes(layout.party_addr.wrapping_add(0x18), &[count as u8, lead]);
                        mem.write_bytes(box_addr, &box_buf);
                        crate::pokexy_live::mark_pc_boxes_dirty();
                        refresh_party_only(mem);
                        if let Some(snap) = read_box_snapshot(mem, box_index, in_battle, zone_id) {
                            *LIVE_PC_BOX.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
                        }
                        Some(match res {
                            PartyBoxTransferResult::Swapped { outgoing, incoming } => {
                                format!("Swapped {} ↔ {} (Box {})", outgoing, incoming, box_index + 1)
                            }
                            PartyBoxTransferResult::Deposited { name, .. } => {
                                format!("Deposited {} → Box {}", name, box_index + 1)
                            }
                            PartyBoxTransferResult::Withdrawn { name, .. } => {
                                format!("Withdrew {} to Party", name)
                            }
                        })
                    }
                    Err(msg) => Some(msg),
                };
            } else {
                log::warn!(
                    "PC transfer: locate_live_poke_party_in_mem returned None (party_base=0x{party_base:08X}, delta={delta})"
                );
            }

            if box_slot_is_cleanly_empty(&box_buf) {
                return Some(
                    "Deposit unavailable right now (party header not located)".to_owned(),
                );
            }
            let mut party_slots = Vec::with_capacity(6);
            for i in 0..6usize {
                let p_addr = party_base.wrapping_add((i as u32) * STRIDE_PARTY_RAM);
                if !mem.is_readable(p_addr, LIVE_PARTY_SLOT_LEN as u32)
                    || !mem.is_writable(p_addr, LIVE_PARTY_SLOT_LEN as u32)
                {
                    return Some("Party RAM unavailable".to_owned());
                }
                let mut buf = vec![0u8; LIVE_PARTY_SLOT_LEN];
                mem.read_bytes(p_addr, &mut buf);
                party_slots.push(buf);
            }
            if pokexy_save::parse_live_ram_party_slot(party_slot + 1, &party_slots[party_slot])
                .is_none()
            {
                return Some(
                    "Withdraw unavailable right now (party header not located)".to_owned(),
                );
            }

            match swap_party_and_box_slot(&mut party_slots, party_slot, &mut box_buf) {
                Ok((out_name, in_name)) => {
                    let p_addr = party_base.wrapping_add((party_slot as u32) * STRIDE_PARTY_RAM);
                    mem.write_bytes(p_addr, &party_slots[party_slot][..SIZE_6STORED]);
                    mem.write_bytes(
                        p_addr.wrapping_add(LIVE_STATS_OFFSET as u32),
                        &party_slots[party_slot][LIVE_STATS_OFFSET..LIVE_PARTY_SLOT_LEN],
                    );
                    mem.write_bytes(box_addr, &box_buf);
                    crate::pokexy_live::mark_pc_boxes_dirty();
                    refresh_party_only(mem);
                    if let Some(snap) = read_box_snapshot(mem, box_index, in_battle, zone_id) {
                        *LIVE_PC_BOX.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
                    }
                    Some(format!(
                        "Swapped {} ↔ {} (Box {})",
                        out_name,
                        in_name,
                        box_index + 1
                    ))
                }
                Err(msg) => Some(msg),
            }
        }
        PcCommand::MoveBoxSlot {
            src_box,
            src_slot,
            dst_box,
            dst_slot,
        } => {
            if in_battle || zone_id < 0 {
                return Some("PC Anywhere is only available in the overworld".to_owned());
            }
            if src_box >= BOX_COUNT
                || dst_box >= BOX_COUNT
                || src_slot >= BOX_SLOTS
                || dst_slot >= BOX_SLOTS
            {
                return Some("Invalid PC Box slot".to_owned());
            }
            if src_box == dst_box && src_slot == dst_slot {
                return None;
            }
            let delta = live_ram_delta();
            let base = addr_with_delta(PC_BOXES_BASE_V15, delta);
            let src_addr = base.wrapping_add((src_box * BOX_STRIDE + src_slot * SIZE_6STORED) as u32);
            let dst_addr = base.wrapping_add((dst_box * BOX_STRIDE + dst_slot * SIZE_6STORED) as u32);
            if !mem.is_readable(src_addr, SIZE_6STORED as u32)
                || !mem.is_writable(src_addr, SIZE_6STORED as u32)
                || !mem.is_readable(dst_addr, SIZE_6STORED as u32)
                || !mem.is_writable(dst_addr, SIZE_6STORED as u32)
            {
                return Some("PC Box RAM unavailable".to_owned());
            }
            let mut a = vec![0u8; SIZE_6STORED];
            let mut b = vec![0u8; SIZE_6STORED];
            mem.read_bytes(src_addr, &mut a);
            mem.read_bytes(dst_addr, &mut b);
            mem.write_bytes(src_addr, &b);
            mem.write_bytes(dst_addr, &a);
            if let Some(snap) = read_box_snapshot(mem, dst_box, in_battle, zone_id) {
                *LIVE_PC_BOX.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
            }
            Some(format!("Moved PC slot -> Box {} #{}", dst_box + 1, dst_slot + 1))
        }
        PcCommand::ReleaseBoxSlot {
            box_index,
            box_slot,
        } => {
            if in_battle || zone_id < 0 {
                return Some("Release is only available in the overworld".to_owned());
            }
            if box_index >= BOX_COUNT || box_slot >= BOX_SLOTS {
                return Some("Invalid PC Box slot".to_owned());
            }
            let delta = live_ram_delta();
            let box_addr = addr_with_delta(PC_BOXES_BASE_V15, delta)
                .wrapping_add((box_index * BOX_STRIDE + box_slot * SIZE_6STORED) as u32);
            if !mem.is_readable(box_addr, SIZE_6STORED as u32)
                || !mem.is_writable(box_addr, SIZE_6STORED as u32)
            {
                return Some("PC Box RAM unavailable".to_owned());
            }
            let mut box_buf = vec![0u8; SIZE_6STORED];
            mem.read_bytes(box_addr, &mut box_buf);
            match release_box_slot_buf(&mut box_buf) {
                Ok(name) => {
                    mem.write_bytes(box_addr, &box_buf);
                    crate::pokexy_live::mark_pc_boxes_dirty();
                    if let Some(snap) = read_box_snapshot(mem, box_index, in_battle, zone_id) {
                        *LIVE_PC_BOX.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
                    }
                    Some(format!("Released {name}. Bye-bye, {name}!"))
                }
                Err(msg) => Some(msg),
            }
        }
        PcCommand::ReleasePartySlot {
            party_slot,
            active_box,
        } => {
            if in_battle || zone_id < 0 {
                return Some("Release is only available in the overworld".to_owned());
            }
            if party_slot >= 6 {
                return Some("Invalid Party slot".to_owned());
            }
            let delta = live_ram_delta();
            let Some(layout) = locate_live_poke_party_in_mem(mem, delta, true) else {
                return Some("Release unavailable right now (party header not located)".to_owned());
            };
            if !mem.is_writable(layout.party_addr.wrapping_add(0x18), 2) {
                return Some("Party RAM unavailable".to_owned());
            }
            let mut slots = [([0u8; SIZE_6STORED], [0u8; LIVE_STATS_LEN]); 6];
            for (i, sp) in layout.slots.iter().enumerate() {
                if !mem.is_readable(sp.core_addr, SIZE_6STORED as u32)
                    || !mem.is_writable(sp.core_addr, SIZE_6STORED as u32)
                    || !mem.is_readable(sp.calc_addr, LIVE_STATS_LEN as u32)
                    || !mem.is_writable(sp.calc_addr, LIVE_STATS_LEN as u32)
                    || !mem.is_writable(sp.acc_addr.wrapping_add(0x0C), 2)
                {
                    return Some("Party RAM unavailable".to_owned());
                }
                mem.read_bytes(sp.core_addr, &mut slots[i].0);
                mem.read_bytes(sp.calc_addr, &mut slots[i].1);
            }
            let mut count = (layout.member_count as usize).min(6);
            match release_party_slot_buf(&mut slots, &mut count, party_slot) {
                Ok(name) => {
                    for (i, sp) in layout.slots.iter().enumerate() {
                        mem.write_bytes(sp.core_addr, &slots[i].0);
                        mem.write_bytes(sp.calc_addr, &slots[i].1);
                        mem.write_bytes(sp.acc_addr.wrapping_add(0x0C), &[1, 0]);
                    }
                    let lead = first_non_egg_party_idx(&slots, count);
                    mem.write_bytes(layout.party_addr.wrapping_add(0x18), &[count as u8, lead]);
                    refresh_party_only(mem);
                    if let Some(snap) = read_box_snapshot(mem, active_box, in_battle, zone_id) {
                        *LIVE_PC_BOX.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
                    }
                    Some(format!("Released {name}. Bye-bye, {name}!"))
                }
                Err(msg) => Some(msg),
            }
        }
        PcCommand::SortBoxes {
            scope_box,
            active_box,
            mode,
        } => {
            if in_battle || zone_id < 0 {
                return Some("PC sorting is only available in the overworld".to_owned());
            }
            let delta = live_ram_delta();
            let base = addr_with_delta(PC_BOXES_BASE_V15, delta);
            let (start_addr, slot_count) = match scope_box {
                Some(b) => (base.wrapping_add((b * BOX_STRIDE) as u32), BOX_SLOTS),
                None => (base, BOX_COUNT * BOX_SLOTS),
            };
            let byte_len = (slot_count * SIZE_6STORED) as u32;
            if !mem.is_readable(start_addr, byte_len) || !mem.is_writable(start_addr, byte_len) {
                return Some("PC Box RAM unavailable".to_owned());
            }
            let mut buf = vec![0u8; byte_len as usize];
            mem.read_bytes(start_addr, &mut buf);
            match sort_box_slice(&mut buf, slot_count, mode) {
                Ok(count) => {
                    mem.write_bytes(start_addr, &buf);
                    if let Some(snap) = read_box_snapshot(mem, active_box, in_battle, zone_id) {
                        *LIVE_PC_BOX.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
                    }
                    Some(match scope_box {
                        Some(b) => format!("Sorted Box {} ({count} Pokémon)", b + 1),
                        None => format!("Sorted Entire PC ({count} Pokémon)"),
                    })
                }
                Err(err) => Some(err),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_encrypted_mon(species: u16, exp: u32, egg: bool, nick: &str) -> Vec<u8> {
        let mut p = vec![0u8; SIZE_6STORED];
        let ec = 0x1020_3040u32 + (species as u32) * 0x2000;
        p[0..4].copy_from_slice(&ec.to_le_bytes());
        p[0x08..0x0A].copy_from_slice(&species.to_le_bytes());
        p[0x10..0x14].copy_from_slice(&exp.to_le_bytes());
        if egg {
            p[0x74..0x78].copy_from_slice(&(1u32 << 30).to_le_bytes());
            p[0xCA] = 10;
        }
        for (i, u) in nick.encode_utf16().enumerate() {
            p[0x40 + i * 2..0x42 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        let chk = pokexy_save::pk6_checksum(&p);
        p[0x06..0x08].copy_from_slice(&chk.to_le_bytes());
        pokexy_save::pk6_encrypt(&mut p);
        p
    }

    #[test]
    fn swaps_party_with_box_safely_and_guards_last_conscious_mon() {
        let lead_stored = make_encrypted_mon(653, 125_000, false, "Fennekin");
        let mut lead_live = vec![0u8; LIVE_PARTY_SLOT_LEN];
        build_live_party_slot_from_stored(&lead_stored, [40, 45, 40, 60, 62, 60], 0, &mut lead_live)
            .unwrap();

        let mut egg_box = make_encrypted_mon(133, 0, true, "Egg");
        let mut mon_box = make_encrypted_mon(656, 8_000, false, "Froakie");

        let mut party = vec![lead_live, vec![0u8; LIVE_PARTY_SLOT_LEN]];
        // Swapping last conscious mon with an Egg must fail cleanly without mutation
        let err = swap_party_and_box_slot(&mut party, 0, &mut egg_box).unwrap_err();
        assert!(err.contains("last conscious"));

        // Swapping with a non-Egg mon succeeds and sets valid +0x158 stats on new party slot
        let (out_name, in_name) =
            swap_party_and_box_slot(&mut party, 0, &mut mon_box).expect("valid swap");
        assert_eq!(out_name, "Fennekin");
        assert_eq!(in_name, "Froakie");

        let new_party0 = pokexy_save::parse_live_ram_party_slot(1, &party[0]).unwrap();
        assert_eq!(new_party0.species, 656);
        assert!(
            matches!(new_party0.level, 20 | 22),
            "expected Froakie 8_000 EXP to be Lv 20 (default Medium Fast) or Lv 22 (Medium Slow), got {}",
            new_party0.level
        );
        assert!(new_party0.hp_max > 10);

        let moved_to_box = pokexy_save::parse_live_ram_party_slot(1, &mon_box).unwrap();
        assert_eq!(moved_to_box.species, 653);

        let sum = summarize_box_slot(4, &mon_box).expect("summarize box slot");
        assert_eq!(sum.slot, 4);
        assert_eq!(sum.species, 653);
        assert_eq!(sum.nickname, "Fennekin");
        assert!(!sum.is_egg);
        assert!(sum.level > 1);
        assert_eq!(sum.form, moved_to_box.form);
        assert_eq!(sum.gender, moved_to_box.gender);
        assert_eq!(sum.held_item, moved_to_box.held_item);
        assert_eq!(sum.ability, moved_to_box.ability);
    }

    #[test]
    fn sorts_single_box_and_entire_pc_losslessly() {
        let mut shiny_sp4 = make_encrypted_mon(4, 1_000, false, "Charmander");
        // Flip TID/PID on slot 4 to make it shiny with valid PK6 checksum
        let mut dec = shiny_sp4.clone();
        pokexy_save::pk6_decrypt_if_needed(&mut dec);
        dec[0x0C..0x10].copy_from_slice(&0u32.to_le_bytes());
        dec[0x18..0x1C].copy_from_slice(&0u32.to_le_bytes());
        let chk = pokexy_save::pk6_checksum(&dec);
        dec[0x06..0x08].copy_from_slice(&chk.to_le_bytes());
        pokexy_save::pk6_encrypt(&mut dec);
        shiny_sp4.copy_from_slice(&dec);

        let high_sp653 = make_encrypted_mon(653, 125_000, false, "Fennekin");
        let egg_sp133 = make_encrypted_mon(133, 0, true, "Egg");

        // Leave gaps at slots 0, 1, 3 across a 6-slot test buffer
        let mut buf = vec![0u8; 6 * SIZE_6STORED];
        buf[2 * SIZE_6STORED..3 * SIZE_6STORED].copy_from_slice(&high_sp653);
        buf[4 * SIZE_6STORED..5 * SIZE_6STORED].copy_from_slice(&egg_sp133);
        buf[5 * SIZE_6STORED..6 * SIZE_6STORED].copy_from_slice(&shiny_sp4);

        // Mode 3: Compact keeps original order (653, 133 Egg, 4) and writes empty PK6 to 3..6
        assert_eq!(sort_box_slice(&mut buf, 6, 3).unwrap(), 3);
        assert_eq!(summarize_box_slot(0, &buf[0..SIZE_6STORED]).unwrap().species, 653);
        assert!(summarize_box_slot(1, &buf[SIZE_6STORED..2 * SIZE_6STORED]).unwrap().is_egg);
        assert_eq!(summarize_box_slot(2, &buf[2 * SIZE_6STORED..3 * SIZE_6STORED]).unwrap().species, 4);
        let (empty_core, _) = build_empty_live_party_buffers();
        for s in 3..6 {
            let sl = &buf[s * SIZE_6STORED..(s + 1) * SIZE_6STORED];
            assert_eq!(sl, &empty_core);
            assert!(box_slot_is_cleanly_empty(sl));
        }

        // Mode 0: National Dex # pushes non-Egg #4 first, #653 second, Egg last
        assert_eq!(sort_box_slice(&mut buf, 6, 0).unwrap(), 3);
        assert_eq!(summarize_box_slot(0, &buf[0..SIZE_6STORED]).unwrap().species, 4);
        assert_eq!(summarize_box_slot(1, &buf[SIZE_6STORED..2 * SIZE_6STORED]).unwrap().species, 653);
        assert!(summarize_box_slot(2, &buf[2 * SIZE_6STORED..3 * SIZE_6STORED]).unwrap().is_egg);

        // Mode 1: Level Desc puts Lv.50 (#653, 125k exp) before Lv.10 (#4), Egg last
        assert_eq!(sort_box_slice(&mut buf, 6, 1).unwrap(), 3);
        assert_eq!(summarize_box_slot(0, &buf[0..SIZE_6STORED]).unwrap().species, 653);
        assert_eq!(summarize_box_slot(1, &buf[SIZE_6STORED..2 * SIZE_6STORED]).unwrap().species, 4);

        // Mode 2: Shiny First puts shiny #4 first even though #653 is higher level
        assert_eq!(sort_box_slice(&mut buf, 6, 2).unwrap(), 3);
        assert_eq!(summarize_box_slot(0, &buf[0..SIZE_6STORED]).unwrap().species, 4);
        assert_eq!(summarize_box_slot(1, &buf[SIZE_6STORED..2 * SIZE_6STORED]).unwrap().species, 653);
    }

    #[test]
    fn deposits_to_empty_box_and_withdraws_to_empty_party_preserving_count_and_guards() {
        let mut party_slots = [build_empty_live_party_buffers(); 6];
        party_slots[0] = build_pair_from_stored(&make_encrypted_mon(653, 125_000, false, "Fennekin"), 653).unwrap();
        party_slots[1] = build_pair_from_stored(&make_encrypted_mon(656, 8_000, false, "Froakie"), 656).unwrap();
        party_slots[2] = build_pair_from_stored(&make_encrypted_mon(133, 0, true, "Egg"), 133).unwrap();
        let mut party_count = 3usize;

        // Guardrail: cannot deposit Fennekin when remaining party (Froakie) is conscious -> actually allowed!
        // First check guardrail: if Froakie is removed or Fennekin is only conscious after Froakie fainted:
        // Deposit Fennekin (slot 0) into empty box slot
        let mut empty_box = vec![0u8; SIZE_6STORED];
        let res = transfer_party_and_box_slot(&mut party_slots, &mut party_count, 0, &mut empty_box)
            .expect("deposit Fennekin");
        assert_eq!(
            res,
            PartyBoxTransferResult::Deposited {
                name: "Fennekin".to_owned(),
                new_party_count: 2,
            }
        );
        assert_eq!(party_count, 2);
        assert_eq!(parse_party_pair(0, &party_slots[0]).unwrap().species, 656); // Froakie shifted to 0
        assert!(parse_party_pair(1, &party_slots[1]).unwrap().is_egg); // Egg shifted to 1
        assert!(parse_party_pair(2, &party_slots[2]).is_none()); // Vacated slot 2 is cleanly encrypted empty!
        assert_eq!(party_slots[2], build_empty_live_party_buffers());
        assert_eq!(summarize_box_slot(0, &empty_box).unwrap().species, 653);

        // Guardrail: remaining party has only Froakie (conscious) + Egg -> cannot deposit Froakie!
        let mut empty_box_2 = vec![0u8; SIZE_6STORED];
        let err = transfer_party_and_box_slot(&mut party_slots, &mut party_count, 0, &mut empty_box_2)
            .unwrap_err();
        assert!(err.contains("last conscious"));
        assert_eq!(party_count, 2);

        // Withdraw Fennekin back into empty Party slot (index 4 tapped -> placed contiguously at index 2)
        let res2 = transfer_party_and_box_slot(&mut party_slots, &mut party_count, 4, &mut empty_box)
            .expect("withdraw Fennekin");
        assert_eq!(
            res2,
            PartyBoxTransferResult::Withdrawn {
                name: "Fennekin".to_owned(),
                new_party_count: 3,
            }
        );
        assert_eq!(party_count, 3);
        let withdrawn = parse_party_pair(2, &party_slots[2]).unwrap();
        assert_eq!(withdrawn.species, 653);
        assert_eq!(withdrawn.level, 50);
        assert!(withdrawn.hp_max > 10);
        assert_eq!(empty_box.as_slice(), &build_empty_live_party_buffers().0);
        assert!(box_slot_is_cleanly_empty(&empty_box));

        // Deposit into various real XY / PKForge empty slot encodings:
        // (a) EC = 0 encrypted empty PK6
        let (mut ec0_box, _) = build_empty_live_party_buffers();
        let mut p_copy = party_slots;
        let mut cnt_copy = party_count;
        assert!(transfer_party_and_box_slot(&mut p_copy, &mut cnt_copy, 0, &mut ec0_box).is_ok());
        // (b) non-zero EC encrypted species == 0
        let mut nonzero_enc_box = vec![0u8; SIZE_6STORED];
        nonzero_enc_box[0..4].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        pokexy_save::pk6_encrypt(&mut nonzero_enc_box);
        assert!(pokexy_save::pk6_is_encrypted(&nonzero_enc_box));
        p_copy = party_slots;
        cnt_copy = party_count;
        assert!(transfer_party_and_box_slot(&mut p_copy, &mut cnt_copy, 0, &mut nonzero_enc_box).is_ok());
        // (c) unencrypted species == 0 with non-zero EC / junk trainer bytes
        let mut nonzero_plain_box = vec![0u8; SIZE_6STORED];
        nonzero_plain_box[0..4].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        nonzero_plain_box[0x1C] = 5;
        p_copy = party_slots;
        cnt_copy = party_count;
        assert!(transfer_party_and_box_slot(&mut p_copy, &mut cnt_copy, 0, &mut nonzero_plain_box).is_ok());
        // (d) genuinely corrupted occupied slot (valid-range species with bad checksum) is still rejected
        let mut corrupt_box = make_encrypted_mon(25, 1_000, false, "Pikachu");
        corrupt_box[12] ^= 0xFF;
        p_copy = party_slots;
        cnt_copy = party_count;
        let corrupt_err = transfer_party_and_box_slot(&mut p_copy, &mut cnt_copy, 0, &mut corrupt_box)
            .unwrap_err();
        assert!(corrupt_err.contains("invalid or corrupted"));

        // Guardrail: depositing Egg (slot 1), then another -> single Pokémon cannot be deposited
        let mut egg_box = vec![0u8; SIZE_6STORED];
        assert!(transfer_party_and_box_slot(&mut party_slots, &mut party_count, 1, &mut egg_box).is_ok());
        assert_eq!(party_count, 2);
        let mut fen_box = vec![0u8; SIZE_6STORED];
        assert!(transfer_party_and_box_slot(&mut party_slots, &mut party_count, 1, &mut fen_box).is_ok());
        assert_eq!(party_count, 1);
        let mut last_box = vec![0u8; SIZE_6STORED];
        let last_err = transfer_party_and_box_slot(&mut party_slots, &mut party_count, 0, &mut last_box)
            .unwrap_err();
        assert!(last_err.contains("last Pokémon"));
    }

    #[test]
    fn request_queue_preserves_swap_followed_by_refresh() {
        clear();
        request_swap_party(2, 21, 14);
        request_box(21);
        request_box(21); // duplicate trailing refresh deduplicated, swap intact!
        let cmds: Vec<PcCommand> = PENDING_CMDS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        assert_eq!(
            cmds,
            vec![
                PcCommand::SwapPartyWithBox {
                    party_slot: 2,
                    box_index: 21,
                    box_slot: 14,
                },
                PcCommand::RefreshBox(21),
            ]
        );
        clear();
    }

    #[test]
    fn release_box_and_party_slots_enforce_guardrails() {
        // 1. Box release clears valid mon and rejects empty or Egg slots
        let mut mon_box = make_encrypted_mon(656, 1_000, false, "Froakie");
        assert_eq!(release_box_slot_buf(&mut mon_box), Ok("Froakie".to_owned()));
        assert!(box_slot_is_cleanly_empty(&mon_box));
        assert!(release_box_slot_buf(&mut mon_box)
            .unwrap_err()
            .contains("empty"));

        let mut egg_box = make_encrypted_mon(650, 1_000, true, "Egg");
        assert!(release_box_slot_buf(&mut egg_box)
            .unwrap_err()
            .contains("Eggs"));

        // 2. Party release shifts members left and enforces conscious + last-mon guardrails
        let make_pair = |sp: u16, egg: bool, nick: &str| {
            let stored = make_encrypted_mon(sp, 125_000, egg, nick);
            build_pair_from_stored(&stored, sp).expect("valid party pair")
        };
        let empty = build_empty_live_party_buffers();
        let mut party_slots = [
            make_pair(656, false, "Froakie"),
            make_pair(653, false, "Fennekin"),
            make_pair(650, true, "MysteryEgg"),
            make_pair(25, false, "Pikachu"),
            empty,
            empty,
        ];
        let mut cnt = 4usize;

        // Egg cannot be released
        assert!(release_party_slot_buf(&mut party_slots, &mut cnt, 2)
            .unwrap_err()
            .contains("Eggs"));
        // Releasing Pikachu succeeds cleanly (3 -> compacted)
        assert_eq!(
            release_party_slot_buf(&mut party_slots, &mut cnt, 3),
            Ok("Pikachu".to_owned())
        );
        assert_eq!(cnt, 3);
        assert_eq!(
            parse_party_pair(0, &party_slots[0]).unwrap().species,
            656
        );
        // Releasing Fennekin succeeds (compacted: Froakie + MysteryEgg)
        assert_eq!(
            release_party_slot_buf(&mut party_slots, &mut cnt, 1),
            Ok("Fennekin".to_owned())
        );
        assert_eq!(cnt, 2);
        // Now party has conscious Froakie + Egg: cannot release Froakie (last conscious mon)
        assert!(release_party_slot_buf(&mut party_slots, &mut cnt, 0)
            .unwrap_err()
            .contains("last conscious"));
        // With a single healthy mon, cannot release last Pokémon
        party_slots[1] = empty;
        cnt = 1;
        assert!(release_party_slot_buf(&mut party_slots, &mut cnt, 0)
            .unwrap_err()
            .contains("last Pokémon"));
    }
}
