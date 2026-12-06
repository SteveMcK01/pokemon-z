//! Live Pokémon X/Y RAM reader for Location Radar, Battle Type Dock, Party & Day Care HUD.
//! Uses checksum-validated PK6 parsing (`pokexy_save::parse_pk6_summary`) and verified
//! `PokeReader` / `Multi-PokemonFramework` X/Y memory addresses so mismatched memory never renders garbage.

use crate::pokexy_save::{self, DaycareSlotSummary, PartyMonSummary};
use serde::Serialize;
use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};
use std::sync::RwLock;

static LIVE_ZONE_ID: AtomicI32 = AtomicI32::new(-1);
static LIVE_ZONE_SOURCE: AtomicU8 = AtomicU8::new(0);
static LIVE_HUD: RwLock<Option<LiveHudSnapshot>> = RwLock::new(None);

const KNOWN_SITUATION_ADDRS: [u32; 2] = [0x08C6_7190, 0x08C6_E884];
const SITUATION_SCAN_START: u32 = 0x08C6_4000;
const SITUATION_SCAN_END: u32 = 0x08C6_E000;
const WARP_MAGIC_ADDR: u32 = 0x0880_3C20;
const WARP_ZONE_ADDR: u32 = 0x0880_3BCA;
const WARP_MAGIC: u16 = 0x5544;
const MAX_XY_ZONE_ID: u16 = 650;

// Verified X/Y RAM addresses from Multi-PokemonFramework & PokeReader:
const BATTLE_FLAG_ADDR: u32 = 0x081F_B170;
const BATTLE_PLAYER_PTR_ADDR: u32 = 0x081F_B284;
const BATTLE_ENEMY_BASE_ADDR: u32 = 0x081F_F744;
const PARTY_BASE_ADDR: u32 = 0x08CE_1CF8;
const DAYCARE_1_FLAG_ADDR: u32 = 0x08C7_FF44;
const DAYCARE_1_PK6_ADDR: u32 = 0x08C7_FF4C;
const DAYCARE_2_FLAG_ADDR: u32 = 0x08C8_0034;
const DAYCARE_2_PK6_ADDR: u32 = 0x08C8_003C;
const DAYCARE_EGG_READY_ADDR: u32 = 0x08C8_0124;

const STRIDE_PARTY_RAM: u32 = 0x1E4;
const SIZE_6PARTY: usize = 0x104;
const SIZE_6STORED: usize = 0xE8;
const BTL_POKE_SIZE: usize = 0x160;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LiveBattleMove {
    pub id: u16,
    pub pp: u8,
    pub pp_max: u8,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LivePlayerBattler {
    pub species: u16,
    pub hp: u16,
    pub hp_max: u16,
    pub moves: Vec<LiveBattleMove>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveHudSnapshot {
    pub zone_id: i32,
    pub zone_source: u8,
    pub in_battle: bool,
    pub player_battler: Option<LivePlayerBattler>,
    pub enemy_battler: Option<PartyMonSummary>,
    pub party: Vec<PartyMonSummary>,
    pub daycare: [DaycareSlotSummary; 2],
    pub egg_available: bool,
}

pub fn live_zone_id() -> i32 {
    LIVE_ZONE_ID.load(Ordering::Acquire)
}

pub fn live_zone_source() -> u8 {
    LIVE_ZONE_SOURCE.load(Ordering::Acquire)
}

pub fn live_hud_json() -> String {
    let guard = LIVE_HUD.read().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(snap) => serde_json::to_string(snap).unwrap_or_else(|_| "{}".to_owned()),
        None => serde_json::json!({
            "zone_id": live_zone_id(),
            "zone_source": live_zone_source(),
            "in_battle": false,
            "party": [],
            "daycare": [],
            "egg_available": false,
        })
        .to_string(),
    }
}

pub fn clear_live_zone() {
    LIVE_ZONE_ID.store(-1, Ordering::Release);
    LIVE_ZONE_SOURCE.store(0, Ordering::Release);
    *LIVE_HUD.write().unwrap_or_else(|e| e.into_inner()) = None;
}

fn read_u8(mem: &mut zakuro_core::memory::Memory, addr: u32) -> Option<u8> {
    if !mem.is_readable(addr, 1) {
        return None;
    }
    let mut b = [0u8; 1];
    mem.read_bytes(addr, &mut b);
    Some(b[0])
}

fn read_u16(mem: &mut zakuro_core::memory::Memory, addr: u32) -> Option<u16> {
    if !mem.is_readable(addr, 2) {
        return None;
    }
    let mut b = [0u8; 2];
    mem.read_bytes(addr, &mut b);
    Some(u16::from_le_bytes(b))
}

fn read_u32(mem: &mut zakuro_core::memory::Memory, addr: u32) -> Option<u32> {
    if !mem.is_readable(addr, 4) {
        return None;
    }
    let mut b = [0u8; 4];
    mem.read_bytes(addr, &mut b);
    Some(u32::from_le_bytes(b))
}

/// Validates a 0x100-byte `Situation6` slice where offsets match `PKHeX/Situation6.cs`.
pub fn match_situation_slice(buf: &[u8]) -> Option<u16> {
    if buf.len() < 0xF8 {
        return None;
    }
    let m1 = u16::from_le_bytes([buf[0x02], buf[0x03]]);
    if m1 == 0 || m1 > MAX_XY_ZONE_ID {
        return None;
    }
    let m2 = u16::from_le_bytes([buf[0xF4], buf[0xF5]]);
    if m1 != m2 {
        return None;
    }
    let r1 = u16::from_le_bytes([buf[0x06], buf[0x07]]);
    let r2 = u16::from_le_bytes([buf[0xF6], buf[0xF7]]);
    if r1 != r2 {
        return None;
    }
    let x = f32::from_le_bytes([buf[0x10], buf[0x11], buf[0x12], buf[0x13]]);
    let y = f32::from_le_bytes([buf[0x18], buf[0x19], buf[0x1A], buf[0x1B]]);
    if !x.is_finite() || !y.is_finite() || x.abs() > 20_000.0 || y.abs() > 20_000.0 {
        return None;
    }
    if x == 0.0 && y == 0.0 {
        return None;
    }
    Some(m1)
}

/// Parses an active Gen 6 battle entity (`BtlPoke`) verifying species `1..=721` and sane HP/PP.
pub fn parse_btlpoke_slice(buf: &[u8]) -> Option<LivePlayerBattler> {
    if buf.len() < BTL_POKE_SIZE {
        return None;
    }
    let species = u16::from_le_bytes([buf[0x0C], buf[0x0D]]);
    let hp = u16::from_le_bytes([buf[0x0E], buf[0x0F]]);
    let hp_max = u16::from_le_bytes([buf[0x10], buf[0x11]]);
    if species == 0 || species > 721 || hp_max == 0 || hp_max > 999 || hp > hp_max {
        return None;
    }
    let mut moves = Vec::with_capacity(4);
    for slot in 0..4usize {
        let off = 0x11C + slot * 0x0E;
        let id = u16::from_le_bytes([buf[off], buf[off + 1]]);
        let pp = buf[off + 2];
        let pp_max = buf[off + 3];
        if id != 0 && id <= 621 && pp_max <= 80 && pp <= pp_max {
            moves.push(LiveBattleMove { id, pp, pp_max });
        }
    }
    if moves.is_empty() {
        return None;
    }
    Some(LivePlayerBattler {
        species,
        hp,
        hp_max,
        moves,
    })
}

fn check_situation_addr(mem: &mut zakuro_core::memory::Memory, base: u32) -> Option<u16> {
    if !mem.is_readable(base, 0xF8) {
        return None;
    }
    let mut buf = [0u8; 0xF8];
    mem.read_bytes(base, &mut buf);
    match_situation_slice(&buf)
}

fn read_party_array(mem: &mut zakuro_core::memory::Memory, base: u32) -> Vec<PartyMonSummary> {
    let mut out = Vec::with_capacity(6);
    let mut buf = [0u8; SIZE_6PARTY];
    for i in 0..6u32 {
        let addr = base.wrapping_add(i * STRIDE_PARTY_RAM);
        if !mem.is_readable(addr, SIZE_6PARTY as u32) {
            break;
        }
        mem.read_bytes(addr, &mut buf);
        if let Some(mon) = pokexy_save::parse_pk6_summary((i + 1) as usize, &buf, true) {
            out.push(mon);
        }
    }
    out
}

fn read_daycare_slot(
    mem: &mut zakuro_core::memory::Memory,
    slot: usize,
    flag_addr: u32,
    pk6_addr: u32,
) -> DaycareSlotSummary {
    let occupied = read_u8(mem, flag_addr) == Some(1);
    if occupied && mem.is_readable(pk6_addr, SIZE_6STORED as u32) {
        let mut buf = [0u8; SIZE_6STORED];
        mem.read_bytes(pk6_addr, &mut buf);
        if let Some(m) = pokexy_save::parse_pk6_summary(slot, &buf, false) {
            return DaycareSlotSummary {
                slot,
                occupied: true,
                exp_gained: 0,
                species: m.species,
                nickname: m.nickname,
                is_shiny: m.is_shiny,
            };
        }
    }
    DaycareSlotSummary {
        slot,
        occupied,
        exp_gained: 0,
        species: 0,
        nickname: String::new(),
        is_shiny: false,
    }
}

#[derive(Default)]
pub struct LiveZoneTracker {
    situation_base: Option<u32>,
    frame_counter: u32,
    scan_cooldown: u32,
    last_logged_zone: i32,
}

impl LiveZoneTracker {
    pub fn reset(&mut self) {
        *self = Self::default();
        clear_live_zone();
    }

    pub fn sync(&mut self, mem: &mut zakuro_core::memory::Memory, in_battle_scene: bool) {
        self.frame_counter = self.frame_counter.wrapping_add(1);
        let interval = if in_battle_scene { 15 } else { 20 };
        if !self.frame_counter.is_multiple_of(interval) {
            return;
        }

        // 1) Active Kalos zone update
        if let Some(base) = self.situation_base {
            if let Some(zone) = check_situation_addr(mem, base) {
                self.publish_zone(zone as i32, 1);
            } else {
                self.situation_base = None;
            }
        }
        if self.situation_base.is_none() {
            let mut found = false;
            for addr in KNOWN_SITUATION_ADDRS {
                if let Some(zone) = check_situation_addr(mem, addr) {
                    self.situation_base = Some(addr);
                    log::info!("Radar: locked Situation6 zone tracker at 0x{addr:08X}");
                    self.publish_zone(zone as i32, 1);
                    found = true;
                    break;
                }
            }
            if !found && read_u16(mem, WARP_MAGIC_ADDR) == Some(WARP_MAGIC) {
                if let Some(zone) = read_u16(mem, WARP_ZONE_ADDR) {
                    if zone > 0 && zone <= MAX_XY_ZONE_ID {
                        self.publish_zone(zone as i32, 2);
                        found = true;
                    }
                }
            }
            if !found {
                if self.scan_cooldown == 0 {
                    let mut addr = SITUATION_SCAN_START;
                    while addr < SITUATION_SCAN_END {
                        if let Some(zone) = check_situation_addr(mem, addr) {
                            self.situation_base = Some(addr);
                            log::info!(
                                "Radar: scanned Situation6 zone tracker -> 0x{addr:08X} (zone {zone})"
                            );
                            self.publish_zone(zone as i32, 1);
                            break;
                        }
                        addr = addr.wrapping_add(4);
                    }
                    self.scan_cooldown = 12;
                } else {
                    self.scan_cooldown -= 1;
                }
            }
        }

        // 2) Live Battle, Party & Day Care snapshot
        let flag_in_battle = read_u32(mem, BATTLE_FLAG_ADDR) == Some(0x0004_0001);
        let in_battle = in_battle_scene || flag_in_battle;

        let mut player_battler = None;
        let mut enemy_battler = None;
        if in_battle {
            if let Some(ptr) = read_u32(mem, BATTLE_PLAYER_PTR_ADDR) {
                if (0x0800_0000..0x1000_0000).contains(&ptr)
                    && mem.is_readable(ptr, BTL_POKE_SIZE as u32)
                {
                    let mut buf = [0u8; BTL_POKE_SIZE];
                    mem.read_bytes(ptr, &mut buf);
                    player_battler = parse_btlpoke_slice(&buf);
                }
            }
            let enemies = read_party_array(mem, BATTLE_ENEMY_BASE_ADDR);
            enemy_battler = enemies
                .iter()
                .find(|m| m.hp > 0)
                .cloned()
                .or_else(|| enemies.into_iter().next());
        }

        let party = read_party_array(mem, PARTY_BASE_ADDR);
        let dc0 = read_daycare_slot(mem, 1, DAYCARE_1_FLAG_ADDR, DAYCARE_1_PK6_ADDR);
        let dc1 = read_daycare_slot(mem, 2, DAYCARE_2_FLAG_ADDR, DAYCARE_2_PK6_ADDR);
        let egg_available = read_u8(mem, DAYCARE_EGG_READY_ADDR) == Some(1);

        let snapshot = LiveHudSnapshot {
            zone_id: live_zone_id(),
            zone_source: live_zone_source(),
            in_battle,
            player_battler,
            enemy_battler,
            party,
            daycare: [dc0, dc1],
            egg_available,
        };
        *LIVE_HUD.write().unwrap_or_else(|e| e.into_inner()) = Some(snapshot);
    }

    fn publish_zone(&mut self, zone: i32, src: u8) {
        LIVE_ZONE_ID.store(zone, Ordering::Release);
        LIVE_ZONE_SOURCE.store(src, Ordering::Release);
        if zone != self.last_logged_zone {
            self.last_logged_zone = zone;
            log::info!("Radar: active zone updated -> {zone} (src={src})");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_valid_mirrored_situation6_and_rejects_zeros() {
        let mut buf = [0u8; 0x100];
        assert_eq!(match_situation_slice(&buf), None);

        buf[0x02..0x04].copy_from_slice(&37u16.to_le_bytes());
        buf[0xF4..0xF6].copy_from_slice(&37u16.to_le_bytes());
        buf[0x06..0x08].copy_from_slice(&1u16.to_le_bytes());
        buf[0xF6..0xF8].copy_from_slice(&1u16.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&369.0f32.to_le_bytes());
        buf[0x18..0x1C].copy_from_slice(&495.0f32.to_le_bytes());
        assert_eq!(match_situation_slice(&buf), Some(37));

        buf[0xF4] = 99;
        assert_eq!(match_situation_slice(&buf), None);
    }

    #[test]
    fn parses_valid_btlpoke_moves_and_hp() {
        let mut btl = [0u8; BTL_POKE_SIZE];
        btl[0x0C..0x0E].copy_from_slice(&653u16.to_le_bytes()); // Fennekin
        btl[0x0E..0x10].copy_from_slice(&19u16.to_le_bytes());
        btl[0x10..0x12].copy_from_slice(&19u16.to_le_bytes());
        // Move 1: Scratch (#10) PP 34/35; Move 2: Ember (#52) PP 25/25
        btl[0x11C..0x11E].copy_from_slice(&10u16.to_le_bytes());
        btl[0x11E] = 34;
        btl[0x11F] = 35;
        btl[0x11C + 0x0E..0x11E + 0x0E].copy_from_slice(&52u16.to_le_bytes());
        btl[0x11E + 0x0E] = 25;
        btl[0x11F + 0x0E] = 25;

        let parsed = parse_btlpoke_slice(&btl).expect("valid btlpoke");
        assert_eq!(parsed.species, 653);
        assert_eq!((parsed.hp, parsed.hp_max), (19, 19));
        assert_eq!(parsed.moves.len(), 2);
        assert_eq!(parsed.moves[0], LiveBattleMove { id: 10, pp: 34, pp_max: 35 });
        assert_eq!(parsed.moves[1], LiveBattleMove { id: 52, pp: 25, pp_max: 25 });
    }
}
