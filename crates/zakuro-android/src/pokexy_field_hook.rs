//! Direct ARM32 runtime hooks for `DllField.cro` (`FieldMenu` subscreen tab & PSS subproc control)
//! and one-shot fast-boot skipping of `DllTitle.cro` / `DllStartMenu.cro` when launching via
//! Pokémon Z Main Menu "TAP TO CONTINUE".

#![allow(dead_code)]

use crate::pokexy_battle_hook::{encode_arm_branch, encode_arm_cond_branch, DirectResult};
use crate::pokexy_patches::read_mapped_cro_prefix;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use zakuro_core::memory::Memory;
use zakuro_core::System;

const CRO_MAGIC: u32 = 0x304F_5243; // "CRO0"
const CAVE_SIZE: usize = 0x5B8;
const MAILBOX_SIZE: usize = 0x48;
const KUSA_MB_OFFSET: u32 = 0x600;
const KUSA_MB_SIZE: usize = 0x90;
const HAVE_WAZA_TRAMP_OFFSET: u32 = KUSA_MB_OFFSET;
const HAVE_WAZA_TRAMP_SIZE: usize = KUSA_MB_SIZE;
const PROXY_MM_OFFSET: u32 = 0x690;
const PROXY_MM_SIZE: usize = 0x8B0;
const TOTAL_CAVE_BYTES: usize = 0xF40;
const BSS_TAIL_RESERVE: u32 = 0x180;
const CODEBIN_CAVE_WORDS: usize = 72; // 288 bytes <= 0x124 trailing cave in Pokémon X code.bin

const FS_MB_CMD: u32 = 0x00;
const FS_MB_SKILL_ID: u32 = 0x04;
const FS_MB_PARTY_SLOT: u32 = 0x08;
const FS_MB_RESULT: u32 = 0x0C;
const FS_MB_HB_FSYS: u32 = 0x14;
const FS_MB_FLY_HDR: u32 = 0x18;
const FS_MB_HM_FREEDOM_EN: u32 = 0x20;
const FS_MB_HM_TABLE: u32 = 0x24;
const FS_MB_SIZE: usize = 0x80;

const FS_CMD_NONE: u32 = 0;
const FS_CMD_EXEC: u32 = 1;
const FS_CMD_FLY: u32 = 2;
const FS_DISPATCH_DISPLACED_INSN: u32 = 0xE92D_4FF8;
const HAVE_WAZA_PLT_STUB_INSN: u32 = 0xE51F_F004;
pub const OBSTACLE_HM_MOVE_IDS: [u16; 5] = [15, 57, 70, 127, 249];
const CAM3D_TRAMP_OFFSET: u32 = 0x370;
const SHOOT_TRAMP_OFFSET: u32 = 0x398;
const EFF_TRAMP_OFFSET: u32 = 0x3C4;
const EFF_TRAMP_SIZE: usize = 0x1F4;

pub const MAX_KUSA_ACTORS: usize = 6;
const KMB_EFF_HB: u32 = 0x00;
const KMB_EFF_MGR: u32 = 0x04;
const KMB_READY: u32 = 0x08;
const KMB_SPAWN_COUNT: u32 = 0x10;
const KMB_ATTR_COUNT: u32 = 0x14;
const KMB_ACTORS_BASE: u32 = 0x18;
const KMB_ACTOR_STRIDE: u32 = 20;
const KA_ACTIVE: u32 = 0x00;
const KA_MOVE_STATE: u32 = 0x01;
const KA_SPAWN_REQ: u32 = 0x02;
const KA_EVICT_SLOT: u32 = 0x03;
const KA_POS_X: u32 = 0x04;
const KA_LIVE_ATTR: u32 = 0x10;

static CAMERA3D_STATE: AtomicU8 = AtomicU8::new(0);
static LIVE_FIELD_MAP_ADDR: AtomicU32 = AtomicU32::new(0);

/// Returns live Photo Spots mode from `DllField.cro` (`app::camera3d`):
/// `0` = inactive, `1` = Viewfinder (`Camera3DMain`), `2` = Shooting/Review (`Shooting`).
pub fn camera3d_state() -> u8 {
    CAMERA3D_STATE.load(Ordering::Acquire)
}

pub fn reset_camera3d_state() {
    CAMERA3D_STATE.store(0, Ordering::Release);
}

pub fn live_field_map_addr() -> u32 {
    LIVE_FIELD_MAP_ADDR.load(Ordering::Acquire)
}

pub fn clear_live_field_map_addr() {
    LIVE_FIELD_MAP_ADDR.store(0, Ordering::Release);
}

fn resolve_field_map_from_fsys(mem: &mut Memory, ptr: u32) -> Option<u32> {
    let is_heap_ptr = |p: u32| (0x0800_0000..0x3800_0000).contains(&p) && (p & 3) == 0;
    let rd32 = |m: &mut Memory, addr: u32| -> Option<u32> {
        if !is_heap_ptr(addr) || !m.is_readable(addr, 4) {
            return None;
        }
        let mut b = [0u8; 4];
        m.read_bytes(addr, &mut b);
        Some(u32::from_le_bytes(b))
    };
    let rd16 = |m: &mut Memory, addr: u32| -> Option<u16> {
        if !is_heap_ptr(addr) || !m.is_readable(addr, 2) {
            return None;
        }
        let mut b = [0u8; 2];
        m.read_bytes(addr, &mut b);
        Some(u16::from_le_bytes(b))
    };
    let is_valid_mm_fmap = |m: &mut Memory, cand: u32| -> bool {
        is_heap_ptr(cand)
            && rd32(m, cand.wrapping_add(0x1490)).is_some_and(is_heap_ptr)
            && rd16(m, cand.wrapping_add(0x1494)).is_some_and(|c| (1..=256).contains(&c))
    };
    if !is_heap_ptr(ptr) {
        return None;
    }
    // 1. ptr is fmap_A -> +0x50 -> FieldSystem -> +0x1C -> +0x20 -> fmap_B (DllField.cro:0x08644C)
    if let Some(fmap_b) = rd32(mem, ptr.wrapping_add(0x50))
        .filter(|&p| is_heap_ptr(p))
        .and_then(|fsys| rd32(mem, fsys.wrapping_add(0x1C)))
        .filter(|&p| is_heap_ptr(p))
        .and_then(|p| rd32(mem, p.wrapping_add(0x20)))
        .filter(|&cand| is_valid_mm_fmap(mem, cand))
    {
        return Some(fmap_b);
    }
    // 2. ptr is FieldSystem -> +0x1C -> +0x20 -> fmap_B (DllField.cro:0x086450)
    if let Some(fmap_b) = rd32(mem, ptr.wrapping_add(0x1C))
        .filter(|&p| is_heap_ptr(p))
        .and_then(|p| rd32(mem, p.wrapping_add(0x20)))
        .filter(|&cand| is_valid_mm_fmap(mem, cand))
    {
        return Some(fmap_b);
    }
    // 3. Direct / legacy fallbacks validated to carry MoveModel array (+0x1490/+0x1494)
    for cand in [
        rd32(mem, ptr.wrapping_add(0x8AC)),
        rd32(mem, ptr.wrapping_add(0x48)),
        Some(ptr),
    ]
    .into_iter()
    .flatten()
    {
        if is_valid_mm_fmap(mem, cand) {
            return Some(cand);
        }
    }
    None
}

// Mailbox offsets (bytes relative to `mailbox_addr`):
const MB_HEARTBEAT: u32 = 0x00;
const MB_FIELD_MENU_PTR: u32 = 0x04;
const MB_STATE_PACK: u32 = 0x08;
const MB_CMD: u32 = 0x0C;
const MB_ARG0: u32 = 0x10;
const MB_ARG1: u32 = 0x14;
const MB_ARG2: u32 = 0x18;
const MB_ACK_SEQ: u32 = 0x1C;
const MB_CAM3D_HB: u32 = 0x20;
const MB_CAM3D_PTR: u32 = 0x24;
const MB_SHOOT_HB: u32 = 0x28;
const MB_SHOOT_STATE: u32 = 0x2C;
const MB_KUSA_CMD: u32 = 0x30;
const MB_KUSA_MGR: u32 = 0x34;
const MB_KUSA_POS_X: u32 = 0x38;
const MB_KUSA_POS_Y: u32 = 0x3C;
const MB_KUSA_POS_Z: u32 = 0x40;
const MB_KUSA_ACK: u32 = 0x44;

const KUSA_CMD_NONE: u32 = 0;
const KUSA_CMD_HIDE: u32 = 1;
const KUSA_CMD_SHOW: u32 = 2;

const CMD_NONE: u32 = 0;
const CMD_SET_TAB: u32 = 1;
const CMD_PSS_SUBPROC: u32 = 2;
const CMD_PSS_VIA_MENU: u32 = 3;
const CMD_FIELD_EVENT: u32 = 4;

/// Packs `(slot_76, next_state, ac_val)` into `MB_ARG2` (`0xFF` = skip field write).
pub const fn pack_field_event_arg2(slot_76: u8, next_state: u8, ac_val: u8) -> u32 {
    (slot_76 as u32) | ((next_state as u32) << 8) | ((ac_val as u32) << 16)
}

const FM_UPDATE_HOOK_OFFSET: usize = 0x3C; // offset of `ldrb r1, [r4, #0xbc]` inside FM_UPDATE_SIG
const FM_CHECK_TRIGGER_HOOK_OFFSET: usize = 0x18; // offset of `str r5, [r4, #0xa4]` inside FM_CHECK_TRIGGER_SIG
const FM_CHECK_TRIGGER_RET1_OFFSET: usize = 0x40; // offset of `mov r0, #1; pop {r3..r7, pc}` inside CheckEventTrigger

// Masked ARM32 signatures verified against Pokémon X `DllField.cro`, `DllTitle.cro`, `DllStartMenu.cro`:
const FM_UPDATE_SIG: [(u32, u32); 16] = [
    (0xE92D_4010, 0xFFFF_FFFF), // push {r4, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (0xE5D0_0020, 0xFFFF_FFFF), // ldrb r0, [r0, #0x20]
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0x13A0_0001, 0xFFFF_FFFF), // movne r0, #1
    (0x1A00_0000, 0xFF00_0000), // bne <any>
    (0xE5D4_009A, 0xFFFF_FFFF), // ldrb r0, [r4, #0x9a]
    (0xE350_0001, 0xFFFF_FFFF), // cmp r0, #1
    (0x1A00_0000, 0xFF00_0000), // bne <any>
    (0xE5D4_0091, 0xFFFF_FFFF), // ldrb r0, [r4, #0x91]
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0x0594_0070, 0xFFFF_FFFF), // ldreq r0, [r4, #0x70]
    (0x0B00_0000, 0xFF00_0000), // bleq <any>
    (0xE1A0_0004, 0xFFFF_FFFF), // mov r0, r4
    (0xEB00_0000, 0xFF00_0000), // bl <any>
    (0xE5D4_10BC, 0xFFFF_FFFF), // ldrb r1, [r4, #0xbc] (hook site)
];

const FM_REQ_TAB_SIG: [(u32, u32); 11] = [
    (0xE92D_4008, 0xFFFF_FFFF), // push {r3, lr}
    (0xE5D0_2074, 0xFFFF_FFFF), // ldrb r2, [r0, #0x74]
    (0xE152_0001, 0xFFFF_FFFF), // cmp r2, r1
    (0x03A0_1004, 0xFFFF_FFFF), // moveq r1, #4
    (0x05C0_10B3, 0xFFFF_FFFF), // strbeq r1, [r0, #0xb3]
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE5D0_20BC, 0xFFFF_FFFF), // ldrb r2, [r0, #0xbc]
    (0xE5C0_10B3, 0xFFFF_FFFF), // strb r1, [r0, #0xb3]
    (0xE352_0031, 0xFFFF_FFFF), // cmp r2, #49
    (0x13A0_1033, 0xFFFF_FFFF), // movne r1, #51
    (0x15C0_10BC, 0xFFFF_FFFF), // strbne r1, [r0, #0xbc]
];

const FM_STATE2_CONFIG_SIG: [(u32, u32); 12] = [
    (0xE594_00A8, 0xFFFF_FFFF), // ldr r0, [r4, #0xa8]
    (0xE380_0502, 0xFFFF_FFFF), // orr r0, r0, #0x800000
    (0xE584_00A8, 0xFFFF_FFFF), // str r0, [r4, #0xa8]
    (0xE3A0_0034, 0xFFFF_FFFF), // mov r0, #52
    (0xE8BD_81F0, 0xFFFF_FFFF), // pop {r4..r8, pc}
    (0xE594_0044, 0xFFFF_FFFF), // ldr r0, [r4, #0x44]
    (0xE280_00B8, 0xFFFF_FFFF), // add r0, r0, #0xb8
    (0xEB00_0000, 0xFF00_0000), // bl PssSubProcConfigMenu (offset +0x1C)
    (0xE3A0_0003, 0xFFFF_FFFF), // mov r0, #3
    (0xE8BD_81F0, 0xFFFF_FFFF), // pop {r4..r8, pc}
    (0xE3A0_0002, 0xFFFF_FFFF), // mov r0, #2
    (0xE8BD_81F0, 0xFFFF_FFFF), // pop {r4..r8, pc}
];
const FM_STATE2_CONFIG_BL_OFFSET: usize = 0x1C;

const FM_CHECK_TRIGGER_SIG: [(u32, u32); 10] = [
    (0xE92D_40F8, 0xFFFF_FFFF), // push {r3, r4, r5, r6, r7, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (0xE5D0_0091, 0xFFFF_FFFF), // ldrb r0, [r0, #0x91]
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0x0A00_0000, 0xFF00_0000), // beq <ret0>
    (0xE3A0_5000, 0xFFFF_FFFF), // mov r5, #0
    (0xE584_50A4, 0xFFFF_FFFF), // str r5, [r4, #0xa4] (hook site #2)
    (0xE1A0_100D, 0xFFFF_FFFF), // mov r1, sp
    (0xE1A0_0004, 0xFFFF_FFFF), // mov r0, r4
    (0xE584_50A8, 0xFFFF_FFFF), // str r5, [r4, #0xa8]
];

const CAM3D_UPDATE_HOOK_OFFSET: usize = 0x08;
const CAM3D_DISPLACED_INSN: u32 = 0xE590_00B4; // ldr r0, [r0, #0xb4]
const CAM3D_UPDATE_SIG: [(u32, u32); 10] = [
    (0xE92D_4010, 0xFFFF_FFFF), // push {r4, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (CAM3D_DISPLACED_INSN, 0xFFFF_FFFF), // ldr r0, [r0, #0xb4] <-- hook site
    (0xE5D0_1004, 0xFFFF_FFFF), // ldrb r1, [r0, #0x4]
    (0xE351_0000, 0xFFFF_FFFF), // cmp r1, #0
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE590_1000, 0xFFFF_FFFF), // ldr r1, [r0]
    (0xE591_1008, 0xFFFF_FFFF), // ldr r1, [r1, #0x8]
    (0xE12F_FF31, 0xFFFF_FFFF), // blx r1
    (0xE594_00BC, 0xFFFF_FFFF), // ldr r0, [r4, #0xbc]
];

const CAM3D_SHOOT_HOOK_OFFSET: usize = 0x08;
const CAM3D_SHOOT_DISPLACED_INSN: u32 = 0xE5D0_0008; // ldrb r0, [r0, #0x8]
const CAM3D_SHOOT_SIG: [(u32, u32); 8] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (CAM3D_SHOOT_DISPLACED_INSN, 0xFFFF_FFFF), // ldrb r0, [r0, #0x8] <-- hook site
    (0xE24D_D010, 0xFFFF_FFFF), // sub sp, sp, #16
    (0xE3A0_6001, 0xFFFF_FFFF), // mov r6, #1
    (0xE350_0007, 0xFFFF_FFFF), // cmp r0, #7
    (0x379F_F100, 0xFFFF_FFFF), // ldrlo pc, [pc, r0, lsl #2]
    (0xEA00_0000, 0xFF00_0000), // b <any>
];

/// Shared 8-word prologue of `DllField.cro`'s `HideStaticGrass` (`0x8486C`, `+0xB0 == 0xE3A03000`)
/// and `ShowStaticGrass` (`0x8498C`, `+0xB0 == 0xE3A03001`), both `(kusa_mgr, &Vec3f)`.
const KUSA_TILE_VIS_PROLOGUE_SIG: [(u32, u32); 8] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xED2D_8B02, 0xFFFF_FFFF), // vpush {d8}
    (0xEDD1_1A00, 0xFFFF_FFFF), // vldr s3, [r1]
    (0xED90_0A03, 0xFFFF_FFFF), // vldr s0, [r0, #0xc]
    (0xED91_1A02, 0xFFFF_FFFF), // vldr s2, [r1, #8]
    (0xE590_C038, 0xFFFF_FFFF), // ldr r12, [r0, #0x38]
    (0xEEC1_0A80, 0xFFFF_FFFF), // vsub.f32 s1, s3, s0
    (0xEEFD_0AE0, 0xFFFF_FFFF), // ...
];

const EFF_MGR_UPDATE_ENTRY_OFFSET: usize = 0x14;
const EFF_MGR_UPDATE_SLOT_OFFSET: usize = 0x5C;
const EFF_ENTRY_DISPLACED_INSN: u32 = 0xE590_00E4; // ldr r0, [r0, #0xe4]
const EFF_SLOT_DISPLACED_INSN: u32 = 0xE594_0004; // ldr r0, [r4, #0x4]
const EFF_MGR_UPDATE_SIG: [(u32, u32); 8] = [
    (0xE92D_43F0, 0xFFFF_FFFF), // push {r4..r9, lr}
    (0xE1A0_6000, 0xFFFF_FFFF), // mov r6, r0
    (0xE3A0_5000, 0xFFFF_FFFF), // mov r5, #0
    (0xED2D_8B02, 0xFFFF_FFFF), // vpush {d8}
    (0xE24D_D00C, 0xFFFF_FFFF), // sub sp, sp, #12
    (EFF_ENTRY_DISPLACED_INSN, 0xFFFF_FFFF), // ldr r0, [r0, #0xe4]
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0x9A00_0000, 0xFF00_0000), // bls <any>
];

const ADD_EFFECT_SIG: [(u32, u32); 8] = [
    (0xE92D_0070, 0xFFFF_FFFF), // push {r4, r5, r6}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (0xE590_50E4, 0xFFFF_FFFF), // ldr r5, [r0, #0xe4]
    (0xE59F_6000, 0xFFFF_F000), // ldr r6, [pc, #imm]
    (0xE3A0_0000, 0xFFFF_FFFF), // mov r0, #0
    (0xE355_0000, 0xFFFF_FFFF), // cmp r5, #0
    (0x8594_30E0, 0xFFFF_FFFF), // ldrhi r3, [r4, #0xe0]
    (0x9A00_0000, 0xFF00_0000), // bls <any>
];

const REMOVE_EFFECT_SIG: [(u32, u32); 8] = [
    (0xE590_20E4, 0xFFFF_FFFF), // ldr r2, [r0, #0xe4]
    (0xE152_0001, 0xFFFF_FFFF), // cmp r2, r1
    (0x9A00_0000, 0xFF00_0000), // bls <any>
    (0xE3A0_2057, 0xFFFF_FFFF), // mov r2, #87
    (0xE590_00E0, 0xFFFF_FFFF), // ldr r0, [r0, #0xe0]
    (0xE001_0291, 0xFFFF_FFFF), // mul r1, r1, r2
    (0xE790_2101, 0xFFFF_FFFF), // ldr r2, [r0, r1, lsl #2]
    (0xE352_0000, 0xFFFF_FFFF), // cmp r2, #0
];

const KUSA_INIT_ATTR_SIG: [(u32, u32); 9] = [
    (0xE59D_01C8, 0xFFFF_FFFF), // ldr r0, [sp, #0x1c8]
    (0xE28D_2F49, 0xFFFF_FFFF), // add r2, sp, #292
    (0xE28D_1008, 0xFFFF_FFFF), // add r1, sp, #8
    (0xEB00_0000, 0xFF00_0000), // bl GetMapAttr (+0x0C)
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0xE320_F000, 0xFFFF_FFFF), // nop
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE59D_0124, 0xFFFF_FFFF), // ldr r0, [sp, #0x124]
    (0xEB00_0000, 0xFF00_0000), // bl IsEncGrass (+0x20)
];
const KUSA_INIT_GET_ATTR_BL_OFF: usize = 0x0C;
const KUSA_INIT_IS_GRASS_BL_OFF: usize = 0x20;

const KUSA_WRAP_ATTR_SIG: [(u32, u32); 9] = [
    (0xE59D_033C, 0xFFFF_FFFF), // ldr r0, [sp, #0x33c]
    (0xE28D_2F7E, 0xFFFF_FFFF), // add r2, sp, #504
    (0xE28D_1060, 0xFFFF_FFFF), // add r1, sp, #96
    (0xEB00_0000, 0xFF00_0000), // bl FieldMoveModel::GetMapAttrWrapped (0x10E0 -> 0x3A4B74) (+0x0C)
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0xE3E0_5000, 0xFFFF_FFFF), // mvn r5, #0
    (0x058D_51F8, 0xFFFF_FFFF), // streq r5, [sp, #0x1f8]
    (0xE59D_01F8, 0xFFFF_FFFF), // ldr r0, [sp, #0x1f8]
    (0xEB00_0000, 0xFF00_0000), // bl <any>
];
const KUSA_WRAP_ATTR_BL_OFF: usize = 0x0C;

fn decode_arm_bl_target(bl_addr: u32, insn: u32) -> Option<u32> {
    if (insn & 0x0F00_0000) != 0x0B00_0000 {
        return None;
    }
    let imm = (((insn & 0x00FF_FFFF) as i32) << 8) >> 8;
    Some(bl_addr.wrapping_add(8).wrapping_add((imm << 2) as u32))
}

const TITLE_MOVIE_SIG: [(u32, u32); 6] = [
    (0xE92D_4010, 0xFFFF_FFFF), // push {r4, lr}
    (0xE1A0_4000, 0xFFFF_FFFF), // mov r4, r0
    (0xE590_0048, 0xFFFF_FFFF), // ldr r0, [r0, #0x48] (patch site: +0x08)
    (0xE350_0000, 0xFFFF_FFFF), // cmp r0, #0
    (0xE594_0044, 0xFFFF_FFFF), // ldr r0, [r4, #0x44]
    (0x0A00_0000, 0xFF00_0000), // beq <any>
];

const TITLE_MOVIE_FINISH_SIG: [(u32, u32); 3] = [
    (0xE3A0_0001, 0xFFFF_FFFF), // mov r0, #1
    (0xE584_004C, 0xFFFF_FFFF), // str r0, [r4, #0x4c]
    (0xE8BD_8010, 0xFFFF_FFFF), // pop {r4, pc}
];

const TITLE_PROC_SIG: [(u32, u32); 9] = [
    (0xE590_6018, 0xFFFF_FFFF), // ldr r6, [r0, #0x18]
    (0xE595_0020, 0xFFFF_FFFF), // ldr r0, [r5, #0x20]
    (0xEB00_0000, 0xFF00_0000), // bl TitleDisp::Update (patch site: +0x08 -> mov r0, #2)
    (0xE350_0002, 0xFFFF_FFFF), // cmp r0, #2
    (0xE585_0024, 0xFFFF_FFFF), // str r0, [r5, #0x24]
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE350_0003, 0xFFFF_FFFF), // cmp r0, #3
    (0x0A00_0000, 0xFF00_0000), // beq <any>
    (0xE350_0004, 0xFFFF_FFFF), // cmp r0, #4
];

const START_MENU_UPDATE_SIG: [(u32, u32); 8] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xE590_4024, 0xFFFF_FFFF), // ldr r4, [r0, #0x24]
    (0xE59F_0000, 0xFFFF_F000), // ldr r0, [pc, #imm]
    (0xE284_5004, 0xFFFF_FFFF), // add r5, r4, #4
    (0xE594_1008, 0xFFFF_FFFF), // ldr r1, [r4, #0x8]
    (0xE080_1181, 0xFFFF_FFFF), // add r1, r0, r1, lsl #3
    (0xE591_0004, 0xFFFF_FFFF), // ldr r0, [r1, #4]
    (0xE591_1000, 0xFFFF_FFFF), // ldr r1, [r1]
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BootSkipMode {
    #[default]
    Disabled = 0,
    Continue = 1,
    NewGame = 2,
    MysteryGift = 3,
}

impl BootSkipMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Continue,
            2 => Self::NewGame,
            3 => Self::MysteryGift,
            _ => Self::Disabled,
        }
    }

    pub fn is_active(self) -> bool {
        !matches!(self, Self::Disabled)
    }
}

pub fn start_menu_choice_patch(choice: u8) -> [u32; 9] {
    [
        0xE590_1024,                     // ldr r1, [r0, #0x24] (MainSystem*)
        0xE351_0000,                     // cmp r1, #0
        0x1591_1004,                     // ldrne r1, [r1, #0x4] (StartMenuParam*)
        0xE351_0000,                     // cmp r1, #0
        0xE3A0_2000 | (choice as u32),   // mov r2, #<choice> (0=Continue, 1=MysteryGift)
        0x15C1_2001,                     // strbne r2, [r1, #0x1] (choice)
        0xE3A0_2000,                     // mov r2, #0
        0x15C1_2002,                     // strbne r2, [r1, #0x2] (canceled = 0)
        0xE3A0_0001,                     // mov r0, #1 (PROC_RES_FINISH)
    ]
}

const START_MENU_PATCH_TAIL: u32 = 0xE12F_FF1E; // bx lr

const HAVE_WAZA_PLT_BL_OFFSET: usize = 0x24;
const HAVE_WAZA_SIG: [(u32, u32); 12] = [
    (0xE92D_4070, 0xFFFF_FFFF), // push {r4, r5, r6, lr}
    (0xE591_0008, 0xFFFF_FFFF), // ldr r0, [r1, #8]
    (0xE591_4004, 0xFFFF_FFFF), // ldr r4, [r1, #4]
    (0xE6FF_5070, 0xFFFF_FFFF), // uxth r5, r0
    (0xEB00_0000, 0xFF00_0000), // bl <any>
    (0xE590_000C, 0xFFFF_FFFF), // ldr r0, [r0, #0xc]
    (0xE1A0_2005, 0xFFFF_FFFF), // mov r2, r5
    (0xE1A0_1004, 0xFFFF_FFFF), // mov r1, r4
    (0xE590_001C, 0xFFFF_FFFF), // ldr r0, [r0, #0x1c]
    (0xEB00_0000, 0xFF00_0000), // bl PokeParty::FindWaza PLT (+0x24)
    (0xE374_0001, 0xFFFF_FFFF), // cmn r4, #1
    (0x0A00_0002, 0xFFFF_FFFF), // beq <any>
];

const FS_DISPATCH_SIG: [(u32, u32); 8] = [
    (FS_DISPATCH_DISPLACED_INSN, 0xFFFF_FFFF), // push {r3..r11, lr}
    (0xE1A0_4001, 0xFFFF_FFFF),               // mov r4, r1
    (0xE3A0_5000, 0xFFFF_FFFF),               // mov r5, #0
    (0xE1B0_8000, 0xFFFF_FFFF),               // movs r8, r0
    (0xE591_001C, 0xFFFF_FFFF),               // ldr r0, [r1, #0x1c]
    (0xE590_71D8, 0xFFFF_FFFF),               // ldr r7, [r0, #0x1d8]
    (0x0A00_0000, 0xFF00_0000),               // beq <any>
    (0xE3A0_1005, 0xFFFF_FFFF),               // mov r1, #5
];

const FS_INIT_CHECK_SIG: [(u32, u32); 10] = [
    (0xE92D_4FF0, 0xFFFF_FFFF),
    (0xE24D_DF41, 0xFFFF_FFFF),
    (0xE1A0_4001, 0xFFFF_FFFF),
    (0xE1A0_9000, 0xFFFF_FFFF),
    (0xE3A0_0000, 0xFFFF_FFFF),
    (0xE581_0000, 0xFFFF_FFFF),
    (0xE581_0004, 0xFFFF_FFFF),
    (0xE581_0008, 0xFFFF_FFFF),
    (0xE581_000C, 0xFFFF_FFFF),
    (0xE1D9_0EB0, 0xFFFF_FFFF),
];

const FS_CHECK_CAN_USE_SIG: [(u32, u32); 8] = [
    (0xE351_000A, 0xFFFF_FFFF),
    (0xE92D_4010, 0xFFFF_FFFF),
    (0x3A00_0005, 0xFFFF_FFFF),
    (0xE3A0_2000, 0xFFFF_FFFF),
    (0xE1A0_1002, 0xFFFF_FFFF),
    (0xE1A0_0002, 0xFFFF_FFFF),
    (0xE1A0_0000, 0xFFFF_FFFF),
    (0xE3A0_0001, 0xFFFF_FFFF),
];

const FS_EXECUTE_SIG: [(u32, u32); 8] = [
    (0xE92D_4070, 0xFFFF_FFFF),
    (0xE1A0_6000, 0xFFFF_FFFF),
    (0xE590_0004, 0xFFFF_FFFF),
    (0xE1A0_5001, 0xFFFF_FFFF),
    (0xE590_416C, 0xFFFF_FFFF),
    (0xE354_0000, 0xFFFF_FFFF),
    (0x0A00_000D, 0xFFFF_FFFF),
    (0xE5D4_0091, 0xFFFF_FFFF),
];

const FS_LAUNCH_TM_SIG: [(u32, u32); 20] = [
    (0xE1A0_0005, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE1A0_1000, 0xFFFF_FFFF),
    (0xE3A0_006C, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE1B0_4000, 0xFFFF_FFFF),
    (0x0A00_0005, 0xFFFF_FFFF),
    (0xE1A0_0005, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE1A0_1000, 0xFFFF_FFFF),
    (0xE1A0_0004, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE1A0_4000, 0xFFFF_FFFF),
    (0xE1A0_1004, 0xFFFF_FFFF),
    (0xE1A0_0005, 0xFFFF_FFFF),
    (0xEB00_0000, 0xFF00_0000),
    (0xE1A0_0004, 0xFFFF_FFFF),
    (0xE3A0_3000, 0xFFFF_FFFF),
    (0xE3A0_2004, 0xFFFF_FFFF),
    (0xE3A0_1013, 0xFFFF_FFFF), // app_id = 19 (TownMap)
];

const FS_SORAWOTOBU_SIG: [(u32, u32); 8] = [
    (0xE92D_47F0, 0xFFFF_FFFF),
    (0xE1A0_6000, 0xFFFF_FFFF),
    (0xE1A0_4001, 0xFFFF_FFFF),
    (0xE3A0_8001, 0xFFFF_FFFF),
    (0xE590_5004, 0xFFFF_FFFF),
    (0xE591_001C, 0xFFFF_FFFF),
    (0xE5D5_1000, 0xFFFF_FFFF),
    (0xE590_2014, 0xFFFF_FFFF),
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

fn cro_text_bounds(cro_base: u32, cro_buf: &[u8], seg1_addr: Option<u32>) -> Result<(usize, usize), &'static str> {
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
pub struct NativeKusaSites {
    pub eff_entry_hook_addr: u32,
    pub eff_slot_hook_addr: u32,
    pub add_effect_addr: u32,
    pub remove_effect_addr: u32,
    pub get_map_attr_addr: u32,
    pub is_enc_grass_addr: u32,
    pub kusa_mb_addr: u32,
    pub proxy_mm_addr: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldHookSites {
    pub hook_addr: u32,
    pub resume_addr: u32,
    pub trigger_hook_addr: u32,
    pub trigger_resume_addr: u32,
    pub trigger_ret1_addr: u32,
    pub req_change_tab_addr: u32,
    pub pss_config_menu_addr: Option<u32>,
    pub cam3d_hook_addr: Option<u32>,
    pub shoot_hook_addr: Option<u32>,
    pub kusa_hide_addr: Option<u32>,
    pub kusa_show_addr: Option<u32>,
    pub native_kusa: Option<NativeKusaSites>,
    pub have_waza_plt_addr: Option<u32>,
    pub cave_addr: u32,
    pub mailbox_addr: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldSkillCodeSites {
    pub dispatch_hook_addr: u32,
    pub dispatch_resume_addr: u32,
    pub init_check_addr: u32,
    pub check_can_use_addr: u32,
    pub execute_addr: u32,
    pub launch_tm_addr: u32,
    pub sorawotobu_addr: u32,
    pub cave_addr: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingFieldSkill {
    skill_id: u8,
    move_id: u16,
    move_name: &'static str,
    pokemon_name: String,
    frames: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSkillOutcome {
    pub skill_id: u8,
    pub move_id: u16,
    pub move_name: &'static str,
    pub pokemon_name: String,
    pub result: u32,
}

/// Scans a mapped `DllField.cro` prefix starting at `cro_base` for `FieldMenu::UpdateFunc`,
/// `FieldMenu::CheckEventTrigger`, `FieldMenu::RequestChangeTab`, `PssSubProcConfigMenu`,
/// and an empty `.text` tail cave before `seg[1]`.
pub fn scan_dllfield_hook_diag(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<FieldHookSites, &'static str> {
    let (code_rel, text_limit) = cro_text_bounds(cro_base, cro_buf, seg1_addr)?;

    let upd_rel = find_masked_sig(cro_buf, code_rel, text_limit, &FM_UPDATE_SIG)
        .ok_or("sig-fm-upd")?;
    let trig_rel = find_masked_sig(cro_buf, code_rel, text_limit, &FM_CHECK_TRIGGER_SIG)
        .ok_or("sig-fm-trig")?;
    if read_u32_le(cro_buf, trig_rel + FM_CHECK_TRIGGER_RET1_OFFSET) != Some(0xE3A0_0001)
        || read_u32_le(cro_buf, trig_rel + FM_CHECK_TRIGGER_RET1_OFFSET + 4) != Some(0xE8BD_80F8)
    {
        return Err("sig-fm-trig-ret");
    }
    let req_tab_rel = find_masked_sig(cro_buf, code_rel, text_limit, &FM_REQ_TAB_SIG)
        .ok_or("sig-fm-tab")?;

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
    let cave_rel = align_up(last_nz + 1, 0x08);
    if cave_rel + TOTAL_CAVE_BYTES > text_limit
        || !cro_buf[cave_rel..cave_rel + TOTAL_CAVE_BYTES]
            .iter()
            .all(|&b| b == 0)
    {
        return Err("no-cave");
    }

    let hook_rel = upd_rel + FM_UPDATE_HOOK_OFFSET;
    let hook_addr = cro_base.wrapping_add(hook_rel as u32);
    let resume_addr = hook_addr.wrapping_add(4);
    let trigger_hook_rel = trig_rel + FM_CHECK_TRIGGER_HOOK_OFFSET;
    let trigger_hook_addr = cro_base.wrapping_add(trigger_hook_rel as u32);
    let trigger_resume_addr = trigger_hook_addr.wrapping_add(4);
    let trigger_ret1_addr = cro_base.wrapping_add((trig_rel + FM_CHECK_TRIGGER_RET1_OFFSET) as u32);
    let req_change_tab_addr = cro_base.wrapping_add(req_tab_rel as u32);
    let cave_addr = cro_base.wrapping_add(cave_rel as u32);
    let mailbox_addr = cave_addr.wrapping_add(CAVE_SIZE as u32);

    encode_arm_branch(hook_addr, cave_addr, false).ok_or("branch-range")?;
    encode_arm_branch(trigger_hook_addr, cave_addr, false).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, trigger_ret1_addr, false).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, trigger_resume_addr, false).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, req_change_tab_addr, true).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, resume_addr, false).ok_or("branch-range")?;

    let pss_config_menu_addr =
        find_masked_sig(cro_buf, code_rel, text_limit, &FM_STATE2_CONFIG_SIG).and_then(|rel| {
            let bl_rel = rel + FM_STATE2_CONFIG_BL_OFFSET;
            let bl_addr = cro_base.wrapping_add(bl_rel as u32);
            let insn = read_u32_le(cro_buf, bl_rel)?;
            let target = decode_arm_bl_target(bl_addr, insn)?;
            encode_arm_branch(cave_addr, target, true)?;
            Some(target)
        });

    let cam3d_hook_addr = find_masked_sig(cro_buf, code_rel, text_limit, &CAM3D_UPDATE_SIG)
        .and_then(|rel| {
            let ha = cro_base.wrapping_add((rel + CAM3D_UPDATE_HOOK_OFFSET) as u32);
            let entry = cave_addr.wrapping_add(CAM3D_TRAMP_OFFSET);
            encode_arm_branch(ha, entry, false)?;
            encode_arm_branch(entry, ha.wrapping_add(4), false)?;
            Some(ha)
        });
    let shoot_hook_addr = find_masked_sig(cro_buf, code_rel, text_limit, &CAM3D_SHOOT_SIG)
        .and_then(|rel| {
            let ha = cro_base.wrapping_add((rel + CAM3D_SHOOT_HOOK_OFFSET) as u32);
            let entry = cave_addr.wrapping_add(SHOOT_TRAMP_OFFSET);
            encode_arm_branch(ha, entry, false)?;
            encode_arm_branch(entry, ha.wrapping_add(4), false)?;
            Some(ha)
        });

    let mut kusa_hide_addr = None;
    let mut kusa_show_addr = None;
    let mut kusa_pos = code_rel;
    while let Some(rel) = find_masked_sig(cro_buf, kusa_pos, text_limit, &KUSA_TILE_VIS_PROLOGUE_SIG)
    {
        if rel + 0xB8 <= text_limit && read_u32_le(cro_buf, rel + 0xB4) == Some(0xE284_0F83) {
            let addr = cro_base.wrapping_add(rel as u32);
            if encode_arm_branch(cave_addr, addr, true).is_some() {
                match read_u32_le(cro_buf, rel + 0xB0) {
                    Some(0xE3A0_3000) => kusa_hide_addr = Some(addr),
                    Some(0xE3A0_3001) => kusa_show_addr = Some(addr),
                    _ => {}
                }
            }
        }
        kusa_pos = rel + 4;
    }

    let native_kusa = (|| {
        let eff_rel = find_masked_sig(cro_buf, code_rel, text_limit, &EFF_MGR_UPDATE_SIG)?;
        let slot_rel = eff_rel + EFF_MGR_UPDATE_SLOT_OFFSET;
        if read_u32_le(cro_buf, slot_rel) != Some(EFF_SLOT_DISPLACED_INSN) {
            return None;
        }
        let add_rel = find_masked_sig(cro_buf, code_rel, text_limit, &ADD_EFFECT_SIG)?;
        let rem_rel = find_masked_sig(cro_buf, code_rel, text_limit, &REMOVE_EFFECT_SIG)?;
        let kinit_rel = find_masked_sig(cro_buf, code_rel, text_limit, &KUSA_INIT_ATTR_SIG)?;
        let attr_bl = cro_base.wrapping_add((kinit_rel + KUSA_INIT_GET_ATTR_BL_OFF) as u32);
        let grass_bl = cro_base.wrapping_add((kinit_rel + KUSA_INIT_IS_GRASS_BL_OFF) as u32);
        let raw_attr_addr =
            decode_arm_bl_target(attr_bl, read_u32_le(cro_buf, kinit_rel + KUSA_INIT_GET_ATTR_BL_OFF)?)?;
        let wrapped_attr_addr =
            find_masked_sig(cro_buf, code_rel, text_limit, &KUSA_WRAP_ATTR_SIG).and_then(|rel| {
                let bl_addr = cro_base.wrapping_add((rel + KUSA_WRAP_ATTR_BL_OFF) as u32);
                decode_arm_bl_target(bl_addr, read_u32_le(cro_buf, rel + KUSA_WRAP_ATTR_BL_OFF)?)
            });
        let get_map_attr_addr = wrapped_attr_addr.unwrap_or(raw_attr_addr);
        let is_enc_grass_addr =
            decode_arm_bl_target(grass_bl, read_u32_le(cro_buf, kinit_rel + KUSA_INIT_IS_GRASS_BL_OFF)?)?;

        let eff_entry_hook_addr = cro_base.wrapping_add((eff_rel + EFF_MGR_UPDATE_ENTRY_OFFSET) as u32);
        let eff_slot_hook_addr = cro_base.wrapping_add(slot_rel as u32);
        let add_effect_addr = cro_base.wrapping_add(add_rel as u32);
        let remove_effect_addr = cro_base.wrapping_add(rem_rel as u32);
        let eff_tramp = cave_addr.wrapping_add(EFF_TRAMP_OFFSET);

        encode_arm_branch(eff_entry_hook_addr, eff_tramp, false)?;
        encode_arm_branch(eff_slot_hook_addr, eff_tramp, false)?;
        encode_arm_branch(eff_tramp, get_map_attr_addr, true)?;
        encode_arm_branch(eff_tramp, is_enc_grass_addr, true)?;
        encode_arm_branch(eff_tramp, add_effect_addr, true)?;
        encode_arm_branch(eff_tramp, remove_effect_addr, true)?;
        encode_arm_branch(eff_tramp, eff_entry_hook_addr.wrapping_add(4), false)?;
        encode_arm_branch(eff_tramp, eff_slot_hook_addr.wrapping_add(4), false)?;

        Some(NativeKusaSites {
            eff_entry_hook_addr,
            eff_slot_hook_addr,
            add_effect_addr,
            remove_effect_addr,
            get_map_attr_addr,
            is_enc_grass_addr,
            kusa_mb_addr: cave_addr.wrapping_add(KUSA_MB_OFFSET),
            proxy_mm_addr: cave_addr.wrapping_add(PROXY_MM_OFFSET),
        })
    })();

    let have_waza_plt_addr = find_masked_sig(cro_buf, code_rel, text_limit, &HAVE_WAZA_SIG)
        .and_then(|rel| {
            let bl_rel = rel + HAVE_WAZA_PLT_BL_OFFSET;
            let bl_addr = cro_base.wrapping_add(bl_rel as u32);
            let insn = read_u32_le(cro_buf, bl_rel)?;
            let plt = decode_arm_bl_target(bl_addr, insn)?;
            let plt_rel = plt.checked_sub(cro_base)? as usize;
            if read_u32_le(cro_buf, plt_rel) != Some(HAVE_WAZA_PLT_STUB_INSN) {
                return None;
            }
            encode_arm_branch(plt, cave_addr.wrapping_add(HAVE_WAZA_TRAMP_OFFSET), false)?;
            Some(plt)
        });

    Ok(FieldHookSites {
        hook_addr,
        resume_addr,
        trigger_hook_addr,
        trigger_resume_addr,
        trigger_ret1_addr,
        req_change_tab_addr,
        pss_config_menu_addr,
        cam3d_hook_addr,
        shoot_hook_addr,
        kusa_hide_addr,
        kusa_show_addr,
        native_kusa,
        have_waza_plt_addr,
        cave_addr,
        mailbox_addr,
    })
}

pub fn scan_dllfield_hook(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Option<FieldHookSites> {
    scan_dllfield_hook_diag(cro_base, cro_buf, seg1_addr).ok()
}

/// Scans mapped `code.bin` `.text` starting at `text_base` for the native FieldSkill helpers,
/// direct TownMap launcher, Fly callback, and the trailing zero cave at the end of `.text`.
pub fn scan_codebin_field_skill_sites(
    text_base: u32,
    text_buf: &[u8],
) -> Result<FieldSkillCodeSites, &'static str> {
    if text_buf.len() < 0x1000 {
        return Err("short-text");
    }
    let disp_rel =
        find_masked_sig(text_buf, 0, text_buf.len(), &FS_DISPATCH_SIG).ok_or("sig-fs-disp")?;
    let init_rel =
        find_masked_sig(text_buf, 0, text_buf.len(), &FS_INIT_CHECK_SIG).ok_or("sig-fs-init")?;
    let chk_rel = find_masked_sig(text_buf, 0, text_buf.len(), &FS_CHECK_CAN_USE_SIG)
        .ok_or("sig-fs-chk")?;
    let exec_rel =
        find_masked_sig(text_buf, 0, text_buf.len(), &FS_EXECUTE_SIG).ok_or("sig-fs-exec")?;
    let tm_rel =
        find_masked_sig(text_buf, 0, text_buf.len(), &FS_LAUNCH_TM_SIG).ok_or("sig-fs-tm")?;
    let fly_rel =
        find_masked_sig(text_buf, 0, text_buf.len(), &FS_SORAWOTOBU_SIG).ok_or("sig-fs-fly")?;

    let scan_floor = text_buf.len().saturating_sub(0x2000);
    let mut last_nz = scan_floor.saturating_sub(1);
    let mut idx = text_buf.len();
    while idx > scan_floor {
        idx -= 1;
        if text_buf[idx] != 0 {
            last_nz = idx;
            break;
        }
    }
    let cave_rel = align_up(last_nz + 1, 8);
    let cave_bytes = CODEBIN_CAVE_WORDS * 4;
    if cave_rel + cave_bytes > text_buf.len()
        || !text_buf[cave_rel..cave_rel + cave_bytes]
            .iter()
            .all(|&b| b == 0)
    {
        return Err("no-codebin-cave");
    }

    let dispatch_hook_addr = text_base.wrapping_add(disp_rel as u32);
    let dispatch_resume_addr = dispatch_hook_addr.wrapping_add(4);
    let init_check_addr = text_base.wrapping_add(init_rel as u32);
    let check_can_use_addr = text_base.wrapping_add(chk_rel as u32);
    let execute_addr = text_base.wrapping_add(exec_rel as u32);
    let launch_tm_addr = text_base.wrapping_add(tm_rel as u32);
    let sorawotobu_addr = text_base.wrapping_add(fly_rel as u32);
    let cave_addr = text_base.wrapping_add(cave_rel as u32);

    encode_arm_branch(dispatch_hook_addr, cave_addr, false).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, dispatch_resume_addr, false).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, init_check_addr, true).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, check_can_use_addr, true).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, execute_addr, true).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, launch_tm_addr, false).ok_or("branch-range")?;
    encode_arm_branch(cave_addr, sorawotobu_addr, true).ok_or("branch-range")?;

    Ok(FieldSkillCodeSites {
        dispatch_hook_addr,
        dispatch_resume_addr,
        init_check_addr,
        check_can_use_addr,
        execute_addr,
        launch_tm_addr,
        sorawotobu_addr,
        cave_addr,
    })
}

/// Locates permanent RW mailbox tail storage at the top of `code.bin`'s `.bss` segment.
/// Returns `(field_skill_mb, kusa_bss_mb)`.
pub fn find_bss_tail_mailboxes(system: &mut System) -> Option<(u32, u32)> {
    let exheader = &system.title.as_ref()?.exheader;
    let data_end = exheader.data.address.checked_add(exheader.data.size)?;
    let bss_end = data_end.checked_add(exheader.bss_size)?;
    let bss_top = (bss_end.checked_add(0xFFF)?) & !0xFFF;
    if bss_end.checked_add(BSS_TAIL_RESERVE)? > bss_top {
        return None;
    }
    let kusa_bss_mb = bss_top.checked_sub(BSS_TAIL_RESERVE)?;
    let field_skill_mb = bss_top.checked_sub(FS_MB_SIZE as u32)?;
    if !system.memory.is_writable(kusa_bss_mb, BSS_TAIL_RESERVE) {
        return None;
    }
    Some((field_skill_mb, kusa_bss_mb))
}

#[derive(Clone, Copy)]
enum FsFixupKind {
    CondBranch(u32, usize),
    AbsBranch(u32, bool),
    Adr(u32, usize),
    LdrLiteral(u32, usize),
}

/// Assembles the `code.bin` `EventFieldMenu::DispatchMenuEvent` + direct `Fly` TownMap
/// trampoline placed at `sites.cave_addr`.
pub fn build_field_skill_trampoline(sites: &FieldSkillCodeSites, mb_addr: u32) -> Option<Vec<u32>> {
    const L_DONE: usize = 0;
    const L_HANDLE_CMD: usize = 1;
    const L_EXEC_END: usize = 2;
    const L_DO_FLY: usize = 3;
    const L_AFTER_TM: usize = 4;
    const L_FLY_CB2: usize = 5;
    const L_LIT_MB: usize = 6;

    let mut insns: Vec<u32> = Vec::with_capacity(CODEBIN_CAVE_WORDS);
    let mut labels = [0usize; 7];
    let mut fixups: Vec<(usize, FsFixupKind)> = Vec::with_capacity(20);

    // Entry: heartbeat r1 = FieldSystem*, check mailbox FS_MB_CMD
    fixups.push((insns.len(), FsFixupKind::LdrLiteral(12, L_LIT_MB)));
    insns.push(0);
    insns.push(0xE58C_1014); // str r1, [r12, #FS_MB_HB_FSYS]
    insns.push(0xE59C_2000); // ldr r2, [r12, #FS_MB_CMD]
    insns.push(0xE352_0000); // cmp r2, #0
    fixups.push((insns.len(), FsFixupKind::CondBranch(0x1, L_HANDLE_CMD))); // bne L_HANDLE_CMD
    insns.push(0);

    // L_DONE: displaced push {r3..r11, lr}; b dispatch_resume_addr
    labels[L_DONE] = insns.len();
    insns.push(FS_DISPATCH_DISPLACED_INSN);
    fixups.push((
        insns.len(),
        FsFixupKind::AbsBranch(sites.dispatch_resume_addr, false),
    ));
    insns.push(0);

    // L_HANDLE_CMD:
    labels[L_HANDLE_CMD] = insns.len();
    insns.push(0xE92D_4070); // push {r4, r5, r6, lr}
    insns.push(0xE1A0_400C); // mov r4, r12 (mb)
    insns.push(0xE1A0_5001); // mov r5, r1 (fsys)
    insns.push(0xE24D_D018); // sub sp, sp, #24 (16B CheckParam + 8B ExecParam)
    insns.push(0xE594_6004); // ldr r6, [r4, #FS_MB_SKILL_ID]
    insns.push(0xE595_0048); // ldr r0, [r5, #0x48] (FieldMap*, required by InitCheckParam)
    insns.push(0xE1A0_100D); // mov r1, sp
    insns.push(0xE3A0_2009); // mov r2, #9 (all-skill bitmask selector)
    fixups.push((
        insns.len(),
        FsFixupKind::AbsBranch(sites.init_check_addr, true),
    ));
    insns.push(0);
    insns.push(0xE1A0_000D); // mov r0, sp
    insns.push(0xE1A0_1006); // mov r1, r6
    fixups.push((
        insns.len(),
        FsFixupKind::AbsBranch(sites.check_can_use_addr, true),
    ));
    insns.push(0);
    insns.push(0xE584_000C); // str r0, [r4, #FS_MB_RESULT]
    insns.push(0xE350_0000); // cmp r0, #0
    fixups.push((insns.len(), FsFixupKind::CondBranch(0x1, L_EXEC_END))); // bne L_EXEC_END
    insns.push(0);
    insns.push(0xE594_0000); // ldr r0, [r4, #FS_MB_CMD]
    insns.push(0xE350_0002); // cmp r0, #2 (FS_CMD_FLY)
    fixups.push((insns.len(), FsFixupKind::CondBranch(0x0, L_DO_FLY))); // beq L_DO_FLY
    insns.push(0);
    insns.push(0xE594_2008); // ldr r2, [r4, #FS_MB_PARTY_SLOT]
    insns.push(0xE1A0_2802); // lsl r2, r2, #16
    insns.push(0xE595_3048); // ldr r3, [r5, #0x48] (FieldMap*)
    insns.push(0xE28D_0010); // add r0, sp, #16 (&ExecParam)
    insns.push(0xE880_000C); // stm r0, {r2, r3}
    insns.push(0xE1A0_1006); // mov r1, r6
    fixups.push((insns.len(), FsFixupKind::AbsBranch(sites.execute_addr, true)));
    insns.push(0);
    fixups.push((insns.len(), FsFixupKind::CondBranch(0xE, L_EXEC_END))); // b L_EXEC_END
    insns.push(0);

    // L_DO_FLY:
    labels[L_DO_FLY] = insns.len();
    insns.push(0xE595_5018); // ldr r5, [r5, #0x18] (EventManager*)
    insns.push(0xE355_0000); // cmp r5, #0
    fixups.push((insns.len(), FsFixupKind::CondBranch(0x0, L_EXEC_END))); // beq L_EXEC_END
    insns.push(0);
    insns.push(0xE3A0_6000); // mov r6, #0 (pre_cb = NULL)
    fixups.push((insns.len(), FsFixupKind::Adr(14, L_AFTER_TM))); // adr lr, L_AFTER_TM
    insns.push(0);
    insns.push(0xE92D_4070); // push {r4, r5, r6, lr}
    insns.push(0xE24D_D010); // sub sp, sp, #16
    fixups.push((insns.len(), FsFixupKind::AbsBranch(sites.launch_tm_addr, false)));
    insns.push(0);

    // L_AFTER_TM: (falls through directly into L_EXEC_END)
    labels[L_AFTER_TM] = insns.len();
    insns.push(0xE350_0000); // cmp r0, #0
    insns.push(0x13A0_1001); // movne r1, #1 (Fly mode)
    insns.push(0x15C0_1000); // strbne r1, [r0]
    insns.push(0xE595_2000); // ldr r2, [r5] (new Event*)
    insns.push(0xE352_0000); // cmp r2, #0
    fixups.push((insns.len(), FsFixupKind::Adr(3, L_FLY_CB2))); // adr r3, L_FLY_CB2
    insns.push(0);
    insns.push(0x1582_3030); // strne r3, [r2, #0x30] (Event.cb1 State 3 = fly_cb2 before FieldMap resumes)

    // L_EXEC_END:
    labels[L_EXEC_END] = insns.len();
    insns.push(0xE28D_D018); // add sp, sp, #24
    insns.push(0xE3A0_0000); // mov r0, #0
    insns.push(0xE584_0000); // str r0, [r4, #FS_MB_CMD]
    insns.push(0xE3A0_0001); // mov r0, #1 (advance EventFieldMenu to State 2 so overworld unlocks on return)
    insns.push(0xE8BD_8070); // pop {r4, r5, r6, pc}

    // L_FLY_CB2(r0=ctx, r1=fsys):
    labels[L_FLY_CB2] = insns.len();
    insns.push(0xE590_3004); // ldr r3, [r0, #0x4] (TownmapParam*)
    insns.push(0xE5D3_2001); // ldrb r2, [r3, #0x1] (result)
    insns.push(0xE352_0002); // cmp r2, #2 (confirmed)
    insns.push(0x112F_FF1E); // bxne lr
    insns.push(0xE92D_4010); // push {r4, lr}
    insns.push(0xE1D3_20B2); // ldrh r2, [r3, #0x2] (dest_zone)
    fixups.push((insns.len(), FsFixupKind::LdrLiteral(12, L_LIT_MB)));
    insns.push(0);
    insns.push(0xE59C_3018); // ldr r3, [r12, #FS_MB_FLY_HDR] (3 | (party_slot << 8))
    insns.push(0xE183_2802); // orr r2, r3, r2, lsl #16
    insns.push(0xE3A0_3013); // mov r3, #19 (Fly script id)
    insns.push(0xE92D_000C); // push {r2, r3} (fake_pl_res)
    insns.push(0xE590_2000); // ldr r2, [r0] (EventApp*)
    insns.push(0xE1A0_300D); // mov r3, sp (&fake_pl_res)
    insns.push(0xE92D_000C); // push {r2, r3} (fake_ctx)
    insns.push(0xE1A0_000D); // mov r0, sp (&fake_ctx)
    fixups.push((insns.len(), FsFixupKind::AbsBranch(sites.sorawotobu_addr, true)));
    insns.push(0);
    insns.push(0xE28D_D010); // add sp, sp, #16
    insns.push(0xE8BD_8010); // pop {r4, pc}

    labels[L_LIT_MB] = insns.len();
    insns.push(mb_addr);

    if insns.len() > CODEBIN_CAVE_WORDS {
        return None;
    }

    for (idx, kind) in fixups {
        let src = sites.cave_addr.wrapping_add((idx * 4) as u32);
        match kind {
            FsFixupKind::CondBranch(cond, lbl) => {
                let dst = sites.cave_addr.wrapping_add((labels[lbl] * 4) as u32);
                insns[idx] = encode_arm_cond_branch(cond, src, dst)?;
            }
            FsFixupKind::AbsBranch(dst, link) => {
                insns[idx] = encode_arm_branch(src, dst, link)?;
            }
            FsFixupKind::Adr(rd, lbl) => {
                let dst = sites.cave_addr.wrapping_add((labels[lbl] * 4) as u32);
                let off = dst.checked_sub(src.wrapping_add(8))?;
                if off > 0xFF || rd > 15 {
                    return None;
                }
                insns[idx] = 0xE28F_0000 | (rd << 12) | off;
            }
            FsFixupKind::LdrLiteral(rd, lbl) => {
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

/// Assembles the `DllField.cro` `PokeParty::FindWaza` PLT interception trampoline (22 words),
/// placed in the freed `0x600..0x690` region when `kusa_mb` is relocated to `code.bin` `.bss`.
/// Matches per-HM `(u16 move_id, i16 compatible_slot)` pairs at `FS_MB_HM_TABLE`.
pub fn build_have_waza_trampoline(mb_addr: u32, orig_target: u32) -> Vec<u32> {
    vec![
        0xE59F_C048, // ldr r12, [pc, #0x48] -> lit_fs_mb
        0xE59C_3020, // ldr r3, [r12, #FS_MB_HM_FREEDOM_EN]
        0xE353_0000, // cmp r3, #0
        0x0A00_000E, // beq orig_call
        0xE28C_C024, // add r12, r12, #FS_MB_HM_TABLE
        0xE0DC_30B4, // ldrh r3, [r12], #4
        0xE353_0000, // cmp r3, #0
        0x0A00_000A, // beq orig_call
        0xE153_0002, // cmp r3, r2
        0x1AFF_FFFA, // bne loop
        0xE15C_30F2, // ldrsh r3, [r12, #-2]
        0xE353_0000, // cmp r3, #0
        0xBA00_0005, // blt orig_call
        0xE371_0001, // cmn r1, #1
        0x01A0_0003, // moveq r0, r3
        0x012F_FF1E, // bxeq lr
        0xE151_0003, // cmp r1, r3
        0x01A0_0001, // moveq r0, r1
        0x012F_FF1E, // bxeq lr
        0xE59F_F000, // ldr pc, [pc, #0] -> lit_target
        mb_addr,     // lit_fs_mb
        orig_target, // lit_target
    ]
}

#[derive(Clone, Copy)]
enum FixupKind {
    CondBranch(u32, usize),
    BranchLink(usize),
    AbsBranch(u32, bool),
    LdrLiteral(u32, usize),
    VldrS3Literal(usize),
}

/// Assembles the dual ARM32 `FieldMenu` trampolines placed at `sites.cave_addr`,
/// returning `(words, trigger_entry_addr)`.
pub fn build_field_trampoline(sites: &FieldHookSites) -> Option<(Vec<u32>, u32)> {
    const L_CHK_SUBPROC: usize = 0;
    const L_CHK_VIA_MENU: usize = 1;
    const L_VIA_MENU_ST2: usize = 2;
    const L_VIA_MENU_SKIP_DTOR: usize = 3;
    const L_VIA_MENU_CFG: usize = 4;
    const L_CHK_SAVE: usize = 5;
    const L_SUBPROC_NEED_PSS: usize = 6;
    const L_CLEAR_BAD: usize = 7;
    const L_DONE: usize = 8;
    const L_TRIG_CHK_VIA: usize = 9;
    const L_TRIG_CHK_SAVE: usize = 10;
    const L_TRIG_ORIG: usize = 11;
    const L_LIT_MAILBOX: usize = 12;
    const L_KUSA_HIDE: usize = 13;
    const L_KUSA_AFTER: usize = 14;
    const L_KUSA_DONE: usize = 15;

    let mut insns: Vec<u32> = Vec::with_capacity(240);
    let mut labels = [0usize; 16];
    let mut fixups: Vec<(usize, FixupKind)> = Vec::with_capacity(40);

    let emit_b_lbl = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, cond, lbl| {
        fixups.push((insns.len(), FixupKind::CondBranch(cond, lbl)));
        insns.push(0);
    };
    let emit_ldr_lit = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, rd, lbl| {
        fixups.push((insns.len(), FixupKind::LdrLiteral(rd, lbl)));
        insns.push(0);
    };

    // === Entry #1: FieldMenu::UpdateFunc (cave_addr) ===
    // r1 = mailbox_addr
    emit_ldr_lit(&mut insns, &mut fixups, 1, L_LIT_MAILBOX);
    // heartbeat++ and field_menu_ptr = r4
    insns.push(0xE591_2000); // ldr r2, [r1, #0]
    insns.push(0xE282_2001); // add r2, r2, #1
    insns.push(0xE581_2000); // str r2, [r1, #0]
    insns.push(0xE581_4004); // str r4, [r1, #4]
    // Pack state_pack = cur_tab | (cur_state << 8) | (unlocked << 16) | (menu_enabled << 24)
    insns.push(0xE5D4_0074); // ldrb r0, [r4, #0x74]
    insns.push(0xE5D4_20BC); // ldrb r2, [r4, #0xbc]
    insns.push(0xE5D4_3075); // ldrb r3, [r4, #0x75]
    insns.push(0xE180_0402); // orr r0, r0, r2, lsl #8
    insns.push(0xE180_0803); // orr r0, r0, r3, lsl #16
    insns.push(0xE5D4_3091); // ldrb r3, [r4, #0x91]
    insns.push(0xE180_0C03); // orr r0, r0, r3, lsl #24
    insns.push(0xE581_0008); // str r0, [r1, #8]

    if let (Some(kusa_hide_addr), Some(kusa_show_addr)) =
        (sites.kusa_hide_addr, sites.kusa_show_addr)
    {
        // Hide/show static chunked FieldH3dKusaModel tile when roaming wilds enter/exit tall grass
        insns.push(0xE591_0000 | MB_KUSA_CMD); // ldr r0, [r1, #0x30]
        insns.push(0xE350_0000); // cmp r0, #0
        emit_b_lbl(&mut insns, &mut fixups, 0x0, L_KUSA_DONE); // beq L_KUSA_DONE
        insns.push(0xE3A0_3000); // mov r3, #0
        insns.push(0xE581_3000 | MB_KUSA_CMD); // str r3, [r1, #0x30] (consume kusa_cmd)
        insns.push(0xE591_3000 | MB_KUSA_MGR); // ldr r3, [r1, #0x34] (kusa_mgr)
        insns.push(0xE353_0000); // cmp r3, #0
        emit_b_lbl(&mut insns, &mut fixups, 0x0, L_KUSA_DONE); // beq L_KUSA_DONE
        insns.push(0xE92D_000F); // push {r0, r1, r2, r3} (preserves mailbox r1 & cur_state r2)
        insns.push(0xE1A0_C000); // mov r12, r0
        insns.push(0xE1A0_0003); // mov r0, r3 (kusa_mgr)
        insns.push(0xE281_1000 | MB_KUSA_POS_X); // add r1, r1, #0x38 (&Vec3f world_pos)
        insns.push(0xE35C_0000 | KUSA_CMD_HIDE); // cmp r12, #1
        emit_b_lbl(&mut insns, &mut fixups, 0x0, L_KUSA_HIDE);
        insns.push(0xE35C_0000 | KUSA_CMD_SHOW); // cmp r12, #2
        emit_b_lbl(&mut insns, &mut fixups, 0x1, L_KUSA_AFTER);
        fixups.push((insns.len(), FixupKind::AbsBranch(kusa_show_addr, true)));
        insns.push(0);
        emit_b_lbl(&mut insns, &mut fixups, 0xE, L_KUSA_AFTER);
        labels[L_KUSA_HIDE] = insns.len();
        fixups.push((insns.len(), FixupKind::AbsBranch(kusa_hide_addr, true)));
        insns.push(0);
        labels[L_KUSA_AFTER] = insns.len();
        insns.push(0xE8BD_000F); // pop {r0, r1, r2, r3}
        insns.push(0xE591_3000 | MB_KUSA_ACK); // ldr r3, [r1, #0x44]
        insns.push(0xE283_3001); // add r3, r3, #1
        insns.push(0xE581_3000 | MB_KUSA_ACK); // str r3, [r1, #0x44]
        labels[L_KUSA_DONE] = insns.len();
    }

    // r3 = mailbox.cmd; if == 0 -> L_DONE
    insns.push(0xE591_300C); // ldr r3, [r1, #0x0c]
    insns.push(0xE353_0000); // cmp r3, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_DONE);

    // cmd == 1: CMD_SET_TAB
    insns.push(0xE353_0001); // cmp r3, #1
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_CHK_SUBPROC); // bne L_CHK_SUBPROC
    // Require cur_state (r2) in {1, 39, 41}
    insns.push(0xE352_0001); // cmp r2, #1
    insns.push(0x1352_0027); // cmpne r2, #39
    insns.push(0x1352_0029); // cmpne r2, #41
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_DONE);
    // Consume cmd and ack_seq++
    insns.push(0xE3A0_0000); // mov r0, #0
    insns.push(0xE581_000C); // str r0, [r1, #0x0c]
    insns.push(0xE591_001C); // ldr r0, [r1, #0x1c]
    insns.push(0xE280_0001); // add r0, r0, #1
    insns.push(0xE581_001C); // str r0, [r1, #0x1c]
    // Call FieldMenu::RequestChangeTab(r0=r4, r1=mailbox.arg0)
    insns.push(0xE92D_000A); // push {r1, r3} (8-byte aligned)
    insns.push(0xE1A0_0004); // mov r0, r4
    insns.push(0xE591_1010); // ldr r1, [r1, #0x10]
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.req_change_tab_addr, true)));
    insns.push(0);
    insns.push(0xE8BD_000A); // pop {r1, r3}
    emit_b_lbl(&mut insns, &mut fixups, 0xE, L_DONE);

    // cmd == 2: CMD_PSS_SUBPROC (switch to tab 2 here if needed; state 1 handled by CheckEventTrigger)
    labels[L_CHK_SUBPROC] = insns.len();
    insns.push(0xE353_0002); // cmp r3, #2
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_CHK_VIA_MENU);
    insns.push(0xE5D4_0074); // ldrb r0, [r4, #0x74] (cur_tab)
    insns.push(0xE350_0002); // cmp r0, #2 (PSS?)
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_SUBPROC_NEED_PSS);
    emit_b_lbl(&mut insns, &mut fixups, 0xE, L_DONE);

    // cmd == 3: CMD_PSS_VIA_MENU (State 2 -> Holo Caster / PSS Settings; State 1 handled by CheckEventTrigger)
    labels[L_CHK_VIA_MENU] = insns.len();
    insns.push(0xE353_0003); // cmp r3, #3
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_CHK_SAVE);
    insns.push(0xE5D4_0074); // ldrb r0, [r4, #0x74] (cur_tab)
    insns.push(0xE350_0002); // cmp r0, #2 (PSS?)
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_SUBPROC_NEED_PSS);
    insns.push(0xE352_0002); // cmp r2, #2 (State 2: PssSubProcMainMenu active)
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_DONE);
    labels[L_VIA_MENU_ST2] = insns.len();
    // Consume cmd and ack_seq++
    insns.push(0xE3A0_0000); // mov r0, #0
    insns.push(0xE581_000C); // str r0, [r1, #0x0c]
    insns.push(0xE591_001C); // ldr r0, [r1, #0x1c]
    insns.push(0xE280_0001); // add r0, r0, #1
    insns.push(0xE581_001C); // str r0, [r1, #0x1c]
    // Destroy active PssSubProcMainMenu at [fm_pss + 0xB8 + 0x430] before replacing it (mirrors 0x69770..0x6978C)
    insns.push(0xE594_0044); // ldr r0, [r4, #0x44]
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_VIA_MENU_SKIP_DTOR);
    insns.push(0xE280_00B8); // add r0, r0, #0xb8 (PssSubProcManager*)
    insns.push(0xE590_2430); // ldr r2, [r0, #0x430] (active subproc ptr)
    insns.push(0xE352_0000); // cmp r2, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_VIA_MENU_SKIP_DTOR);
    insns.push(0xE92D_0003); // push {r0, r1} (save mgr + mailbox, 8-byte aligned)
    insns.push(0xE1A0_0002); // mov r0, r2 (this = subproc)
    insns.push(0xE592_3000); // ldr r3, [r2] (vtable)
    insns.push(0xE593_3004); // ldr r3, [r3, #4] (vt[1] deleting destructor)
    insns.push(0xE12F_FF33); // blx r3
    insns.push(0xE8BD_0003); // pop {r0, r1}
    insns.push(0xE3A0_2000); // mov r2, #0
    insns.push(0xE580_2430); // str r2, [r0, #0x430] (clear active subproc slot)
    labels[L_VIA_MENU_SKIP_DTOR] = insns.len();
    // arg0 == 0 -> external [r4+0xA8] app + target state arg2
    insns.push(0xE591_0010); // ldr r0, [r1, #0x10]
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_VIA_MENU_CFG);
    insns.push(0xE591_2014); // ldr r2, [r1, #0x14]
    insns.push(0xE594_00A8); // ldr r0, [r4, #0xa8]
    insns.push(0xE180_0002); // orr r0, r0, r2
    insns.push(0xE584_00A8); // str r0, [r4, #0xa8]
    insns.push(0xE591_0018); // ldr r0, [r1, #0x18]
    insns.push(0xE5C4_00BC); // strb r0, [r4, #0xbc]
    emit_b_lbl(&mut insns, &mut fixups, 0xE, L_DONE);

    labels[L_VIA_MENU_CFG] = insns.len();
    if let Some(cfg_addr) = sites.pss_config_menu_addr {
        insns.push(0xE350_0001); // cmp r0, #1
        emit_b_lbl(&mut insns, &mut fixups, 0x1, L_DONE);
        insns.push(0xE92D_000A); // push {r1, r3} (8-byte aligned)
        insns.push(0xE594_0044); // ldr r0, [r4, #0x44]
        insns.push(0xE280_00B8); // add r0, r0, #0xb8
        fixups.push((insns.len(), FixupKind::AbsBranch(cfg_addr, true)));
        insns.push(0);
        insns.push(0xE8BD_000A); // pop {r1, r3}
        insns.push(0xE591_0018); // ldr r0, [r1, #0x18]
        insns.push(0xE5C4_00BC); // strb r0, [r4, #0xbc]
        emit_b_lbl(&mut insns, &mut fixups, 0xE, L_DONE);
    } else {
        emit_b_lbl(&mut insns, &mut fixups, 0xE, L_DONE);
    }

    // cmd == 4: CMD_FIELD_EVENT (in UpdateFunc ONLY when cur_state == 44 X-Menu is already active
    // and (arg2 & 0xFF) != 0xFF; overworld idle states {1, 39, 41} are handled by Entry #2 CheckEventTrigger)
    labels[L_CHK_SAVE] = insns.len();
    insns.push(0xE353_0004); // cmp r3, #4
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_CLEAR_BAD);
    insns.push(0xE352_002C); // cmp r2, #44
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_DONE);
    insns.push(0xE591_2018); // ldr r2, [r1, #0x18] (arg2)
    insns.push(0xE202_00FF); // and r0, r2, #0xff (slot_76)
    insns.push(0xE350_00FF); // cmp r0, #0xff
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_DONE);
    // Consume cmd and ack_seq++
    insns.push(0xE3A0_3000); // mov r3, #0
    insns.push(0xE581_300C); // str r3, [r1, #0x0c]
    insns.push(0xE591_301C); // ldr r3, [r1, #0x1c]
    insns.push(0xE283_3001); // add r3, r3, #1
    insns.push(0xE581_301C); // str r3, [r1, #0x1c]
    // [r4 + 0x76] = slot_76, [r4 + 0xA4] |= arg0, [r4 + 0xA8] |= arg1
    insns.push(0xE5C4_0076); // strb r0, [r4, #0x76]
    insns.push(0xE594_00A4); // ldr r0, [r4, #0xa4]
    insns.push(0xE591_3010); // ldr r3, [r1, #0x10]
    insns.push(0xE180_0003); // orr r0, r0, r3
    insns.push(0xE584_00A4); // str r0, [r4, #0xa4]
    insns.push(0xE594_00A8); // ldr r0, [r4, #0xa8]
    insns.push(0xE591_3014); // ldr r3, [r1, #0x14]
    insns.push(0xE180_0003); // orr r0, r0, r3
    insns.push(0xE584_00A8); // str r0, [r4, #0xa8]
    // next_state = (arg2 >> 8) & 0xFF (if != 0xFF)
    insns.push(0xE1A0_0422); // mov r0, r2, lsr #8
    insns.push(0xE200_00FF); // and r0, r0, #0xff
    insns.push(0xE350_00FF); // cmp r0, #0xff
    insns.push(0x15C4_00BC); // strbne r0, [r4, #0xbc]
    emit_b_lbl(&mut insns, &mut fixups, 0xE, L_DONE);

    // Not on PSS tab yet: request switch to tab 2 while keeping cmd pending
    labels[L_SUBPROC_NEED_PSS] = insns.len();
    insns.push(0xE352_0027); // cmp r2, #39
    insns.push(0x1352_0029); // cmpne r2, #41
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_DONE);
    insns.push(0xE92D_000A); // push {r1, r3} (8-byte aligned)
    insns.push(0xE1A0_0004); // mov r0, r4
    insns.push(0xE3A0_1002); // mov r1, #2 (PSS tab)
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.req_change_tab_addr, true)));
    insns.push(0);
    insns.push(0xE8BD_000A); // pop {r1, r3}
    emit_b_lbl(&mut insns, &mut fixups, 0xE, L_DONE);

    labels[L_CLEAR_BAD] = insns.len();
    insns.push(0xE3A0_0000); // mov r0, #0
    insns.push(0xE581_000C); // str r0, [r1, #0x0c]

    labels[L_DONE] = insns.len();
    insns.push(0xE5D4_10BC); // ldrb r1, [r4, #0xbc] (replaced instruction at hook_addr)
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.resume_addr, false)));
    insns.push(0);

    // === Entry #2: FieldMenu::CheckEventTrigger (trigger_entry_addr) ===
    // r4 = FieldMenu*, r5 = 0 (MUST preserve both r4 and r5!)
    let trigger_entry_addr = sites.cave_addr.wrapping_add((insns.len() * 4) as u32);
    emit_ldr_lit(&mut insns, &mut fixups, 1, L_LIT_MAILBOX);
    insns.push(0xE591_300C); // ldr r3, [r1, #0x0c] (cmd)
    insns.push(0xE353_0000); // cmp r3, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_TRIG_ORIG);
    insns.push(0xE5D4_20BC); // ldrb r2, [r4, #0xbc] (cur_state)

    // cmd == 2: CMD_PSS_SUBPROC (PSS Menu ac=14, O-Powers ac=16, Profile ac=13)
    insns.push(0xE353_0002); // cmp r3, #2
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_TRIG_CHK_VIA);
    insns.push(0xE5D4_0074); // ldrb r0, [r4, #0x74] (cur_tab)
    insns.push(0xE350_0002); // cmp r0, #2 (PSS?)
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_TRIG_ORIG);
    insns.push(0xE352_0001); // cmp r2, #1 (PSS idle)
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_TRIG_ORIG);
    insns.push(0xE581_500C); // str r5, [r1, #0x0c] (consume cmd = 0)
    insns.push(0xE591_001C); // ldr r0, [r1, #0x1c]
    insns.push(0xE280_0001); // add r0, r0, #1
    insns.push(0xE581_001C); // str r0, [r1, #0x1c] (ack_seq++)
    insns.push(0xE591_2010); // ldr r2, [r1, #0x10] (arg0)
    insns.push(0xE312_0902); // tst r2, #0x8000
    insns.push(0x1591_0018); // ldrne r0, [r1, #0x18] (arg2)
    insns.push(0x1584_00AC); // strne r0, [r4, #0xac]
    insns.push(0xE584_20A4); // str r2, [r4, #0xa4]
    insns.push(0xE591_2014); // ldr r2, [r1, #0x14] (arg1)
    insns.push(0xE584_20A8); // str r2, [r4, #0xa8]
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.trigger_ret1_addr, false)));
    insns.push(0);

    // cmd == 3: CMD_PSS_VIA_MENU step 1 (leave cmd=3 pending for State 2 in UpdateFunc)
    labels[L_TRIG_CHK_VIA] = insns.len();
    insns.push(0xE353_0003); // cmp r3, #3
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_TRIG_CHK_SAVE);
    insns.push(0xE5D4_0074); // ldrb r0, [r4, #0x74]
    insns.push(0xE350_0002); // cmp r0, #2
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_TRIG_ORIG);
    insns.push(0xE352_0001); // cmp r2, #1
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_TRIG_ORIG);
    insns.push(0xE3A0_000E); // mov r0, #14
    insns.push(0xE584_00AC); // str r0, [r4, #0xac]
    insns.push(0xE3A0_0902); // mov r0, #0x8000
    insns.push(0xE584_00A4); // str r0, [r4, #0xa4]
    insns.push(0xE584_50A8); // str r5, [r4, #0xa8]
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.trigger_ret1_addr, false)));
    insns.push(0);

    // cmd == 4: CMD_FIELD_EVENT from overworld idle {1, 39, 41}
    labels[L_TRIG_CHK_SAVE] = insns.len();
    insns.push(0xE353_0004); // cmp r3, #4
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_TRIG_ORIG);
    insns.push(0xE352_0001); // cmp r2, #1
    insns.push(0x1352_0027); // cmpne r2, #39
    insns.push(0x1352_0029); // cmpne r2, #41
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_TRIG_ORIG);
    insns.push(0xE581_500C); // str r5, [r1, #0x0c] (consume cmd = 0)
    insns.push(0xE591_001C); // ldr r0, [r1, #0x1c]
    insns.push(0xE280_0001); // add r0, r0, #1
    insns.push(0xE581_001C); // str r0, [r1, #0x1c] (ack_seq++)
    insns.push(0xE591_2018); // ldr r2, [r1, #0x18] (arg2)
    // slot_76 = arg2 & 0xFF (if != 0xFF)
    insns.push(0xE202_00FF); // and r0, r2, #0xff
    insns.push(0xE350_00FF); // cmp r0, #0xff
    insns.push(0x15C4_0076); // strbne r0, [r4, #0x76]
    // next_state = (arg2 >> 8) & 0xFF (if != 0xFF)
    insns.push(0xE1A0_0422); // mov r0, r2, lsr #8
    insns.push(0xE200_00FF); // and r0, r0, #0xff
    insns.push(0xE350_00FF); // cmp r0, #0xff
    insns.push(0x15C4_00BC); // strbne r0, [r4, #0xbc]
    // ac_val = (arg2 >> 16) & 0xFF (if != 0xFF)
    insns.push(0xE1A0_0822); // mov r0, r2, lsr #16
    insns.push(0xE200_00FF); // and r0, r0, #0xff
    insns.push(0xE350_00FF); // cmp r0, #0xff
    insns.push(0x1584_00AC); // strne r0, [r4, #0xac]
    // [r4 + 0xA4] = arg0, [r4 + 0xA8] = arg1
    insns.push(0xE591_0010); // ldr r0, [r1, #0x10]
    insns.push(0xE584_00A4); // str r0, [r4, #0xa4]
    insns.push(0xE591_0014); // ldr r0, [r1, #0x14]
    insns.push(0xE584_00A8); // str r0, [r4, #0xa8]
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.trigger_ret1_addr, false)));
    insns.push(0);

    labels[L_TRIG_ORIG] = insns.len();
    insns.push(0xE584_50A4); // str r5, [r4, #0xa4] (replaced instruction at trigger_hook_addr)
    fixups.push((insns.len(), FixupKind::AbsBranch(sites.trigger_resume_addr, false)));
    insns.push(0);

    labels[L_LIT_MAILBOX] = insns.len();
    insns.push(sites.mailbox_addr);

    if insns.len() * 4 > CAM3D_TRAMP_OFFSET as usize {
        return None;
    }

    for (idx, kind) in fixups {
        let src = sites.cave_addr.wrapping_add((idx * 4) as u32);
        match kind {
            FixupKind::CondBranch(cond, lbl) => {
                let dst = sites.cave_addr.wrapping_add((labels[lbl] * 4) as u32);
                insns[idx] = encode_arm_cond_branch(cond, src, dst)?;
            }
            FixupKind::BranchLink(_) | FixupKind::VldrS3Literal(_) => return None,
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

    Some((insns, trigger_entry_addr))
}

/// Assembles optional ARMv6K Photo Spots telemetry trampolines placed at `CAM3D_TRAMP_OFFSET`
/// and `SHOOT_TRAMP_OFFSET` inside `sites.cave_addr`.
pub fn build_camera3d_trampolines(sites: &FieldHookSites) -> (Option<Vec<u32>>, Option<Vec<u32>>) {
    let cam3d = sites.cam3d_hook_addr.and_then(|hook_addr| {
        let entry = sites.cave_addr.wrapping_add(CAM3D_TRAMP_OFFSET);
        let resume = hook_addr.wrapping_add(4);
        let lit_idx = 9u32;
        let ldr_lit_off = (lit_idx - 1 - 2) * 4;
        let b_idx = 8u32;
        let b_back = encode_arm_branch(entry.wrapping_add(b_idx * 4), resume, false)?;
        let words = vec![
            0xE92D_0006, // stmfd sp!, {r1, r2}
            0xE59F_1000 | ldr_lit_off, // ldr r1, [pc, #lit] -> mailbox_addr
            0xE591_2000 | MB_CAM3D_HB, // ldr r2, [r1, #MB_CAM3D_HB]
            0xE282_2001, // add r2, r2, #1
            0xE581_2000 | MB_CAM3D_HB, // str r2, [r1, #MB_CAM3D_HB]
            0xE581_4000 | MB_CAM3D_PTR, // str r4, [r1, #MB_CAM3D_PTR]
            0xE8BD_0006, // ldmfd sp!, {r1, r2}
            CAM3D_DISPLACED_INSN, // ldr r0, [r0, #0xb4]
            b_back,
            sites.mailbox_addr,
        ];
        if (CAM3D_TRAMP_OFFSET as usize) + words.len() * 4 <= SHOOT_TRAMP_OFFSET as usize {
            Some(words)
        } else {
            None
        }
    });

    let shoot = sites.shoot_hook_addr.and_then(|hook_addr| {
        let entry = sites.cave_addr.wrapping_add(SHOOT_TRAMP_OFFSET);
        let resume = hook_addr.wrapping_add(4);
        let lit_idx = 10u32;
        let ldr_lit_off = (lit_idx - 1 - 2) * 4;
        let b_idx = 9u32;
        let b_back = encode_arm_branch(entry.wrapping_add(b_idx * 4), resume, false)?;
        let words = vec![
            0xE92D_0006, // stmfd sp!, {r1, r2}
            0xE59F_1000 | ldr_lit_off, // ldr r1, [pc, #lit] -> mailbox_addr
            0xE591_2000 | MB_SHOOT_HB, // ldr r2, [r1, #MB_SHOOT_HB]
            0xE282_2001, // add r2, r2, #1
            0xE581_2000 | MB_SHOOT_HB, // str r2, [r1, #MB_SHOOT_HB]
            0xE5D4_2008, // ldrb r2, [r4, #0x8] (Shooting state)
            0xE581_2000 | MB_SHOOT_STATE, // str r2, [r1, #MB_SHOOT_STATE]
            0xE8BD_0006, // ldmfd sp!, {r1, r2}
            CAM3D_SHOOT_DISPLACED_INSN, // ldrb r0, [r0, #0x8]
            b_back,
            sites.mailbox_addr,
        ];
        if (SHOOT_TRAMP_OFFSET as usize) + words.len() * 4 <= EFF_TRAMP_OFFSET as usize {
            Some(words)
        } else {
            None
        }
    });

    (cam3d, shoot)
}

/// Assembles the native `FieldMoveModelEffectManager::Update` Entry & Per-Slot trampolines
/// placed at `sites.cave_addr + EFF_TRAMP_OFFSET`, returning `(words, entry_addr, slot_addr)`.
pub fn build_native_kusa_trampolines(sites: &FieldHookSites) -> Option<(Vec<u32>, u32, u32)> {
    let kusa = sites.native_kusa?;
    let tramp_base = sites.cave_addr.wrapping_add(EFF_TRAMP_OFFSET);

    const L_LOOP: usize = 0;
    const L_SPAWN: usize = 1;
    const L_NEXT: usize = 2;
    const L_EXIT: usize = 3;
    const L_SLOT_FAR: usize = 4;
    const L_SLOT_ORIG: usize = 5;
    const L_LIT_KUSA_MB: usize = 6;
    const L_LIT_PROXY_MM: usize = 7;
    const L_LIT_FAR: usize = 8;
    const L_WRITE_POS: usize = 9;
    const L_LIT_18: usize = 10;

    let mut insns: Vec<u32> = Vec::with_capacity(144);
    let mut labels = [0usize; 11];
    let mut fixups: Vec<(usize, FixupKind)> = Vec::with_capacity(28);

    let emit_b_lbl = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, cond, lbl| {
        fixups.push((insns.len(), FixupKind::CondBranch(cond, lbl)));
        insns.push(0);
    };
    let emit_ldr_lit = |insns: &mut Vec<u32>, fixups: &mut Vec<(usize, FixupKind)>, rd, lbl| {
        fixups.push((insns.len(), FixupKind::LdrLiteral(rd, lbl)));
        insns.push(0);
    };

    // === Entry trampoline (hooked at eff_entry_hook_addr: r6 = eff_mgr) ===
    let entry_addr = tramp_base;
    insns.push(0xE92D_5FFF); // push {r0-r12, lr}
    insns.push(0xED2D_0B10); // vpush {d0-d7}
    insns.push(0xE24D_D008); // sub sp, sp, #8 (8-byte aligned; [sp] = attr_out)

    emit_ldr_lit(&mut insns, &mut fixups, 7, L_LIT_KUSA_MB); // r7 = kusa_mb_addr
    emit_ldr_lit(&mut insns, &mut fixups, 8, L_LIT_PROXY_MM); // r8 = proxy_mm_addr
    insns.push(0xE597_0000); // ldr r0, [r7, #0] (KMB_EFF_HB)
    insns.push(0xE280_0001); // add r0, r0, #1
    insns.push(0xE587_0000); // str r0, [r7, #0]
    insns.push(0xE587_6004); // str r6, [r7, #4] (KMB_EFF_MGR)
    insns.push(0xE597_0008); // ldr r0, [r7, #8] (KMB_READY)
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_EXIT); // beq L_EXIT
    insns.push(0xE596_90E0); // ldr r9, [r6, #0xe0] (slots ptr)
    insns.push(0xE596_A0E4); // ldr r10, [r6, #0xe4] (cap)
    insns.push(0xE359_0000); // cmp r9, #0
    insns.push(0x135A_0000); // cmpne r10, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_EXIT); // beq L_EXIT

    insns.push(0xE3A0_4000); // mov r4, #0 (actor index)
    insns.push(0xE287_5018); // add r5, r7, #0x18 (&actors[0])
    labels[L_LOOP] = insns.len();
    insns.push(0xE5D5_0002); // ldrb r0, [r5, #2] (KA_SPAWN_REQ)
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_NEXT); // beq L_NEXT
    insns.push(0xE3A0_0000); // mov r0, #0
    insns.push(0xE5C5_0002); // strb r0, [r5, #2] (consume spawn_req)
    insns.push(0xE5D5_0000); // ldrb r0, [r5, #0] (KA_ACTIVE)
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_NEXT); // beq L_NEXT

    // Populate proxy_mm_addr world pos (+0x114), grid pos (+0xC0), & move_state (+0x58)
    insns.push(0xE1A0_0008); // mov r0, r8 (proxy_mm_addr)
    insns.push(0xE285_1004); // add r1, r5, #4 (&actor.wx)
    fixups.push((insns.len(), FixupKind::BranchLink(L_WRITE_POS)));
    insns.push(0);
    insns.push(0xE5D5_0001); // ldrb r0, [r5, #1] (KA_MOVE_STATE)
    insns.push(0xE5C8_0058); // strb r0, [r8, #0x58]

    // attr_count++
    insns.push(0xE597_0014); // ldr r0, [r7, #0x14]
    insns.push(0xE280_0001); // add r0, r0, #1
    insns.push(0xE587_0014); // str r0, [r7, #0x14]

    // Call FieldMoveModel::GetMapAttr(proxy_mm, proxy_mm + 0xB4 FieldPosWrapper, &attr_out)
    insns.push(0xE1A0_0008); // mov r0, r8
    insns.push(0xE288_10B4); // add r1, r8, #0xb4
    insns.push(0xE1A0_200D); // mov r2, sp
    fixups.push((insns.len(), FixupKind::AbsBranch(kusa.get_map_attr_addr, true)));
    insns.push(0);
    insns.push(0xE350_0000); // cmp r0, #0
    insns.push(0x03E0_0000); // mvneq r0, #0 (0xFFFF_FFFF on query failure)
    insns.push(0x0585_0010); // streq r0, [r5, #0x10] (KA_LIVE_ATTR)
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_NEXT);
    insns.push(0xE59D_0000); // ldr r0, [sp, #0]
    insns.push(0xE585_0010); // str r0, [r5, #0x10] (KA_LIVE_ATTR)

    // Call IsEncGrass(attr)
    fixups.push((insns.len(), FixupKind::AbsBranch(kusa.is_enc_grass_addr, true)));
    insns.push(0);
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_NEXT);

    // Optional age-based eviction requested by Rust (evict_slot != 0xFF)
    insns.push(0xE5D5_1003); // ldrb r1, [r5, #3] (KA_EVICT_SLOT)
    insns.push(0xE351_00FF); // cmp r1, #0xff
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SPAWN); // beq L_SPAWN
    insns.push(0xE1A0_0006); // mov r0, r6 (eff_mgr)
    fixups.push((insns.len(), FixupKind::AbsBranch(kusa.remove_effect_addr, true)));
    insns.push(0);

    // Call AddEffect(eff_mgr, effect_id = 0 [EffectEncKusa], move_model = proxy_mm)
    labels[L_SPAWN] = insns.len();
    insns.push(0xE1A0_0006); // mov r0, r6
    insns.push(0xE3A0_1000); // mov r1, #0
    insns.push(0xE1A0_2008); // mov r2, r8
    fixups.push((insns.len(), FixupKind::AbsBranch(kusa.add_effect_addr, true)));
    insns.push(0);
    insns.push(0xE150_000A); // cmp r0, r10 (slot_idx < cap?)
    emit_b_lbl(&mut insns, &mut fixups, 0x2, L_NEXT); // bhs L_NEXT
    insns.push(0xE3A0_1057); // mov r1, #87
    insns.push(0xE001_0190); // mul r1, r0, r1
    insns.push(0xE089_1101); // add r1, r9, r1, lsl #2 (&slots[slot_idx])
    insns.push(0xE284_2001); // add r2, r4, #1 (actor_tag = 1..=8)
    insns.push(0xE581_2018); // str r2, [r1, #0x18] (slot.user_param = actor_tag)
    insns.push(0xE597_0010); // ldr r0, [r7, #0x10] (KMB_SPAWN_COUNT)
    insns.push(0xE280_0001); // add r0, r0, #1
    insns.push(0xE587_0010); // str r0, [r7, #0x10]

    labels[L_NEXT] = insns.len();
    insns.push(0xE284_4001); // add r4, r4, #1
    insns.push(0xE285_5014); // add r5, r5, #20
    insns.push(0xE354_0006); // cmp r4, #6
    emit_b_lbl(&mut insns, &mut fixups, 0x3, L_LOOP); // blo L_LOOP

    labels[L_EXIT] = insns.len();
    insns.push(0xE28D_D008); // add sp, sp, #8
    insns.push(0xECBD_0B10); // vpop {d0-d7}
    insns.push(0xE8BD_5FFF); // pop {r0-r12, lr}
    insns.push(EFF_ENTRY_DISPLACED_INSN); // ldr r0, [r0, #0xe4]
    fixups.push((
        insns.len(),
        FixupKind::AbsBranch(kusa.eff_entry_hook_addr.wrapping_add(4), false),
    ));
    insns.push(0);

    // === Per-Slot trampoline (hooked at eff_slot_hook_addr: r4 = slot_ptr) ===
    let slot_addr = tramp_base.wrapping_add((insns.len() * 4) as u32);
    insns.push(0xE92D_500E); // push {r1, r2, r3, r12, lr}
    emit_ldr_lit(&mut insns, &mut fixups, 12, L_LIT_PROXY_MM); // r12 = proxy_mm_addr
    insns.push(0xE594_0014); // ldr r0, [r4, #0x14] (slot.move_model)
    insns.push(0xE150_000C); // cmp r0, r12
    emit_b_lbl(&mut insns, &mut fixups, 0x1, L_SLOT_ORIG); // bne L_SLOT_ORIG
    insns.push(0xE594_1018); // ldr r1, [r4, #0x18] (actor_tag)
    insns.push(0xE251_1001); // subs r1, r1, #1
    insns.push(0xE351_0006); // cmp r1, #6
    emit_b_lbl(&mut insns, &mut fixups, 0x2, L_SLOT_ORIG); // bhs L_SLOT_ORIG
    emit_ldr_lit(&mut insns, &mut fixups, 2, L_LIT_KUSA_MB); // r2 = kusa_mb_addr
    insns.push(0xE3A0_3014); // mov r3, #20
    insns.push(0xE001_0193); // mul r1, r3, r1
    insns.push(0xE282_2018); // add r2, r2, #0x18
    insns.push(0xE082_2001); // add r2, r2, r1 (&actors[actor_idx])
    insns.push(0xE5D2_0000); // ldrb r0, [r2, #0] (KA_ACTIVE)
    insns.push(0xE350_0000); // cmp r0, #0
    emit_b_lbl(&mut insns, &mut fixups, 0x0, L_SLOT_FAR); // beq L_SLOT_FAR
    insns.push(0xE5D2_0001); // ldrb r0, [r2, #1] (KA_MOVE_STATE)
    insns.push(0xE5CC_0058); // strb r0, [r12, #0x58]
    insns.push(0xE1A0_000C); // mov r0, r12 (proxy_mm_addr)
    insns.push(0xE282_1004); // add r1, r2, #4 (&actor.wx)
    fixups.push((insns.len(), FixupKind::BranchLink(L_WRITE_POS)));
    insns.push(0);
    emit_b_lbl(&mut insns, &mut fixups, 0xE, L_SLOT_ORIG); // b L_SLOT_ORIG

    labels[L_SLOT_FAR] = insns.len();
    emit_ldr_lit(&mut insns, &mut fixups, 0, L_LIT_FAR);
    insns.push(0xE58C_0114); // str r0, [r12, #0x114]
    insns.push(0xE58C_00C0); // str r0, [r12, #0xc0]

    labels[L_SLOT_ORIG] = insns.len();
    insns.push(0xE8BD_500E); // pop {r1, r2, r3, r12, lr}
    insns.push(EFF_SLOT_DISPLACED_INSN); // ldr r0, [r4, #0x4]
    fixups.push((
        insns.len(),
        FixupKind::AbsBranch(kusa.eff_slot_hook_addr.wrapping_add(4), false),
    ));
    insns.push(0);

    // === Shared helper: write world pos to [r0+0x114] and grid pos (wx/18, wy/18, wz/18) to [r0+0xC0] ===
    // Inputs: r0 = proxy_mm_addr, r1 = &Vec3f(wx, wy, wz). Clobbers r2, lr; preserves r0, r1, r3-r12, d0-d1.
    labels[L_WRITE_POS] = insns.len();
    insns.push(0xED2D_0B04); // vpush {d0, d1}
    insns.push(0xEC91_0A03); // vldmia r1, {s0, s1, s2}
    insns.push(0xE280_2F45); // add r2, r0, #0x114
    insns.push(0xEC82_0A03); // vstmia r2, {s0, s1, s2}
    fixups.push((insns.len(), FixupKind::VldrS3Literal(L_LIT_18)));
    insns.push(0); // vldr s3, [pc, #off] (= 18.0f)
    insns.push(0xEE80_0A21); // vdiv.f32 s0, s0, s3
    insns.push(0xEEC0_0AA1); // vdiv.f32 s1, s1, s3
    insns.push(0xEE81_1A21); // vdiv.f32 s2, s2, s3
    insns.push(0xEEBD_0AC0); // vcvt.s32.f32 s0, s0
    insns.push(0xEEBD_1AC1); // vcvt.s32.f32 s2, s2
    insns.push(0xEEB8_0AC0); // vcvt.f32.s32 s0, s0
    insns.push(0xEEB8_1AC1); // vcvt.f32.s32 s2, s2
    insns.push(0xE280_20C0); // add r2, r0, #0xc0
    insns.push(0xEC82_0A03); // vstmia r2, {s0, s1, s2}
    insns.push(0xECBD_0B04); // vpop {d0, d1}
    insns.push(0xE12F_FF1E); // bx lr

    labels[L_LIT_KUSA_MB] = insns.len();
    insns.push(kusa.kusa_mb_addr);
    labels[L_LIT_PROXY_MM] = insns.len();
    insns.push(kusa.proxy_mm_addr);
    labels[L_LIT_FAR] = insns.len();
    insns.push(99999.0f32.to_bits()); // 0x47C3_4F80
    labels[L_LIT_18] = insns.len();
    insns.push(18.0f32.to_bits()); // 0x4190_0000

    if insns.len() * 4 > EFF_TRAMP_SIZE {
        return None;
    }

    for (idx, kind) in fixups {
        let src = tramp_base.wrapping_add((idx * 4) as u32);
        match kind {
            FixupKind::CondBranch(cond, lbl) => {
                let dst = tramp_base.wrapping_add((labels[lbl] * 4) as u32);
                insns[idx] = encode_arm_cond_branch(cond, src, dst)?;
            }
            FixupKind::BranchLink(lbl) => {
                let dst = tramp_base.wrapping_add((labels[lbl] * 4) as u32);
                insns[idx] = encode_arm_branch(src, dst, true)?;
            }
            FixupKind::AbsBranch(dst, link) => {
                insns[idx] = encode_arm_branch(src, dst, link)?;
            }
            FixupKind::LdrLiteral(rd, lbl) => {
                let dst = tramp_base.wrapping_add((labels[lbl] * 4) as u32);
                let off = dst.checked_sub(src.wrapping_add(8))?;
                if off >= 4096 || rd > 15 {
                    return None;
                }
                insns[idx] = 0xE59F_0000 | (rd << 12) | off;
            }
            FixupKind::VldrS3Literal(lbl) => {
                let dst = tramp_base.wrapping_add((labels[lbl] * 4) as u32);
                let off = dst.checked_sub(src.wrapping_add(8))?;
                if (off & 3) != 0 || off >= 1024 {
                    return None;
                }
                insns[idx] = 0xEDDF_1A00 | (off >> 2);
            }
        }
    }

    Some((insns, entry_addr, slot_addr))
}

pub struct FieldHook {
    dllfield_base: Option<u32>,
    sites: Option<FieldHookSites>,
    installed: bool,
    install_status: &'static str,
    last_fallback_reason: &'static str,
    last_heartbeat: u32,
    frames_since_heartbeat: u8,
    last_cam3d_hb: u32,
    cam3d_stale: u8,
    last_shoot_hb: u32,
    shoot_stale: u8,
    last_field_menu_ptr: u32,
    last_cur_tab: u8,
    last_cur_state: u8,
    last_unlocked_tabs: u8,
    last_menu_enabled: u8,
    event_manager_active: Option<bool>,
    last_ack_seq: u32,
    pending_cmd_frames: u16,
    kusa_installed: bool,
    kusa_diag_stage: &'static str,
    kusa_last_eff_mgr: u32,
    kusa_ready: bool,
    kusa_eff_hb: u32,
    kusa_diag_frames: u16,
    kusa_diag_reported: bool,
    kusa_spawn_reported: bool,
    kusa_fail_frames: u16,
    kusa_fail_reported: bool,
    kusa_last_nz_attr: [u32; MAX_KUSA_ACTORS],
    kusa_slot_ids: [u32; MAX_KUSA_ACTORS],
    kusa_last_tile: [Option<(i32, i32)>; MAX_KUSA_ACTORS],
    kusa_recheck_cd: [u8; MAX_KUSA_ACTORS],
    kusa_tile_non_grass: [Option<(i32, i32)>; MAX_KUSA_ACTORS],
    field_skill_attempted: bool,
    field_skill_installed: bool,
    field_skill_sites: Option<FieldSkillCodeSites>,
    field_skill_mb: Option<u32>,
    kusa_bss_mb: Option<u32>,
    have_waza_installed: bool,
    pending_skill_exec: Option<PendingFieldSkill>,
    last_hm_sync: Option<(bool, [i16; 5])>,
}

impl Default for FieldHook {
    fn default() -> Self {
        Self {
            dllfield_base: None,
            sites: None,
            installed: false,
            install_status: "no-cro",
            last_fallback_reason: "no-cro",
            last_heartbeat: 0,
            frames_since_heartbeat: 0,
            last_cam3d_hb: 0,
            cam3d_stale: 0xFF,
            last_shoot_hb: 0,
            shoot_stale: 0xFF,
            last_field_menu_ptr: 0,
            last_cur_tab: 0,
            last_cur_state: 0,
            last_unlocked_tabs: 0,
            last_menu_enabled: 1,
            event_manager_active: None,
            last_ack_seq: 0,
            pending_cmd_frames: 0,
            kusa_installed: false,
            kusa_diag_stage: "init",
            kusa_last_eff_mgr: 0,
            kusa_ready: false,
            kusa_eff_hb: 0,
            kusa_diag_frames: 0,
            kusa_diag_reported: false,
            kusa_spawn_reported: false,
            kusa_fail_frames: 0,
            kusa_fail_reported: false,
            kusa_last_nz_attr: [0; MAX_KUSA_ACTORS],
            kusa_slot_ids: [0; MAX_KUSA_ACTORS],
            kusa_last_tile: [None; MAX_KUSA_ACTORS],
            kusa_recheck_cd: [0; MAX_KUSA_ACTORS],
            kusa_tile_non_grass: [None; MAX_KUSA_ACTORS],
            field_skill_attempted: false,
            field_skill_installed: false,
            field_skill_sites: None,
            field_skill_mb: None,
            kusa_bss_mb: None,
            have_waza_installed: false,
            pending_skill_exec: None,
            last_hm_sync: None,
        }
    }
}

impl FieldHook {
    pub fn reset(&mut self) {
        *self = Self::default();
        reset_camera3d_state();
        clear_live_field_map_addr();
    }

    pub fn is_installed(&self) -> bool {
        self.installed
    }

    pub fn last_fallback_reason(&self) -> &'static str {
        self.last_fallback_reason
    }

    pub fn last_fallback_detail(&self) -> String {
        if !self.installed {
            self.install_status.to_owned()
        } else {
            format!(
                "{}(st={},tab={},hb={})",
                self.last_fallback_reason,
                self.last_cur_state,
                self.last_cur_tab,
                self.last_heartbeat
            )
        }
    }

    pub fn last_cur_state(&self) -> u8 {
        self.last_cur_state
    }

    pub fn is_in_pss_subscreen(&self) -> bool {
        self.installed && self.last_cur_tab == 2 && matches!(self.last_cur_state, 2 | 3 | 12 | 33)
    }

    pub fn is_field_menu_live(&self) -> bool {
        self.installed
            && self.frames_since_heartbeat <= 6
            && (0x0010_0000..0x4000_0000).contains(&self.last_field_menu_ptr)
    }

    pub fn is_field_event_active(&self) -> bool {
        self.installed && (!self.is_field_menu_live() || self.last_menu_enabled == 0)
    }

    /// Returns `true` when `EventManager::m_currentEvent` (`[[FieldSystem + 0x18]]`) is non-null,
    /// falling back to `is_field_event_active()` if `EventManager` is unavailable.
    pub fn is_event_manager_active(&self) -> bool {
        self.installed
            && self
                .event_manager_active
                .unwrap_or_else(|| self.is_field_event_active())
    }

    pub fn last_field_menu_ptr(&self) -> u32 {
        self.last_field_menu_ptr
    }

    fn clear_module(&mut self) {
        self.dllfield_base = None;
        self.sites = None;
        self.installed = false;
        self.install_status = "no-cro";
        self.last_heartbeat = 0;
        self.frames_since_heartbeat = 0;
        self.last_cam3d_hb = 0;
        self.cam3d_stale = 0xFF;
        self.last_shoot_hb = 0;
        self.shoot_stale = 0xFF;
        self.last_field_menu_ptr = 0;
        self.last_cur_tab = 0;
        self.last_cur_state = 0;
        self.last_unlocked_tabs = 0;
        self.last_menu_enabled = 1;
        self.event_manager_active = None;
        self.last_ack_seq = 0;
        self.pending_cmd_frames = 0;
        self.kusa_installed = false;
        self.kusa_diag_stage = "init";
        self.kusa_last_eff_mgr = 0;
        self.kusa_ready = false;
        self.kusa_eff_hb = 0;
        self.kusa_diag_frames = 0;
        self.kusa_diag_reported = false;
        self.kusa_spawn_reported = false;
        self.kusa_fail_frames = 0;
        self.kusa_fail_reported = false;
        self.kusa_last_nz_attr = [0; MAX_KUSA_ACTORS];
        self.kusa_slot_ids = [0; MAX_KUSA_ACTORS];
        self.kusa_last_tile = [None; MAX_KUSA_ACTORS];
        self.kusa_recheck_cd = [0; MAX_KUSA_ACTORS];
        self.kusa_tile_non_grass = [None; MAX_KUSA_ACTORS];
        self.have_waza_installed = false;
        self.pending_skill_exec = None;
        reset_camera3d_state();
    }

    pub fn native_kusa_stage(&self) -> &'static str {
        self.kusa_diag_stage
    }

    fn set_kusa_stage(&mut self, stage: &'static str) {
        if self.kusa_diag_stage != stage {
            self.kusa_diag_stage = stage;
            log::info!(
                "PokeZPatcher: native kusa stage -> {stage} (eff_hb={}, eff_mgr=0x{:08X})",
                self.kusa_eff_hb,
                self.kusa_last_eff_mgr
            );
        }
    }

    fn note_kusa_fail(&mut self, stage: &'static str, in_battle: bool, overworld_ready: bool) {
        self.set_kusa_stage(stage);
        if !in_battle && overworld_ready && !self.kusa_fail_reported {
            self.kusa_fail_frames = self.kusa_fail_frames.saturating_add(1);
            if self.kusa_fail_frames >= 240 {
                self.kusa_fail_reported = true;
                let msg = format!(
                    "[KUSA FAIL] st={} inst={} fm={} kinst={} hb={}",
                    stage,
                    self.install_status,
                    self.installed as u8,
                    self.kusa_installed as u8,
                    self.kusa_eff_hb
                );
                log::info!("PokeZPatcher: {msg}");
            }
        }
    }

    fn read_u32(mem: &mut Memory, addr: u32) -> Option<u32> {
        if !(0x0010_0000..0x4000_0000).contains(&addr) || !mem.is_readable(addr, 4) {
            return None;
        }
        let mut b = [0u8; 4];
        mem.read_bytes(addr, &mut b);
        Some(u32::from_le_bytes(b))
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

    fn check_ready(&mut self, mem: &mut Memory) -> bool {
        if !self.installed {
            self.last_fallback_reason = self.install_status;
            return false;
        }
        if !self.is_field_menu_live() {
            self.last_fallback_reason = if self.frames_since_heartbeat > 6 {
                "fm-idle"
            } else {
                "no-fm"
            };
            return false;
        }
        if !self.mailbox_cmd_idle(mem) {
            self.last_fallback_reason = "cmd-busy";
            return false;
        }
        true
    }

    fn write_mailbox(&mut self, mem: &mut Memory, cmd: u32, arg0: u32, arg1: u32, arg2: u32) -> bool {
        let Some(sites) = self.sites else {
            return false;
        };
        let mb = sites.mailbox_addr;
        let ok = mem.write32_privileged(mb + MB_ARG0, arg0)
            && mem.write32_privileged(mb + MB_ARG1, arg1)
            && mem.write32_privileged(mb + MB_ARG2, arg2)
            && mem.write32_privileged(mb + MB_CMD, cmd);
        if ok {
            self.pending_cmd_frames = 0;
        }
        ok
    }

    /// Installs the permanent `code.bin` FieldSkill & direct Fly TownMap trampoline once.
    /// Returns `true` when code memory changed so AOT invalidates `code.bin`.
    pub fn sync_codebin_before_frame(&mut self, system: &mut System) -> bool {
        if self.field_skill_attempted {
            return false;
        }
        let Some((text_base, text_size)) = system.title.as_ref().map(|t| {
            let ex = &t.exheader;
            (ex.text.address, ex.text.num_pages.saturating_mul(0x1000))
        }) else {
            return false;
        };
        if text_size < 0x1000 || !system.memory.is_readable(text_base, 0x1000) {
            return false;
        }
        let Some((fs_mb, kusa_bss_mb)) = find_bss_tail_mailboxes(system) else {
            return false;
        };
        self.field_skill_attempted = true;

        let mut text_buf = vec![0u8; text_size as usize];
        system.memory.read_bytes(text_base, &mut text_buf);
        let sites = match scan_codebin_field_skill_sites(text_base, &text_buf) {
            Ok(s) => s,
            Err(reason) => {
                log::info!("PokeZPatcher: code.bin FieldSkill scan failed ({reason})");
                return false;
            }
        };
        let Some(tramp) = build_field_skill_trampoline(&sites, fs_mb) else {
            log::info!("PokeZPatcher: code.bin FieldSkill trampoline build failed");
            return false;
        };
        let Some(branch_word) = encode_arm_branch(sites.dispatch_hook_addr, sites.cave_addr, false)
        else {
            return false;
        };
        if Self::read_u32(&mut system.memory, sites.dispatch_hook_addr)
            != Some(FS_DISPATCH_DISPLACED_INSN)
        {
            return false;
        }

        let mut ok = true;
        for off in (0..BSS_TAIL_RESERVE).step_by(4) {
            ok &= system
                .memory
                .write32_privileged(kusa_bss_mb.wrapping_add(off), 0);
        }
        for (i, &mv) in OBSTACLE_HM_MOVE_IDS.iter().enumerate() {
            let packed = (mv as u32) | 0xFFFF_0000;
            ok &= system
                .memory
                .write32_privileged(fs_mb + FS_MB_HM_TABLE + (i as u32) * 4, packed);
        }
        ok &= system
            .memory
            .write32_privileged(fs_mb + FS_MB_HM_TABLE + 20, 0);

        for (i, &w) in tramp.iter().enumerate() {
            ok &= system
                .memory
                .write32_privileged(sites.cave_addr.wrapping_add((i * 4) as u32), w);
        }
        ok &= system
            .memory
            .write32_privileged(sites.dispatch_hook_addr, branch_word);

        if !ok {
            return false;
        }
        self.field_skill_sites = Some(sites);
        self.field_skill_mb = Some(fs_mb);
        self.kusa_bss_mb = Some(kusa_bss_mb);
        self.field_skill_installed = true;
        self.last_hm_sync = None;
        log::info!(
            "PokeZPatcher: installed code.bin FieldSkill hook dispatch=0x{:08X} tm=0x{:08X} fly=0x{:08X} cave=0x{:08X} fs_mb=0x{:08X} kusa_mb=0x{:08X}",
            sites.dispatch_hook_addr,
            sites.launch_tm_addr,
            sites.sorawotobu_addr,
            sites.cave_addr,
            fs_mb,
            kusa_bss_mb,
        );
        true
    }

    pub fn is_field_skill_hook_live(&self, mem: &mut Memory) -> bool {
        let Some(fs_mb) = self.field_skill_mb else {
            return false;
        };
        if !self.field_skill_installed || !mem.is_readable(fs_mb, FS_MB_SIZE as u32) {
            return false;
        }
        Self::read_u32(mem, fs_mb + FS_MB_HB_FSYS)
            .is_some_and(|p| (0x0800_0000..0x3800_0000).contains(&p) && (p & 3) == 0)
    }

    pub fn is_have_waza_hook_installed(&self) -> bool {
        self.have_waza_installed
    }

    pub fn sync_hm_freedom_table(
        &mut self,
        mem: &mut Memory,
        enabled: bool,
        slots: [i16; 5],
    ) {
        let Some(fs_mb) = self.field_skill_mb else {
            return;
        };
        if !self.field_skill_installed || !mem.is_writable(fs_mb, FS_MB_SIZE as u32) {
            return;
        }
        if self.last_hm_sync == Some((enabled, slots)) {
            return;
        }
        let mut ok = true;
        for (i, &mv) in OBSTACLE_HM_MOVE_IDS.iter().enumerate() {
            let packed = (mv as u32) | (((slots[i] as u16) as u32) << 16);
            ok &= mem.write32_privileged(fs_mb + FS_MB_HM_TABLE + (i as u32) * 4, packed);
        }
        ok &= mem.write32_privileged(fs_mb + FS_MB_HM_TABLE + 20, 0);
        ok &= mem.write32_privileged(fs_mb + FS_MB_HM_FREEDOM_EN, enabled as u32);
        if ok {
            self.last_hm_sync = Some((enabled, slots));
        }
    }

    pub fn try_use_field_skill(
        &mut self,
        mem: &mut Memory,
        skill_id: u8,
        party_slot: u8,
        move_id: u16,
        move_name: &'static str,
        pokemon_name: String,
    ) -> Result<(), &'static str> {
        if !self.is_field_skill_hook_live(mem) {
            return Err("fs-not-live");
        }
        let Some(fs_mb) = self.field_skill_mb else {
            return Err("no-fs-mb");
        };
        if !mem.is_writable(fs_mb, FS_MB_SIZE as u32) {
            return Err("mb-not-writable");
        }
        if Self::read_u32(mem, fs_mb + FS_MB_CMD) != Some(FS_CMD_NONE) {
            return Err("fs-cmd-busy");
        }
        let cmd = if skill_id == 5 {
            FS_CMD_FLY
        } else {
            FS_CMD_EXEC
        };
        let fly_hdr = 3u32 | ((party_slot as u32) << 8);
        let ok = mem.write32_privileged(fs_mb + FS_MB_SKILL_ID, skill_id as u32)
            && mem.write32_privileged(fs_mb + FS_MB_PARTY_SLOT, party_slot as u32)
            && mem.write32_privileged(fs_mb + FS_MB_RESULT, 0xFFFF_FFFF)
            && mem.write32_privileged(fs_mb + FS_MB_FLY_HDR, fly_hdr)
            && mem.write32_privileged(fs_mb + FS_MB_CMD, cmd);
        if !ok {
            return Err("mb-write-fail");
        }
        self.pending_skill_exec = Some(PendingFieldSkill {
            skill_id,
            move_id,
            move_name,
            pokemon_name,
            frames: 0,
        });
        Ok(())
    }

    pub fn poll_field_skill_result(&mut self, mem: &mut Memory) -> Option<FieldSkillOutcome> {
        let fs_mb = self.field_skill_mb?;
        let mut pend = self.pending_skill_exec.take()?;
        if !mem.is_readable(fs_mb, FS_MB_SIZE as u32) {
            self.pending_skill_exec = Some(pend);
            return None;
        }
        let cmd = Self::read_u32(mem, fs_mb + FS_MB_CMD).unwrap_or(FS_CMD_NONE);
        if cmd == FS_CMD_NONE {
            let result = Self::read_u32(mem, fs_mb + FS_MB_RESULT).unwrap_or(1);
            return Some(FieldSkillOutcome {
                skill_id: pend.skill_id,
                move_id: pend.move_id,
                move_name: pend.move_name,
                pokemon_name: pend.pokemon_name,
                result,
            });
        }
        pend.frames = pend.frames.saturating_add(1);
        if pend.frames >= 90 {
            let _ = mem.write32_privileged(fs_mb + FS_MB_CMD, FS_CMD_NONE);
            return Some(FieldSkillOutcome {
                skill_id: pend.skill_id,
                move_id: pend.move_id,
                move_name: pend.move_name,
                pokemon_name: pend.pokemon_name,
                result: 1,
            });
        }
        self.pending_skill_exec = Some(pend);
        None
    }

    /// Installs the `DllField.cro` `FieldMenu` hook once when `DllField` loads.
    /// Returns `Some(("DllField", cro_base))` when code memory changed so AOT can refresh.
    pub fn sync_before_frame(&mut self, system: &mut System) -> Option<(String, u32)> {
        let dllfield = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllField"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));

        let Some((cro_base, cro_size, seg1_addr)) = dllfield else {
            self.clear_module();
            return None;
        };

        if self.dllfield_base == Some(cro_base) {
            return None;
        }

        self.clear_module();
        self.dllfield_base = Some(cro_base);

        let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
        let mut sites = match scan_dllfield_hook_diag(cro_base, &cro_buf, seg1_addr) {
            Ok(s) => s,
            Err(reason) => {
                self.install_status = reason;
                log::info!(
                    "PokeZPatcher: DllField.cro at 0x{cro_base:08X}+0x{cro_size:X} (mapped=0x{:X}, seg1={seg1_addr:?}) FieldMenu hook scan failed ({reason}); using macro fallback",
                    cro_buf.len()
                );
                return None;
            }
        };
        if let Some(kusa_bss) = self.kusa_bss_mb {
            if let Some(ref mut k) = sites.native_kusa {
                k.kusa_mb_addr = kusa_bss;
            }
        }
        let Some((trampoline, trigger_entry_addr)) = build_field_trampoline(&sites) else {
            self.install_status = "bad-trampoline";
            return None;
        };
        let Some(branch_word) = encode_arm_branch(sites.hook_addr, sites.cave_addr, false) else {
            self.install_status = "bad-branch";
            return None;
        };
        let Some(trig_branch_word) =
            encode_arm_branch(sites.trigger_hook_addr, trigger_entry_addr, false)
        else {
            self.install_status = "bad-branch";
            return None;
        };
        if !system
            .memory
            .is_writable(sites.mailbox_addr, MAILBOX_SIZE as u32)
        {
            self.install_status = "not-writable";
            return None;
        }
        if !system.memory.is_readable(sites.hook_addr, 4)
            || Self::read_u32(&mut system.memory, sites.hook_addr)
                != Some(FM_UPDATE_SIG[FM_UPDATE_HOOK_OFFSET / 4].0)
            || !system.memory.is_readable(sites.trigger_hook_addr, 4)
            || Self::read_u32(&mut system.memory, sites.trigger_hook_addr)
                != Some(FM_CHECK_TRIGGER_SIG[FM_CHECK_TRIGGER_HOOK_OFFSET / 4].0)
        {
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
        ok &= system
            .memory
            .write32_privileged(sites.trigger_hook_addr, trig_branch_word);

        let (cam3d_tramp, shoot_tramp) = build_camera3d_trampolines(&sites);
        if let (Some(ha), Some(words)) = (sites.cam3d_hook_addr, cam3d_tramp) {
            if system.memory.is_readable(ha, 4)
                && Self::read_u32(&mut system.memory, ha) == Some(CAM3D_DISPLACED_INSN)
            {
                let entry = sites.cave_addr.wrapping_add(CAM3D_TRAMP_OFFSET);
                if let Some(br) = encode_arm_branch(ha, entry, false) {
                    let mut cam_ok = true;
                    for (i, &w) in words.iter().enumerate() {
                        cam_ok &= system
                            .memory
                            .write32_privileged(entry.wrapping_add((i * 4) as u32), w);
                    }
                    if cam_ok {
                        let _ = system.memory.write32_privileged(ha, br);
                    }
                }
            }
        }
        if let (Some(ha), Some(words)) = (sites.shoot_hook_addr, shoot_tramp) {
            if system.memory.is_readable(ha, 4)
                && Self::read_u32(&mut system.memory, ha) == Some(CAM3D_SHOOT_DISPLACED_INSN)
            {
                let entry = sites.cave_addr.wrapping_add(SHOOT_TRAMP_OFFSET);
                if let Some(br) = encode_arm_branch(ha, entry, false) {
                    let mut sh_ok = true;
                    for (i, &w) in words.iter().enumerate() {
                        sh_ok &= system
                            .memory
                            .write32_privileged(entry.wrapping_add((i * 4) as u32), w);
                    }
                    if sh_ok {
                        let _ = system.memory.write32_privileged(ha, br);
                    }
                }
            }
        }

        if !ok {
            self.install_status = "write-fail";
            return None;
        }

        if let (Some(kusa), Some((kusa_words, k_entry, k_slot))) =
            (sites.native_kusa, build_native_kusa_trampolines(&sites))
        {
            if system.memory.is_writable(kusa.kusa_mb_addr, KUSA_MB_SIZE as u32)
                && system.memory.is_writable(kusa.proxy_mm_addr, PROXY_MM_SIZE as u32)
                && Self::read_u32(&mut system.memory, kusa.eff_entry_hook_addr)
                    == Some(EFF_ENTRY_DISPLACED_INSN)
                && Self::read_u32(&mut system.memory, kusa.eff_slot_hook_addr)
                    == Some(EFF_SLOT_DISPLACED_INSN)
            {
                if let (Some(b_entry), Some(b_slot)) = (
                    encode_arm_branch(kusa.eff_entry_hook_addr, k_entry, false),
                    encode_arm_branch(kusa.eff_slot_hook_addr, k_slot, false),
                ) {
                    let eff_tramp = sites.cave_addr.wrapping_add(EFF_TRAMP_OFFSET);
                    let mut kok = true;
                    for (i, &w) in kusa_words.iter().enumerate() {
                        kok &= system
                            .memory
                            .write32_privileged(eff_tramp.wrapping_add((i * 4) as u32), w);
                    }
                    for i in 0..(KUSA_MB_SIZE / 4) {
                        kok &= system
                            .memory
                            .write32_privileged(kusa.kusa_mb_addr.wrapping_add((i * 4) as u32), 0);
                    }
                    for i in 0..(PROXY_MM_SIZE / 4) {
                        kok &= system
                            .memory
                            .write32_privileged(kusa.proxy_mm_addr.wrapping_add((i * 4) as u32), 0);
                    }
                    if kok {
                        kok &= system
                            .memory
                            .write32_privileged(kusa.eff_entry_hook_addr, b_entry);
                        kok &= system
                            .memory
                            .write32_privileged(kusa.eff_slot_hook_addr, b_slot);
                    }
                    self.kusa_installed = kok;
                }
            }
        }

        if let (Some(plt_addr), Some(fs_mb)) = (sites.have_waza_plt_addr, self.field_skill_mb) {
            if self.kusa_bss_mb.is_some()
                && Self::read_u32(&mut system.memory, plt_addr) == Some(HAVE_WAZA_PLT_STUB_INSN)
            {
                if let Some(orig_target) = Self::read_u32(&mut system.memory, plt_addr.wrapping_add(4))
                    .filter(|&t| (0x0010_0000..0x0060_0000).contains(&t))
                {
                    let tramp_addr = sites.cave_addr.wrapping_add(HAVE_WAZA_TRAMP_OFFSET);
                    let hw_tramp = build_have_waza_trampoline(fs_mb, orig_target);
                    if hw_tramp.len() * 4 <= HAVE_WAZA_TRAMP_SIZE {
                        if let Some(br) = encode_arm_branch(plt_addr, tramp_addr, false) {
                            let mut hw_ok = true;
                            for (i, &w) in hw_tramp.iter().enumerate() {
                                hw_ok &= system
                                    .memory
                                    .write32_privileged(tramp_addr.wrapping_add((i * 4) as u32), w);
                            }
                            if hw_ok {
                                hw_ok &= system.memory.write32_privileged(plt_addr, br);
                            }
                            self.have_waza_installed = hw_ok;
                        }
                    }
                }
            }
        }

        self.sites = Some(sites);
        self.installed = true;
        self.install_status = "installed";
        log::info!(
            "PokeZPatcher: installed DllField FieldMenu hooks upd=0x{:08X} trig=0x{:08X} (cro_base=0x{:08X}, req_tab=0x{:08X}, cave=0x{:08X}, kusa_installed={}, kusa_mb=0x{:08X}, have_waza_installed={})",
            sites.hook_addr,
            sites.trigger_hook_addr,
            cro_base,
            sites.req_change_tab_addr,
            sites.cave_addr,
            self.kusa_installed,
            sites.native_kusa.map_or(0, |k| k.kusa_mb_addr),
            self.have_waza_installed,
        );
        Some(("DllField".to_owned(), cro_base))
    }

    /// Reads the `FieldMenu` heartbeat and clears stale pending mailbox commands if unconsumed.
    pub fn sync_after_frame(&mut self, mem: &mut Memory) {
        if !self.installed {
            return;
        }
        let Some(sites) = self.sites else {
            return;
        };
        if !mem.is_readable(sites.mailbox_addr, MAILBOX_SIZE as u32) {
            return;
        }
        let mut raw = [0u8; MAILBOX_SIZE];
        mem.read_bytes(sites.mailbox_addr, &mut raw);
        let heartbeat = u32::from_le_bytes(raw[0..4].try_into().unwrap());
        let fm_ptr = u32::from_le_bytes(raw[4..8].try_into().unwrap());
        let state_pack = u32::from_le_bytes(raw[8..12].try_into().unwrap());
        let cmd = u32::from_le_bytes(raw[12..16].try_into().unwrap());
        let ack_seq = u32::from_le_bytes(raw[0x1C..0x20].try_into().unwrap());
        let cam3d_hb = u32::from_le_bytes(raw[0x20..0x24].try_into().unwrap());
        let cam3d_ptr = u32::from_le_bytes(raw[0x24..0x28].try_into().unwrap());
        let shoot_hb = u32::from_le_bytes(raw[0x28..0x2C].try_into().unwrap());

        if cam3d_hb != self.last_cam3d_hb {
            self.last_cam3d_hb = cam3d_hb;
            self.cam3d_stale = 0;
        } else {
            self.cam3d_stale = self.cam3d_stale.saturating_add(1);
        }
        if shoot_hb != self.last_shoot_hb {
            self.last_shoot_hb = shoot_hb;
            self.shoot_stale = 0;
        } else {
            self.shoot_stale = self.shoot_stale.saturating_add(1);
        }
        let cam_state = if self.shoot_stale < 12 {
            2
        } else if self.cam3d_stale < 12 && (0x0010_0000..0x4000_0000).contains(&cam3d_ptr) {
            1
        } else {
            0
        };
        CAMERA3D_STATE.store(cam_state, Ordering::Release);

        if heartbeat != self.last_heartbeat {
            self.last_heartbeat = heartbeat;
            self.frames_since_heartbeat = 0;
            self.last_field_menu_ptr = fm_ptr;
            self.last_cur_tab = (state_pack & 0xFF) as u8;
            self.last_cur_state = ((state_pack >> 8) & 0xFF) as u8;
            self.last_unlocked_tabs = ((state_pack >> 16) & 0xFF) as u8;
            self.last_menu_enabled = ((state_pack >> 24) & 0xFF) as u8;
        } else {
            self.frames_since_heartbeat = self.frames_since_heartbeat.saturating_add(1);
        }

        let is_heap_ptr = |p: u32| (0x0800_0000..0x3800_0000).contains(&p) && (p & 3) == 0;
        let fm_ptr = self.last_field_menu_ptr;
        let fmap_from_menu = is_heap_ptr(fm_ptr)
            .then(|| Self::read_u32(mem, fm_ptr.wrapping_add(0x1C)))
            .flatten()
            .filter(|&fmap| {
                is_heap_ptr(fmap)
                    && Self::read_u32(mem, fmap.wrapping_add(0x16C)) == Some(fm_ptr)
            });
        let fsys_ptr = fmap_from_menu
            .and_then(|fmap| {
                Self::read_u32(mem, fmap.wrapping_add(0x50)).filter(|&fsys| {
                    is_heap_ptr(fsys)
                        && Self::read_u32(mem, fsys.wrapping_add(0x48)) == Some(fmap)
                })
            })
            .or_else(|| {
                self.field_skill_mb
                    .and_then(|mb| Self::read_u32(mem, mb + FS_MB_HB_FSYS))
                    .filter(|&fsys| {
                        is_heap_ptr(fsys)
                            && Self::read_u32(mem, fsys.wrapping_add(0x48)).is_some_and(|fmap| {
                                is_heap_ptr(fmap)
                                    && (!is_heap_ptr(fm_ptr)
                                        || Self::read_u32(mem, fmap.wrapping_add(0x16C))
                                            == Some(fm_ptr))
                            })
                    })
            });
        if let Some(live_fmap) = fmap_from_menu
            .and_then(|fa| resolve_field_map_from_fsys(mem, fa))
            .or_else(|| fsys_ptr.and_then(|fsys| resolve_field_map_from_fsys(mem, fsys)))
        {
            LIVE_FIELD_MAP_ADDR.store(live_fmap, Ordering::Release);
        }
        self.event_manager_active = fsys_ptr
            .and_then(|fsys| Self::read_u32(mem, fsys.wrapping_add(0x18)))
            .filter(|&ev_mgr| is_heap_ptr(ev_mgr))
            .and_then(|ev_mgr| Self::read_u32(mem, ev_mgr))
            .filter(|&cur_ev| cur_ev == 0 || is_heap_ptr(cur_ev))
            .map(|cur_ev| cur_ev != 0);

        if ack_seq != self.last_ack_seq {
            self.last_ack_seq = ack_seq;
        }

        if cmd != CMD_NONE {
            self.pending_cmd_frames = self.pending_cmd_frames.saturating_add(1);
            if self.pending_cmd_frames > 90 {
                mem.write32_privileged(sites.mailbox_addr + MB_CMD, CMD_NONE);
                self.pending_cmd_frames = 0;
            }
        } else {
            self.pending_cmd_frames = 0;
        }
    }

    /// Maps `sheet3_mode` (`1=PSS`, `2=Amie`, `3=SuperTraining`) to `DllField` tab ID and switches directly.
    pub fn try_set_subscreen_tab(
        &mut self,
        mem: &mut Memory,
        sheet3_mode: u8,
        allow_pending_resume: bool,
    ) -> DirectResult {
        let (target_tab, label) = match sheet3_mode {
            1 => (2u8, "[HOOK] Direct PSS"),
            2 => (3u8, "[HOOK] Direct Pokémon-Amie"),
            3 => (1u8, "[HOOK] Direct Super Training"),
            _ => {
                self.last_fallback_reason = "bad-tab";
                return DirectResult::Fallback;
            }
        };
        if allow_pending_resume {
            if !self.installed {
                self.last_fallback_reason = self.install_status;
                return DirectResult::Fallback;
            }
            if !self.mailbox_cmd_idle(mem) {
                self.last_fallback_reason = "cmd-busy";
                return DirectResult::Fallback;
            }
        } else if !self.check_ready(mem) {
            return DirectResult::Fallback;
        }
        if self.last_unlocked_tabs != 0
            && (self.last_unlocked_tabs & (1 << (target_tab - 1))) == 0
        {
            return DirectResult::Handled(Some("That feature isn't unlocked yet!"));
        }
        if self.last_cur_tab == target_tab {
            return DirectResult::Handled(Some(label));
        }
        if !allow_pending_resume && !matches!(self.last_cur_state, 1 | 39 | 41 | 51) {
            self.last_fallback_reason = "tab-busy";
            return DirectResult::Fallback;
        }
        if self.write_mailbox(mem, CMD_SET_TAB, target_tab as u32, 0, 0) {
            DirectResult::Handled(Some(label))
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }

    /// Returns `true` if `FieldMenu` is currently in a PSS subscreen that should be closed
    /// with `B` before launching `ui_act`.
    pub fn needs_b_for_pss_subproc(&self, ui_act: u32) -> bool {
        if !self.installed || self.last_cur_tab != 2 {
            return false;
        }
        match ui_act {
            60 => matches!(self.last_cur_state, 3 | 12 | 33),
            61 => matches!(self.last_cur_state, 2 | 3 | 12),
            62 => matches!(self.last_cur_state, 3 | 12 | 33),
            63 => matches!(self.last_cur_state, 2 | 3 | 12 | 33),
            64 => matches!(self.last_cur_state, 12 | 33),
            _ => false,
        }
    }

    /// Launches offline PSS subprocs directly (`60=Menu`, `61=O-Powers`, `62=Holo Caster`, `63=Profile`, `64=Settings`).
    pub fn try_pss_subproc(&mut self, mem: &mut Memory, ui_act: u32) -> DirectResult {
        let (cmd, arg0, arg1, arg2, already_open, label) = match ui_act {
            60 => (
                CMD_PSS_SUBPROC,
                0x0000_8000u32,
                0u32,
                14u32,
                self.last_cur_tab == 2 && self.last_cur_state == 2,
                "[HOOK] Direct PSS Menu",
            ),
            61 => (
                CMD_PSS_SUBPROC,
                0x0000_8000u32,
                0u32,
                16u32,
                self.last_cur_tab == 2 && self.last_cur_state == 33,
                "[HOOK] Direct O-Powers",
            ),
            62 => (
                CMD_PSS_VIA_MENU,
                0u32,
                0x0010_0000u32,
                52u32,
                false,
                "[HOOK] Direct Holo Caster",
            ),
            63 => (
                CMD_PSS_SUBPROC,
                0x0000_8000u32,
                0u32,
                13u32,
                false,
                "[HOOK] Direct PSS Profile",
            ),
            64 => (
                CMD_PSS_VIA_MENU,
                1u32,
                0u32,
                3u32,
                self.last_cur_tab == 2 && self.last_cur_state == 3,
                "[HOOK] Direct PSS Settings",
            ),
            _ => {
                self.last_fallback_reason = "bad-pss-act";
                return DirectResult::Fallback;
            }
        };
        if !self.check_ready(mem) {
            return DirectResult::Fallback;
        }
        if self.last_unlocked_tabs != 0 && (self.last_unlocked_tabs & (1 << (2 - 1))) == 0 {
            return DirectResult::Handled(Some("PSS isn't unlocked yet!"));
        }
        if already_open {
            return DirectResult::Handled(Some(label));
        }
        if ui_act == 64
            && self
                .sites
                .and_then(|s| s.pss_config_menu_addr)
                .is_none()
        {
            self.last_fallback_reason = "no-cfg-sig";
            return DirectResult::Fallback;
        }
        let state_ok = matches!(self.last_cur_state, 1 | 39 | 41)
            || self.needs_b_for_pss_subproc(ui_act)
            || (matches!(ui_act, 62 | 64)
                && self.last_cur_tab == 2
                && self.last_cur_state == 2);
        if !state_ok {
            self.last_fallback_reason = "pss-busy";
            return DirectResult::Fallback;
        }
        if self.write_mailbox(mem, cmd, arg0, arg1, arg2) {
            DirectResult::Handled(Some(label))
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }

    fn try_field_event(
        &mut self,
        mem: &mut Memory,
        a4_mask: u32,
        a8_mask: u32,
        arg2: u32,
        allow_pending_resume: bool,
        required_state: Option<u8>,
        label: &'static str,
    ) -> DirectResult {
        if allow_pending_resume {
            if !self.installed {
                self.last_fallback_reason = self.install_status;
                return DirectResult::Fallback;
            }
            if !self.mailbox_cmd_idle(mem) {
                self.last_fallback_reason = "cmd-busy";
                return DirectResult::Fallback;
            }
        } else if !self.check_ready(mem) {
            return DirectResult::Fallback;
        }
        if let Some(req_st) = required_state {
            if self.last_cur_state != req_st {
                self.last_fallback_reason = "state-mismatch";
                return DirectResult::Fallback;
            }
        } else if !allow_pending_resume && !matches!(self.last_cur_state, 1 | 39 | 41 | 44) {
            self.last_fallback_reason = "event-busy";
            return DirectResult::Fallback;
        }
        if self.write_mailbox(mem, CMD_FIELD_EVENT, a4_mask, a8_mask, arg2) {
            DirectResult::Handled(Some(label))
        } else {
            self.last_fallback_reason = "mb-write";
            DirectResult::Fallback
        }
    }

    /// Launches `EventReport` / `FieldReport` (the 3DS Save confirmation screen) directly via `FieldMenu` State 52.
    pub fn try_open_save(&mut self, mem: &mut Memory, allow_pending_resume: bool) -> DirectResult {
        self.try_field_event(
            mem,
            0x210,
            0,
            pack_field_event_arg2(4, 52, 0xFF),
            allow_pending_resume,
            None,
            "[HOOK] Direct Save",
        )
    }

    /// Launches an X-Menu slot (`0=Pokédex`, `1=Party`, `2=Bag`, `3=Trainer Card`, `4=Save`, `5=Options`)
    /// directly via `FieldMenu` event bitmask without touch macros.
    pub fn try_open_xmenu_submenu(
        &mut self,
        mem: &mut Memory,
        slot: u8,
        allow_pending_resume: bool,
    ) -> DirectResult {
        let (a4_mask, slot_76, label) = match slot {
            0 => (0x040u32, 1u8, "[HOOK] Direct Pokédex"),
            1 => (0x020, 0, "[HOOK] Direct Party"),
            2 => (0x080, 2, "[HOOK] Direct Bag"),
            3 => (0x100, 3, "[HOOK] Direct Trainer Card"),
            4 => (0x210, 4, "[HOOK] Direct Save"),
            5 => (0x400, 5, "[HOOK] Direct Options"),
            _ => {
                self.last_fallback_reason = "bad-xmenu-slot";
                return DirectResult::Fallback;
            }
        };
        self.try_field_event(
            mem,
            a4_mask,
            0,
            pack_field_event_arg2(slot_76, 52, 0xFF),
            allow_pending_resume,
            None,
            label,
        )
    }

    /// Opens the X-Menu bar (`[r4+0xA4] |= 0x1`) directly on overworld idle.
    #[allow(dead_code)]
    pub fn try_open_x_menu(
        &mut self,
        mem: &mut Memory,
        allow_pending_resume: bool,
        label: &'static str,
    ) -> DirectResult {
        self.try_field_event(
            mem,
            0x1,
            0,
            pack_field_event_arg2(0xFF, 0xFF, 0xFF),
            allow_pending_resume,
            None,
            label,
        )
    }

    /// Launches Super Training Regimens (`DllSparringMenu`) directly from Super Training Hub (`cur_state == 41`).
    pub fn try_open_super_training_regimens(&mut self, mem: &mut Memory) -> DirectResult {
        self.try_field_event(
            mem,
            0,
            0x4000,
            pack_field_event_arg2(0xFF, 0xFF, 0),
            false,
            Some(41),
            "[HOOK] Direct Super Training Regimens",
        )
    }

    /// Launches Super Training Party / Summary switcher (`a8 |= 0x1000`) directly from `cur_state == 41`.
    pub fn try_open_super_training_party(&mut self, mem: &mut Memory) -> DirectResult {
        self.try_field_event(
            mem,
            0,
            0x1000,
            pack_field_event_arg2(0xFF, 0xFF, 0xFF),
            false,
            Some(41),
            "[HOOK] Direct Super Training Party",
        )
    }

    /// Queues a `HideStaticGrass` (`hide=true`) or `ShowStaticGrass` (`hide=false`) tile visibility
    /// call for the next overworld `FieldMenu::UpdateFunc` frame without disturbing `MB_CMD`.
    pub fn try_dispatch_kusa_tile(
        &mut self,
        mem: &mut Memory,
        kusa_mgr: u32,
        hide: bool,
        world_pos: [f32; 3],
    ) -> bool {
        let Some(sites) = self.sites else {
            return false;
        };
        if !self.installed
            || sites.kusa_hide_addr.is_none()
            || sites.kusa_show_addr.is_none()
            || !self.is_field_menu_live()
            || !(0x0800_0000..0x1000_0000).contains(&kusa_mgr)
        {
            return false;
        }
        let mb = sites.mailbox_addr;
        if !mem.is_writable(mb, MAILBOX_SIZE as u32) {
            return false;
        }
        if Self::read_u32(mem, mb + MB_KUSA_CMD).unwrap_or(KUSA_CMD_NONE) != KUSA_CMD_NONE {
            return false;
        }
        let cmd = if hide { KUSA_CMD_HIDE } else { KUSA_CMD_SHOW };
        mem.write32_privileged(mb + MB_KUSA_MGR, kusa_mgr)
            && mem.write32_privileged(mb + MB_KUSA_POS_X, world_pos[0].to_bits())
            && mem.write32_privileged(mb + MB_KUSA_POS_Y, world_pos[1].to_bits())
            && mem.write32_privileged(mb + MB_KUSA_POS_Z, world_pos[2].to_bits())
            && mem.write32_privileged(mb + MB_KUSA_CMD, cmd)
    }

    pub fn is_native_kusa_live(&self) -> bool {
        self.kusa_installed && self.kusa_ready && self.kusa_eff_hb > 0
    }

    /// Drives the native 3DS `EffectEncKusa` engine inside `DllField.cro` for the Following
    /// Pokémon (slot `0`) and up to `7` closest non-water roaming Wild Pokémon (slots `1..8`).
    /// Returns `true` when the native 3DS hook is live and initialized for the active `FieldMap`.
    pub fn sync_native_kusa_actors(
        &mut self,
        mem: &mut Memory,
        suppress: bool,
        overworld_ready: bool,
        follower: Option<([f32; 3], bool)>,
        wilds: &[(u32, [f32; 3], bool)],
    ) -> bool {
        let Some(sites) = self.sites else {
            self.note_kusa_fail("no-sites", suppress, overworld_ready);
            return false;
        };
        let Some(kusa) = sites.native_kusa else {
            self.note_kusa_fail("no-kusa-sig", suppress, overworld_ready);
            return false;
        };
        if !self.kusa_installed {
            self.note_kusa_fail("not-inst", suppress, overworld_ready);
            return false;
        }
        if !mem.is_writable(kusa.kusa_mb_addr, KUSA_MB_SIZE as u32) {
            self.note_kusa_fail("mb-ro", suppress, overworld_ready);
            return false;
        }

        let mb = kusa.kusa_mb_addr;
        let is_heap_ptr = |p: u32| (0x0800_0000..0x3800_0000).contains(&p) && (p & 3) == 0;
        let rd32_heap = |m: &mut Memory, addr: u32| -> Option<u32> {
            if !is_heap_ptr(addr) || !m.is_readable(addr, 4) {
                return None;
            }
            let mut b = [0u8; 4];
            m.read_bytes(addr, &mut b);
            Some(u32::from_le_bytes(b))
        };
        let rd16_heap = |m: &mut Memory, addr: u32| -> Option<u16> {
            if !is_heap_ptr(addr) || !m.is_readable(addr, 2) {
                return None;
            }
            let mut b = [0u8; 2];
            m.read_bytes(addr, &mut b);
            Some(u16::from_le_bytes(b))
        };

        let eff_hb = Self::read_u32(mem, mb + KMB_EFF_HB).unwrap_or(0);
        let eff_mgr = Self::read_u32(mem, mb + KMB_EFF_MGR).unwrap_or(0);
        self.kusa_eff_hb = eff_hb;

        if overworld_ready && is_heap_ptr(eff_mgr) {
            if let Some(fsys) = rd32_heap(mem, eff_mgr.wrapping_add(0x10)).filter(|&p| is_heap_ptr(p)) {
                if let Some(fmap) = resolve_field_map_from_fsys(mem, fsys) {
                    LIVE_FIELD_MAP_ADDR.store(fmap, Ordering::Release);
                }
            }
        }

        if suppress || !overworld_ready || !is_heap_ptr(eff_mgr) {
            if !overworld_ready {
                clear_live_field_map_addr();
            }
            let _ = mem.write32_privileged(mb + KMB_READY, 0);
            for i in 0..MAX_KUSA_ACTORS {
                let a_off = mb + KMB_ACTORS_BASE + (i as u32) * KMB_ACTOR_STRIDE;
                let _ = mem.write32_privileged(a_off + KA_ACTIVE, 0xFF00_0000);
            }
            self.kusa_ready = false;
            self.kusa_last_tile = [None; MAX_KUSA_ACTORS];
            self.kusa_tile_non_grass = [None; MAX_KUSA_ACTORS];
            self.kusa_recheck_cd = [0; MAX_KUSA_ACTORS];
            if suppress || !overworld_ready {
                self.set_kusa_stage("paused");
            } else {
                self.note_kusa_fail("no-eff-mgr", suppress, overworld_ready);
            }
            return false;
        }

        if let Some(fsys) = rd32_heap(mem, eff_mgr.wrapping_add(0x10)).filter(|&p| is_heap_ptr(p)) {
            if let Some(fmap) = resolve_field_map_from_fsys(mem, fsys) {
                LIVE_FIELD_MAP_ADDR.store(fmap, Ordering::Release);
            }
        }

        if eff_mgr != self.kusa_last_eff_mgr || !self.kusa_ready {
            let mut initialized = false;
            let mut fail_stage = "no-fsys";
            if let Some(fsys) = rd32_heap(mem, eff_mgr.wrapping_add(0x10)).filter(|&p| is_heap_ptr(p)) {
                fail_stage = "no-fmap";
                let field_map = rd32_heap(mem, fsys.wrapping_add(0x50))
                    .filter(|&p| is_heap_ptr(p))
                    .and_then(|p| rd32_heap(mem, p.wrapping_add(0x1C)))
                    .filter(|&p| is_heap_ptr(p))
                    .and_then(|p| rd32_heap(mem, p.wrapping_add(0x20)))
                    .filter(|&p| is_heap_ptr(p))
                    .or_else(|| rd32_heap(mem, fsys.wrapping_add(0x8AC)).filter(|&p| is_heap_ptr(p)));

                if let Some(field_map) = field_map {
                    fail_stage = "no-kmgr";
                    let kusa_mgr_opt = rd32_heap(mem, field_map.wrapping_add(0x14))
                        .filter(|&p| is_heap_ptr(p))
                        .and_then(|env| rd32_heap(mem, env.wrapping_add(0xFC)))
                        .filter(|&p| is_heap_ptr(p));
                    if let Some(_kusa_mgr) = kusa_mgr_opt {
                        fail_stage = "no-csys";
                        let mut collision_sys = 0u32;
                        let mut template_mm = 0u32;

                        // 1. Live FieldMoveModel array at [FieldMap + 0x1490], stride 0xAA8
                        if let (Some(mm_arr), Some(mm_cnt)) = (
                            rd32_heap(mem, field_map.wrapping_add(0x1490)).filter(|&p| is_heap_ptr(p)),
                            rd16_heap(mem, field_map.wrapping_add(0x1494)),
                        ) {
                            for idx in 0..mm_cnt.min(64) as u32 {
                                let mm = mm_arr.wrapping_add(idx * 0xAA8);
                                if rd32_heap(mem, mm.wrapping_add(0x8AC)) == Some(field_map) {
                                    if let Some(cs) =
                                        rd32_heap(mem, mm.wrapping_add(0x898)).filter(|&p| is_heap_ptr(p))
                                    {
                                        collision_sys = cs;
                                        template_mm = mm;
                                        break;
                                    }
                                }
                            }
                        }

                        // 2. Fallback: scan active EffectManager slots for a valid native FieldMoveModel
                        if collision_sys == 0 {
                            if let (Some(slots), Some(cap)) = (
                                rd32_heap(mem, eff_mgr.wrapping_add(0xE0)).filter(|&p| is_heap_ptr(p)),
                                rd32_heap(mem, eff_mgr.wrapping_add(0xE4)),
                            ) {
                                for s in 0..cap.min(64) {
                                    let slot = slots.wrapping_add(s * 348);
                                    if rd32_heap(mem, slot).unwrap_or(0) != 0 {
                                        if let Some(mm) = rd32_heap(mem, slot.wrapping_add(0x14))
                                            .filter(|&p| is_heap_ptr(p) && p != kusa.proxy_mm_addr)
                                        {
                                            if rd32_heap(mem, mm.wrapping_add(0x8AC)) == Some(field_map) {
                                                if let Some(cs) = rd32_heap(mem, mm.wrapping_add(0x898))
                                                    .filter(|&p| is_heap_ptr(p))
                                                {
                                                    collision_sys = cs;
                                                    template_mm = mm;
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if is_heap_ptr(collision_sys) {
                            fail_stage = "proxy-ro";
                            if mem.is_writable(kusa.proxy_mm_addr, PROXY_MM_SIZE as u32) {
                                let p = kusa.proxy_mm_addr;
                                let csys_7c = rd32_heap(mem, collision_sys.wrapping_add(0x7C)).unwrap_or(0);
                                let mut ok = true;
                                if is_heap_ptr(template_mm)
                                    && mem.is_readable(template_mm, PROXY_MM_SIZE as u32)
                                {
                                    for off in (0..PROXY_MM_SIZE as u32).step_by(4) {
                                        let w = rd32_heap(mem, template_mm.wrapping_add(off)).unwrap_or(0);
                                        ok &= mem.write32_privileged(p.wrapping_add(off), w);
                                    }
                                } else {
                                    for off in (0..PROXY_MM_SIZE as u32).step_by(4) {
                                        ok &= mem.write32_privileged(p.wrapping_add(off), 0);
                                    }
                                }
                                ok &= mem.write32_privileged(p + 0x004, 0)
                                    && mem.write32_privileged(p + 0x008, 0)
                                    && mem.write32_privileged(p + 0x87C, 0);
                                for off in (0x0BC..0x0ECu32).step_by(4) {
                                    ok &= mem.write32_privileged(p.wrapping_add(off), 0);
                                }
                                for off in (0x154..0x82Cu32).step_by(4) {
                                    ok &= mem.write32_privileged(p.wrapping_add(off), 0);
                                }
                                ok &= mem.write32_privileged(p + 0x058, 3)
                                    && mem.write32_privileged(p + 0x0B4, csys_7c)
                                    && mem.write32_privileged(p + 0x0B8, collision_sys)
                                    && mem.write32_privileged(p + 0x0D8, 1.0f32.to_bits())
                                    && mem.write32_privileged(p + 0x0E0, 1.0f32.to_bits())
                                    && mem.write32_privileged(p + 0x898, collision_sys)
                                    && mem.write32_privileged(p + 0x8AC, field_map);
                                if ok {
                                    self.kusa_last_eff_mgr = eff_mgr;
                                    self.kusa_ready = true;
                                    self.kusa_diag_frames = 0;
                                    self.kusa_diag_reported = false;
                                    self.kusa_spawn_reported = false;
                                    self.kusa_last_nz_attr = [0; MAX_KUSA_ACTORS];
                                    self.kusa_slot_ids = [0; MAX_KUSA_ACTORS];
                                    self.kusa_last_tile = [None; MAX_KUSA_ACTORS];
                                    self.kusa_tile_non_grass = [None; MAX_KUSA_ACTORS];
                                    self.kusa_recheck_cd = [0; MAX_KUSA_ACTORS];
                                    for i in 0..MAX_KUSA_ACTORS {
                                        let a_off =
                                            mb + KMB_ACTORS_BASE + (i as u32) * KMB_ACTOR_STRIDE;
                                        let _ = mem.write32_privileged(a_off + KA_ACTIVE, 0xFF00_0000);
                                        let _ = mem.write32_privileged(a_off + KA_LIVE_ATTR, 0);
                                    }
                                    let _ = mem.write32_privileged(mb + KMB_READY, 1);
                                    initialized = true;
                                }
                            }
                        }
                    }
                }
            }
            if !initialized {
                let _ = mem.write32_privileged(mb + KMB_READY, 0);
                self.kusa_ready = false;
                self.note_kusa_fail(fail_stage, suppress, overworld_ready);
                return false;
            }
        }

        // Scan EffectManager slots in Rust to count free slots, per-actor active slots,
        // and age-based oldest slot index (`[slot + 0x08]`) for cap=2 eviction.
        let mut free_slots: usize = 0;
        let mut cap_val: u32 = 0;
        let mut proxy_slots: u32 = 0;
        let mut h3d_ok: u32 = 0;
        let mut active_counts = [0u8; MAX_KUSA_ACTORS];
        let mut oldest_slot = [0xFFu8; MAX_KUSA_ACTORS];
        let mut oldest_age = [0u32; MAX_KUSA_ACTORS];
        if let (Some(slots), Some(cap)) = (
            rd32_heap(mem, eff_mgr.wrapping_add(0xE0)).filter(|&p| is_heap_ptr(p)),
            rd32_heap(mem, eff_mgr.wrapping_add(0xE4)),
        ) {
            cap_val = cap;
            for idx in 0..cap.min(64) {
                let slot = slots.wrapping_add(idx * 348);
                let active = rd32_heap(mem, slot).unwrap_or(0);
                if active == 0 {
                    free_slots += 1;
                    continue;
                }
                if rd32_heap(mem, slot.wrapping_add(0x14)) == Some(kusa.proxy_mm_addr) {
                    proxy_slots = proxy_slots.saturating_add(1);
                    if (0..9u32)
                        .any(|k| rd32_heap(mem, slot.wrapping_add(0x44 + k * 20)).unwrap_or(0) != 0)
                    {
                        h3d_ok = h3d_ok.saturating_add(1);
                    }
                    if rd32_heap(mem, slot.wrapping_add(0x04)).unwrap_or(0) != 2 {
                        let tag = rd32_heap(mem, slot.wrapping_add(0x18)).unwrap_or(0);
                        if (1..=MAX_KUSA_ACTORS as u32).contains(&tag) {
                            let ai = (tag - 1) as usize;
                            active_counts[ai] = active_counts[ai].saturating_add(1);
                            let age = rd32_heap(mem, slot.wrapping_add(0x08)).unwrap_or(0);
                            if oldest_slot[ai] == 0xFF || age >= oldest_age[ai] {
                                oldest_slot[ai] = idx as u8;
                                oldest_age[ai] = age;
                            }
                        }
                    }
                }
            }
        }

        // Assign Slot 0 to Follower, and Slots 1..8 stably to roaming wild Pokémon by ID.
        let mut slot_actors: [Option<([f32; 3], bool)>; MAX_KUSA_ACTORS] = [None; MAX_KUSA_ACTORS];
        if follower.is_some() {
            self.kusa_slot_ids[0] = u32::MAX;
            slot_actors[0] = follower;
        } else {
            self.kusa_slot_ids[0] = 0;
        }

        for s in 1..MAX_KUSA_ACTORS {
            let wid = self.kusa_slot_ids[s];
            if wid != 0 {
                if let Some(&(_, pos, walking)) = wilds.iter().find(|&&(id, _, _)| id == wid) {
                    slot_actors[s] = Some((pos, walking));
                } else {
                    self.kusa_slot_ids[s] = 0;
                    self.kusa_last_tile[s] = None;
                    self.kusa_tile_non_grass[s] = None;
                    self.kusa_recheck_cd[s] = 0;
                }
            }
        }
        for &(id, pos, walking) in wilds {
            if self.kusa_slot_ids[1..].contains(&id) {
                continue;
            }
            if let Some(s) = (1..MAX_KUSA_ACTORS).find(|&s| self.kusa_slot_ids[s] == 0) {
                self.kusa_slot_ids[s] = id;
                self.kusa_last_tile[s] = None;
                self.kusa_tile_non_grass[s] = None;
                self.kusa_recheck_cd[s] = 0;
                slot_actors[s] = Some((pos, walking));
            } else {
                break;
            }
        }

        let mut free_rem = free_slots;
        for (i, actor_opt) in slot_actors.iter().enumerate() {
            let a_off = mb + KMB_ACTORS_BASE + (i as u32) * KMB_ACTOR_STRIDE;
            self.kusa_recheck_cd[i] = self.kusa_recheck_cd[i].saturating_sub(1);
            let Some((pos, is_moving)) = *actor_opt else {
                let _ = mem.write32_privileged(a_off + KA_ACTIVE, 0xFF00_0000);
                self.kusa_last_tile[i] = None;
                self.kusa_tile_non_grass[i] = None;
                self.kusa_recheck_cd[i] = 0;
                continue;
            };

            let tx = (pos[0] / 18.0).floor() as i32;
            let tz = (pos[2] / 18.0).floor() as i32;
            let _ = mem.write32_privileged(a_off + KA_POS_X, pos[0].to_bits());
            let _ = mem.write32_privileged(a_off + KA_POS_X + 4, pos[1].to_bits());
            let _ = mem.write32_privileged(a_off + KA_POS_X + 8, pos[2].to_bits());

            let cur_word = Self::read_u32(mem, a_off + KA_ACTIVE).unwrap_or(0);
            let req_pending = ((cur_word >> 16) & 0xFF) != 0;
            let live_attr = Self::read_u32(mem, a_off + KA_LIVE_ATTR).unwrap_or(0);
            if live_attr != 0 {
                self.kusa_last_nz_attr[i] = live_attr;
            }
            let is_live_grass =
                matches!((live_attr >> 24) as u8, 32 | 33 | 34 | 35 | 39);
            if live_attr != 0 && !is_live_grass && self.kusa_last_tile[i] == Some((tx, tz)) {
                self.kusa_tile_non_grass[i] = Some((tx, tz));
            }

            let tile_changed = self.kusa_last_tile[i] != Some((tx, tz));
            let need_recheck = active_counts[i] == 0
                && self.kusa_tile_non_grass[i] != Some((tx, tz))
                && self.kusa_recheck_cd[i] == 0;
            let has_headroom = free_rem >= 4 || (active_counts[i] >= 2 && free_rem >= 1);
            let want_spawn = !req_pending && (tile_changed || need_recheck) && has_headroom;

            let move_state = if is_moving { 3u32 } else { 0u32 };
            let (spawn_req, evict_slot) = if want_spawn {
                let evict = if active_counts[i] >= 2 {
                    free_rem = free_rem.saturating_sub(1);
                    oldest_slot[i]
                } else {
                    free_rem = free_rem.saturating_sub(1);
                    0xFF
                };
                self.kusa_last_tile[i] = Some((tx, tz));
                self.kusa_tile_non_grass[i] = None;
                self.kusa_recheck_cd[i] = 8;
                let _ = mem.write32_privileged(a_off + KA_LIVE_ATTR, 0);
                (1u32, evict)
            } else {
                let pending_evict = if req_pending {
                    ((cur_word >> 24) & 0xFF) as u8
                } else {
                    0xFFu8
                };
                (u32::from(req_pending), pending_evict)
            };

            let packed = 1u32
                | (move_state << 8)
                | (spawn_req << 16)
                | ((evict_slot as u32) << 24);
            let _ = mem.write32_privileged(a_off + KA_ACTIVE, packed);
        }

        let live = self.is_native_kusa_live();
        if live {
            self.set_kusa_stage("live");
            self.kusa_fail_frames = 0;
            let attr_cnt = Self::read_u32(mem, mb + KMB_ATTR_COUNT).unwrap_or(0);
            let spn_cnt = Self::read_u32(mem, mb + KMB_SPAWN_COUNT).unwrap_or(0);
            self.kusa_diag_frames = self.kusa_diag_frames.saturating_add(1);
            let want_init_toast = !self.kusa_diag_reported
                && ((spn_cnt > 0 && self.kusa_diag_frames >= 8)
                    || (attr_cnt >= 3 && spn_cnt == 0 && self.kusa_diag_frames >= 20)
                    || self.kusa_diag_frames >= 120);
            let want_spawn_toast = self.kusa_diag_reported && !self.kusa_spawn_reported && spn_cnt > 0;
            if want_init_toast || want_spawn_toast {
                self.kusa_diag_reported = true;
                if spn_cnt > 0 {
                    self.kusa_spawn_reported = true;
                }
                let msg = format!(
                    "[KUSA] st={} hb={} attr={} spn={} ps={} h3d={} free={}/{} a0={:08X} a1={:08X}",
                    self.kusa_diag_stage,
                    eff_hb,
                    attr_cnt,
                    spn_cnt,
                    proxy_slots,
                    h3d_ok,
                    free_slots,
                    cap_val,
                    self.kusa_last_nz_attr[0],
                    self.kusa_last_nz_attr[1]
                );
                log::info!("PokeZPatcher: {msg}");
            }
        } else {
            self.note_kusa_fail("no-hb", suppress, overworld_ready);
        }
        live
    }
}

/// Resolves the active `FieldMapKusaManager*` in Pokémon X/Y RAM via `DllField.cro`'s verified
/// pointer chain (`FieldSys* -> [+0x8AC] FieldMap* -> [+0x14] FieldEnv* -> [+0xFC]`).
pub fn read_kusa_mgr_with_menu(
    mem: &mut Memory,
    delta: i32,
    field_menu_ptr: u32,
) -> Option<u32> {
    let rd32 = |m: &mut Memory, addr: u32| -> Option<u32> {
        if !(0x0800_0000..0x1000_0000).contains(&addr) || !m.is_readable(addr, 4) {
            return None;
        }
        let mut b = [0u8; 4];
        m.read_bytes(addr, &mut b);
        Some(u32::from_le_bytes(b))
    };
    let rd16 = |m: &mut Memory, addr: u32| -> Option<u16> {
        if !(0x0800_0000..0x1000_0000).contains(&addr) || !m.is_readable(addr, 2) {
            return None;
        }
        let mut b = [0u8; 2];
        m.read_bytes(addr, &mut b);
        Some(u16::from_le_bytes(b))
    };
    let is_ram_ptr = |p: u32| (0x0800_0000..0x1000_0000).contains(&p);
    let validate_km = |m: &mut Memory, km: u32| -> Option<u32> {
        if !is_ram_ptr(km) || !m.is_readable(km, 0x80) {
            return None;
        }
        let count = rd16(m, km.wrapping_add(0x30))?;
        let stride = rd32(m, km.wrapping_add(0x38))?;
        let chunks = rd32(m, km.wrapping_add(0x78))?;
        if (1..=512).contains(&count)
            && (1..=512).contains(&stride)
            && is_ram_ptr(chunks)
            && m.is_readable(chunks, 12)
        {
            Some(km)
        } else {
            None
        }
    };
    let check_fsys = |m: &mut Memory, fsys: u32| -> Option<u32> {
        if !is_ram_ptr(fsys) {
            return None;
        }
        let field_map = rd32(m, fsys.wrapping_add(0x50))
            .filter(|&p| is_ram_ptr(p))
            .and_then(|p| rd32(m, p.wrapping_add(0x1C)))
            .filter(|&p| is_ram_ptr(p))
            .and_then(|p| rd32(m, p.wrapping_add(0x20)))
            .filter(|&p| is_ram_ptr(p))
            .or_else(|| rd32(m, fsys.wrapping_add(0x8AC)).filter(|&p| is_ram_ptr(p)))?;
        let env = rd32(m, field_map.wrapping_add(0x14)).filter(|&p| is_ram_ptr(p))?;
        let km = rd32(m, env.wrapping_add(0xFC)).filter(|&p| is_ram_ptr(p))?;
        validate_km(m, km)
    };
    let check_legacy_holder = |m: &mut Memory, holder: u32| -> Option<u32> {
        if !is_ram_ptr(holder) {
            return None;
        }
        let sub = rd32(m, holder.wrapping_add(0x14)).filter(|&p| is_ram_ptr(p))?;
        let env = rd32(m, sub.wrapping_add(0x48)).filter(|&p| is_ram_ptr(p))?;
        let km = rd32(m, env.wrapping_add(0xFC)).filter(|&p| is_ram_ptr(p))?;
        validate_km(m, km)
    };

    let field_root = rd32(mem, 0x08C5_4044)
        .filter(|&p| is_ram_ptr(p))
        .or_else(|| {
            rd32(mem, 0x08C5_4044u32.wrapping_add_signed(delta)).filter(|&p| is_ram_ptr(p))
        });

    let mut fsys_opt = None;
    if let Some(root) = field_root {
        if let Some(fsys) = rd32(mem, root.wrapping_add(0xD8)).filter(|&p| is_ram_ptr(p)) {
            if let Some(km) = check_fsys(mem, fsys) {
                return Some(km);
            }
            fsys_opt = Some(fsys);
        }
        if let Some(km) = check_fsys(mem, root) {
            return Some(km);
        }
    }

    if is_ram_ptr(field_menu_ptr) && mem.is_readable(field_menu_ptr, 0x84) {
        for &off in &[0x3Cu32, 0x44, 0x70] {
            if let Some(ptr) = rd32(mem, field_menu_ptr.wrapping_add(off)) {
                if let Some(km) = check_fsys(mem, ptr) {
                    return Some(km);
                }
            }
        }
        for off in (0..=0x80u32).step_by(4) {
            if matches!(off, 0x3C | 0x44 | 0x70) {
                continue;
            }
            if let Some(ptr) = rd32(mem, field_menu_ptr.wrapping_add(off)) {
                if let Some(km) = check_fsys(mem, ptr) {
                    return Some(km);
                }
            }
        }
    }

    if let Some(fsys) = fsys_opt {
        if let Some(csys) = rd32(mem, fsys.wrapping_add(0x21C)).filter(|&p| is_ram_ptr(p)) {
            if let Some(km) = check_legacy_holder(mem, csys) {
                return Some(km);
            }
        }
        if let Some(km) = check_legacy_holder(mem, fsys) {
            return Some(km);
        }
    }
    None
}

pub fn read_kusa_mgr(mem: &mut Memory, delta: i32) -> Option<u32> {
    read_kusa_mgr_with_menu(mem, delta, 0)
}

/// Decodes `gfl::pawn::PawnBase` (`r4`) and its embedded `AMX` / `AMX_HEADER` state when execution
/// stalls inside `PawnBase::Execute` (`0x0039391C..=0x00393984`).
pub fn inspect_pawn_stall(mem: &mut Memory, pc: u32, r0: u32, r4: u32) -> Option<String> {
    if !(0x0039_391C..=0x0039_3984).contains(&pc) {
        return None;
    }
    if (r4 & 3) != 0 || r4 < 0x0010_0000 || !mem.is_readable(r4, 0x90) {
        return None;
    }
    let rd32 = |m: &mut Memory, addr: u32| -> Option<u32> {
        if (addr & 3) != 0 || !m.is_readable(addr, 4) {
            return None;
        }
        let mut b = [0u8; 4];
        m.read_bytes(addr, &mut b);
        Some(u32::from_le_bytes(b))
    };
    let rd16 = |m: &mut Memory, addr: u32| -> Option<u16> {
        if (addr & 1) != 0 || !m.is_readable(addr, 2) {
            return None;
        }
        let mut b = [0u8; 2];
        m.read_bytes(addr, &mut b);
        Some(u16::from_le_bytes(b))
    };

    let amx = r4.wrapping_add(4);
    let halt = rd32(mem, r4.wrapping_add(0x88)).unwrap_or(0);
    let amx_err = rd16(mem, r4.wrapping_add(0x8C)).unwrap_or(0);
    let fin = rd16(mem, r4.wrapping_add(0x8E)).unwrap_or(0);

    let base = rd32(mem, amx).unwrap_or(0);
    let code = rd32(mem, amx.wrapping_add(0x04)).unwrap_or(0);
    let cb = rd32(mem, amx.wrapping_add(0x0C)).unwrap_or(0);
    let cip = rd32(mem, amx.wrapping_add(0x18)).unwrap_or(0);
    let flags = rd32(mem, amx.wrapping_add(0x30)).unwrap_or(0);
    let err = rd32(mem, amx.wrapping_add(0x54)).unwrap_or(0);

    let mut magic = 0u16;
    let mut hdr_cip = 0u32;
    let mut miss_info: Option<(u32, u32)> = None;
    if base != 0 && (base & 3) == 0 && mem.is_readable(base, 0x30) {
        magic = rd16(mem, base.wrapping_add(0x04)).unwrap_or(0);
        let defsize = rd16(mem, base.wrapping_add(0x0A)).unwrap_or(0) as i16;
        hdr_cip = rd32(mem, base.wrapping_add(0x1C)).unwrap_or(0);
        let natives = rd32(mem, base.wrapping_add(0x24)).unwrap_or(0);
        let libraries = rd32(mem, base.wrapping_add(0x28)).unwrap_or(0);
        if defsize >= 8 && libraries > natives && libraries - natives <= 0x1_0000 {
            let stride = defsize as u32;
            let count = ((libraries - natives) / stride).min(256);
            let mut first_miss = None;
            let mut miss_cnt = 0u32;
            for i in 0..count {
                let entry = base.wrapping_add(natives).wrapping_add(i * stride);
                if let (Some(fn_ptr), Some(hash)) =
                    (rd32(mem, entry), rd32(mem, entry.wrapping_add(4)))
                {
                    if fn_ptr == 0 {
                        if first_miss.is_none() {
                            first_miss = Some(hash);
                        }
                        miss_cnt += 1;
                    }
                }
            }
            if let Some(hash) = first_miss {
                miss_info = Some((hash, miss_cnt));
            }
        }
    }

    let mut out = format!(
        "pawn r0={r0} err={err} amx_err={amx_err} fin={fin} halt={halt} fl=0x{flags:X} cip=0x{cip:X} cb=0x{cb:X} magic=0x{magic:X} hcip=0x{hdr_cip:X}"
    );
    if let Some((hash, cnt)) = miss_info {
        out.push_str(&format!(" miss=0x{hash:08X}({cnt})"));
    }
    if code != 0 && (code & 3) == 0 && cip >= 8 {
        if let (Some(op0), Some(op1)) = (
            rd32(mem, code.wrapping_add(cip - 8)),
            rd32(mem, code.wrapping_add(cip - 4)),
        ) {
            out.push_str(&format!(" op={op0:X}/{op1:X}"));
        }
    }
    Some(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitleSkipSites {
    pub movie_branch_addr: u32,
    pub movie_branch_insn: u32,
    pub title_mov_addr: u32,
}

pub fn scan_dlltitle_skip_diag(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<TitleSkipSites, &'static str> {
    let (code_rel, text_limit) = cro_text_bounds(cro_base, cro_buf, seg1_addr)?;
    let movie_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &TITLE_MOVIE_SIG).ok_or("sig-movie")?;
    let search_end = (movie_rel + 0x100).min(text_limit);
    let finish_rel = find_masked_sig(
        cro_buf,
        movie_rel + 0x20,
        search_end,
        &TITLE_MOVIE_FINISH_SIG,
    )
    .ok_or("sig-finish")?;
    let title_rel =
        find_masked_sig(cro_buf, code_rel, text_limit, &TITLE_PROC_SIG).ok_or("sig-title")?;

    let movie_branch_addr = cro_base.wrapping_add((movie_rel + 0x08) as u32);
    let finish_addr = cro_base.wrapping_add(finish_rel as u32);
    let movie_branch_insn =
        encode_arm_branch(movie_branch_addr, finish_addr, false).ok_or("branch-range")?;
    let title_mov_addr = cro_base.wrapping_add((title_rel + 0x08) as u32);

    Ok(TitleSkipSites {
        movie_branch_addr,
        movie_branch_insn,
        title_mov_addr,
    })
}

pub fn scan_dlltitle_skip(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Option<TitleSkipSites> {
    scan_dlltitle_skip_diag(cro_base, cro_buf, seg1_addr).ok()
}

pub fn scan_dllstartmenu_skip_diag(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Result<u32, &'static str> {
    let (code_rel, text_limit) = cro_text_bounds(cro_base, cro_buf, seg1_addr)?;
    let upd_rel = find_masked_sig(cro_buf, code_rel, text_limit, &START_MENU_UPDATE_SIG)
        .ok_or("sig-start")?;
    Ok(cro_base.wrapping_add(upd_rel as u32))
}

pub fn scan_dllstartmenu_skip(
    cro_base: u32,
    cro_buf: &[u8],
    seg1_addr: Option<u32>,
) -> Option<u32> {
    scan_dllstartmenu_skip_diag(cro_base, cro_buf, seg1_addr).ok()
}

#[derive(Default)]
pub struct BootSkipHook {
    mode: BootSkipMode,
    disarmed_by_dest: bool,
    reported_disabled: bool,
    patched_title_base: Option<u32>,
    patched_start_base: Option<u32>,
    pending_toasts: VecDeque<String>,
}

impl BootSkipHook {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.set_mode(if enabled {
            BootSkipMode::Continue
        } else {
            BootSkipMode::Disabled
        });
    }

    pub fn set_mode(&mut self, mode: BootSkipMode) {
        self.mode = mode;
        self.disarmed_by_dest = false;
        self.reported_disabled = false;
        self.patched_title_base = None;
        self.patched_start_base = None;
        self.pending_toasts.clear();
    }

    pub fn mode(&self) -> BootSkipMode {
        self.mode
    }

    pub fn is_enabled(&self) -> bool {
        self.mode.is_active()
    }

    pub fn take_toast(&mut self) -> Option<String> {
        self.pending_toasts.pop_front()
    }

    pub fn sync_before_frame(&mut self, system: &mut System) -> Vec<(String, u32)> {
        let mut dirty = Vec::new();
        // Disarm once the destination CRO has loaded so soft resets don't unexpectedly auto-skip.
        if system.cro.modules.iter().any(|m| {
            m.name.eq_ignore_ascii_case("DllField")
                || m.name.eq_ignore_ascii_case("DllLangSelect")
                || m.name.eq_ignore_ascii_case("DllIntro")
                || m.name.eq_ignore_ascii_case("DllGift")
                || m.name.eq_ignore_ascii_case("DllMysteryGift")
        }) {
            self.mode = BootSkipMode::Disabled;
            self.disarmed_by_dest = true;
            return dirty;
        }

        let dlltitle = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllTitle"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        if dlltitle.is_none() {
            self.patched_title_base = None;
        }

        let dllstart = system
            .cro
            .modules
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("DllStartMenu"))
            .map(|m| (m.base, m.size, m.segments.get(1).copied()));
        if dllstart.is_none() {
            self.patched_start_base = None;
        }

        if !self.mode.is_active() {
            if !self.disarmed_by_dest && !self.reported_disabled && dllstart.is_some() {
                self.reported_disabled = true;
                self.pending_toasts
                    .push_back("[BOOT: boot_mode=normal]".to_owned());
            }
            return dirty;
        }

        if let Some((cro_base, cro_size, seg1_addr)) = dlltitle {
            if self.patched_title_base != Some(cro_base) {
                self.patched_title_base = Some(cro_base);
                let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                match scan_dlltitle_skip_diag(cro_base, &cro_buf, seg1_addr) {
                    Ok(sites) => {
                        if system.memory.is_readable(sites.movie_branch_addr, 4)
                            && system.memory.is_readable(sites.title_mov_addr, 4)
                        {
                            let ok = system
                                .memory
                                .write32_privileged(sites.movie_branch_addr, sites.movie_branch_insn)
                                && system
                                    .memory
                                    .write32_privileged(sites.title_mov_addr, 0xE3A0_0002); // mov r0, #2
                            if ok {
                                log::info!(
                                    "PokeZPatcher: fast-boot skipped DllTitle at 0x{cro_base:08X} (movie=0x{:08X}, title=0x{:08X})",
                                    sites.movie_branch_addr,
                                    sites.title_mov_addr
                                );
                                self.pending_toasts
                                    .push_back("[HOOK] Fast Boot: Skipped Title".to_owned());
                                dirty.push(("DllTitle".to_owned(), cro_base));
                            } else {
                                self.pending_toasts
                                    .push_back("[BOOT: title-write-fail]".to_owned());
                            }
                        } else {
                            self.pending_toasts
                                .push_back("[BOOT: title-unmapped]".to_owned());
                        }
                    }
                    Err(reason) => {
                        log::info!(
                            "PokeZPatcher: DllTitle.cro at 0x{cro_base:08X}+0x{cro_size:X} (mapped=0x{:X}, seg1={seg1_addr:?}) skip scan failed ({reason})",
                            cro_buf.len()
                        );
                        self.pending_toasts
                            .push_back(format!("[BOOT: title-{reason}]"));
                    }
                }
            }
        }

        if let Some((cro_base, cro_size, seg1_addr)) = dllstart {
            if self.patched_start_base != Some(cro_base) {
                self.patched_start_base = Some(cro_base);
                let (choice, label) = match self.mode {
                    BootSkipMode::Continue => (0u8, "[HOOK] Fast Boot → Overworld"),
                    BootSkipMode::MysteryGift => (1u8, "[HOOK] Direct Mystery Gift"),
                    BootSkipMode::NewGame => {
                        self.mode = BootSkipMode::Disabled;
                        self.disarmed_by_dest = true;
                        return dirty;
                    }
                    BootSkipMode::Disabled => return dirty,
                };
                let cro_buf = read_mapped_cro_prefix(&mut system.memory, cro_base, cro_size);
                match scan_dllstartmenu_skip_diag(cro_base, &cro_buf, seg1_addr) {
                    Ok(patch_addr) => {
                        let body = start_menu_choice_patch(choice);
                        let byte_len = ((body.len() + 1) * 4) as u32;
                        if system.memory.is_readable(patch_addr, byte_len) {
                            let mut ok = true;
                            for (i, &w) in body.iter().enumerate() {
                                ok &= system.memory.write32_privileged(
                                    patch_addr.wrapping_add((i * 4) as u32),
                                    w,
                                );
                            }
                            ok &= system.memory.write32_privileged(
                                patch_addr.wrapping_add((body.len() * 4) as u32),
                                START_MENU_PATCH_TAIL,
                            );
                            if ok {
                                log::info!(
                                    "PokeZPatcher: fast-boot DllStartMenu choice={choice} at 0x{patch_addr:08X}"
                                );
                                self.pending_toasts.push_back(label.to_owned());
                                dirty.push(("DllStartMenu".to_owned(), cro_base));
                            } else {
                                self.pending_toasts
                                    .push_back("[BOOT: start-write-fail]".to_owned());
                            }
                        } else {
                            self.pending_toasts
                                .push_back("[BOOT: start-unmapped]".to_owned());
                        }
                    }
                    Err(reason) => {
                        log::info!(
                            "PokeZPatcher: DllStartMenu.cro at 0x{cro_base:08X}+0x{cro_size:X} (mapped=0x{:X}, seg1={seg1_addr:?}) skip scan failed ({reason})",
                            cro_buf.len()
                        );
                        self.pending_toasts
                            .push_back(format!("[BOOT: start-{reason}]"));
                    }
                }
            }
        }

        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokexy_battle_hook::decode_arm_branch_target;

    fn write_u32_le(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn make_synthetic_dllfield(
        base: u32,
        with_sigs: bool,
    ) -> (Vec<u8>, u32, u32, u32, u32, u32) {
        let code_rel = 0x180usize;
        let seg1_rel = 0xEE000usize;
        let code_size = 0x10CE80usize;
        let total = align_up(code_rel + code_size, 0x1000) + 0x1000;
        let mut buf = vec![0u8; total];
        write_u32_le(&mut buf, 0x80, CRO_MAGIC);
        write_u32_le(&mut buf, 0xB0, base.wrapping_add(code_rel as u32));
        write_u32_le(&mut buf, 0xB4, code_size as u32);
        write_u32_le(&mut buf, seg1_rel, 0x1234_5678);
        write_u32_le(&mut buf, 0xED05C, 0xE12F_FF1E);

        let upd_off = code_rel + 0x0C_6B20;
        let trig_off = code_rel + 0x0C_7B4C;
        let tab_off = code_rel + 0x07_5CE0;
        let cfg_sig_off = code_rel + 0x0C_972C;
        let cfg_target_off = code_rel + 0x0B_0BBC;
        let cam3d_off = code_rel + 0x01_64F8;
        let shoot_off = code_rel + 0x01_9E58;
        if with_sigs {
            for (i, &(w, _)) in FM_UPDATE_SIG.iter().enumerate() {
                write_u32_le(&mut buf, upd_off + i * 4, w);
            }
            for (i, &(w, _)) in FM_CHECK_TRIGGER_SIG.iter().enumerate() {
                write_u32_le(&mut buf, trig_off + i * 4, w);
            }
            write_u32_le(&mut buf, trig_off + FM_CHECK_TRIGGER_RET1_OFFSET, 0xE3A0_0001);
            write_u32_le(
                &mut buf,
                trig_off + FM_CHECK_TRIGGER_RET1_OFFSET + 4,
                0xE8BD_80F8,
            );
            for (i, &(w, _)) in FM_REQ_TAB_SIG.iter().enumerate() {
                write_u32_le(&mut buf, tab_off + i * 4, w);
            }
            for (i, &(w, _)) in FM_STATE2_CONFIG_SIG.iter().enumerate() {
                let word = if i * 4 == FM_STATE2_CONFIG_BL_OFFSET {
                    encode_arm_branch(
                        base + (cfg_sig_off + i * 4) as u32,
                        base + cfg_target_off as u32,
                        true,
                    )
                    .unwrap()
                } else {
                    w
                };
                write_u32_le(&mut buf, cfg_sig_off + i * 4, word);
            }
            for (i, &(w, _)) in CAM3D_UPDATE_SIG.iter().enumerate() {
                write_u32_le(&mut buf, cam3d_off + i * 4, w);
            }
            for (i, &(w, _)) in CAM3D_SHOOT_SIG.iter().enumerate() {
                write_u32_le(&mut buf, shoot_off + i * 4, w);
            }
        }
        (
            buf,
            base + (upd_off + FM_UPDATE_HOOK_OFFSET) as u32,
            base + (trig_off + FM_CHECK_TRIGGER_HOOK_OFFSET) as u32,
            base + (trig_off + FM_CHECK_TRIGGER_RET1_OFFSET) as u32,
            base + tab_off as u32,
            base + cfg_target_off as u32,
        )
    }

    #[test]
    fn scans_dllfield_and_builds_verified_trampoline() {
        let base = 0x0070_0000u32;
        let (buf, hook, trig_hook, trig_ret1, req_tab, cfg_target) =
            make_synthetic_dllfield(base, true);
        let sites = scan_dllfield_hook(base, &buf, Some(base + 0x000E_E000))
            .expect("should match FieldMenu Update, Trigger, RequestChangeTab, ConfigMenu sigs and cave");
        assert_eq!(sites.hook_addr, hook);
        assert_eq!(sites.resume_addr, hook + 4);
        assert_eq!(sites.trigger_hook_addr, trig_hook);
        assert_eq!(sites.trigger_resume_addr, trig_hook + 4);
        assert_eq!(sites.trigger_ret1_addr, trig_ret1);
        assert_eq!(sites.req_change_tab_addr, req_tab);
        assert_eq!(sites.pss_config_menu_addr, Some(cfg_target));
        assert_eq!(sites.cave_addr, base + 0x000E_D060);
        assert_eq!(sites.mailbox_addr, base + 0x000E_D618);
        assert!(sites.cam3d_hook_addr.is_some());
        assert!(sites.shoot_hook_addr.is_some());
        assert_eq!(sites.kusa_hide_addr, None);
        assert_eq!(sites.kusa_show_addr, None);
        assert_eq!(sites.native_kusa, None);

        let (words, trig_entry) =
            build_field_trampoline(&sites).expect("trampoline builds cleanly");
        assert!(words.len() * 4 <= CAM3D_TRAMP_OFFSET as usize);
        let (cam_tramp, shoot_tramp) = build_camera3d_trampolines(&sites);
        let cam_words = cam_tramp.expect("cam3d trampoline builds");
        let shoot_words = shoot_tramp.expect("shoot trampoline builds");
        assert_eq!(cam_words[cam_words.len() - 1], sites.mailbox_addr);
        assert_eq!(shoot_words[shoot_words.len() - 1], sites.mailbox_addr);
        assert_eq!(
            decode_arm_branch_target(
                sites.cave_addr + CAM3D_TRAMP_OFFSET + ((cam_words.len() - 2) as u32) * 4,
                cam_words[cam_words.len() - 2]
            ),
            sites.cam3d_hook_addr.unwrap() + 4
        );
        assert_eq!(
            decode_arm_branch_target(
                sites.cave_addr + SHOOT_TRAMP_OFFSET + ((shoot_words.len() - 2) as u32) * 4,
                shoot_words[shoot_words.len() - 2]
            ),
            sites.shoot_hook_addr.unwrap() + 4
        );
        assert!(trig_entry > sites.cave_addr);
        assert!(trig_entry < sites.mailbox_addr);
        assert_eq!(words[words.len() - 1], sites.mailbox_addr);
        assert_eq!(words[words.len() - 3], 0xE584_50A4); // replaced insn at trigger_hook_addr
        let trig_ret_idx = words.len() - 2;
        assert_eq!(
            decode_arm_branch_target(
                sites.cave_addr + (trig_ret_idx as u32) * 4,
                words[trig_ret_idx]
            ),
            sites.trigger_resume_addr
        );
        // Verify Entry #2 branches to trigger_ret1_addr (for cmd 2, 3, 4)
        let trig_entry_idx = ((trig_entry - sites.cave_addr) / 4) as usize;
        assert_eq!(words[trig_entry_idx - 2], 0xE5D4_10BC); // Entry #1 replaced insn
        let upd_ret_idx = trig_entry_idx - 1;
        assert_eq!(
            decode_arm_branch_target(
                sites.cave_addr + (upd_ret_idx as u32) * 4,
                words[upd_ret_idx]
            ),
            sites.resume_addr
        );
        let ret1_branches: Vec<u32> = words[trig_entry_idx..]
            .iter()
            .enumerate()
            .filter_map(|(i, &w)| {
                if (w & 0xFF00_0000) == 0xEA00_0000 {
                    Some(decode_arm_branch_target(
                        trig_entry + (i as u32) * 4,
                        w,
                    ))
                } else {
                    None
                }
            })
            .filter(|&t| t == sites.trigger_ret1_addr)
            .collect();
        assert_eq!(ret1_branches.len(), 3);

        let bl_targets: Vec<u32> = words
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w))
            .collect();
        assert_eq!(
            bl_targets,
            vec![
                sites.req_change_tab_addr,
                cfg_target,
                sites.req_change_tab_addr,
            ]
        );
        // Destructor teardown of PssSubProcMainMenu before PssSubProcConfigMenu
        assert!(words.contains(&0xE590_2430)); // ldr r2, [r0, #0x430]
        assert!(words.contains(&0xE12F_FF33)); // blx r3 (vt[1])
        assert!(words.contains(&0xE580_2430)); // str r2, [r0, #0x430]
        assert!(words.contains(&0xE353_0003)); // CMD_PSS_VIA_MENU
        assert!(words.contains(&0xE353_0004)); // CMD_FIELD_EVENT
        assert!(words.contains(&0xE5C4_0076)); // strb r0, [r4, #0x76]
        assert!(words.contains(&0xE1A0_0422)); // mov r0, r2, lsr #8 (next_state)
        assert!(words.contains(&0xE1A0_0822)); // mov r0, r2, lsr #16 (ac_val)
        assert!(words.contains(&0x15C4_00BC)); // strbne r0, [r4, #0xbc]
    }

    #[test]
    fn scans_dlltitle_and_dllstartmenu_skip_sites() {
        let base = 0x0050_0000u32;
        let mut title_buf = vec![0u8; 0x20000];
        write_u32_le(&mut title_buf, 0x80, CRO_MAGIC);
        write_u32_le(&mut title_buf, 0xB0, base + 0x180);
        write_u32_le(&mut title_buf, 0xB4, 0x1CE80);
        for (i, &(w, _)) in TITLE_MOVIE_SIG.iter().enumerate() {
            write_u32_le(&mut title_buf, 0x16904 + i * 4, w);
        }
        for (i, &(w, _)) in TITLE_MOVIE_FINISH_SIG.iter().enumerate() {
            write_u32_le(&mut title_buf, 0x169AC + i * 4, w);
        }
        for (i, &(w, _)) in TITLE_PROC_SIG.iter().enumerate() {
            write_u32_le(&mut title_buf, 0x17A80 + i * 4, w);
        }
        let ts = scan_dlltitle_skip(base, &title_buf, Some(base + 0x1D000))
            .expect("should find DllTitle movie and title skip sites");
        assert_eq!(ts.movie_branch_addr, base + 0x1690C);
        assert_eq!(
            decode_arm_branch_target(ts.movie_branch_addr, ts.movie_branch_insn),
            base + 0x169AC
        );
        assert_eq!(ts.title_mov_addr, base + 0x17A88);

        let mut start_buf = vec![0u8; 0x4000];
        write_u32_le(&mut start_buf, 0x80, CRO_MAGIC);
        write_u32_le(&mut start_buf, 0xB0, base + 0x180);
        write_u32_le(&mut start_buf, 0xB4, 0x2000);
        for (i, &(w, _)) in START_MENU_UPDATE_SIG.iter().enumerate() {
            write_u32_le(&mut start_buf, 0x1890 + i * 4, w);
        }
        assert_eq!(
            scan_dllstartmenu_skip(base, &start_buf, Some(base + 0x2000)),
            Some(base + 0x1890)
        );
        assert_eq!(start_menu_choice_patch(0)[4], 0xE3A0_2000);
        assert_eq!(start_menu_choice_patch(1)[4], 0xE3A0_2001);
        assert_eq!(BootSkipMode::from_i32(0), BootSkipMode::Disabled);
        assert_eq!(BootSkipMode::from_i32(1), BootSkipMode::Continue);
        assert_eq!(BootSkipMode::from_i32(2), BootSkipMode::NewGame);
        assert_eq!(BootSkipMode::from_i32(3), BootSkipMode::MysteryGift);
    }

    #[test]
    fn field_hook_unhooked_falls_back() {
        let mut hook = FieldHook::default();
        let mut mem = Memory::new(false, 0x0400_0000);
        assert!(!hook.is_field_menu_live());
        assert_eq!(
            hook.try_set_subscreen_tab(&mut mem, 1, false),
            DirectResult::Fallback
        );
        assert_eq!(hook.last_fallback_reason(), "no-cro");
        assert_eq!(hook.last_fallback_detail(), "no-cro");
        assert_eq!(
            hook.try_set_subscreen_tab(&mut mem, 1, true),
            DirectResult::Fallback
        );
        assert_eq!(hook.last_fallback_reason(), "no-cro");
        assert_eq!(hook.try_pss_subproc(&mut mem, 61), DirectResult::Fallback);
        assert_eq!(hook.last_fallback_reason(), "no-cro");
    }

    #[test]
    fn field_hook_allow_pending_resume_writes_mailbox_when_installed() {
        let mut hook = FieldHook::default();
        let mut mem = Memory::new(false, 0x0400_0000);
        let blk = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x1000)
            .expect("allocate test page");
        mem.map(
            0x0800_0000,
            blk.addr,
            blk.size,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );
        hook.installed = true;
        hook.install_status = "installed";
        hook.last_cur_tab = 2; // PSS currently active
        hook.last_cur_state = 1;
        hook.frames_since_heartbeat = 20; // e.g. X-menu paused FieldMenu heartbeat
        hook.sites = Some(FieldHookSites {
            hook_addr: 0x0800_0000,
            resume_addr: 0x0800_0004,
            trigger_hook_addr: 0x0800_0030,
            trigger_resume_addr: 0x0800_0034,
            trigger_ret1_addr: 0x0800_005C,
            req_change_tab_addr: 0x0800_0010,
            pss_config_menu_addr: Some(0x0800_0020),
            cam3d_hook_addr: None,
            shoot_hook_addr: None,
            kusa_hide_addr: None,
            kusa_show_addr: None,
            native_kusa: None,
            have_waza_plt_addr: None,
            cave_addr: 0x0800_0100,
            mailbox_addr: 0x0800_05E0,
        });

        // Strict direct call falls back when heartbeat is stale
        assert_eq!(
            hook.try_set_subscreen_tab(&mut mem, 2, false),
            DirectResult::Fallback
        );
        assert_eq!(hook.last_fallback_reason(), "fm-idle");
        assert_eq!(hook.last_fallback_detail(), "fm-idle(st=1,tab=2,hb=0)");
        assert_eq!(
            hook.try_open_save(&mut mem, false),
            DirectResult::Fallback
        );

        // Resuming from X-Menu writes CMD_SET_TAB even while heartbeat is paused
        assert_eq!(
            hook.try_set_subscreen_tab(&mut mem, 2, true),
            DirectResult::Handled(Some("[HOOK] Direct Pokémon-Amie"))
        );
        let mut cmd = [0u8; 4];
        let mut arg0 = [0u8; 4];
        mem.read_bytes(0x0800_05E0 + MB_CMD, &mut cmd);
        mem.read_bytes(0x0800_05E0 + MB_ARG0, &mut arg0);
        assert_eq!(u32::from_le_bytes(cmd), CMD_SET_TAB);
        assert_eq!(u32::from_le_bytes(arg0), 3);

        // Clear mailbox & test try_open_save with pending resume
        mem.write32_privileged(0x0800_05E0 + MB_CMD, CMD_NONE);
        assert_eq!(
            hook.try_open_save(&mut mem, true),
            DirectResult::Handled(Some("[HOOK] Direct Save"))
        );
        mem.read_bytes(0x0800_05E0 + MB_CMD, &mut cmd);
        assert_eq!(u32::from_le_bytes(cmd), CMD_FIELD_EVENT);

        // Test generalized CMD_FIELD_EVENT entry points (X-Menu slots, Y key-item, ST Regimens, ST Party)
        hook.frames_since_heartbeat = 0;
        hook.last_field_menu_ptr = 0x0810_0000;
        hook.last_menu_enabled = 1;
        assert!(!hook.is_field_event_active());
        hook.last_menu_enabled = 0;
        assert!(hook.is_field_event_active());
        // With EventManager available, riding Rhyhorn (menu_enabled == 0, current_event == 0) is NOT an event;
        // non-null EventManager::m_currentEvent IS an event.
        hook.event_manager_active = Some(false);
        assert!(!hook.is_event_manager_active());
        hook.last_menu_enabled = 1;
        hook.event_manager_active = Some(true);
        assert!(hook.is_event_manager_active());
        hook.event_manager_active = None;

        mem.write32_privileged(0x0800_05E0 + MB_CMD, CMD_NONE);
        assert_eq!(
            hook.try_open_xmenu_submenu(&mut mem, 0, true),
            DirectResult::Handled(Some("[HOOK] Direct Pokédex"))
        );
        let mut b = [0u8; 16];
        mem.read_bytes(0x0800_05E0 + MB_CMD, &mut b);
        assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), CMD_FIELD_EVENT);
        assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 0x040);
        assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), 0);
        assert_eq!(
            u32::from_le_bytes(b[12..16].try_into().unwrap()),
            pack_field_event_arg2(1, 52, 0xFF)
        );

        mem.write32_privileged(0x0800_05E0 + MB_CMD, CMD_NONE);
        assert_eq!(
            hook.try_open_xmenu_submenu(&mut mem, 1, true),
            DirectResult::Handled(Some("[HOOK] Direct Party"))
        );
        mem.read_bytes(0x0800_05E0 + MB_CMD, &mut b);
        assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), CMD_FIELD_EVENT);
        assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 0x020);
        assert_eq!(
            u32::from_le_bytes(b[12..16].try_into().unwrap()),
            pack_field_event_arg2(0, 52, 0xFF)
        );

        mem.write32_privileged(0x0800_05E0 + MB_CMD, CMD_NONE);
        assert_eq!(
            hook.try_open_x_menu(&mut mem, false, "[HOOK] Direct X-Menu"),
            DirectResult::Handled(Some("[HOOK] Direct X-Menu"))
        );
        mem.read_bytes(0x0800_05E0 + MB_CMD, &mut b);
        assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 0x1);
        assert_eq!(
            u32::from_le_bytes(b[12..16].try_into().unwrap()),
            pack_field_event_arg2(0xFF, 0xFF, 0xFF)
        );

        // Super Training Regimens & Party require cur_state == 41
        mem.write32_privileged(0x0800_05E0 + MB_CMD, CMD_NONE);
        assert_eq!(hook.try_open_super_training_regimens(&mut mem), DirectResult::Fallback);
        hook.last_cur_state = 41;
        assert_eq!(
            hook.try_open_super_training_regimens(&mut mem),
            DirectResult::Handled(Some("[HOOK] Direct Super Training Regimens"))
        );
        mem.read_bytes(0x0800_05E0 + MB_CMD, &mut b);
        assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), 0x4000);
        assert_eq!(
            u32::from_le_bytes(b[12..16].try_into().unwrap()),
            pack_field_event_arg2(0xFF, 0xFF, 0)
        );

        mem.write32_privileged(0x0800_05E0 + MB_CMD, CMD_NONE);
        assert_eq!(
            hook.try_open_super_training_party(&mut mem),
            DirectResult::Handled(Some("[HOOK] Direct Super Training Party"))
        );
        mem.read_bytes(0x0800_05E0 + MB_CMD, &mut b);
        assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), 0x1000);

        // Live heartbeat tests PSS subproc dispatch (60..=64)
        hook.last_cur_state = 1;
        let expected = [
            (60u32, CMD_PSS_SUBPROC, 0x8000u32, 0u32, 14u32),
            (61, CMD_PSS_SUBPROC, 0x8000, 0, 16),
            (62, CMD_PSS_VIA_MENU, 0, 0x0010_0000, 52),
            (63, CMD_PSS_SUBPROC, 0x8000, 0, 13),
            (64, CMD_PSS_VIA_MENU, 1, 0, 3),
        ];
        for (act, ec, ea0, ea1, ea2) in expected {
            mem.write32_privileged(0x0800_05E0 + MB_CMD, CMD_NONE);
            assert!(matches!(
                hook.try_pss_subproc(&mut mem, act),
                DirectResult::Handled(Some(_))
            ));
            mem.read_bytes(0x0800_05E0 + MB_CMD, &mut b);
            assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), ec);
            assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), ea0);
            assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), ea1);
            assert_eq!(u32::from_le_bytes(b[12..16].try_into().unwrap()), ea2);
        }
    }

    #[test]
    fn real_rom_dllfield_cro_scans_and_builds_kusa_hooks() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let cro = title
            .romfs_file_slice("DllField.cro")
            .or_else(|| title.romfs_file_slice("cro/DllField.cro"))
            .expect("DllField.cro in RomFS");
        let base = 0x0070_0000u32;
        let mut mapped = cro.to_vec();
        let seg_tbl = u32::from_le_bytes(mapped[0xC8..0xCC].try_into().unwrap()) as usize;
        let s0_off = u32::from_le_bytes(mapped[seg_tbl..seg_tbl + 4].try_into().unwrap());
        let s0_sz = u32::from_le_bytes(mapped[seg_tbl + 4..seg_tbl + 8].try_into().unwrap());
        let s1_off = u32::from_le_bytes(mapped[seg_tbl + 12..seg_tbl + 16].try_into().unwrap());
        write_u32_le(&mut mapped, 0xB0, base.wrapping_add(s0_off));
        write_u32_le(&mut mapped, 0xB4, s0_sz);
        // Simulate live ldr:ro internal relocations at 0xED060..0xED0A4 after linking DllField.cro.
        for off in (0xED060usize..0xED0A4usize).step_by(4) {
            write_u32_le(&mut mapped, off, base.wrapping_add(0x000E_81D4));
        }

        let sites = scan_dllfield_hook_diag(base, &mapped, Some(base.wrapping_add(s1_off)))
            .expect("real DllField.cro must scan cleanly with Kusa hooks");
        assert!(sites.cave_addr >= base + 0x000E_D0A4);
        assert!(sites.cave_addr + TOTAL_CAVE_BYTES as u32 <= base + 0x000E_E000);
        let hide = sites.kusa_hide_addr.expect("kusa_hide_addr");
        let show = sites.kusa_show_addr.expect("kusa_show_addr");
        let kusa = sites.native_kusa.expect("native_kusa sites");
        assert_ne!(hide, show);
        assert_eq!(kusa.eff_entry_hook_addr, base + 0x0005_636C);
        assert_eq!(kusa.eff_slot_hook_addr, base + 0x0005_63B4);
        assert_eq!(kusa.add_effect_addr, base + 0x0008_B434);
        assert_eq!(kusa.remove_effect_addr, base + 0x0008_9C9C);
        assert_eq!(kusa.get_map_attr_addr, base + 0x0000_10E0);
        assert_eq!(kusa.is_enc_grass_addr, base + 0x0000_1640);

        let (kusa_words, k_entry, k_slot) =
            build_native_kusa_trampolines(&sites).expect("native kusa trampolines build cleanly");
        assert!(
            kusa_words.len() * 4 <= EFF_TRAMP_SIZE,
            "native kusa trampolines ({}) exceeded EFF_TRAMP_SIZE ({})",
            kusa_words.len() * 4,
            EFF_TRAMP_SIZE
        );
        assert_eq!(k_entry, sites.cave_addr + EFF_TRAMP_OFFSET);
        assert!(k_slot > k_entry);
        assert_eq!(kusa_words[kusa_words.len() - 4], kusa.kusa_mb_addr);
        assert_eq!(kusa_words[kusa_words.len() - 3], kusa.proxy_mm_addr);
        assert_eq!(kusa_words[kusa_words.len() - 2], 99999.0f32.to_bits());
        assert_eq!(kusa_words[kusa_words.len() - 1], 18.0f32.to_bits());
        let kusa_bls: Vec<u32> = kusa_words
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(k_entry + (i as u32) * 4, w))
            .collect();
        let write_pos_addr = kusa_bls[0];
        let kusa_end = k_entry + (kusa_words.len() * 4) as u32;
        assert!(write_pos_addr > k_slot && write_pos_addr < kusa_end);
        assert_eq!(kusa_bls[kusa_bls.len() - 1], write_pos_addr);
        let write_pos_idx = ((write_pos_addr - k_entry) / 4) as usize;
        assert_eq!(kusa_words[write_pos_idx], 0xED2D_0B04); // vpush {d0, d1}
        assert_eq!(kusa_words[kusa_words.len() - 5], 0xE12F_FF1E); // bx lr
        let vldr_idx = write_pos_idx + 4;
        let vldr_word = kusa_words[vldr_idx];
        assert_eq!(vldr_word & 0xFFFF_FF00, 0xEDDF_1A00);
        let lit_18_addr = k_entry + (vldr_idx as u32) * 4 + 8 + (vldr_word & 0xFF) * 4;
        assert_eq!(
            lit_18_addr,
            k_entry + ((kusa_words.len() - 1) * 4) as u32
        );
        assert_eq!(
            kusa_bls,
            vec![
                write_pos_addr,
                kusa.get_map_attr_addr,
                kusa.is_enc_grass_addr,
                kusa.remove_effect_addr,
                kusa.add_effect_addr,
                write_pos_addr,
            ]
        );
        let kusa_tail_bs: Vec<u32> = kusa_words
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEA00_0000)
            .map(|(i, &w)| decode_arm_branch_target(k_entry + (i as u32) * 4, w))
            .collect();
        assert!(kusa_tail_bs.contains(&(kusa.eff_entry_hook_addr + 4)));
        assert!(kusa_tail_bs.contains(&(kusa.eff_slot_hook_addr + 4)));

        let (words, _trig_entry) =
            build_field_trampoline(&sites).expect("real DllField trampoline must fit");
        assert!(
            words.len() * 4 <= CAM3D_TRAMP_OFFSET as usize,
            "trampoline ({}) exceeded CAM3D_TRAMP_OFFSET ({})",
            words.len() * 4,
            CAM3D_TRAMP_OFFSET
        );
        let bl_targets: Vec<u32> = words
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w))
            .collect();
        assert!(bl_targets.contains(&hide), "missing HideStaticGrass BL");
        assert!(bl_targets.contains(&show), "missing ShowStaticGrass BL");
    }

    #[test]
    fn read_kusa_mgr_follows_verified_field_chain_and_dispatches_mailbox() {
        let mut mem = Memory::new(false, 0x0400_0000);
        let heap = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x20_000)
            .unwrap();
        mem.map(
            0x08C5_0000,
            heap.addr,
            0x20_000,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );
        let root = 0x08C5_6000u32;
        let fsys = 0x08C5_7000u32;
        let field_map = 0x08C5_8000u32;
        let env = 0x08C5_A000u32;
        let kusa_mgr = 0x08C5_B000u32;
        let chunks = 0x08C5_C000u32;
        mem.write32_privileged(0x08C5_4044, root);
        mem.write32_privileged(root + 0xD8, fsys);
        mem.write32_privileged(fsys + 0x8AC, field_map);
        mem.write32_privileged(field_map + 0x14, env);
        mem.write32_privileged(env + 0xFC, kusa_mgr);
        mem.write32_privileged(kusa_mgr + 0x30, 4); // 4 chunks
        mem.write32_privileged(kusa_mgr + 0x38, 12); // valid chunk stride
        mem.write32_privileged(kusa_mgr + 0x78, chunks);
        mem.write32_privileged(kusa_mgr + 0x7C, 0); // non-pointer extra must not reject valid KusaManager

        assert_eq!(read_kusa_mgr(&mut mem, 0), Some(kusa_mgr));

        // Also verify FieldMenu* + 0x3C fallback works when FIELD_ROOT_ADDR is zeroed
        let fm_ptr = 0x08C5_E000u32;
        mem.write32_privileged(0x08C5_4044, 0);
        mem.write32_privileged(fm_ptr + 0x3C, fsys);
        assert_eq!(read_kusa_mgr_with_menu(&mut mem, 0, fm_ptr), Some(kusa_mgr));

        let mb = 0x08C5_D000u32;
        let mut hook = FieldHook::default();
        hook.installed = true;
        hook.last_field_menu_ptr = 0x08C5_E000;
        hook.sites = Some(FieldHookSites {
            hook_addr: 0x08C5_E010,
            resume_addr: 0x08C5_E014,
            trigger_hook_addr: 0x08C5_E020,
            trigger_resume_addr: 0x08C5_E024,
            trigger_ret1_addr: 0x08C5_E040,
            req_change_tab_addr: 0x08C5_E050,
            pss_config_menu_addr: None,
            cam3d_hook_addr: None,
            shoot_hook_addr: None,
            kusa_hide_addr: Some(0x08C5_E100),
            kusa_show_addr: Some(0x08C5_E200),
            native_kusa: None,
            have_waza_plt_addr: None,
            cave_addr: 0x08C5_E500,
            mailbox_addr: mb,
        });
        assert!(hook.try_dispatch_kusa_tile(&mut mem, kusa_mgr, true, [297.0, 12.0, 315.0]));
        assert_eq!(FieldHook::read_u32(&mut mem, mb + MB_KUSA_CMD), Some(KUSA_CMD_HIDE));
        assert_eq!(FieldHook::read_u32(&mut mem, mb + MB_KUSA_MGR), Some(kusa_mgr));
        assert_eq!(
            FieldHook::read_u32(&mut mem, mb + MB_KUSA_POS_X),
            Some(297.0f32.to_bits())
        );
        assert_eq!(
            FieldHook::read_u32(&mut mem, mb + MB_KUSA_POS_Z),
            Some(315.0f32.to_bits())
        );
        // Busy while previous cmd unconsumed
        assert!(!hook.try_dispatch_kusa_tile(&mut mem, kusa_mgr, false, [297.0, 12.0, 315.0]));
    }

    #[test]
    fn sync_native_kusa_actors_initializes_proxy_and_manages_actors() {
        let mut mem = Memory::new(false, 0x0400_0000);
        let heap = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x20_000)
            .unwrap();
        mem.map(
            0x08D0_0000,
            heap.addr,
            0x20_000,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );

        let root_blk = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x1_000)
            .unwrap();
        mem.map(
            0x08C5_4000,
            root_blk.addr,
            0x1_000,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );

        let cro_blk = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x2_000)
            .unwrap();
        mem.map(
            0x006E_D000,
            cro_blk.addr,
            0x2_000,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );

        let cave = 0x006E_D000u32;
        let kusa_mb = cave + KUSA_MB_OFFSET;
        let proxy = cave + PROXY_MM_OFFSET;
        let eff_mgr = 0x08D0_4000u32;
        let fsys = 0x08D0_5000u32;
        let ptr_50 = 0x08D0_5100u32;
        let ptr_1c = 0x08D0_5200u32;
        let field_map = 0x08D0_6000u32;
        let env = 0x08D0_8000u32;
        let kusa_mgr = 0x08D0_8200u32;
        let mm_arr = 0x08D0_9000u32;
        let collision_sys = 0x08D0_B000u32;
        let slots = 0x08D0_C000u32;

        // Wire FieldSys::GetFieldMap chain -> [+0x50] -> [+0x1C] -> [+0x20]
        mem.write32_privileged(eff_mgr + 0x10, fsys);
        mem.write32_privileged(eff_mgr + 0xE0, slots);
        mem.write32_privileged(eff_mgr + 0xE4, 24);
        mem.write32_privileged(fsys + 0x50, ptr_50);
        mem.write32_privileged(ptr_50 + 0x1C, ptr_1c);
        mem.write32_privileged(ptr_1c + 0x20, field_map);
        mem.write32_privileged(field_map + 0x14, env);
        mem.write32_privileged(env + 0xFC, kusa_mgr);
        mem.write32_privileged(kusa_mgr + 0x30, 4);
        mem.write32_privileged(kusa_mgr + 0x38, 12);
        mem.write32_privileged(kusa_mgr + 0x78, 0x08D0_8400);
        mem.write32_privileged(kusa_mgr + 0x7C, 0x1234_5678);

        // Native player FieldMoveModel[0] at [FieldMap + 0x1490]
        mem.write32_privileged(field_map + 0x1490, mm_arr);
        mem.write32_privileged(field_map + 0x1494, 1);
        mem.write32_privileged(collision_sys + 0x7C, 0xCAFE_BABE);
        mem.write32_privileged(mm_arr + 0x008, 0x0080_0002);
        mem.write32_privileged(mm_arr + 0x200, 0xDEAD_BEEF);
        mem.write32_privileged(mm_arr + 0x898, collision_sys);
        mem.write32_privileged(mm_arr + 0x89C, 0x08D0_B400);
        mem.write32_privileged(mm_arr + 0x8AC, field_map);

        // Verify read_kusa_mgr_with_menu finds kusa_mgr via [FieldSys+0x50][+0x1C][+0x20] even when fsys+0x8AC == 0
        mem.write32_privileged(0x08C5_4044, fsys);
        assert_eq!(read_kusa_mgr(&mut mem, 0), Some(kusa_mgr));

        // Simulate heartbeat & eff_mgr pointer written by ARM Entry trampoline
        mem.write32_privileged(kusa_mb + KMB_EFF_HB, 5);
        mem.write32_privileged(kusa_mb + KMB_EFF_MGR, eff_mgr);

        let mut hook = FieldHook::default();
        hook.installed = true;
        hook.kusa_installed = true;
        hook.sites = Some(FieldHookSites {
            hook_addr: 0x0060_0000,
            resume_addr: 0x0060_0004,
            trigger_hook_addr: 0x0060_0010,
            trigger_resume_addr: 0x0060_0014,
            trigger_ret1_addr: 0x0060_0020,
            req_change_tab_addr: 0x0060_0030,
            pss_config_menu_addr: None,
            cam3d_hook_addr: None,
            shoot_hook_addr: None,
            kusa_hide_addr: None,
            kusa_show_addr: None,
            native_kusa: Some(NativeKusaSites {
                eff_entry_hook_addr: 0x0060_0100,
                eff_slot_hook_addr: 0x0060_0148,
                add_effect_addr: 0x0060_0200,
                remove_effect_addr: 0x0060_0300,
                get_map_attr_addr: 0x0060_0400,
                is_enc_grass_addr: 0x0060_0500,
                kusa_mb_addr: kusa_mb,
                proxy_mm_addr: proxy,
            }),
            have_waza_plt_addr: None,
            cave_addr: cave,
            mailbox_addr: cave + CAVE_SIZE as u32,
        });

        let live = hook.sync_native_kusa_actors(
            &mut mem,
            false,
            true,
            Some(([297.0, 0.0, 315.0], true)),
            &[(42, [351.0, 0.0, 333.0], false)],
        );
        assert!(live);
        assert_eq!(hook.native_kusa_stage(), "live");
        assert_eq!(FieldHook::read_u32(&mut mem, kusa_mb + KMB_READY), Some(1));
        assert_eq!(FieldHook::read_u32(&mut mem, proxy + 0x008), Some(0));
        assert_eq!(FieldHook::read_u32(&mut mem, proxy + 0x058), Some(3));
        assert_eq!(FieldHook::read_u32(&mut mem, proxy + 0x0B4), Some(0xCAFE_BABE));
        assert_eq!(FieldHook::read_u32(&mut mem, proxy + 0x0B8), Some(collision_sys));
        assert_eq!(FieldHook::read_u32(&mut mem, proxy + 0x200), Some(0));
        assert_eq!(
            FieldHook::read_u32(&mut mem, proxy + 0x0D8),
            Some(1.0f32.to_bits())
        );
        assert_eq!(
            FieldHook::read_u32(&mut mem, proxy + 0x0E0),
            Some(1.0f32.to_bits())
        );
        assert_eq!(FieldHook::read_u32(&mut mem, proxy + 0x898), Some(collision_sys));
        assert_eq!(FieldHook::read_u32(&mut mem, proxy + 0x89C), Some(0x08D0_B400));
        assert_eq!(FieldHook::read_u32(&mut mem, proxy + 0x8AC), Some(field_map));

        // Slot 0 = Follower (active=1, move_state=3, spawn_req=1, evict=0xFF)
        let a0 = kusa_mb + KMB_ACTORS_BASE;
        assert_eq!(FieldHook::read_u32(&mut mem, a0 + KA_ACTIVE), Some(0xFF01_0301));
        assert_eq!(
            FieldHook::read_u32(&mut mem, a0 + KA_POS_X),
            Some(297.0f32.to_bits())
        );
        // Slot 1 = Wild id=42 (active=1, move_state=0, spawn_req=1, evict=0xFF)
        let a1 = a0 + KMB_ACTOR_STRIDE;
        assert_eq!(FieldHook::read_u32(&mut mem, a1 + KA_ACTIVE), Some(0xFF01_0001));

        // Simulate 2 active EffectEncKusa slots for Follower (slot index 3 age=5, slot index 7 age=12)
        // plus >=4 free slots, and move Follower to next tile -> must pick oldest slot 7 for eviction.
        let s3 = slots + 3 * 348;
        let s7 = slots + 7 * 348;
        mem.write32_privileged(s3, 1);
        mem.write32_privileged(s3 + 0x04, 1);
        mem.write32_privileged(s3 + 0x08, 5);
        mem.write32_privileged(s3 + 0x14, proxy);
        mem.write32_privileged(s3 + 0x18, 1);
        mem.write32_privileged(s7, 1);
        mem.write32_privileged(s7 + 0x04, 1);
        mem.write32_privileged(s7 + 0x08, 12);
        mem.write32_privileged(s7 + 0x14, proxy);
        mem.write32_privileged(s7 + 0x18, 1);
        // Clear pending spawn_req (simulating ARM consumption) and move follower one tile over
        mem.write32_privileged(a0 + KA_ACTIVE, 0xFF00_0301);
        assert!(hook.sync_native_kusa_actors(
            &mut mem,
            false,
            true,
            Some(([315.0, 0.0, 315.0], true)),
            &[(42, [351.0, 0.0, 333.0], false)],
        ));
        assert_eq!(FieldHook::read_u32(&mut mem, a0 + KA_ACTIVE), Some(0x0701_0301));

        // Simulate ARM reporting live MapAttr = 0x2700_0000 (extra tall grass, b3 = 0x27 = 39):
        // sync_native_kusa_actors must recognize it as live grass (NOT mark kusa_tile_non_grass).
        mem.write32_privileged(a0 + KA_LIVE_ATTR, 0x2700_0000);
        mem.write32_privileged(a0 + KA_ACTIVE, 0xFF00_0301);
        assert!(hook.sync_native_kusa_actors(
            &mut mem,
            false,
            true,
            Some(([315.0, 0.0, 315.0], true)),
            &[(42, [351.0, 0.0, 333.0], false)],
        ));
        assert!(!hook.sync_native_kusa_actors(&mut mem, true, true, None, &[]));
        assert_eq!(FieldHook::read_u32(&mut mem, kusa_mb + KMB_READY), Some(0));
        assert!(
            hook.kusa_tile_non_grass[0].is_none(),
            "extra tall grass attr 0x2700_0000 must be treated as live grass"
        );

        // Entering battle disarms cleanly and zeroes KMB_READY + active flags
        assert!(!hook.sync_native_kusa_actors(&mut mem, true, false, None, &[]));
        assert_eq!(hook.native_kusa_stage(), "paused");
        assert_eq!(FieldHook::read_u32(&mut mem, kusa_mb + KMB_READY), Some(0));
        assert_eq!(FieldHook::read_u32(&mut mem, a0 + KA_ACTIVE), Some(0xFF00_0000));
    }

    #[test]
    fn diag_scanners_report_specific_reasons() {
        let bad = vec![0u8; 0x2000];
        assert_eq!(
            scan_dlltitle_skip_diag(0x0050_0000, &bad, None),
            Err("bad-cro")
        );
        assert_eq!(
            scan_dllstartmenu_skip_diag(0x0050_0000, &bad, None),
            Err("bad-cro")
        );
    }

    #[test]
    fn field_skill_and_have_waza_trampolines_build_cleanly() {
        let sites = FieldSkillCodeSites {
            dispatch_hook_addr: 0x003B_9414,
            dispatch_resume_addr: 0x003B_9418,
            init_check_addr: 0x003B_5F54,
            check_can_use_addr: 0x003B_590C,
            execute_addr: 0x003B_6860,
            launch_tm_addr: 0x003B_45F8,
            sorawotobu_addr: 0x003C_D8E4,
            cave_addr: 0x0053_BEE0,
        };
        let mb_addr = 0x0066_0F80;
        let words =
            build_field_skill_trampoline(&sites, mb_addr).expect("FieldSkill trampoline builds");
        assert!(words.len() <= CODEBIN_CAVE_WORDS);
        assert_eq!(*words.last().unwrap(), mb_addr);
        assert!(words.contains(&FS_DISPATCH_DISPLACED_INSN));
        assert!(words.contains(&0xE595_0048)); // ldr r0, [r5, #0x48] (FieldMap*)
        assert!(words.contains(&0xE3A0_2009)); // mov r2, #9 (InitCheckParam selector)
        assert!(words.contains(&0x1582_3030)); // EventApp +0x30 State 3 callback
        assert!(!words.contains(&0x1582_302C));
        assert!(words.contains(&0xE3A0_0001)); // returns 1 from DispatchMenuEvent
        assert!(words.contains(&0xE8BD_8070)); // pop {r4, r5, r6, pc}

        let bl_targets: Vec<u32> = words
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEB00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w))
            .collect();
        assert_eq!(
            bl_targets,
            vec![
                sites.init_check_addr,
                sites.check_can_use_addr,
                sites.execute_addr,
                sites.sorawotobu_addr,
            ]
        );
        let b_targets: Vec<u32> = words
            .iter()
            .enumerate()
            .filter(|&(_, &w)| (w & 0xFF00_0000) == 0xEA00_0000)
            .map(|(i, &w)| decode_arm_branch_target(sites.cave_addr + (i as u32) * 4, w))
            .collect();
        assert!(b_targets.contains(&sites.dispatch_resume_addr));
        assert!(b_targets.contains(&sites.launch_tm_addr));

        let hw = build_have_waza_trampoline(mb_addr, 0x003B_5AC0);
        assert_eq!(hw.len(), 22);
        assert!(hw.len() * 4 <= HAVE_WAZA_TRAMP_SIZE);
        assert_eq!(hw[5], 0xE0DC_30B4);
        assert_eq!(hw[10], 0xE15C_30F2);
        assert_eq!(hw[19], 0xE59F_F000);
        assert_eq!(hw[20], mb_addr);
        assert_eq!(hw[21], 0x003B_5AC0);
    }

    #[test]
    fn field_skill_mailbox_queues_polls_and_syncs_hm_table() {
        let mut mem = Memory::new(false, 0x0400_0000);
        let bss_blk = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x1000)
            .unwrap();
        mem.map(
            0x0066_0000,
            bss_blk.addr,
            0x1000,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );
        let fs_mb = 0x0066_0F80;
        mem.write32_privileged(fs_mb + FS_MB_HB_FSYS, 0x08C5_4000);

        let mut hook = FieldHook::default();
        hook.field_skill_installed = true;
        hook.field_skill_mb = Some(fs_mb);

        hook.sync_hm_freedom_table(&mut mem, true, [1, 2, -1, 3, -1]);
        assert_eq!(FieldHook::read_u32(&mut mem, fs_mb + FS_MB_HM_FREEDOM_EN), Some(1));
        assert_eq!(
            FieldHook::read_u32(&mut mem, fs_mb + FS_MB_HM_TABLE),
            Some(15u32 | (1u32 << 16))
        );
        assert_eq!(
            FieldHook::read_u32(&mut mem, fs_mb + FS_MB_HM_TABLE + 4),
            Some(57u32 | (2u32 << 16))
        );
        assert_eq!(
            FieldHook::read_u32(&mut mem, fs_mb + FS_MB_HM_TABLE + 8),
            Some(70u32 | 0xFFFF_0000)
        );
        assert_eq!(FieldHook::read_u32(&mut mem, fs_mb + FS_MB_HM_TABLE + 20), Some(0));

        hook.try_use_field_skill(&mut mem, 0, 1, 15, "Cut", "Frogadier".to_owned())
            .expect("queues Cut");
        assert_eq!(FieldHook::read_u32(&mut mem, fs_mb + FS_MB_CMD), Some(FS_CMD_EXEC));
        assert_eq!(FieldHook::read_u32(&mut mem, fs_mb + FS_MB_SKILL_ID), Some(0));
        assert_eq!(FieldHook::read_u32(&mut mem, fs_mb + FS_MB_PARTY_SLOT), Some(1));
        assert!(hook.poll_field_skill_result(&mut mem).is_none());

        // Simulate ARM handler completing Cut with result = 0
        mem.write32_privileged(fs_mb + FS_MB_RESULT, 0);
        mem.write32_privileged(fs_mb + FS_MB_CMD, FS_CMD_NONE);
        let out = hook.poll_field_skill_result(&mut mem).unwrap();
        assert_eq!(out.result, 0);
        assert_eq!(out.skill_id, 0);
        assert_eq!(out.move_id, 15);
    }

    #[test]
    fn real_rom_codebin_and_dllfield_scan_field_skill_sites() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X");
        let code = title.code().expect("decompressed .code");
        let text_len = (title.exheader.text.num_pages * 0x1000) as usize;
        let text_base = title.exheader.text.address;
        let sites = scan_codebin_field_skill_sites(text_base, &code[..text_len])
            .expect("real Pokémon X code.bin FieldSkill scan must succeed");
        assert_eq!(sites.dispatch_hook_addr, 0x003B_9414);
        assert_eq!(sites.init_check_addr, 0x003B_5F54);
        assert_eq!(sites.check_can_use_addr, 0x003B_590C);
        assert_eq!(sites.execute_addr, 0x003B_6860);
        assert_eq!(sites.launch_tm_addr, 0x003B_45F8);
        assert_eq!(sites.sorawotobu_addr, 0x003C_D8E4);
        let tramp = build_field_skill_trampoline(&sites, 0x0066_0F80)
            .expect("FieldSkill trampoline fits real cave");
        assert!(tramp.len() <= CODEBIN_CAVE_WORDS);

        let cro = title
            .romfs_file_slice("DllField.cro")
            .or_else(|| title.romfs_file_slice("cro/DllField.cro"))
            .expect("DllField.cro in RomFS");
        let base = 0x0070_0000u32;
        let mut mapped = cro.to_vec();
        let seg_tbl = u32::from_le_bytes(mapped[0xC8..0xCC].try_into().unwrap()) as usize;
        let s0_off = u32::from_le_bytes(mapped[seg_tbl..seg_tbl + 4].try_into().unwrap());
        let s0_sz = u32::from_le_bytes(mapped[seg_tbl + 4..seg_tbl + 8].try_into().unwrap());
        let s1_off = u32::from_le_bytes(mapped[seg_tbl + 12..seg_tbl + 16].try_into().unwrap());
        write_u32_le(&mut mapped, 0xB0, base.wrapping_add(s0_off));
        write_u32_le(&mut mapped, 0xB4, s0_sz);
        for off in (0xED060usize..0xED0A4usize).step_by(4) {
            write_u32_le(&mut mapped, off, base.wrapping_add(0x000E_81D4));
        }
        let cro_sites = scan_dllfield_hook_diag(base, &mapped, Some(base.wrapping_add(s1_off)))
            .expect("DllField scans cleanly");
        assert_eq!(cro_sites.have_waza_plt_addr, Some(base + 0x0000_1D68));
    }

    #[test]
    fn sync_after_frame_reads_verified_event_manager_from_field_menu_chain() {
        let mut mem = Memory::new(false, 0x0400_0000);
        let blk = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x3000)
            .unwrap();
        let base = 0x0850_0000u32;
        mem.map(
            base,
            blk.addr,
            0x3000,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );

        let mb_addr = base + 0x0000;
        let fm_ptr = base + 0x0200;
        let decoy_alloc = base + 0x0400;
        let decoy_ev = base + 0x0500;
        let fmap = base + 0x0800;
        let fsys = base + 0x0C00;
        let ev_mgr = base + 0x0F00;
        let active_ev = base + 0x1000;

        // Mailbox heartbeat + fm_ptr + state_pack (menu_enabled = 0, e.g. riding Rhyhorn)
        mem.write32_privileged(mb_addr + 0, 1);
        mem.write32_privileged(mb_addr + 4, fm_ptr);
        mem.write32_privileged(mb_addr + 8, 0);

        // Decoy NwAllocator* at [fm_ptr + 0x3C] whose +0x18 -> +0 is non-zero heap garbage: must be ignored
        mem.write32_privileged(fm_ptr + 0x3C, decoy_alloc);
        mem.write32_privileged(decoy_alloc + 0x18, decoy_ev);
        mem.write32_privileged(decoy_ev, 0xDEAD_BEEF);

        // Verified chain: FieldMenu+0x1C -> FieldMap (+0x16C == fm_ptr), FieldMap+0x50 -> FieldSystem (+0x48 == fmap),
        // FieldSystem+0x18 -> EventManager.
        mem.write32_privileged(fm_ptr + 0x1C, fmap);
        mem.write32_privileged(fmap + 0x16C, fm_ptr);
        mem.write32_privileged(fmap + 0x50, fsys);
        mem.write32_privileged(fsys + 0x48, fmap);
        mem.write32_privileged(fsys + 0x18, ev_mgr);
        mem.write32_privileged(ev_mgr, 0);

        let mut hook = FieldHook::default();
        hook.installed = true;
        hook.sites = Some(FieldHookSites {
            hook_addr: 0,
            resume_addr: 0,
            trigger_hook_addr: 0,
            trigger_resume_addr: 0,
            trigger_ret1_addr: 0,
            req_change_tab_addr: 0,
            pss_config_menu_addr: None,
            cam3d_hook_addr: None,
            shoot_hook_addr: None,
            kusa_hide_addr: None,
            kusa_show_addr: None,
            native_kusa: None,
            have_waza_plt_addr: None,
            cave_addr: 0,
            mailbox_addr: mb_addr,
        });

        // 1. m_currentEvent == 0 -> Some(false), and is_event_manager_active() == false even with menu_enabled == 0
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.event_manager_active, Some(false));
        assert!(!hook.is_event_manager_active());

        // 2. m_currentEvent == active_ev (valid heap Event*) -> Some(true)
        mem.write32_privileged(ev_mgr, active_ev);
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.event_manager_active, Some(true));
        assert!(hook.is_event_manager_active());

        // 3. m_currentEvent == 0x0058_EA24 (code/vtable address, not heap) -> rejected (None)
        mem.write32_privileged(ev_mgr, 0x0058_EA24);
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.event_manager_active, None);

        // 4. Broken back-pointer [fmap + 0x16C] != fm_ptr -> rejected (None), even with valid Event*
        mem.write32_privileged(ev_mgr, active_ev);
        mem.write32_privileged(fmap + 0x16C, base + 0x0300);
        hook.sync_after_frame(&mut mem);
        assert_eq!(hook.event_manager_active, None);
    }

    #[test]
    fn inspect_pawn_stall_decodes_amx_error_and_unresolved_native() {
        let mut mem = Memory::new(false, 0x0400_0000);
        let blk = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x2000)
            .unwrap();
        let mem_base = 0x0850_0000u32;
        mem.map(
            mem_base,
            blk.addr,
            0x2000,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );

        let pawn = mem_base + 0x0100;
        let amx = pawn + 0x04;
        let amx_hdr = mem_base + 0x0400;
        let amx_code = amx_hdr + 0x0100;

        // Outside PawnBase::Execute -> None
        assert!(inspect_pawn_stall(&mut mem, 0x0039_3900, 19, pawn).is_none());

        // Populate AMX_HEADER at amx_hdr:
        // +0x04: magic=0xF1E0, +0x0A: defsize=8, +0x1C: hdr_cip=0, +0x24: natives=0x40, +0x28: libraries=0x50 (2 natives)
        mem.write32_privileged(amx_hdr + 0x04, 0x000A_F1E0);
        mem.write32_privileged(amx_hdr + 0x08, 8u32 << 16);
        mem.write32_privileged(amx_hdr + 0x1C, 0);
        mem.write32_privileged(amx_hdr + 0x24, 0x40);
        mem.write32_privileged(amx_hdr + 0x28, 0x50);
        // Native 0: resolved, Native 1: unresolved (fn_ptr == 0, hash = 0xABCD_1234)
        mem.write32_privileged(amx_hdr + 0x40, 0x0012_3456);
        mem.write32_privileged(amx_hdr + 0x44, 0x1111_2222);
        mem.write32_privileged(amx_hdr + 0x48, 0);
        mem.write32_privileged(amx_hdr + 0x4C, 0xABCD_1234);

        // Populate PawnBase + AMX
        mem.write32_privileged(amx + 0x00, amx_hdr);
        mem.write32_privileged(amx + 0x04, amx_code);
        mem.write32_privileged(amx + 0x0C, 0x003D_DA00);
        mem.write32_privileged(amx + 0x18, 0x20);
        mem.write32_privileged(amx + 0x30, 0x8000);
        mem.write32_privileged(amx + 0x54, 19);
        mem.write32_privileged(pawn + 0x88, 0);
        mem.write32_privileged(pawn + 0x8C, 19); // m_amxError = 19, m_finished = 0

        // Populate bytecode cells before cip=0x20
        mem.write32_privileged(amx_code + 0x18, 0x78);
        mem.write32_privileged(amx_code + 0x1C, 0x01);

        let diag = inspect_pawn_stall(&mut mem, 0x0039_3958, 19, pawn).expect("decoded");
        assert!(diag.contains("r0=19"), "{diag}");
        assert!(diag.contains("fl=0x8000"), "{diag}");
        assert!(diag.contains("cip=0x20"), "{diag}");
        assert!(diag.contains("miss=0xABCD1234(1)"), "{diag}");
        assert!(diag.contains("op=78/1"), "{diag}");
    }

    #[test]
    fn poll_updates_live_field_map_addr_and_step_kusa_preserves_it_in_lumiose() {
        clear_live_field_map_addr();
        let mut mem = Memory::new(false, 0x0400_0000);
        let blk = mem
            .phys
            .allocate(zakuro_core::memory::MemoryRegion::Application, 0x3000)
            .unwrap();
        let base = 0x0850_0000u32;
        mem.map(
            base,
            blk.addr,
            0x3000,
            zakuro_core::memory::Permission::RW,
            zakuro_core::memory::MemoryState::Private,
        );

        let mb_addr = base + 0x0000;
        let kusa_mb = base + 0x0100;
        let fm_ptr = base + 0x0200;
        let fmap_a = base + 0x0800;
        let fsys = base + 0x0C00;
        let map_ctrl = base + 0x0E00;
        let fmap_b = base + 0x1000;
        let eff_mgr = base + 0x0600;
        let mm_arr = base + 0x2600;

        // Real XY chain:
        // FieldMenu + 0x1C -> fmap_A (has back-ptrs +0x16C=fm_ptr, +0x50=fsys, NO mm_arr!)
        // FieldSystem + 0x48 -> fmap_A; FieldSystem + 0x1C -> map_ctrl (+0x20 -> fmap_B)
        // fmap_B holds mm_arr at +0x1490 and mm_cnt at +0x1494!
        mem.write32_privileged(mb_addr + MB_HEARTBEAT, 5);
        mem.write32_privileged(mb_addr + MB_FIELD_MENU_PTR, fm_ptr);
        mem.write32_privileged(fm_ptr + 0x1C, fmap_a);
        mem.write32_privileged(fmap_a + 0x16C, fm_ptr);
        mem.write32_privileged(fmap_a + 0x50, fsys);
        mem.write32_privileged(fsys + 0x48, fmap_a);
        mem.write32_privileged(fsys + 0x1C, map_ctrl);
        mem.write32_privileged(map_ctrl + 0x20, fmap_b);
        mem.write32_privileged(fmap_b + 0x1490, mm_arr);
        mem.write32_privileged(fmap_b + 0x1494, 4);
        mem.write32_privileged(eff_mgr + 0x10, fsys);

        let mut hook = FieldHook::default();
        hook.installed = true;
        hook.kusa_installed = true;
        hook.sites = Some(FieldHookSites {
            hook_addr: 0,
            resume_addr: 0,
            trigger_hook_addr: 0,
            trigger_resume_addr: 0,
            trigger_ret1_addr: 0,
            req_change_tab_addr: 0,
            pss_config_menu_addr: None,
            cam3d_hook_addr: None,
            shoot_hook_addr: None,
            kusa_hide_addr: None,
            kusa_show_addr: None,
            native_kusa: Some(NativeKusaSites {
                eff_entry_hook_addr: 0,
                eff_slot_hook_addr: 0,
                add_effect_addr: 0,
                remove_effect_addr: 0,
                get_map_attr_addr: 0,
                is_enc_grass_addr: 0,
                kusa_mb_addr: kusa_mb,
                proxy_mm_addr: 0,
            }),
            have_waza_plt_addr: None,
            cave_addr: 0,
            mailbox_addr: mb_addr,
        });

        hook.sync_after_frame(&mut mem);
        assert_eq!(live_field_map_addr(), fmap_b);

        // Even when EffectEncKusa manager pointer is null AND suppress=true (Lumiose City), sync_native_kusa_actors must preserve fmap_b
        mem.write32_privileged(kusa_mb + KMB_EFF_MGR, 0);
        let _ = hook.sync_native_kusa_actors(&mut mem, true, true, None, &[]);
        assert_eq!(live_field_map_addr(), fmap_b);

        // If eff_mgr IS valid while suppress=true (e.g. Lumiose zones 63..=70), it still refreshes fmap_b
        clear_live_field_map_addr();
        mem.write32_privileged(kusa_mb + KMB_EFF_MGR, eff_mgr);
        let _ = hook.sync_native_kusa_actors(&mut mem, true, true, None, &[]);
        assert_eq!(live_field_map_addr(), fmap_b);

        // Only when overworld_ready=false (leaving overworld) is LIVE_FIELD_MAP_ADDR cleared
        let _ = hook.sync_native_kusa_actors(&mut mem, true, false, None, &[]);
        assert_eq!(live_field_map_addr(), 0);
    }
}
