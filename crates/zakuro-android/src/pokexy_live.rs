//! Live Pokémon X/Y RAM zone & Pokédex state reader for location-aware Radar.
//! Scans `Situation6` save-mirror RAM (`0x08C6_7190` / `0x08C6_4000..0x08C6_E000`) and
//! active warp-table magic (`0x0880_3C20 == 0x5544` -> `u16[0x0880_3BCA]`) to support
//! both v1.0 and v1.5 game builds without hardcoded single-revision crashes.

use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};

static LIVE_ZONE_ID: AtomicI32 = AtomicI32::new(-1);
static LIVE_ZONE_SOURCE: AtomicU8 = AtomicU8::new(0);

const KNOWN_SITUATION_ADDRS: [u32; 2] = [0x08C6_7190, 0x08C6_E884];
const SITUATION_SCAN_START: u32 = 0x08C6_4000;
const SITUATION_SCAN_END: u32 = 0x08C6_E000;
const WARP_MAGIC_ADDR: u32 = 0x0880_3C20;
const WARP_ZONE_ADDR: u32 = 0x0880_3BCA;
const WARP_MAGIC: u16 = 0x5544;
const MAX_XY_ZONE_ID: u16 = 650;

pub fn live_zone_id() -> i32 {
    LIVE_ZONE_ID.load(Ordering::Acquire)
}

pub fn live_zone_source() -> u8 {
    LIVE_ZONE_SOURCE.load(Ordering::Acquire)
}

pub fn clear_live_zone() {
    LIVE_ZONE_ID.store(-1, Ordering::Release);
    LIVE_ZONE_SOURCE.store(0, Ordering::Release);
}

fn read_u16(mem: &mut zakuro_core::memory::Memory, addr: u32) -> Option<u16> {
    if !mem.is_readable(addr, 2) {
        return None;
    }
    let mut b = [0u8; 2];
    mem.read_bytes(addr, &mut b);
    Some(u16::from_le_bytes(b))
}

fn read_f32(mem: &mut zakuro_core::memory::Memory, addr: u32) -> Option<f32> {
    if !mem.is_readable(addr, 4) {
        return None;
    }
    let mut b = [0u8; 4];
    mem.read_bytes(addr, &mut b);
    Some(f32::from_le_bytes(b))
}

/// Validates a 0x100-byte `Situation6` slice where offsets match `PKHeX/Situation6.cs`:
/// - `M` (`u16` at `+0x02`) == mirrored `M` at `+0xF4`, in `1..=MAX_XY_ZONE_ID`
/// - `R` (`u16` at `+0x06`) == mirrored `R` at `+0xF6`
/// - `X` (`f32` at `+0x10`) and `Y` (`f32` at `+0x18`) are finite world coordinates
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

fn check_situation_addr(mem: &mut zakuro_core::memory::Memory, base: u32) -> Option<u16> {
    if !mem.is_readable(base, 0xF8) {
        return None;
    }
    let mut buf = [0u8; 0xF8];
    mem.read_bytes(base, &mut buf);
    match_situation_slice(&buf)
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

    pub fn sync(&mut self, mem: &mut zakuro_core::memory::Memory) {
        self.frame_counter = self.frame_counter.wrapping_add(1);
        if !self.frame_counter.is_multiple_of(20) {
            return;
        }

        // Fast path 1: locked Situation6 struct base
        if let Some(base) = self.situation_base {
            if let Some(zone) = check_situation_addr(mem, base) {
                self.publish(zone as i32, 1);
                return;
            }
            self.situation_base = None;
        }

        // Fast path 2: known X/Y Situation6 bases
        for addr in KNOWN_SITUATION_ADDRS {
            if let Some(zone) = check_situation_addr(mem, addr) {
                self.situation_base = Some(addr);
                log::info!("Radar: locked Situation6 zone tracker at 0x{addr:08X}");
                self.publish(zone as i32, 1);
                return;
            }
        }

        // Fallback 3: Warp-table active magic verified from Multi-PokemonFramework
        if read_u16(mem, WARP_MAGIC_ADDR) == Some(WARP_MAGIC) {
            if let Some(zone) = read_u16(mem, WARP_ZONE_ADDR) {
                if zone > 0 && zone <= MAX_XY_ZONE_ID {
                    self.publish(zone as i32, 2);
                    return;
                }
            }
        }

        // Periodic bounded scan for v1.0/v1.5 Situation6 relocation
        if self.scan_cooldown == 0 {
            let mut addr = SITUATION_SCAN_START;
            while addr < SITUATION_SCAN_END {
                if let Some(zone) = check_situation_addr(mem, addr) {
                    self.situation_base = Some(addr);
                    log::info!("Radar: scanned Situation6 zone tracker -> 0x{addr:08X} (zone {zone})");
                    self.publish(zone as i32, 1);
                    return;
                }
                addr = addr.wrapping_add(4);
            }
            self.scan_cooldown = 12; // ~4 seconds at 60fps (20-frame ticks)
        } else {
            self.scan_cooldown -= 1;
        }
        let _ = read_f32;
    }

    fn publish(&mut self, zone: i32, src: u8) {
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

        // Zone M = 37 (Cyllage City / Coastal area), R = 1, coords (369.0, 495.0)
        buf[0x02..0x04].copy_from_slice(&37u16.to_le_bytes());
        buf[0xF4..0xF6].copy_from_slice(&37u16.to_le_bytes());
        buf[0x06..0x08].copy_from_slice(&1u16.to_le_bytes());
        buf[0xF6..0xF8].copy_from_slice(&1u16.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&369.0f32.to_le_bytes());
        buf[0x18..0x1C].copy_from_slice(&495.0f32.to_le_bytes());
        assert_eq!(match_situation_slice(&buf), Some(37));

        // Corrupt mirror -> must reject
        buf[0xF4] = 99;
        assert_eq!(match_situation_slice(&buf), None);
    }
}
