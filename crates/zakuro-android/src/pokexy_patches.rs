//! Live ARM32 runtime patcher for Pokémon X/Y `.text` hooks and AOT code invalidation.
//! Every patch verifies its exact expected original instruction (or byte signature) before writing
//! via `write32_privileged` and calls `recompiled::Library::check` so modified functions run
//! cleanly in the interpreter while leaving the rest of `title.so` running at full AOT speed.

use crate::pokexy_config::PokeZConfig;
use crate::pokexy_dex::{kalos_level_cap_for_badges, min_exp_for_level, species_growth_rate};
use crate::pokexy_live::{addr_with_delta, live_ram_delta};
use crate::pokexy_save::{
    self, clamp_live_ram_party_slot_exp, LIVE_PARTY_SLOT_LEN,
};
use crate::pokexy_wild::WildEncounterCommand;
use zakuro_core::memory::Memory;
use zakuro_core::System;

const PAGE_SIZE: u32 = 0x1000;
const PARTY_BASE_ADDR: u32 = 0x08CE_1CF8;
const STRIDE_PARTY_RAM: u32 = 0x1E4;
const MISC_BADGES_ADDR: u32 = 0x08C6_A6B0;
const ENCOUNT_REPEL_STEPS_ADDR: u32 = 0x08C7_D23A;

// Verified Gen 6 Shiny Reroll signature (kwsch/pk3DS ShinyRate.cs):
// Target instruction is 4 bytes before the signature: `ldrb r0, [r4, #0x23]` = 0xE5D40023.
const SHINY_REROLL_SIG: [u8; 12] = [
    0x01, 0x50, 0x85, 0xE2, 0x05, 0x00, 0x50, 0xE1, 0xDE, 0xFF, 0xFF, 0xCA,
];
const SHINY_REROLL_ORIG: u32 = 0xE5D4_0023;

// Verified Gen 6 Always Shiny signature (kwsch/pk3DS ShinyRate.cs / Multi-PokemonFramework):
// Target instruction is the branch at match+12: `beq +0x78` (0x0A00001C -> 0xEA00001C).
const ALWAYS_SHINY_SIG: [u8; 16] = [
    0x00, 0x20, 0x22, 0xE0, 0x02, 0x30, 0x21, 0xE2, 0x03, 0x20, 0x92, 0xE1, 0x1C, 0x00, 0x00, 0x0A,
];
const ALWAYS_SHINY_ORIG: u32 = 0x0A00_001C;
const ALWAYS_SHINY_PATCH: u32 = 0xEA00_001C;

const ARM_NOP: u32 = 0xE1A0_0000;
const ARM_BX_LR: u32 = 0xE12F_FF1E;
const ARM_MOV_R0_0: u32 = 0xE3A0_0000;

// Verified XY 1.5 addresses (only armed if original opcode matches).
const NO_ENCOUNTERS_ADDR: u32 = 0x0043_6AC8;
const NO_ENCOUNTERS_ORIG: u32 = 0xE350_0000; // cmp r0, #0
const EXP_HOOK_ADDR: u32 = 0x0017_5FB0;
const EXP_HOOK_ORIG: u32 = 0xE1D0_02B2; // ldrh r0, [r0, #0x22]

// Verified No Outlines float constants (-1.0f / +1.0f -> 0.0f / 0.0f):
const NO_OUTLINES_V15_ADDR: u32 = 0x0036_2ED8;
const NO_OUTLINES_V10_ADDR: u32 = 0x0036_1D34;
const NO_OUTLINES_ORIG_0: u32 = 0xBF80_0000;
const NO_OUTLINES_ORIG_1: u32 = 0x3F80_0000;

// Verified DllField.cro 2x Walk/Run/Skate speed divisor pairs (Multi-PokemonFramework Movement.cpp):
const SPEED_ORIG_A: [u32; 2] = [0x13A0_5006, 0x03A0_5004];
const SPEED_PATCH_A: [u32; 2] = [0x13A0_5003, 0x03A0_5002];
const SPEED_ORIG_B: [u32; 2] = [0x13A0_500A, 0x03A0_5007];
const SPEED_PATCH_B: [u32; 2] = [0x13A0_5005, 0x03A0_5003];

// Verified CanUseFlyAnywhere / FlyMapInSummary RAM function-pointer override:
// Enables Fly map from any Pokémon's Summary menu (Multi-PokemonFramework / Gen6CTRPluginFramework).
const FLY_SUMMARY_ADDR: u32 = 0x08C6_1CF0;
const FLY_SUMMARY_ORIG: u32 = 0x006B_65C4;
const FLY_SUMMARY_PATCH: u32 = 0x006B_6A30;

// Verified DllField.cro random-encounter rate hook (X v1.5, Y v1.5, XY v1.0 / low-base):
// Check word at `patch_addr + 8` is `mov r0, #100` (0xE3A00064); `patch_addr` writes `mov r11, #0/#100`.
const DLLFIELD_ENC_CHECK_WORD: u32 = 0xE3A0_0064;
const DLLFIELD_ENC_SUPPRESS: u32 = 0xE3A0_B000;
const DLLFIELD_ENC_INSTANT: u32 = 0xE3A0_B064;
const DLLFIELD_ENC_CANDIDATES: [(u32, u32); 4] = [
    (0x080C_79A8, 0x080C_79B0), // Pokémon X v1.5
    (0x080C_79B0, 0x080C_79B8), // Pokémon Y v1.5
    (0x0072_C9A8, 0x0072_C9B0), // Pokémon X v1.0 / low-base CRO
    (0x0072_C9B0, 0x0072_C9B8), // Pokémon Y v1.0 / low-base CRO
];
const TEXT_ENC_V10_ADDRS: [u32; 2] = [0x0072_C9A8, 0x0072_C9B0];

// Verified DllField.cro `EventFishing::TryFishingEncounter` (seg[0]+0xA19AC in X):
//   mov r6, r1        (0xE1A06001)
//   mov r0, #100      (0xE3A00064)
//   bl  rand          (0xEBxxxxxx)
//   cmp r0, r6        (0xE1500006)
//   nop               (0xE320F000)
//   blo +8            (0x3A000002) -> patched to `b +8` (0xEA000002)
//   mov r0, #0        (0xE3A00000)
const FISHING_BITE_ORIG: u32 = 0x3A00_0002;
const FISHING_BITE_PATCH: u32 = 0xEA00_0002;

// Verified DllField.cro `field::mmodel::EffectCycleLight::Update` (vtable[4]) headlight gate:
//   ldr   r0, [r1, #368] ; 0xE5910170
//   cmp   r0, #0         ; 0xE3500000
//   ldrne r0, [r0, #64]  ; 0x15900040
//   cmpne r0, #0         ; 0x13500000
//   beq   +12            ; 0x0A000003
//   mov   r0, #1         ; 0xE3A00001
//   bl    GetTimeOfDay   ; 0xEBxxxxxx
//   cmp   r0, #2         ; 0xE3500002
//   movhs r6, #1         ; 0x23A06001 -> patched to ARM_NOP when riding the Skateboard
const CYCLE_LIGHT_RTTI: &[u8] = b"N5field6mmodel16EffectCycleLightE\0";
const CYCLE_LIGHT_CMP: u32 = 0xE350_0002;
const CYCLE_LIGHT_ORIG: u32 = 0x23A0_6001;

// Verified DllBattle.cro `CalcPartyExpShares` Exp. Share gate (`ldrb r0, [r0, #0x8c]`):
//   ldr   r0, [sp, #0x50] ; 0xE59D0050
//   ldr   r0, [r0, #0x04] ; 0xE5900004
//   ldr   r0, [r0, #0x10] ; 0xE5900010
//   ldrb  r0, [r0, #0x8c] ; 0xE5D0008C <-- patch site (+0x0C)
//   cmp   r0, #0          ; 0xE3500000
//   beq   +0x18           ; 0x0A000004
//   ldr   r8, [sp, #0x30] ; 0xE59D8030
//   mov   r12, #1         ; 0xE3A0C001
//   cmp   r8, #0          ; 0xE3580000
//   moveq r8, #1          ; 0x03A08001
const DLLBATTLE_EXP_SHARE_SIG: [u32; 10] = [
    0xE59D_0050,
    0xE590_0004,
    0xE590_0010,
    0xE5D0_008C,
    0xE350_0000,
    0x0A00_0004,
    0xE59D_8030,
    0xE3A0_C001,
    0xE358_0000,
    0x03A0_8001,
];
const DLLBATTLE_EXP_SHARE_ORIG: u32 = 0xE5D0_008C;
const DLLBATTLE_EXP_SHARE_ON: u32 = 0xE3A0_0001; // mov r0, #1
const DLLBATTLE_EXP_SHARE_OFF: u32 = 0xE3A0_0000; // mov r0, #0

// Active zone ZO encounter table pointer in RAM (`Battle.cpp` InitPokemon):
const LIVE_ZO_ENC_PTR_ADDR: u32 = 0x08CE_C564;
const LIVE_ZO_ENC_TABLE_LEN: usize = 0x178;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookSite {
    pub addr: u32,
    pub original: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScannedHooks {
    pub shiny_reroll: Option<HookSite>,
    pub always_shiny: Option<HookSite>,
    pub shiny_lock: Option<HookSite>,
    pub no_encounters: Option<HookSite>,
    pub exp_hook: Option<HookSite>,
    pub no_outlines_0: Option<HookSite>,
    pub no_outlines_1: Option<HookSite>,
    pub text_enc_site: Option<HookSite>,
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let b = buf.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Scans an in-memory `.text` image beginning at virtual `base_addr` for verified X/Y hooks.
pub fn scan_text_hooks(base_addr: u32, text: &[u8]) -> ScannedHooks {
    let mut out = ScannedHooks::default();

    if let Some(pos) = find_bytes(text, &SHINY_REROLL_SIG) {
        if let Some(off) = pos.checked_sub(4) {
            if let Some(orig) = read_u32_le(text, off) {
                if orig == SHINY_REROLL_ORIG {
                    out.shiny_reroll = Some(HookSite {
                        addr: base_addr.wrapping_add(off as u32),
                        original: orig,
                    });
                }
            }
        }
    }

    if let Some(pos) = find_bytes(text, &ALWAYS_SHINY_SIG) {
        let off = pos + 12;
        if let Some(orig) = read_u32_le(text, off) {
            if orig == ALWAYS_SHINY_ORIG {
                let always_addr = base_addr.wrapping_add(off as u32);
                out.always_shiny = Some(HookSite {
                    addr: always_addr,
                    original: orig,
                });
                if let Some(lock_off) = off.checked_sub(0x14) {
                    if let Some(lock_orig) = read_u32_le(text, lock_off) {
                        if lock_orig != 0 && lock_orig != ARM_NOP {
                            out.shiny_lock = Some(HookSite {
                                addr: base_addr.wrapping_add(lock_off as u32),
                                original: lock_orig,
                            });
                        }
                    }
                }
            }
        }
    }

    for (target, expected, dst) in [
        (NO_ENCOUNTERS_ADDR, NO_ENCOUNTERS_ORIG, &mut out.no_encounters),
        (EXP_HOOK_ADDR, EXP_HOOK_ORIG, &mut out.exp_hook),
    ] {
        if let Some(off) = target.checked_sub(base_addr).map(|d| d as usize) {
            if let Some(orig) = read_u32_le(text, off) {
                if orig == expected {
                    *dst = Some(HookSite {
                        addr: target,
                        original: orig,
                    });
                }
            }
        }
    }

    for candidate in [NO_OUTLINES_V15_ADDR, NO_OUTLINES_V10_ADDR] {
        if let Some(off) = candidate.checked_sub(base_addr).map(|d| d as usize) {
            if read_u32_le(text, off) == Some(NO_OUTLINES_ORIG_0)
                && read_u32_le(text, off + 4) == Some(NO_OUTLINES_ORIG_1)
            {
                out.no_outlines_0 = Some(HookSite {
                    addr: candidate,
                    original: NO_OUTLINES_ORIG_0,
                });
                out.no_outlines_1 = Some(HookSite {
                    addr: candidate + 4,
                    original: NO_OUTLINES_ORIG_1,
                });
                break;
            }
        }
    }

    for target in TEXT_ENC_V10_ADDRS {
        if let Some(off) = target.checked_sub(base_addr).map(|d| d as usize) {
            if let Some(orig) = read_u32_le(text, off) {
                if orig != 0 && read_u32_le(text, off + 8) == Some(DLLFIELD_ENC_CHECK_WORD) {
                    out.text_enc_site = Some(HookSite {
                        addr: target,
                        original: orig,
                    });
                    break;
                }
            }
        }
    }

    out
}

fn find_word_pair(base: u32, code: &[u8], a: [u32; 2], b: [u32; 2]) -> Option<u32> {
    let target_a: Vec<u8> = a.iter().flat_map(|w| w.to_le_bytes()).collect();
    let target_b: Vec<u8> = b.iter().flat_map(|w| w.to_le_bytes()).collect();
    for off in (0..code.len().saturating_sub(7)).step_by(4) {
        let w = &code[off..off + 8];
        if w == target_a.as_slice() || w == target_b.as_slice() {
            return Some(base.wrapping_add(off as u32));
        }
    }
    None
}

/// Scans loaded `DllField.cro` machine code for the two verified walk/run/skate speed divisor pairs.
pub fn scan_dllfield_speed_hooks(base: u32, code: &[u8]) -> Option<(u32, u32)> {
    let addr_a = find_word_pair(base, code, SPEED_ORIG_A, SPEED_PATCH_A)?;
    let addr_b = find_word_pair(base, code, SPEED_ORIG_B, SPEED_PATCH_B)?;
    Some((addr_a, addr_b))
}

fn scan_fixed_encounter_hook(cro_base: u32, cro_code: &[u8]) -> Option<HookSite> {
    let cro_end = cro_base.checked_add(cro_code.len() as u32)?;
    for (patch_addr, check_addr) in DLLFIELD_ENC_CANDIDATES {
        if patch_addr < cro_base || check_addr.checked_add(4)? > cro_end {
            continue;
        }
        let patch_off = (patch_addr - cro_base) as usize;
        let check_off = (check_addr - cro_base) as usize;
        let Some(orig) = read_u32_le(cro_code, patch_off) else {
            continue;
        };
        if orig != 0 && read_u32_le(cro_code, check_off) == Some(DLLFIELD_ENC_CHECK_WORD) {
            return Some(HookSite {
                addr: patch_addr,
                original: orig,
            });
        }
    }
    None
}

fn scan_pattern_encounter_hook(
    cro_base: u32,
    cro_code: &[u8],
    strict_r11_orig: bool,
) -> Option<HookSite> {
    for off in (0..cro_code.len().saturating_sub(23)).step_by(4) {
        if read_u32_le(cro_code, off + 8) != Some(DLLFIELD_ENC_CHECK_WORD) {
            continue;
        }
        let Some(orig) = read_u32_le(cro_code, off) else {
            continue;
        };
        if orig == 0 || (orig >> 28) != 0xE {
            continue;
        }
        if strict_r11_orig && (orig & 0x0000_F000) != 0x0000_B000 {
            continue;
        }
        let Some(bl_word) = read_u32_le(cro_code, off + 12) else {
            continue;
        };
        if (bl_word & 0xFF00_0000) != 0xEB00_0000 {
            continue;
        }
        let cmp_ok = [off + 16, off + 20, off + 24]
            .into_iter()
            .filter_map(|o| read_u32_le(cro_code, o))
            .any(|w| w == 0xE150_000B || w == 0xE15B_0000);
        if cmp_ok {
            return Some(HookSite {
                addr: cro_base.wrapping_add(off as u32),
                original: orig,
            });
        }
    }
    None
}

/// Scans loaded `DllField.cro` machine code for the verified `EventFishing` RNG bite gate
/// (`blo +8` -> `b +8`) using a position-independent 7-word ARM32 signature.
pub fn scan_dllfield_fishing_hook(cro_base: u32, cro_code: &[u8]) -> Option<HookSite> {
    if cro_code.len() < 28 {
        return None;
    }
    for off in (0..=cro_code.len() - 28).step_by(4) {
        if read_u32_le(cro_code, off) != Some(0xE1A0_6001)
            || read_u32_le(cro_code, off + 4) != Some(0xE3A0_0064)
        {
            continue;
        }
        let Some(bl_word) = read_u32_le(cro_code, off + 8) else {
            continue;
        };
        if (bl_word & 0xFF00_0000) != 0xEB00_0000 {
            continue;
        }
        if read_u32_le(cro_code, off + 12) != Some(0xE150_0006)
            || read_u32_le(cro_code, off + 16) != Some(0xE320_F000)
            || read_u32_le(cro_code, off + 24) != Some(0xE3A0_0000)
        {
            continue;
        }
        let Some(branch_word) = read_u32_le(cro_code, off + 20) else {
            continue;
        };
        if branch_word == FISHING_BITE_ORIG || branch_word == FISHING_BITE_PATCH {
            return Some(HookSite {
                addr: cro_base.wrapping_add((off + 20) as u32),
                original: FISHING_BITE_ORIG,
            });
        }
    }
    None
}

/// Scans loaded `DllField.cro` machine code for `EffectCycleLight::Update` (`movhs r6, #1`),
/// using RTTI -> vtable[4] resolution first and a 9-word ARM32 signature fallback.
pub fn scan_dllfield_cycle_light_hook(cro_base: u32, cro_code: &[u8]) -> Option<HookSite> {
    let cro_end = cro_base.checked_add(cro_code.len() as u32)?;

    // Pass 1: RTTI string -> typeinfo -> vtable[4] (`EffectCycleLight::Update`).
    if let Some(rtti_off) = find_bytes(cro_code, CYCLE_LIGHT_RTTI) {
        let rtti_va = cro_base.wrapping_add(rtti_off as u32);
        let mut ti_ref = 4usize;
        while ti_ref + 4 <= cro_code.len() {
            if read_u32_le(cro_code, ti_ref) == Some(rtti_va) {
                let typeinfo_va = cro_base.wrapping_add((ti_ref - 4) as u32);
                let mut vt_ref = 0usize;
                while vt_ref + 24 <= cro_code.len() {
                    if read_u32_le(cro_code, vt_ref) == Some(typeinfo_va) {
                        if let Some(update_va) = read_u32_le(cro_code, vt_ref + 4 + 16) {
                            if update_va >= cro_base && update_va + 8 <= cro_end {
                                let update_off = (update_va - cro_base) as usize;
                                let scan_end = (update_off + 0xC0).min(cro_code.len().saturating_sub(7));
                                for o in (update_off..scan_end).step_by(4) {
                                    if read_u32_le(cro_code, o) == Some(CYCLE_LIGHT_CMP) {
                                        if let Some(w) = read_u32_le(cro_code, o + 4) {
                                            if w == CYCLE_LIGHT_ORIG || w == ARM_NOP {
                                                return Some(HookSite {
                                                    addr: cro_base.wrapping_add((o + 4) as u32),
                                                    original: CYCLE_LIGHT_ORIG,
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    vt_ref += 4;
                }
            }
            ti_ref += 4;
        }
    }

    // Pass 2: position-independent 9-word ARM32 signature fallback.
    if cro_code.len() < 36 {
        return None;
    }
    for off in (0..=cro_code.len() - 36).step_by(4) {
        if read_u32_le(cro_code, off) != Some(0xE591_0170)
            || read_u32_le(cro_code, off + 4) != Some(0xE350_0000)
            || read_u32_le(cro_code, off + 8) != Some(0x1590_0040)
            || read_u32_le(cro_code, off + 12) != Some(0x1350_0000)
            || read_u32_le(cro_code, off + 16) != Some(0x0A00_0003)
            || read_u32_le(cro_code, off + 20) != Some(0xE3A0_0001)
            || read_u32_le(cro_code, off + 28) != Some(CYCLE_LIGHT_CMP)
        {
            continue;
        }
        let Some(bl_word) = read_u32_le(cro_code, off + 24) else {
            continue;
        };
        if (bl_word & 0xFF00_0000) != 0xEB00_0000 {
            continue;
        }
        let Some(gate_word) = read_u32_le(cro_code, off + 32) else {
            continue;
        };
        if gate_word == CYCLE_LIGHT_ORIG || gate_word == ARM_NOP {
            return Some(HookSite {
                addr: cro_base.wrapping_add((off + 32) as u32),
                original: CYCLE_LIGHT_ORIG,
            });
        }
    }
    None
}

/// Scans loaded `DllBattle.cro` machine code for `CalcPartyExpShares`'s `setup->is_exp_share_on`
/// gate (`ldrb r0, [r0, #0x8c]`).
pub fn scan_dllbattle_exp_share_hook(cro_base: u32, cro_buf: &[u8]) -> Option<HookSite> {
    let byte_len = DLLBATTLE_EXP_SHARE_SIG.len() * 4;
    if cro_buf.len() < byte_len {
        return None;
    }
    for off in (0..=cro_buf.len() - byte_len).step_by(4) {
        let mut matched = true;
        for (i, &expected) in DLLBATTLE_EXP_SHARE_SIG.iter().enumerate() {
            let Some(word) = read_u32_le(cro_buf, off + i * 4) else {
                matched = false;
                break;
            };
            if i == 3 {
                if word != DLLBATTLE_EXP_SHARE_ORIG
                    && word != DLLBATTLE_EXP_SHARE_ON
                    && word != DLLBATTLE_EXP_SHARE_OFF
                {
                    matched = false;
                    break;
                }
            } else if word != expected {
                matched = false;
                break;
            }
        }
        if matched {
            return Some(HookSite {
                addr: cro_base.wrapping_add((off + 0x0C) as u32),
                original: DLLBATTLE_EXP_SHARE_ORIG,
            });
        }
    }
    None
}

/// Maps `PokeZConfig::exp_share_mode` (`0=Vanilla, 1=Always On, 2=Always Off`) to its patch word.
pub fn exp_share_patch_word(mode: u8) -> Option<u32> {
    match mode {
        1 => Some(DLLBATTLE_EXP_SHARE_ON),
        2 => Some(DLLBATTLE_EXP_SHARE_OFF),
        _ => None,
    }
}

/// Resolves the encounter-rate check word so `No Random Encounters` blocks invisible random battles
/// without blocking physical-contact `WildEncounterCommand::Trigger` overworld battles.
pub fn resolve_encounter_patch_word(
    orig: u32,
    in_battle: bool,
    no_random_encounters: bool,
    wild_cmd: WildEncounterCommand,
) -> u32 {
    if in_battle {
        orig
    } else {
        match wild_cmd {
            WildEncounterCommand::Trigger { .. } => DLLFIELD_ENC_INSTANT,
            WildEncounterCommand::Suppress => DLLFIELD_ENC_SUPPRESS,
            WildEncounterCommand::Vanilla => {
                if no_random_encounters {
                    DLLFIELD_ENC_SUPPRESS
                } else {
                    orig
                }
            }
        }
    }
}

/// Scans loaded `DllField.cro` machine code for the verified encounter-rate gate `(patch, check + 8)`
/// with a position-independent ARM32 pattern fallback when relocated.
pub fn scan_dllfield_encounter_hook(cro_base: u32, cro_code: &[u8]) -> Option<HookSite> {
    if let Some(fixed) = scan_fixed_encounter_hook(cro_base, cro_code) {
        return Some(fixed);
    }
    if let Some(site) = scan_pattern_encounter_hook(cro_base, cro_code, true) {
        return Some(site);
    }
    scan_pattern_encounter_hook(cro_base, cro_code, false)
}

/// Reads the largest contiguous mapped prefix of a CRO starting at `base`, capped at
/// `max_len.min(0x40_0000)`. Necessary because `ldr:ro::shrink()` unmaps tail pages
/// while `cro::Module::size` keeps the original unshrunk file size.
pub(crate) fn read_mapped_cro_prefix(mem: &mut Memory, base: u32, max_len: u32) -> Vec<u8> {
    let cap = max_len.min(0x40_0000);
    let mut mapped_len = 0u32;
    while mapped_len < cap {
        let chunk = (cap - mapped_len).min(PAGE_SIZE);
        if !mem.is_readable(base.wrapping_add(mapped_len), chunk) {
            break;
        }
        mapped_len += chunk;
    }
    if mapped_len == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; mapped_len as usize];
    mem.read_bytes(base, &mut buf);
    buf
}

/// Overwrites every non-zero 4-byte `ZO` encounter slot in `table` with `(species, form, level)`.
pub fn overwrite_enc_table_bytes(table: &mut [u8], species: u16, form: u8, level: u8) -> usize {
    let word = (species & 0x7FF) | (((form as u16) & 0x1F) << 11);
    let word_bytes = word.to_le_bytes();
    let lv = level.clamp(1, 100);
    let mut patched = 0usize;
    for chunk in table.chunks_exact_mut(4) {
        let cur_sp = u16::from_le_bytes([chunk[0], chunk[1]]) & 0x7FF;
        if cur_sp != 0 {
            chunk[0] = word_bytes[0];
            chunk[1] = word_bytes[1];
            chunk[2] = lv;
            chunk[3] = lv;
            patched += 1;
        }
    }
    patched
}

/// Maps `PokeZConfig::shiny_odds_mode` (`1..=5`) into an ARM32 `mov r0, #rerolls` word.
pub fn shiny_reroll_word(mode: u8) -> Option<u32> {
    let rerolls: u32 = match mode {
        1 => 2,
        2 => 4,
        3 => 8,
        4 => 16,
        5 => 64,
        _ => return None,
    };
    Some(0xE3A0_0000 | rerolls)
}

#[derive(Default)]
struct PatchSlot {
    site: Option<HookSite>,
    applied: Option<u32>,
}

impl PatchSlot {
    fn sync(&mut self, mem: &mut Memory, desired: Option<u32>) -> bool {
        let Some(site) = self.site else {
            return false;
        };
        let target = desired.unwrap_or(site.original);
        let cur = self.applied.unwrap_or(site.original);
        if cur == target {
            return false;
        }
        if !mem.write32_privileged(site.addr, target) {
            return false;
        }
        self.applied = if target == site.original {
            None
        } else {
            Some(target)
        };
        true
    }
}

#[derive(Default)]
pub struct PokeZPatcher {
    scanned: bool,
    shiny_reroll: PatchSlot,
    always_shiny: PatchSlot,
    shiny_lock: PatchSlot,
    no_encounters: PatchSlot,
    exp_hook: PatchSlot,
    no_outlines_0: PatchSlot,
    no_outlines_1: PatchSlot,
    dllfield_base: Option<u32>,
    speed_sites: Option<(u32, u32)>,
    speed_applied: bool,
    fishing_slot: PatchSlot,
    cycle_light_slot: PatchSlot,
    dllbattle_exp_base: Option<u32>,
    exp_share_slot: PatchSlot,
    dllfield_enc_site: Option<HookSite>,
    dllfield_enc_applied: Option<u32>,
    dllfield_enc_cro: Option<(String, u32)>,
    text_enc_site: Option<HookSite>,
    text_enc_applied: Option<u32>,
    enc_table_backup: Option<(u32, Vec<u8>)>,
    enc_table_target: Option<(u16, u8, u8)>,
    wild_force_shiny_frames: u8,
    fly_summary_addr: Option<u32>,
    last_fly_anywhere: Option<bool>,
    repel_fallback_active: bool,
    was_in_battle: bool,
    pre_battle_levels: [u8; 6],
    frame_counter: u32,
    battle_hook: crate::pokexy_battle_hook::BattleHook,
    field_hook: crate::pokexy_field_hook::FieldHook,
    boot_skip: crate::pokexy_field_hook::BootSkipHook,
    strinput_hook: crate::pokexy_strinput_hook::StrInputHook,
    intro_hook: crate::pokexy_intro_hook::IntroHookSuite,
    facility_hook: crate::pokexy_facility_hook::FacilityHookSuite,
    hook_toasts: std::collections::VecDeque<String>,
    hook_verify: crate::pokexy_hook_verify::HookVerifyTracker,
}

impl PokeZPatcher {
    pub fn attach_files_dir(&mut self, dir: &std::path::Path) {
        self.hook_verify.attach_files_dir(dir);
    }

    pub fn reset(&mut self) {
        let mut tracker = std::mem::take(&mut self.hook_verify);
        tracker.reset();
        *self = Self::default();
        self.hook_verify = tracker;
    }

    pub fn hooks(
        &self,
    ) -> (
        &crate::pokexy_battle_hook::BattleHook,
        &crate::pokexy_field_hook::FieldHook,
    ) {
        (&self.battle_hook, &self.field_hook)
    }

    pub fn hooks_mut(
        &mut self,
    ) -> (
        &mut crate::pokexy_battle_hook::BattleHook,
        &mut crate::pokexy_field_hook::FieldHook,
    ) {
        (&mut self.battle_hook, &mut self.field_hook)
    }

    pub fn set_auto_continue_boot(&mut self, enabled: bool) {
        self.boot_skip.set_enabled(enabled);
    }

    pub fn set_boot_mode(&mut self, mode: i32) {
        self.boot_skip
            .set_mode(crate::pokexy_field_hook::BootSkipMode::from_i32(mode));
    }

    pub fn take_boot_skip_toast(&mut self) -> Option<String> {
        while let Some(msg) = self.boot_skip.take_toast() {
            if let Some(filtered) = self
                .hook_verify
                .observe_toast(msg, &crate::pokexy_hook_verify::VerifySnapshot::default())
            {
                self.hook_toasts.push_back(filtered);
            }
        }
        None
    }

    pub fn take_hook_toast(&mut self) -> Option<String> {
        self.hook_toasts.pop_front()
    }

    pub fn is_boot_skip_active(&self) -> bool {
        self.boot_skip.is_enabled()
    }

    pub fn poll_battle_hook_after_frame(&mut self, _mem: &mut Memory) -> Option<String> {
        self.take_hook_toast()
    }

    fn build_verify_snapshot(
        &self,
        system: &System,
        in_battle: bool,
    ) -> crate::pokexy_hook_verify::VerifySnapshot {
        let has_cro = |target: &str| {
            system.cro.modules.iter().any(|m| {
                let base = m.name.strip_suffix(".cro").unwrap_or(&m.name);
                base.eq_ignore_ascii_case(target)
            })
        };
        let str_live = crate::pokexy_strinput_hook::is_session_live();
        crate::pokexy_hook_verify::VerifySnapshot {
            cro_start_menu: has_cro("DllStartMenu"),
            cro_strinput: has_cro("DllStrInput"),
            cro_lang: has_cro("DllLangSelect"),
            cro_intro: has_cro("DllIntro"),
            cro_starter: has_cro("DllPoke3Select"),
            cro_waza_oboe: has_cro("DllWazaOboe"),
            cro_waza_omoidashi: has_cro("DllWazaOmoidashi"),
            cro_bps: has_cro("DllBattlePartySelect"),
            cro_training: has_cro("DllSparringMenu")
                || has_cro("DllSparring")
                || has_cro("DllTraining"),
            cro_pokelist: has_cro("DllPokeList") || has_cro("DllBox"),
            cro_hologram: has_cro("DllHologramMail"),
            cro_promotion: has_cro("DllPromotion"),
            battle_root_live: self.battle_hook.is_root_menu_live(),
            battle_yesno_live: self.battle_hook.is_yesno_live(),
            battle_pokelist_live: self.battle_hook.is_pokelist_live(),
            battle_prompt_code: self.battle_hook.prompt_state_code(),
            pending_learn_move: crate::pokexy_battle_hook::pending_learn_move_id(),
            in_battle,
            strinput_active: str_live,
            strinput_live: str_live,
            intro_step: crate::pokexy_intro_hook::intro_step_code(),
            camera3d_state: crate::pokexy_field_hook::camera3d_state(),
            hologram_playing: crate::pokexy_facility_hook::is_hologram_playing(),
            promo_edit_mode: crate::pokexy_facility_hook::promotion_edit_mode(),
            facility_kind: crate::pokexy_facility_hook::active_facility_kind(),
            last_move_multi_target: self.battle_hook.last_move_was_multi_target(),
        }
    }

    fn push_filtered_toast(
        &mut self,
        msg: String,
        snap: &crate::pokexy_hook_verify::VerifySnapshot,
    ) {
        if let Some(filtered) = self.hook_verify.observe_toast(msg, snap) {
            self.hook_toasts.push_back(filtered);
        }
    }

    pub fn process_external_toast(
        &mut self,
        msg: String,
        system: &System,
        in_battle: bool,
    ) -> Option<String> {
        let snap = self.build_verify_snapshot(system, in_battle);
        self.hook_verify.observe_toast(msg, &snap)
    }

    pub fn wild_hook_status(&self) -> &'static str {
        if self.dllfield_enc_site.is_some() {
            "CRO+RAM"
        } else if self.text_enc_site.is_some() {
            "TXT+RAM"
        } else if self.dllfield_base.is_some() {
            "RAM-only"
        } else {
            "NoCRO"
        }
    }

    fn read_u32_mem(mem: &mut Memory, addr: u32) -> Option<u32> {
        if !mem.is_readable(addr, 4) {
            return None;
        }
        let mut b = [0u8; 4];
        mem.read_bytes(addr, &mut b);
        Some(u32::from_le_bytes(b))
    }

    fn restore_enc_table(&mut self, mem: &mut Memory) {
        if let Some((addr, orig)) = self.enc_table_backup.take() {
            if mem.is_writable(addr, orig.len() as u32) {
                mem.write_bytes(addr, &orig);
            }
        }
        self.enc_table_target = None;
    }

    fn apply_enc_table_override(&mut self, mem: &mut Memory, species: u16, form: u8, level: u8) {
        if self.enc_table_target == Some((species, form, level)) && self.enc_table_backup.is_some()
        {
            return;
        }
        let delta = live_ram_delta();
        let mut resolved_enc: Option<u32> = None;
        for ptr_addr in [
            LIVE_ZO_ENC_PTR_ADDR,
            addr_with_delta(LIVE_ZO_ENC_PTR_ADDR, delta),
        ] {
            let Some(zo_ptr) = Self::read_u32_mem(mem, ptr_addr) else {
                continue;
            };
            if !(0x0800_0000..0x1000_0000).contains(&zo_ptr) {
                continue;
            }
            let (Some(h10), Some(h14)) = (
                Self::read_u32_mem(mem, zo_ptr.wrapping_add(0x10)),
                Self::read_u32_mem(mem, zo_ptr.wrapping_add(0x14)),
            ) else {
                continue;
            };
            if h10 != h14 && h10 < 0x10_0000 {
                let cand = zo_ptr.wrapping_add(h10).wrapping_add(0x10);
                if mem.is_readable(cand, LIVE_ZO_ENC_TABLE_LEN as u32)
                    && mem.is_writable(cand, LIVE_ZO_ENC_TABLE_LEN as u32)
                {
                    resolved_enc = Some(cand);
                    break;
                }
            }
        }
        let Some(enc_addr) = resolved_enc else {
            return;
        };
        if let Some((prev_addr, _)) = &self.enc_table_backup {
            if *prev_addr != enc_addr {
                self.restore_enc_table(mem);
            }
        }
        if self.enc_table_backup.is_none() {
            let mut orig = vec![0u8; LIVE_ZO_ENC_TABLE_LEN];
            mem.read_bytes(enc_addr, &mut orig);
            self.enc_table_backup = Some((enc_addr, orig));
        }
        if let Some((addr, orig)) = &self.enc_table_backup {
            let mut patched = orig.clone();
            let count = overwrite_enc_table_bytes(&mut patched, species, form, level);
            if count > 0 {
                mem.write_bytes(*addr, &patched);
                self.enc_table_target = Some((species, form, level));
            }
        }
    }

    fn ensure_scanned(&mut self, system: &mut System) {
        if self.scanned {
            return;
        }
        let Some(title) = system.title.as_ref() else {
            return;
        };
        let text = &title.exheader.text;
        let base = text.address;
        let len = text.num_pages.saturating_mul(PAGE_SIZE);
        if len < 0x1000 || !system.memory.is_readable(base, len) {
            return;
        }
        let mut buf = vec![0u8; len as usize];
        system.memory.read_bytes(base, &mut buf);
        let found = scan_text_hooks(base, &buf);
        self.shiny_reroll.site = found.shiny_reroll;
        self.always_shiny.site = found.always_shiny;
        self.shiny_lock.site = found.shiny_lock;
        self.no_encounters.site = found.no_encounters;
        self.exp_hook.site = found.exp_hook;
        self.no_outlines_0.site = found.no_outlines_0;
        self.no_outlines_1.site = found.no_outlines_1;
        self.text_enc_site = found.text_enc_site;
        self.scanned = true;
        log::info!(
            "PokeZPatcher scanned .text 0x{base:08X}+0x{len:X}: shiny_reroll={}, always_shiny={}, shiny_lock={}, no_encounters={}, exp_hook={}, no_outlines={}, text_enc={}",
            found.shiny_reroll.is_some(),
            found.always_shiny.is_some(),
            found.shiny_lock.is_some(),
            found.no_encounters.is_some(),
            found.exp_hook.is_some(),
            found.no_outlines_0.is_some(),
            found.text_enc_site.is_some(),
        );
    }

    fn read_party_levels(mem: &mut Memory) -> ([u8; 6], u8, bool) {
        let mut levels = [0u8; 6];
        let delta = live_ram_delta();
        let badges_addr = addr_with_delta(MISC_BADGES_ADDR, delta);
        let badges = if mem.is_readable(badges_addr, 1) {
            let mut b = [0u8; 1];
            mem.read_bytes(badges_addr, &mut b);
            b[0].count_ones() as u8
        } else {
            0
        };
        let badge_cap = kalos_level_cap_for_badges(badges);
        let mut buf = [0u8; LIVE_PARTY_SLOT_LEN];
        let mut any_non_egg = false;
        let party_base = addr_with_delta(PARTY_BASE_ADDR, delta);
        for i in 0..6usize {
            let addr = party_base.wrapping_add((i as u32) * STRIDE_PARTY_RAM);
            if !mem.is_readable(addr, LIVE_PARTY_SLOT_LEN as u32) {
                break;
            }
            mem.read_bytes(addr, &mut buf);
            if let Some(mon) = pokexy_save::parse_live_ram_party_slot(i + 1, &buf) {
                if !mon.is_egg {
                    any_non_egg = true;
                    levels[i] = mon.level;
                }
            }
        }
        (levels, badge_cap, any_non_egg)
    }

    pub fn sync_before_frame(
        &mut self,
        system: &mut System,
        cfg: &PokeZConfig,
        in_battle: bool,
        wild_cmd: WildEncounterCommand,
    ) {
        self.ensure_scanned(system);
        if !self.scanned {
            return;
        }
        self.frame_counter = self.frame_counter.wrapping_add(1);

        if in_battle {
            self.restore_enc_table(&mut system.memory);
            if self.wild_force_shiny_frames > 0 {
                self.wild_force_shiny_frames -= 1;
            }
        } else {
            match wild_cmd {
                WildEncounterCommand::Trigger {
                    species,
                    form,
                    level,
                    is_shiny,
                } => {
                    self.apply_enc_table_override(&mut system.memory, species, form, level);
                    if is_shiny {
                        self.wild_force_shiny_frames = 4;
                    } else {
                        self.wild_force_shiny_frames = 0;
                    }
                }
                WildEncounterCommand::Vanilla | WildEncounterCommand::Suppress => {
                    self.restore_enc_table(&mut system.memory);
                    self.wild_force_shiny_frames = 0;
                }
            }
        }

        let wild_triggering = !in_battle && matches!(wild_cmd, WildEncounterCommand::Trigger { .. });
        let want_reroll = shiny_reroll_word(cfg.shiny_odds_mode);
        let want_always = (cfg.shiny_odds_mode == 6 || self.wild_force_shiny_frames > 0)
            .then_some(ALWAYS_SHINY_PATCH);
        let want_lock = cfg.disable_shiny_lock.then_some(ARM_NOP);
        let want_no_enc = (cfg.no_random_encounters && !wild_triggering).then_some(ARM_BX_LR);
        let want_no_outlines = cfg.no_outlines.then_some(0u32);

        let mut text_dirty = false;
        let mut cro_dirty: Vec<(String, u32)> = Vec::new();
        text_dirty |= self.shiny_reroll.sync(&mut system.memory, want_reroll);
        text_dirty |= self.always_shiny.sync(&mut system.memory, want_always);
        text_dirty |= self.shiny_lock.sync(&mut system.memory, want_lock);
        text_dirty |= self.no_encounters.sync(&mut system.memory, want_no_enc);
        text_dirty |= self.no_outlines_0.sync(&mut system.memory, want_no_outlines);
        text_dirty |= self.no_outlines_1.sync(&mut system.memory, want_no_outlines);

        if self.dllfield_enc_site.is_none() {
            if let Some(site) = self.text_enc_site {
                let desired = resolve_encounter_patch_word(
                    site.original,
                    in_battle,
                    cfg.no_random_encounters,
                    wild_cmd,
                );
                let cur = self.text_enc_applied.unwrap_or(site.original);
                let prev_was_orig = self.text_enc_applied.is_none();
                let new_is_orig = desired == site.original;
                if cur != desired && system.memory.write32_privileged(site.addr, desired) {
                    self.text_enc_applied = if new_is_orig {
                        None
                    } else {
                        Some(desired)
                    };
                    if prev_was_orig != new_is_orig {
                        text_dirty = true;
                    }
                }
            }
        }

        // Fallback if encounter suppression offsets didn't match (e.g. unknown build): sustain Repel.
        // Only engage after boot/zone load so early title frames never stomp `ENCOUNT_REPEL_STEPS_ADDR`.
        let repel_addr = addr_with_delta(ENCOUNT_REPEL_STEPS_ADDR, live_ram_delta());
        let in_overworld_ready =
            self.frame_counter >= 180 && crate::pokexy_live::live_zone_id() >= 0;
        if self.no_encounters.site.is_none()
            && self.dllfield_enc_site.is_none()
            && self.text_enc_site.is_none()
            && in_overworld_ready
            && system.memory.is_writable(repel_addr, 1)
        {
            if cfg.no_random_encounters && !in_battle && !wild_triggering {
                if self.frame_counter.is_multiple_of(15) {
                    system.memory.write_bytes(repel_addr, &[250]);
                    self.repel_fallback_active = true;
                }
            } else if self.repel_fallback_active {
                system.memory.write_bytes(repel_addr, &[0]);
                self.repel_fallback_active = false;
            }
        } else if self.repel_fallback_active && system.memory.is_writable(repel_addr, 1) {
            system.memory.write_bytes(repel_addr, &[0]);
            self.repel_fallback_active = false;
        }

        // Snapshot pre-battle levels periodically in overworld; evaluate Hard Cap during battle.
        let mut want_exp_zero: Option<u32> = None;
        if !in_battle {
            if self.frame_counter.is_multiple_of(20) || self.was_in_battle {
                let (levels, _, _) = Self::read_party_levels(&mut system.memory);
                self.pre_battle_levels = levels;
            }
        } else if cfg.hard_level_cap {
            let (levels, badge_cap, any_non_egg) = Self::read_party_levels(&mut system.memory);
            if any_non_egg {
                let mut all_capped = true;
                for i in 0..6usize {
                    if levels[i] > 0 && levels[i] < badge_cap.max(self.pre_battle_levels[i]) {
                        all_capped = false;
                        break;
                    }
                }
                if all_capped {
                    want_exp_zero = Some(ARM_MOV_R0_0);
                }
            }
        }
        text_dirty |= self.exp_hook.sync(&mut system.memory, want_exp_zero);

        // Verified FlyMapInSummary (CanUseFlyAnywhere) live RAM function-pointer patch.
        let fly_toggled = self.last_fly_anywhere != Some(cfg.fly_anywhere);
        if !in_battle && (fly_toggled || self.frame_counter.is_multiple_of(15)) {
            self.last_fly_anywhere = Some(cfg.fly_anywhere);
            if cfg.fly_anywhere {
                let delta = live_ram_delta();
                let candidates = [FLY_SUMMARY_ADDR, addr_with_delta(FLY_SUMMARY_ADDR, delta)];
                for addr in candidates {
                    if system.memory.is_readable(addr, 4) && system.memory.is_writable(addr, 4) {
                        let mut word = [0u8; 4];
                        system.memory.read_bytes(addr, &mut word);
                        let cur = u32::from_le_bytes(word);
                        if cur == FLY_SUMMARY_ORIG {
                            system
                                .memory
                                .write_bytes(addr, &FLY_SUMMARY_PATCH.to_le_bytes());
                            self.fly_summary_addr = Some(addr);
                            log::info!("PokeZPatcher: armed CanUseFlyAnywhere at 0x{addr:08X}");
                            break;
                        } else if cur == FLY_SUMMARY_PATCH {
                            self.fly_summary_addr = Some(addr);
                            break;
                        }
                    }
                }
            } else if let Some(addr) = self.fly_summary_addr {
                if system.memory.is_readable(addr, 4) && system.memory.is_writable(addr, 4) {
                    let mut word = [0u8; 4];
                    system.memory.read_bytes(addr, &mut word);
                    if u32::from_le_bytes(word) == FLY_SUMMARY_PATCH {
                        system
                            .memory
                            .write_bytes(addr, &FLY_SUMMARY_ORIG.to_le_bytes());
                        log::info!("PokeZPatcher: restored vanilla Summary action at 0x{addr:08X}");
                    }
                }
                self.fly_summary_addr = None;
            }
        }

        // DllField.cro Turbo Movement / Fast Skates live scan & patch.
        let dllfield = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllField"))
            .map(|m| (m.base, m.size));
        match dllfield {
            None => {
                self.dllfield_base = None;
                self.speed_sites = None;
                self.speed_applied = false;
                self.fishing_slot = PatchSlot::default();
                self.cycle_light_slot = PatchSlot::default();
                self.dllfield_enc_site = None;
                self.dllfield_enc_applied = None;
                self.dllfield_enc_cro = None;
            }
            Some((cro_base, cro_size)) => {
                if self.dllfield_base != Some(cro_base) {
                    self.dllfield_base = Some(cro_base);
                    self.speed_sites = None;
                    self.speed_applied = false;
                    self.fishing_slot = PatchSlot::default();
                    self.cycle_light_slot = PatchSlot::default();
                    self.dllfield_enc_site = None;
                    self.dllfield_enc_applied = None;
                    self.dllfield_enc_cro = None;
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if cro_buf.len() >= 0x1000 {
                        self.speed_sites = scan_dllfield_speed_hooks(cro_base, &cro_buf);
                        self.fishing_slot.site = scan_dllfield_fishing_hook(cro_base, &cro_buf);
                        self.cycle_light_slot.site = scan_dllfield_cycle_light_hook(cro_base, &cro_buf);
                        self.dllfield_enc_site = scan_dllfield_encounter_hook(cro_base, &cro_buf);
                        if self.dllfield_enc_site.is_some() {
                            self.dllfield_enc_cro = Some(("DllField".to_owned(), cro_base));
                        }
                    }
                    if self.dllfield_enc_site.is_none() {
                        let other_cros: Vec<(String, u32, u32)> = system
                            .cro
                            .modules
                            .iter()
                            .filter(|m| !m.name.eq_ignore_ascii_case("DllField"))
                            .map(|m| (m.name.clone(), m.base, m.size))
                            .collect();
                        for (name, base, size) in other_cros {
                            let buf = read_mapped_cro_prefix(&mut system.memory, base, size);
                            if buf.len() >= 0x1000 {
                                if let Some(site) = scan_fixed_encounter_hook(base, &buf) {
                                    self.dllfield_enc_site = Some(site);
                                    self.dllfield_enc_cro = Some((name, base));
                                    break;
                                }
                            }
                        }
                    }
                    log::info!(
                        "PokeZPatcher scanned DllField.cro 0x{cro_base:08X}+0x{cro_size:X} (mapped=0x{:X}): speed_hooks={}, fishing_hook={}, cycle_light_hook={}, wild_enc_hook={:?} @ {:?}",
                        cro_buf.len(),
                        self.speed_sites.is_some(),
                        self.fishing_slot.site.is_some(),
                        self.cycle_light_slot.site.is_some(),
                        self.dllfield_enc_site.map(|s| s.addr),
                        self.dllfield_enc_cro.as_ref().map(|(n, _)| n.as_str()),
                    );
                }
                let want_fishing = cfg.always_bite_fishing.then_some(FISHING_BITE_PATCH);
                if self.fishing_slot.sync(&mut system.memory, want_fishing)
                    && !cro_dirty
                        .iter()
                        .any(|(n, b)| *b == cro_base && n == "DllField")
                {
                    cro_dirty.push(("DllField".to_owned(), cro_base));
                }
                let want_no_cycle_light = cfg.skateboard_mode.then_some(ARM_NOP);
                if self.cycle_light_slot.sync(&mut system.memory, want_no_cycle_light)
                    && !cro_dirty
                        .iter()
                        .any(|(n, b)| *b == cro_base && n == "DllField")
                {
                    cro_dirty.push(("DllField".to_owned(), cro_base));
                }
                if let (Some(site), Some((enc_cro_name, enc_cro_base))) =
                    (self.dllfield_enc_site, self.dllfield_enc_cro.clone())
                {
                    let desired = resolve_encounter_patch_word(
                        site.original,
                        in_battle,
                        cfg.no_random_encounters,
                        wild_cmd,
                    );
                    let cur = Self::read_u32_mem(&mut system.memory, site.addr)
                        .unwrap_or_else(|| self.dllfield_enc_applied.unwrap_or(site.original));
                    let prev_was_orig = cur == site.original;
                    let new_is_orig = desired == site.original;
                    if cur != desired && system.memory.write32_privileged(site.addr, desired) {
                        self.dllfield_enc_applied = if new_is_orig {
                            None
                        } else {
                            Some(desired)
                        };
                        if prev_was_orig != new_is_orig
                            && !cro_dirty
                                .iter()
                                .any(|(n, b)| *b == enc_cro_base && *n == enc_cro_name)
                        {
                            cro_dirty.push((enc_cro_name, enc_cro_base));
                        }
                    }
                }
                if let Some((addr_a, addr_b)) = self.speed_sites {
                    if self.speed_applied != cfg.fast_movement {
                        let (want_a, want_b) = if cfg.fast_movement {
                            (SPEED_PATCH_A, SPEED_PATCH_B)
                        } else {
                            (SPEED_ORIG_A, SPEED_ORIG_B)
                        };
                        let (expect_a, expect_b) = if cfg.fast_movement {
                            (SPEED_ORIG_A, SPEED_ORIG_B)
                        } else {
                            (SPEED_PATCH_A, SPEED_PATCH_B)
                        };
                        let mut wrote = false;
                        if system.memory.is_readable(addr_a, 8) && system.memory.is_readable(addr_b, 8) {
                            let mut cur_a = [0u8; 8];
                            let mut cur_b = [0u8; 8];
                            system.memory.read_bytes(addr_a, &mut cur_a);
                            system.memory.read_bytes(addr_b, &mut cur_b);
                            let cur_a_words = [
                                u32::from_le_bytes(cur_a[0..4].try_into().unwrap()),
                                u32::from_le_bytes(cur_a[4..8].try_into().unwrap()),
                            ];
                            let cur_b_words = [
                                u32::from_le_bytes(cur_b[0..4].try_into().unwrap()),
                                u32::from_le_bytes(cur_b[4..8].try_into().unwrap()),
                            ];
                            if (cur_a_words == expect_a || cur_a_words == want_a)
                                && (cur_b_words == expect_b || cur_b_words == want_b)
                            {
                                wrote |= system.memory.write32_privileged(addr_a, want_a[0]);
                                wrote |= system.memory.write32_privileged(addr_a + 4, want_a[1]);
                                wrote |= system.memory.write32_privileged(addr_b, want_b[0]);
                                wrote |= system.memory.write32_privileged(addr_b + 4, want_b[1]);
                                self.speed_applied = cfg.fast_movement;
                                if wrote
                                    && !cro_dirty
                                        .iter()
                                        .any(|(n, b)| *b == cro_base && n == "DllField")
                                {
                                    cro_dirty.push(("DllField".to_owned(), cro_base));
                                }
                            }
                        }
                    }
                }
            }
        }

        // DllBattle.cro Modern Exp. Share live gate scan & patch (`CalcPartyExpShares`)
        let dllbattle_exp = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllBattle"))
            .map(|m| (m.base, m.size));
        match dllbattle_exp {
            None => {
                self.dllbattle_exp_base = None;
                self.exp_share_slot = PatchSlot::default();
            }
            Some((cro_base, cro_size)) => {
                if self.dllbattle_exp_base != Some(cro_base) {
                    self.dllbattle_exp_base = Some(cro_base);
                    self.exp_share_slot = PatchSlot::default();
                    let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                    if cro_buf.len() >= 0x1000 {
                        self.exp_share_slot.site = scan_dllbattle_exp_share_hook(cro_base, &cro_buf);
                    }
                    log::info!(
                        "PokeZPatcher scanned DllBattle.cro Exp. Share hook @ {:?}",
                        self.exp_share_slot.site.map(|s| s.addr)
                    );
                }
                if self
                    .exp_share_slot
                    .sync(&mut system.memory, exp_share_patch_word(cfg.exp_share_mode))
                    && !cro_dirty
                        .iter()
                        .any(|(n, b)| *b == cro_base && n == "DllBattle")
                {
                    cro_dirty.push(("DllBattle".to_owned(), cro_base));
                }
            }
        }

        if let Some(dirty) = self.battle_hook.sync_before_frame(system, in_battle) {
            if !cro_dirty
                .iter()
                .any(|(n, b)| *b == dirty.1 && *n == dirty.0)
            {
                cro_dirty.push(dirty);
            }
        }
        if let Some(dirty) = self.battle_hook.sync_shinka_before_frame(system) {
            if !cro_dirty
                .iter()
                .any(|(n, b)| *b == dirty.1 && *n == dirty.0)
            {
                cro_dirty.push(dirty);
            }
        }
        text_dirty |= self.field_hook.sync_codebin_before_frame(system);
        if let Some(dirty) = self.field_hook.sync_before_frame(system) {
            if !cro_dirty
                .iter()
                .any(|(n, b)| *b == dirty.1 && *n == dirty.0)
            {
                cro_dirty.push(dirty);
            }
        }
        let mut raw_hook_msgs = Vec::new();
        for dirty in self.boot_skip.sync_before_frame(system) {
            if !cro_dirty
                .iter()
                .any(|(n, b)| *b == dirty.1 && *n == dirty.0)
            {
                cro_dirty.push(dirty);
            }
        }
        while let Some(msg) = self.boot_skip.take_toast() {
            raw_hook_msgs.push(msg);
        }
        let (str_dirty, str_toast) = self.strinput_hook.sync_before_frame(system);
        if let Some(dirty) = str_dirty {
            if !cro_dirty
                .iter()
                .any(|(n, b)| *b == dirty.1 && *n == dirty.0)
            {
                cro_dirty.push(dirty);
            }
        }
        if let Some(msg) = str_toast {
            raw_hook_msgs.push(msg);
        }

        let (intro_dirty, intro_toasts) = self.intro_hook.sync_before_frame(system);
        for dirty in intro_dirty {
            if !cro_dirty
                .iter()
                .any(|(n, b)| *b == dirty.1 && *n == dirty.0)
            {
                cro_dirty.push(dirty);
            }
        }
        raw_hook_msgs.extend(intro_toasts);

        let (fac_dirty, fac_toasts) = self.facility_hook.sync_before_frame(system);
        for dirty in fac_dirty {
            if !cro_dirty
                .iter()
                .any(|(n, b)| *b == dirty.1 && *n == dirty.0)
            {
                cro_dirty.push(dirty);
            }
        }
        raw_hook_msgs.extend(fac_toasts);

        if !raw_hook_msgs.is_empty() {
            let snap = self.build_verify_snapshot(system, in_battle);
            for msg in raw_hook_msgs {
                self.push_filtered_toast(msg, &snap);
            }
        }

        if let Some(lib) = system.recompiled.as_mut() {
            if text_dirty {
                if lib.checks_itself() {
                    let stale = lib.check(&mut system.memory);
                    log::info!(
                        "PokeZPatcher refreshed AOT table after .text patch ({stale} functions run in interpreter)"
                    );
                } else {
                    log::warn!("PokeZPatcher: AOT library lacks origin checks; rebuild title.so for patch verification");
                }
            }
            for (cro_name, cro_base) in cro_dirty {
                lib.place(&cro_name, cro_base, &mut system.memory);
                log::info!(
                    "PokeZPatcher refreshed AOT table for CRO {cro_name} at 0x{cro_base:08X}"
                );
            }
        }
    }

    pub fn sync_after_frame(&mut self, system: &mut System, cfg: &PokeZConfig, in_battle: bool) {
        if cfg.hard_level_cap && (in_battle || self.was_in_battle) {
            let delta = live_ram_delta();
            let badges_addr = addr_with_delta(MISC_BADGES_ADDR, delta);
            let badges = if system.memory.is_readable(badges_addr, 1) {
                let mut b = [0u8; 1];
                system.memory.read_bytes(badges_addr, &mut b);
                b[0].count_ones() as u8
            } else {
                0
            };
            let badge_cap = kalos_level_cap_for_badges(badges);
            let mut buf = [0u8; LIVE_PARTY_SLOT_LEN];
            let party_base = addr_with_delta(PARTY_BASE_ADDR, delta);
            for i in 0..6usize {
                let addr = party_base.wrapping_add((i as u32) * STRIDE_PARTY_RAM);
                if !system.memory.is_readable(addr, LIVE_PARTY_SLOT_LEN as u32)
                    || !system.memory.is_writable(addr, LIVE_PARTY_SLOT_LEN as u32)
                {
                    break;
                }
                system.memory.read_bytes(addr, &mut buf);
                if let Some(mon) = pokexy_save::parse_live_ram_party_slot(i + 1, &buf) {
                    if mon.is_egg {
                        continue;
                    }
                    let eff_cap = badge_cap.max(self.pre_battle_levels[i]);
                    let max_exp = min_exp_for_level(species_growth_rate(mon.species), eff_cap);
                    if mon.level > eff_cap || mon.exp > max_exp {
                        if clamp_live_ram_party_slot_exp(&mut buf, max_exp, eff_cap) {
                            system
                                .memory
                                .write_bytes(addr, &buf[..pokexy_save::SIZE_6STORED]);
                            system.memory.write_bytes(
                                addr.wrapping_add(pokexy_save::LIVE_STATS_OFFSET as u32),
                                &buf[pokexy_save::LIVE_STATS_OFFSET..LIVE_PARTY_SLOT_LEN],
                            );
                        }
                    }
                }
            }
        }
        self.field_hook.sync_after_frame(&mut system.memory);
        let battle_msg = self.battle_hook.sync_after_frame(&mut system.memory);
        let snap = self.build_verify_snapshot(system, in_battle);
        if let Some(msg) = battle_msg {
            self.push_filtered_toast(msg, &snap);
        }
        let verified_msgs = self.hook_verify.poll_after_frame(&snap);
        self.hook_toasts.extend(verified_msgs);
        self.was_in_battle = in_battle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_shiny_reroll_always_shiny_and_lock_in_text_slice() {
        let base = 0x0010_0000u32;
        let mut text = vec![0u8; 0x50_0000];

        // Place shiny reroll at 0x0014_F680 (target 0x14_F67C = SHINY_REROLL_ORIG)
        let rr_off = 0x0004_F680usize;
        text[rr_off - 4..rr_off].copy_from_slice(&SHINY_REROLL_ORIG.to_le_bytes());
        text[rr_off..rr_off + SHINY_REROLL_SIG.len()].copy_from_slice(&SHINY_REROLL_SIG);

        // Place shiny lock & always shiny at 0x0014_F690 and 0x0014_F6A4
        let alw_off = 0x0004_F6A4usize;
        text[alw_off - 0x14..alw_off - 0x10].copy_from_slice(&0x1A00_0005u32.to_le_bytes());
        text[alw_off - 12..alw_off + 4].copy_from_slice(&ALWAYS_SHINY_SIG);

        // Place no_encounters & exp_hook
        let no_enc_off = (NO_ENCOUNTERS_ADDR - base) as usize;
        text[no_enc_off..no_enc_off + 4].copy_from_slice(&NO_ENCOUNTERS_ORIG.to_le_bytes());
        let exp_off = (EXP_HOOK_ADDR - base) as usize;
        text[exp_off..exp_off + 4].copy_from_slice(&EXP_HOOK_ORIG.to_le_bytes());

        let hooks = scan_text_hooks(base, &text);
        assert_eq!(
            hooks.shiny_reroll,
            Some(HookSite {
                addr: 0x0014_F67C,
                original: SHINY_REROLL_ORIG
            })
        );
        assert_eq!(
            hooks.always_shiny,
            Some(HookSite {
                addr: 0x0014_F6A4,
                original: ALWAYS_SHINY_ORIG
            })
        );
        assert_eq!(
            hooks.shiny_lock,
            Some(HookSite {
                addr: 0x0014_F690,
                original: 0x1A00_0005
            })
        );
        assert_eq!(
            hooks.no_encounters,
            Some(HookSite {
                addr: NO_ENCOUNTERS_ADDR,
                original: NO_ENCOUNTERS_ORIG
            })
        );
        assert_eq!(
            hooks.exp_hook,
            Some(HookSite {
                addr: EXP_HOOK_ADDR,
                original: EXP_HOOK_ORIG
            })
        );
    }

    #[test]
    fn scans_empty_or_mismatched_text_safely() {
        let zeros = vec![0u8; 0x2000];
        assert_eq!(scan_text_hooks(0x0010_0000, &zeros), ScannedHooks::default());
        assert_eq!(shiny_reroll_word(0), None);
        assert_eq!(shiny_reroll_word(1), Some(0xE3A0_0002));
        assert_eq!(shiny_reroll_word(4), Some(0xE3A0_0010));
        assert_eq!(shiny_reroll_word(5), Some(0xE3A0_0040));
        assert_eq!(shiny_reroll_word(6), None);
    }

    #[test]
    fn scans_no_outlines_v15_v10_and_dllfield_speed_hooks() {
        let base = 0x0010_0000u32;
        let mut text = vec![0u8; 0x30_0000];
        let v15_off = (NO_OUTLINES_V15_ADDR - base) as usize;
        text[v15_off..v15_off + 4].copy_from_slice(&NO_OUTLINES_ORIG_0.to_le_bytes());
        text[v15_off + 4..v15_off + 8].copy_from_slice(&NO_OUTLINES_ORIG_1.to_le_bytes());
        let hooks15 = scan_text_hooks(base, &text);
        assert_eq!(
            hooks15.no_outlines_0,
            Some(HookSite {
                addr: NO_OUTLINES_V15_ADDR,
                original: NO_OUTLINES_ORIG_0
            })
        );
        assert_eq!(
            hooks15.no_outlines_1,
            Some(HookSite {
                addr: NO_OUTLINES_V15_ADDR + 4,
                original: NO_OUTLINES_ORIG_1
            })
        );

        let mut text10 = vec![0u8; 0x30_0000];
        let v10_off = (NO_OUTLINES_V10_ADDR - base) as usize;
        text10[v10_off..v10_off + 4].copy_from_slice(&NO_OUTLINES_ORIG_0.to_le_bytes());
        text10[v10_off + 4..v10_off + 8].copy_from_slice(&NO_OUTLINES_ORIG_1.to_le_bytes());
        let hooks10 = scan_text_hooks(base, &text10);
        assert_eq!(
            hooks10.no_outlines_0,
            Some(HookSite {
                addr: NO_OUTLINES_V10_ADDR,
                original: NO_OUTLINES_ORIG_0
            })
        );

        let cro_base = 0x0800_0000u32;
        let mut cro = vec![0u8; 0x1000];
        cro[0x100..0x104].copy_from_slice(&SPEED_ORIG_A[0].to_le_bytes());
        cro[0x104..0x108].copy_from_slice(&SPEED_ORIG_A[1].to_le_bytes());
        cro[0x240..0x244].copy_from_slice(&SPEED_ORIG_B[0].to_le_bytes());
        cro[0x244..0x248].copy_from_slice(&SPEED_ORIG_B[1].to_le_bytes());
        assert_eq!(
            scan_dllfield_speed_hooks(cro_base, &cro),
            Some((cro_base + 0x100, cro_base + 0x240))
        );

        // Also matches already-patched speed pairs for toggle-off
        cro[0x100..0x104].copy_from_slice(&SPEED_PATCH_A[0].to_le_bytes());
        cro[0x104..0x108].copy_from_slice(&SPEED_PATCH_A[1].to_le_bytes());
        assert_eq!(
            scan_dllfield_speed_hooks(cro_base, &cro),
            Some((cro_base + 0x100, cro_base + 0x240))
        );

        assert_eq!(scan_dllfield_speed_hooks(cro_base, &vec![0u8; 0x200]), None);
    }

    #[test]
    fn scans_dllfield_encounter_hook_and_overwrites_zo_table() {
        let cro_base = 0x0807_0000u32;
        let mut cro = vec![0u8; 0x6_0000];
        let patch_off = (0x080C_79A8 - cro_base) as usize;
        let check_off = (0x080C_79B0 - cro_base) as usize;
        cro[patch_off..patch_off + 4].copy_from_slice(&0xE3A0_B010u32.to_le_bytes());
        cro[check_off..check_off + 4].copy_from_slice(&DLLFIELD_ENC_CHECK_WORD.to_le_bytes());

        assert_eq!(
            scan_dllfield_encounter_hook(cro_base, &cro),
            Some(HookSite {
                addr: 0x080C_79A8,
                original: 0xE3A0_B010,
            })
        );

        let mut table = vec![0u8; 16];
        // Slot 0: Pidgey #016 Lv 3-4
        table[0..4].copy_from_slice(&[16, 0, 3, 4]);
        // Slot 1: empty (zeros)
        // Slot 2: Fletchling #661 Lv 2-4
        table[8..12].copy_from_slice(&[0x95, 0x02, 2, 4]);
        let n = overwrite_enc_table_bytes(&mut table, 653, 2, 18);
        assert_eq!(n, 2);
        let expected_word = (653u16 | (2u16 << 11)).to_le_bytes();
        assert_eq!(&table[0..4], &[expected_word[0], expected_word[1], 18, 18]);
        assert_eq!(&table[4..8], &[0, 0, 0, 0]);
        assert_eq!(&table[8..12], &[expected_word[0], expected_word[1], 18, 18]);
    }

    #[test]
    fn scans_v10_text_encounter_hook_fallback() {
        let base = 0x0072_0000u32;
        let mut text = vec![0u8; 0x1_0000];
        let patch_off = (0x0072_C9B0 - base) as usize;
        text[patch_off..patch_off + 4].copy_from_slice(&0xE3A0_B010u32.to_le_bytes());
        text[patch_off + 8..patch_off + 12]
            .copy_from_slice(&DLLFIELD_ENC_CHECK_WORD.to_le_bytes());

        let hooks = scan_text_hooks(base, &text);
        assert_eq!(
            hooks.text_enc_site,
            Some(HookSite {
                addr: 0x0072_C9B0,
                original: 0xE3A0_B010,
            })
        );
    }

    #[test]
    fn scans_relocated_dllfield_encounter_hook_by_pattern() {
        let cro_base = 0x0820_0000u32;
        let mut cro = vec![0u8; 0x1000];
        // Decoy `mov r0, #100` without `bl` + `cmp r0, r11` must be skipped
        cro[0x40..0x44].copy_from_slice(&0xE3A0_B010u32.to_le_bytes());
        cro[0x48..0x4C].copy_from_slice(&DLLFIELD_ENC_CHECK_WORD.to_le_bytes());

        // Real relocated pattern at 0x100
        cro[0x100..0x104].copy_from_slice(&0xE1A0_B004u32.to_le_bytes());
        cro[0x104..0x108].copy_from_slice(&0xE1A0_0000u32.to_le_bytes());
        cro[0x108..0x10C].copy_from_slice(&DLLFIELD_ENC_CHECK_WORD.to_le_bytes());
        cro[0x10C..0x110].copy_from_slice(&0xEB00_0010u32.to_le_bytes());
        cro[0x110..0x114].copy_from_slice(&0xE150_000Bu32.to_le_bytes());

        assert_eq!(
            scan_dllfield_encounter_hook(cro_base, &cro),
            Some(HookSite {
                addr: cro_base + 0x100,
                original: 0xE1A0_B004,
            })
        );
    }

    #[test]
    fn reads_mapped_prefix_after_cro_shrink_and_matches_x_low_addr() {
        use zakuro_core::memory::{Memory, MemoryRegion, MemoryState, Permission};

        let mut memory = Memory::new(false, 0x0400_0000);
        let cro_base = 0x0807_0000u32;
        let mapped_len = 0x2000u32;
        let unshrunk_size = 0x5000u32;
        let block = memory.phys.allocate(MemoryRegion::Application, 0x4000).unwrap();
        memory.map(
            cro_base,
            block.addr,
            mapped_len,
            Permission::RW,
            MemoryState::Private,
        );

        // Write speed hooks and an encounter hook pattern (Pass 2b non-r11 orig) inside mapped prefix.
        memory.write_bytes(cro_base + 0x100, &SPEED_ORIG_A[0].to_le_bytes());
        memory.write_bytes(cro_base + 0x104, &SPEED_ORIG_A[1].to_le_bytes());
        memory.write_bytes(cro_base + 0x240, &SPEED_ORIG_B[0].to_le_bytes());
        memory.write_bytes(cro_base + 0x244, &SPEED_ORIG_B[1].to_le_bytes());

        memory.write_bytes(cro_base + 0x300, &0xE594_0010u32.to_le_bytes());
        memory.write_bytes(cro_base + 0x304, &0xE1A0_1005u32.to_le_bytes());
        memory.write_bytes(cro_base + 0x308, &DLLFIELD_ENC_CHECK_WORD.to_le_bytes());
        memory.write_bytes(cro_base + 0x30C, &0xEB00_0020u32.to_le_bytes());
        memory.write_bytes(cro_base + 0x318, &0xE15B_0000u32.to_le_bytes());

        // Whole unshrunk range is NOT readable after ldr:ro::shrink unmaps tail pages.
        assert!(!memory.is_readable(cro_base, unshrunk_size));

        let cro_buf = read_mapped_cro_prefix(&mut memory, cro_base, unshrunk_size);
        assert_eq!(cro_buf.len(), mapped_len as usize);
        assert_eq!(
            scan_dllfield_speed_hooks(cro_base, &cro_buf),
            Some((cro_base + 0x100, cro_base + 0x240))
        );
        assert_eq!(
            scan_dllfield_encounter_hook(cro_base, &cro_buf),
            Some(HookSite {
                addr: cro_base + 0x300,
                original: 0xE594_0010,
            })
        );

        // Pokémon X low-base/v1.0 address (0x0072_C9A8, 0x0072_C9B0) matches in both CRO and .text.
        let low_base = 0x0072_0000u32;
        let mut low_buf = vec![0u8; 0x1_0000];
        let x_off = (0x0072_C9A8 - low_base) as usize;
        low_buf[x_off..x_off + 4].copy_from_slice(&0xE3A0_B014u32.to_le_bytes());
        low_buf[x_off + 8..x_off + 12].copy_from_slice(&DLLFIELD_ENC_CHECK_WORD.to_le_bytes());
        assert_eq!(
            scan_dllfield_encounter_hook(low_base, &low_buf),
            Some(HookSite {
                addr: 0x0072_C9A8,
                original: 0xE3A0_B014,
            })
        );
        assert_eq!(
            scan_text_hooks(low_base, &low_buf).text_enc_site,
            Some(HookSite {
                addr: 0x0072_C9A8,
                original: 0xE3A0_B014,
            })
        );
    }

    #[test]
    fn scans_dllfield_always_bite_fishing_hook() {
        let cro_base = 0x0807_0000u32;
        let mut cro = vec![0u8; 0x1000];
        let off = 0x240usize;
        let words = [
            0xE1A0_6001u32,
            0xE3A0_0064u32,
            0xEBFF_9999u32,
            0xE150_0006u32,
            0xE320_F000u32,
            FISHING_BITE_ORIG,
            0xE3A0_0000u32,
        ];
        for (i, w) in words.iter().enumerate() {
            cro[off + i * 4..off + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        assert_eq!(
            scan_dllfield_fishing_hook(cro_base, &cro),
            Some(HookSite {
                addr: cro_base + (off + 20) as u32,
                original: FISHING_BITE_ORIG,
            })
        );
        // Also recognizes already-patched `b +8` for toggle-off
        cro[off + 20..off + 24].copy_from_slice(&FISHING_BITE_PATCH.to_le_bytes());
        assert_eq!(
            scan_dllfield_fishing_hook(cro_base, &cro),
            Some(HookSite {
                addr: cro_base + (off + 20) as u32,
                original: FISHING_BITE_ORIG,
            })
        );
    }

    #[test]
    fn scans_dllfield_cycle_light_hook_via_rtti_and_signature() {
        let cro_base = 0x0807_0000u32;

        // Pass 1: RTTI -> TypeInfo -> Vtable[4] resolution.
        let mut rtti_cro = vec![0u8; 0x1000];
        let fn_off = 0x180usize;
        let cmp_off = fn_off + 0x40;
        let gate_off = cmp_off + 4;
        rtti_cro[cmp_off..cmp_off + 4].copy_from_slice(&CYCLE_LIGHT_CMP.to_le_bytes());
        rtti_cro[gate_off..gate_off + 4].copy_from_slice(&CYCLE_LIGHT_ORIG.to_le_bytes());

        let rtti_off = 0x400usize;
        rtti_cro[rtti_off..rtti_off + CYCLE_LIGHT_RTTI.len()].copy_from_slice(CYCLE_LIGHT_RTTI);
        let typeinfo_off = 0x500usize;
        let rtti_va = cro_base + rtti_off as u32;
        rtti_cro[typeinfo_off + 4..typeinfo_off + 8].copy_from_slice(&rtti_va.to_le_bytes());
        let vtable_hdr_off = 0x600usize;
        let typeinfo_va = cro_base + typeinfo_off as u32;
        rtti_cro[vtable_hdr_off..vtable_hdr_off + 4].copy_from_slice(&typeinfo_va.to_le_bytes());
        let update_va = cro_base + fn_off as u32;
        rtti_cro[vtable_hdr_off + 4 + 16..vtable_hdr_off + 4 + 20]
            .copy_from_slice(&update_va.to_le_bytes());

        assert_eq!(
            scan_dllfield_cycle_light_hook(cro_base, &rtti_cro),
            Some(HookSite {
                addr: cro_base + gate_off as u32,
                original: CYCLE_LIGHT_ORIG,
            })
        );
        // Recognizes already-patched ARM_NOP when toggling skateboard_mode off.
        rtti_cro[gate_off..gate_off + 4].copy_from_slice(&ARM_NOP.to_le_bytes());
        assert_eq!(
            scan_dllfield_cycle_light_hook(cro_base, &rtti_cro),
            Some(HookSite {
                addr: cro_base + gate_off as u32,
                original: CYCLE_LIGHT_ORIG,
            })
        );

        // Pass 2: 9-word ARM32 signature fallback without RTTI.
        let mut sig_cro = vec![0u8; 0x1000];
        let off = 0x200usize;
        let words = [
            0xE591_0170u32,
            0xE350_0000u32,
            0x1590_0040u32,
            0x1350_0000u32,
            0x0A00_0003u32,
            0xE3A0_0001u32,
            0xEBFC_90FEu32,
            CYCLE_LIGHT_CMP,
            CYCLE_LIGHT_ORIG,
        ];
        for (i, w) in words.iter().enumerate() {
            sig_cro[off + i * 4..off + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        assert_eq!(
            scan_dllfield_cycle_light_hook(cro_base, &sig_cro),
            Some(HookSite {
                addr: cro_base + (off + 32) as u32,
                original: CYCLE_LIGHT_ORIG,
            })
        );
        sig_cro[off + 32..off + 36].copy_from_slice(&ARM_NOP.to_le_bytes());
        assert_eq!(
            scan_dllfield_cycle_light_hook(cro_base, &sig_cro),
            Some(HookSite {
                addr: cro_base + (off + 32) as u32,
                original: CYCLE_LIGHT_ORIG,
            })
        );
    }

    #[test]
    fn scans_dllbattle_exp_share_hook_and_decouples_wild_encounters() {
        let cro_base = 0x080F_0000u32;
        let mut cro = vec![0u8; 0x1000];
        let off = 0x3C0usize;
        for (i, w) in DLLBATTLE_EXP_SHARE_SIG.iter().enumerate() {
            cro[off + i * 4..off + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        assert_eq!(
            scan_dllbattle_exp_share_hook(cro_base, &cro),
            Some(HookSite {
                addr: cro_base + (off + 0x0C) as u32,
                original: DLLBATTLE_EXP_SHARE_ORIG,
            })
        );
        assert_eq!(exp_share_patch_word(0), None);
        assert_eq!(exp_share_patch_word(1), Some(DLLBATTLE_EXP_SHARE_ON));
        assert_eq!(exp_share_patch_word(2), Some(DLLBATTLE_EXP_SHARE_OFF));

        let orig = 0xE3A0_B010u32;
        let trig = WildEncounterCommand::Trigger {
            species: 664,
            form: 0,
            level: 3,
            is_shiny: false,
        };
        assert_eq!(resolve_encounter_patch_word(orig, false, true, trig), DLLFIELD_ENC_INSTANT);
        assert_eq!(
            resolve_encounter_patch_word(orig, false, true, WildEncounterCommand::Vanilla),
            DLLFIELD_ENC_SUPPRESS
        );
        assert_eq!(
            resolve_encounter_patch_word(orig, false, false, WildEncounterCommand::Vanilla),
            orig
        );
        assert_eq!(resolve_encounter_patch_word(orig, true, true, trig), orig);
    }
}
