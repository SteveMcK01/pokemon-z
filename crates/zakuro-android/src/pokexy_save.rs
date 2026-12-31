//! PKForge-safe Gen 6 (`SAV6XY`, 415,232 bytes / 0x65600) parser, inspector,
//! and atomic PC Box / Bag Auto-Sorter with exact BlockInfo6 CRC-16-CCITT recalculation.

use crate::pokexy_dex::{level_for_exp, species_growth_rate};
use serde::Serialize;

pub const SAV6XY_SIZE: usize = 0x65600;
const BLOCK_INFO_OFFSET: usize = SAV6XY_SIZE - 0x200; // 0x65400
const MY_ITEM_OFFSET: usize = 0x00400;
const MY_ITEM_LEN: usize = 0x00B88;
const PLAY_TIME_OFFSET: usize = 0x01800;
const SITUATION_OFFSET: usize = 0x01400;
const MISC_OFFSET: usize = 0x04200;
const BOX_LAYOUT_OFFSET: usize = 0x04400;
const MY_STATUS_OFFSET: usize = 0x14000;
const PARTY_OFFSET: usize = 0x14200;
const ZUKAN_OFFSET: usize = 0x15000;
const ZUKAN_OWNED_OFF: usize = 0x08;
const ZUKAN_SEEN_OFF: usize = 0x68;
const ZUKAN_DISPLAYED_OFF: usize = 0x1E8;
const ZUKAN_FOREIGN_OFF: usize = 0x368;
const ENCOUNT_OFFSET: usize = 0x17E00;
const DAYCARE_OFFSET: usize = 0x1B200;
const BOX_OFFSET: usize = 0x22600;
const BOX_LEN: usize = 0x34AD0; // 31 * 30 * 232

pub const SIZE_6STORED: usize = 0xE8; // 232
const SIZE_6PARTY: usize = 0x104; // 260
pub const LIVE_PARTY_SLOT_LEN: usize = 0x174;
pub const LIVE_STATS_OFFSET: usize = 0x158;
pub const LIVE_STATS_LEN: usize = 0x1C;
const BOX_COUNT: usize = 31;
const BOX_SLOTS: usize = 30;
const TOTAL_BOX_SLOTS: usize = BOX_COUNT * BOX_SLOTS; // 930

// All 55 blocks from PKHeX `SaveBlockAccessor6XY.cs` -> (offset, length)
const BLOCKS_XY: [(usize, usize); 55] = [
    (0x00000, 0x002C8), // 00 Puff
    (0x00400, 0x00B88), // 01 MyItem
    (0x01000, 0x0002C), // 02 ItemInfo
    (0x01200, 0x00038), // 03 GameTime
    (0x01400, 0x00150), // 04 Situation
    (0x01600, 0x00004), // 05 RandomGroup
    (0x01800, 0x00008), // 06 PlayTime
    (0x01A00, 0x001C0), // 07 Fashion
    (0x01C00, 0x000BE), // 08 Amie minigames
    (0x01E00, 0x00024), // 09 Temp vars
    (0x02000, 0x02100), // 10 FieldMoveModelSave
    (0x04200, 0x00140), // 11 Misc
    (0x04400, 0x00440), // 12 BoxLayout
    (0x04A00, 0x00574), // 13 BattleBox
    (0x05000, 0x04E28), // 14 PSS1
    (0x0A000, 0x04E28), // 15 PSS2
    (0x0F000, 0x04E28), // 16 PSS3
    (0x14000, 0x00170), // 17 MyStatus
    (0x14200, 0x0061C), // 18 PokePartySave
    (0x14A00, 0x00504), // 19 EventWork
    (0x15000, 0x006A0), // 20 ZukanData
    (0x15800, 0x00644), // 21 Hologram clips
    (0x16000, 0x00104), // 22 UnionPokemon
    (0x16200, 0x00004), // 23 ConfigSave
    (0x16400, 0x00420), // 24 Amie decoration
    (0x16A00, 0x00064), // 25 OPower
    (0x16C00, 0x003F0), // 26 Strength Rocks
    (0x17000, 0x0070C), // 27 Trainer PR Video
    (0x17800, 0x00180), // 28 GtsData
    (0x17A00, 0x00004), // 29 Packed Menu Bits
    (0x17C00, 0x0000C), // 30 PSS Profile
    (0x17E00, 0x00048), // 31 Encount
    (0x18000, 0x00054), // 32 BOSS data
    (0x18200, 0x00644), // 33 Streetpass
    (0x18A00, 0x005C8), // 34 LiveMatchData
    (0x19000, 0x002F8), // 35 MAC Logging
    (0x19400, 0x01B40), // 36 HallOfFame
    (0x1B000, 0x001F4), // 37 Maison
    (0x1B200, 0x001F0), // 38 Daycare
    (0x1B400, 0x00216), // 39 TrialHouse
    (0x1B800, 0x00390), // 40 BerryField
    (0x1BC00, 0x01A90), // 41 MysteryGiftSave
    (0x1D800, 0x00308), // 42 SubEventLog
    (0x1DC00, 0x00618), // 43 PokeDiarySave
    (0x1E400, 0x0025C), // 44 Record
    (0x1E800, 0x00834), // 45 Friend Safari
    (0x1F200, 0x00318), // 46 SuperTrain
    (0x1F600, 0x007D0), // 47 Unused
    (0x1FE00, 0x00C48), // 48 LinkInfo
    (0x20C00, 0x00078), // 49 PSS usage
    (0x20E00, 0x00200), // 50 GameSyncSave
    (0x21000, 0x00C84), // 51 PSS Icon
    (0x21E00, 0x00628), // 52 ValidationSave
    (0x22600, 0x34AD0), // 53 Box
    (0x57200, 0x0E058), // 54 JPEG
];

const POUCHES: [(&str, usize, usize); 5] = [
    ("Items", 0x000, 400),
    ("Key Items", 0x640, 96),
    ("TMs / HMs", 0x7C0, 106),
    ("Medicine", 0x968, 64),
    ("Berries", 0xA68, 72),
];

const BLOCK_POSITION: [u8; 128] = [
    0, 1, 2, 3, 0, 1, 3, 2, 0, 2, 1, 3, 0, 3, 1, 2,
    0, 2, 3, 1, 0, 3, 2, 1, 1, 0, 2, 3, 1, 0, 3, 2,
    2, 0, 1, 3, 3, 0, 1, 2, 2, 0, 3, 1, 3, 0, 2, 1,
    1, 2, 0, 3, 1, 3, 0, 2, 2, 1, 0, 3, 3, 1, 0, 2,
    2, 3, 0, 1, 3, 2, 0, 1, 1, 2, 3, 0, 1, 3, 2, 0,
    2, 1, 3, 0, 3, 1, 2, 0, 2, 3, 1, 0, 3, 2, 1, 0,
    0, 1, 2, 3, 0, 1, 3, 2, 0, 2, 1, 3, 0, 3, 1, 2,
    0, 2, 3, 1, 0, 3, 2, 1, 1, 0, 2, 3, 1, 0, 3, 2,
];

const BLOCK_POSITION_INVERT: [u8; 32] = [
    0, 1, 2, 4, 3, 5, 6, 7, 12, 18, 13, 19, 8, 10, 14, 20,
    16, 22, 9, 11, 15, 21, 17, 23, 0, 1, 2, 4, 3, 5, 6, 7,
];

/// Exact PKHeX `Checksums.CRC16_CCITT` algorithm over a slice.
pub fn crc16_ccitt(data: &[u8]) -> u16 {
    let mut top: u8 = 0xFF;
    let mut bot: u8 = 0xFF;
    for &b in data {
        let mut x = b ^ top;
        x ^= x >> 4;
        top = bot ^ (x >> 3) ^ (x << 4);
        bot = x ^ (x << 5);
    }
    ((top as u16) << 8) | (bot as u16)
}

fn block_crc_offset(id: usize) -> usize {
    BLOCK_INFO_OFFSET + 0x14 + (id * 8) + 6
}

pub(crate) fn update_block_checksum(raw: &mut [u8], id: usize) -> Result<(), String> {
    let (off, len) = BLOCKS_XY
        .get(id)
        .copied()
        .ok_or_else(|| format!("invalid block id {id}"))?;
    let crc = crc16_ccitt(&raw[off..off + len]);
    let chk_off = block_crc_offset(id);
    raw[chk_off..chk_off + 2].copy_from_slice(&crc.to_le_bytes());
    Ok(())
}

pub fn count_invalid_blocks(raw: &[u8]) -> usize {
    if raw.len() != SAV6XY_SIZE {
        return BLOCKS_XY.len();
    }
    let mut bad = 0usize;
    for (id, &(off, len)) in BLOCKS_XY.iter().enumerate() {
        let calc = crc16_ccitt(&raw[off..off + len]);
        let chk_off = block_crc_offset(id);
        let stored = u16::from_le_bytes([raw[chk_off], raw[chk_off + 1]]);
        if calc != stored {
            bad += 1;
        }
    }
    bad
}

pub(crate) fn crypt_array(data: &mut [u8], mut seed: u32) {
    for chunk in data.chunks_exact_mut(2) {
        seed = seed.wrapping_mul(0x41C6_4E6D).wrapping_add(0x0000_6073);
        let xor = (seed >> 16) as u16;
        let cur = u16::from_le_bytes([chunk[0], chunk[1]]);
        chunk.copy_from_slice(&(cur ^ xor).to_le_bytes());
    }
}

fn shuffle_blocks_56(data: &mut [u8], sv: usize) {
    let sv = sv & 31;
    if sv == 0 {
        return;
    }
    let mut perm = [0u8, 1, 2, 3];
    let mut slot_of = [0u8, 1, 2, 3];
    let want = &BLOCK_POSITION[sv * 4..sv * 4 + 4];
    for i in 0..3usize {
        let desired = want[i];
        let j = slot_of[desired as usize] as usize;
        if j == i {
            continue;
        }
        let a_start = i * 56;
        let b_start = j * 56;
        for k in 0..56usize {
            data.swap(a_start + k, b_start + k);
        }
        let block_at_i = perm[i];
        perm[j] = block_at_i;
        slot_of[block_at_i as usize] = j as u8;
    }
}

pub fn pk6_is_encrypted(data: &[u8]) -> bool {
    if data.len() < SIZE_6STORED {
        return false;
    }
    let nick_end = u16::from_le_bytes([data[0x58], data[0x59]]);
    let ot_end = u16::from_le_bytes([data[0xC8], data[0xC9]]);
    nick_end != 0 || ot_end != 0
}

/// Unconditionally decrypts and unshuffles a 232+ byte Gen 6 `PK6` buffer using its EC.
/// Unlike `pk6_decrypt_if_needed`, this still decrypts even if bytes `0x58..0x5A` and
/// `0xC8..0xCA` happen to be zero (e.g. certain empty or cleared `BoxData` slots).
pub(crate) fn pk6_force_decrypt(data: &mut [u8]) {
    if data.len() < SIZE_6STORED {
        return;
    }
    let pv = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let sv = ((pv >> 13) & 31) as usize;
    crypt_array(&mut data[8..SIZE_6STORED], pv);
    if data.len() > SIZE_6STORED {
        crypt_array(&mut data[SIZE_6STORED..], pv);
    }
    shuffle_blocks_56(&mut data[8..SIZE_6STORED], sv);
}

pub fn pk6_decrypt_if_needed(data: &mut [u8]) {
    if data.len() < SIZE_6STORED || !pk6_is_encrypted(data) {
        return;
    }
    pk6_force_decrypt(data);
}

pub fn pk6_encrypt(data: &mut [u8]) {
    let pv = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let sv = BLOCK_POSITION_INVERT[((pv >> 13) & 31) as usize] as usize;
    shuffle_blocks_56(&mut data[8..SIZE_6STORED], sv);
    crypt_array(&mut data[8..SIZE_6STORED], pv);
    if data.len() > SIZE_6STORED {
        crypt_array(&mut data[SIZE_6STORED..], pv);
    }
}

/// Clamps an encrypted party `PK6` (`0x104` bytes) in-place so `exp <= max_exp` and
/// `stat_level <= max_level`, recomputing `Add16` checksum and preserving encryption/shuffle.
/// Returns `true` only if `encrypted` was valid non-Egg and actually modified.
pub fn clamp_party_pk6_exp(encrypted: &mut [u8], max_exp: u32, max_level: u8) -> bool {
    if encrypted.len() != SIZE_6PARTY {
        return false;
    }
    if encrypted[..SIZE_6STORED].iter().all(|&b| b == 0) {
        return false;
    }
    let was_encrypted = pk6_is_encrypted(encrypted);
    let mut buf = encrypted.to_vec();
    if was_encrypted {
        pk6_decrypt_if_needed(&mut buf);
    }
    let sanity = u16::from_le_bytes([buf[0x04], buf[0x05]]);
    let species = u16::from_le_bytes([buf[0x08], buf[0x09]]);
    let chk = u16::from_le_bytes([buf[0x06], buf[0x07]]);
    if sanity != 0 || species == 0 || species > 721 || chk != pk6_checksum(&buf) {
        return false;
    }
    let iv32 = u32::from_le_bytes([buf[0x74], buf[0x75], buf[0x76], buf[0x77]]);
    if ((iv32 >> 30) & 1) == 1 {
        return false;
    }
    let exp = u32::from_le_bytes([buf[0x10], buf[0x11], buf[0x12], buf[0x13]]);
    let level = buf[0xEC];
    if exp <= max_exp && level <= max_level {
        return false;
    }
    if exp > max_exp {
        buf[0x10..0x14].copy_from_slice(&max_exp.to_le_bytes());
    }
    if level > max_level {
        buf[0xEC] = max_level;
    }
    let new_chk = pk6_checksum(&buf);
    buf[0x06..0x08].copy_from_slice(&new_chk.to_le_bytes());
    if was_encrypted {
        pk6_encrypt(&mut buf);
    }
    encrypted.copy_from_slice(&buf);
    true
}

fn nature_stat_mult(nature: u8, stat_idx_0_to_4: usize, val: u32) -> u16 {
    let up = (nature / 5) as usize;
    let down = (nature % 5) as usize;
    if up == down {
        return val as u16;
    }
    if stat_idx_0_to_4 == up {
        ((val * 11) / 10) as u16
    } else if stat_idx_0_to_4 == down {
        ((val * 9) / 10) as u16
    } else {
        val as u16
    }
}

fn calc_party_stat(base: u8, iv: u8, ev: u8, lv: u8) -> u32 {
    (((2 * (base as u32) + (iv as u32) + ((ev as u32) / 4)) * (lv as u32)) / 100) + 5
}

fn calc_party_hp(species: u16, base: u8, iv: u8, ev: u8, lv: u8) -> u16 {
    if species == 292 {
        return 1;
    }
    ((((2 * (base as u32) + (iv as u32) + ((ev as u32) / 4)) * (lv as u32)) / 100)
        + (lv as u32)
        + 10) as u16
}

fn parse_decrypted_stored(slot: usize, buf: &[u8]) -> Option<PartyMonSummary> {
    if buf.len() < SIZE_6STORED {
        return None;
    }
    let sanity = u16::from_le_bytes([buf[0x04], buf[0x05]]);
    let species = u16::from_le_bytes([buf[0x08], buf[0x09]]);
    if sanity != 0 || species == 0 || species > 721 {
        return None;
    }
    let chk = u16::from_le_bytes([buf[0x06], buf[0x07]]);
    if chk != pk6_checksum(buf) {
        return None;
    }

    let held_item = u16::from_le_bytes([buf[0x0A], buf[0x0B]]);
    let tid = u16::from_le_bytes([buf[0x0C], buf[0x0D]]);
    let sid = u16::from_le_bytes([buf[0x0E], buf[0x0F]]);
    let exp = u32::from_le_bytes([buf[0x10], buf[0x11], buf[0x12], buf[0x13]]);
    let ability = buf[0x14];
    let pid = u32::from_le_bytes([buf[0x18], buf[0x19], buf[0x1A], buf[0x1B]]);
    let tsv = (tid ^ sid) >> 4;
    let psv = (((pid >> 16) as u16) ^ (pid as u16)) >> 4;
    let is_shiny = tsv == psv;
    let nature = buf[0x1C];
    let gender = (buf[0x1D] >> 1) & 0x03;
    let form = buf[0x1D] >> 3;
    let evs = [buf[0x1E], buf[0x1F], buf[0x20], buf[0x21], buf[0x22], buf[0x23]];
    let nickname = read_utf16_string(&buf[0x40..0x5A]);
    let moves = [
        u16::from_le_bytes([buf[0x5A], buf[0x5B]]),
        u16::from_le_bytes([buf[0x5C], buf[0x5D]]),
        u16::from_le_bytes([buf[0x5E], buf[0x5F]]),
        u16::from_le_bytes([buf[0x60], buf[0x61]]),
    ];
    let iv32 = u32::from_le_bytes([buf[0x74], buf[0x75], buf[0x76], buf[0x77]]);
    let ivs = [
        (iv32 & 0x1F) as u8,
        ((iv32 >> 5) & 0x1F) as u8,
        ((iv32 >> 10) & 0x1F) as u8,
        ((iv32 >> 15) & 0x1F) as u8,
        ((iv32 >> 20) & 0x1F) as u8,
        ((iv32 >> 25) & 0x1F) as u8,
    ];
    let is_egg = ((iv32 >> 30) & 1) == 1;
    let handler = buf[0x93];
    let ot_name = read_utf16_string(&buf[0xB0..0xCA]);
    let ribbon_count: u8 = buf[0x30..0x36].iter().map(|b| b.count_ones() as u8).sum();
    let friendship_or_cycles = if handler == 0 { buf[0xCA] } else { buf[0xA2] };
    let affection = if is_egg { 0 } else if handler == 0 { buf[0xCB] } else { buf[0xA3] };
    let fullness = if is_egg { 0 } else { buf[0xAE] };
    let enjoyment = if is_egg { 0 } else { buf[0xAF] };
    let egg_cycles = if is_egg { friendship_or_cycles } else { 0 };
    let friendship = if is_egg { 0 } else { friendship_or_cycles };
    let egg_steps = (egg_cycles as u32) * 256;
    let egg_steps_flame = (egg_cycles as u32) * 128;

    let computed_level = if is_egg {
        1
    } else {
        level_for_exp(species_growth_rate(species), exp)
    };

    Some(PartyMonSummary {
        slot,
        species,
        form,
        gender,
        friendship,
        affection,
        fullness,
        enjoyment,
        tid,
        ot_name,
        ribbon_count,
        nickname,
        level: computed_level,
        exp,
        hp: 0,
        hp_max: 0,
        held_item,
        ability,
        nature,
        moves,
        ivs,
        evs,
        is_shiny,
        is_egg,
        egg_cycles,
        egg_steps,
        egg_steps_flame,
    })
}

fn decrypt_tail_if_valid(tail_enc: &[u8], pv: u32) -> Option<(u8, u16, u16)> {
    if tail_enc.len() < LIVE_STATS_LEN {
        return None;
    }
    let mut tail = tail_enc[..LIVE_STATS_LEN].to_vec();
    if pk6_is_encrypted_tail_likely(&tail) {
        crypt_array(&mut tail, pv);
    }
    let lv = tail[4];
    let hp = u16::from_le_bytes([tail[8], tail[9]]);
    let hp_max = u16::from_le_bytes([tail[10], tail[11]]);
    if (1..=100).contains(&lv) && (1..=999).contains(&hp_max) && hp <= hp_max {
        Some((lv, hp, hp_max))
    } else {
        None
    }
}

fn pk6_is_encrypted_tail_likely(tail: &[u8]) -> bool {
    let lv = tail[4];
    let hp = u16::from_le_bytes([tail[8], tail[9]]);
    let hp_max = u16::from_le_bytes([tail[10], tail[11]]);
    !((1..=100).contains(&lv) && (1..=999).contains(&hp_max) && hp <= hp_max && tail[22..28] == [0; 6])
}

/// Parses a live RAM party slot (`0x174` bytes, with stats at `+0x158` in XY/ORAS RAM, falling back to `+0xE8` or EXP).
pub(crate) fn parse_live_ram_party_slot(slot: usize, raw_slot: &[u8]) -> Option<PartyMonSummary> {
    if raw_slot.len() < SIZE_6STORED || raw_slot[..SIZE_6STORED].iter().all(|&b| b == 0) {
        return None;
    }
    let mut stored = raw_slot[..SIZE_6STORED].to_vec();
    let encrypted = pk6_is_encrypted(&stored);
    pk6_decrypt_if_needed(&mut stored);
    let mut mon = parse_decrypted_stored(slot, &stored)?;
    let pv = u32::from_le_bytes([stored[0], stored[1], stored[2], stored[3]]);

    let live_tail = if raw_slot.len() >= LIVE_PARTY_SLOT_LEN {
        let mut t = raw_slot[LIVE_STATS_OFFSET..LIVE_PARTY_SLOT_LEN].to_vec();
        if encrypted {
            crypt_array(&mut t, pv);
        }
        let lv = t[4];
        let hp = u16::from_le_bytes([t[8], t[9]]);
        let hp_max = u16::from_le_bytes([t[10], t[11]]);
        if (1..=100).contains(&lv) && (1..=999).contains(&hp_max) && hp <= hp_max {
            Some((lv, hp, hp_max))
        } else {
            None
        }
    } else {
        None
    };

    if let Some((lv, hp, hp_max)) = live_tail.or_else(|| {
        if raw_slot.len() >= SIZE_6PARTY {
            decrypt_tail_if_valid(&raw_slot[SIZE_6STORED..SIZE_6PARTY], pv)
        } else {
            None
        }
    }) {
        mon.level = lv;
        mon.hp = hp;
        mon.hp_max = hp_max;
    }
    Some(mon)
}

/// Clamps live RAM party slot (`0x174` bytes) EXP & level in both stored block and `+0x158`/`+0xE8` stats tails.
pub fn clamp_live_ram_party_slot_exp(raw_slot: &mut [u8], max_exp: u32, max_level: u8) -> bool {
    if raw_slot.len() < LIVE_PARTY_SLOT_LEN || raw_slot[..SIZE_6STORED].iter().all(|&b| b == 0) {
        return false;
    }
    let was_encrypted = pk6_is_encrypted(&raw_slot[..SIZE_6STORED]);
    let mut stored = raw_slot[..SIZE_6STORED].to_vec();
    if was_encrypted {
        pk6_decrypt_if_needed(&mut stored);
    }
    let sanity = u16::from_le_bytes([stored[0x04], stored[0x05]]);
    let species = u16::from_le_bytes([stored[0x08], stored[0x09]]);
    let chk = u16::from_le_bytes([stored[0x06], stored[0x07]]);
    if sanity != 0 || species == 0 || species > 721 || chk != pk6_checksum(&stored) {
        return false;
    }
    let iv32 = u32::from_le_bytes([stored[0x74], stored[0x75], stored[0x76], stored[0x77]]);
    if ((iv32 >> 30) & 1) == 1 {
        return false;
    }
    let pv = u32::from_le_bytes([stored[0], stored[1], stored[2], stored[3]]);
    let mut changed = false;

    let exp = u32::from_le_bytes([stored[0x10], stored[0x11], stored[0x12], stored[0x13]]);
    if exp > max_exp {
        stored[0x10..0x14].copy_from_slice(&max_exp.to_le_bytes());
        let new_chk = pk6_checksum(&stored);
        stored[0x06..0x08].copy_from_slice(&new_chk.to_le_bytes());
        if was_encrypted {
            pk6_encrypt(&mut stored);
        }
        raw_slot[..SIZE_6STORED].copy_from_slice(&stored);
        changed = true;
    }

    let tail_off = LIVE_STATS_OFFSET;
    let mut tail = raw_slot[tail_off..tail_off + LIVE_STATS_LEN].to_vec();
    if was_encrypted {
        crypt_array(&mut tail, pv);
    }
    let lv = tail[4];
    let hp = u16::from_le_bytes([tail[8], tail[9]]);
    let hp_max = u16::from_le_bytes([tail[10], tail[11]]);
    if (1..=100).contains(&lv) && (1..=999).contains(&hp_max) && hp <= hp_max && lv > max_level {
        tail[4] = max_level;
        if was_encrypted {
            crypt_array(&mut tail, pv);
        }
        raw_slot[tail_off..tail_off + LIVE_STATS_LEN].copy_from_slice(&tail);
        changed = true;
    }
    changed
}

/// Safely heals HP / status / fainted state inside a `0x174`-byte live RAM party slot,
/// updating only the encrypted `+0x158..+0x174` stats tail without touching `+0xE8..+0x158` or `PK6` checksum.
pub fn heal_live_party_slot(
    raw_slot: &mut [u8],
    hp_delta: u16,
    full_hp: bool,
    cure_status: bool,
    revive: bool,
) -> Result<bool, String> {
    if raw_slot.len() < LIVE_PARTY_SLOT_LEN {
        return Err("Live party slot buffer truncated".to_owned());
    }
    let mon = parse_live_ram_party_slot(1, raw_slot)
        .ok_or_else(|| "Selected party slot is empty or invalid".to_owned())?;
    if mon.is_egg {
        return Err("Eggs cannot use medicine".to_owned());
    }
    if mon.hp_max == 0 {
        return Err("Invalid max HP on party slot".to_owned());
    }
    let was_encrypted = pk6_is_encrypted(&raw_slot[..SIZE_6STORED]);
    let pv = u32::from_le_bytes([raw_slot[0], raw_slot[1], raw_slot[2], raw_slot[3]]);
    let mut changed = false;

    let tail_off = LIVE_STATS_OFFSET;
    let mut tail = raw_slot[tail_off..tail_off + LIVE_STATS_LEN].to_vec();
    if was_encrypted {
        crypt_array(&mut tail, pv);
    }
    let lv = tail[4];
    let hp = u16::from_le_bytes([tail[8], tail[9]]);
    let hp_max = u16::from_le_bytes([tail[10], tail[11]]);
    if (1..=100).contains(&lv) && (1..=999).contains(&hp_max) && hp <= hp_max {
        let status = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]);
        let next_hp = if hp == 0 {
            if revive {
                if full_hp {
                    hp_max
                } else {
                    (hp_max / 2).max(1)
                }
            } else {
                0
            }
        } else if full_hp {
            hp_max
        } else {
            hp.saturating_add(hp_delta).min(hp_max)
        };
        let next_status = if cure_status || (revive && hp == 0) {
            0
        } else {
            status
        };
        if next_hp != hp || next_status != status {
            tail[0..4].copy_from_slice(&next_status.to_le_bytes());
            tail[8..10].copy_from_slice(&next_hp.to_le_bytes());
            if was_encrypted {
                crypt_array(&mut tail, pv);
            }
            raw_slot[tail_off..tail_off + LIVE_STATS_LEN].copy_from_slice(&tail);
            changed = true;
        }
    }
    Ok(changed)
}

/// Restores PP in-place on `raw_slot` (`>= SIZE_6STORED`) for either a single move (`all_moves == false`,
/// targeting the first move with `cur_pp < max_pp`) or all moves (`all_moves == true`).
/// Returns `Ok(true)` if at least one move gained PP, `Ok(false)` if all known moves are already full.
pub fn restore_live_party_slot_pp(
    raw_slot: &mut [u8],
    pp_delta: u8,
    full_pp: bool,
    all_moves: bool,
    base_pp_lookup: impl Fn(u16) -> u8,
) -> Result<bool, String> {
    if raw_slot.len() < SIZE_6STORED || raw_slot[..SIZE_6STORED].iter().all(|&b| b == 0) {
        return Err("Selected party slot is empty or invalid".to_owned());
    }
    let was_encrypted = pk6_is_encrypted(&raw_slot[..SIZE_6STORED]);
    let mut stored = raw_slot[..SIZE_6STORED].to_vec();
    if was_encrypted {
        pk6_decrypt_if_needed(&mut stored);
    }
    let sanity = u16::from_le_bytes([stored[0x04], stored[0x05]]);
    let species = u16::from_le_bytes([stored[0x08], stored[0x09]]);
    let chk = u16::from_le_bytes([stored[0x06], stored[0x07]]);
    if sanity != 0 || species == 0 || species > 721 || chk != pk6_checksum(&stored) {
        return Err("Selected party slot is empty or invalid".to_owned());
    }
    let iv32 = u32::from_le_bytes([stored[0x74], stored[0x75], stored[0x76], stored[0x77]]);
    if ((iv32 >> 30) & 1) == 1 {
        return Err("Eggs cannot use PP items".to_owned());
    }

    let mut changed = false;
    for mi in 0..4usize {
        let move_id = u16::from_le_bytes([stored[0x5A + mi * 2], stored[0x5A + mi * 2 + 1]]);
        if move_id == 0 || move_id > 621 {
            continue;
        }
        let base_pp = base_pp_lookup(move_id);
        if base_pp == 0 {
            continue;
        }
        let cur_pp = stored[0x62 + mi];
        let pp_up = stored[0x66 + mi].min(3);
        let max_pp = base_pp.saturating_add((base_pp / 5).saturating_mul(pp_up));
        if cur_pp < max_pp {
            let next_pp = if full_pp {
                max_pp
            } else {
                cur_pp.saturating_add(pp_delta).min(max_pp)
            };
            if next_pp != cur_pp {
                stored[0x62 + mi] = next_pp;
                changed = true;
                if !all_moves {
                    break;
                }
            }
        }
    }
    if changed {
        let new_chk = pk6_checksum(&stored);
        stored[0x06..0x08].copy_from_slice(&new_chk.to_le_bytes());
        if was_encrypted {
            pk6_encrypt(&mut stored);
        }
        raw_slot[..SIZE_6STORED].copy_from_slice(&stored);
    }
    Ok(changed)
}

/// Replaces the held item (`0x0A..0x0C`) inside an active party `PK6` slot with valid encryption & checksum.
/// Returns `Some(previous_item_id)` on success, refusing Eggs or invalid slots.
pub fn patch_live_party_slot_held_item(raw_slot: &mut [u8], new_item: u16) -> Option<u16> {
    if raw_slot.len() < SIZE_6STORED || raw_slot[..SIZE_6STORED].iter().all(|&b| b == 0) {
        return None;
    }
    let was_encrypted = pk6_is_encrypted(&raw_slot[..SIZE_6STORED]);
    let mut stored = raw_slot[..SIZE_6STORED].to_vec();
    if was_encrypted {
        pk6_decrypt_if_needed(&mut stored);
    }
    let sanity = u16::from_le_bytes([stored[0x04], stored[0x05]]);
    let species = u16::from_le_bytes([stored[0x08], stored[0x09]]);
    let chk = u16::from_le_bytes([stored[0x06], stored[0x07]]);
    if sanity != 0 || species == 0 || species > 721 || chk != pk6_checksum(&stored) {
        return None;
    }
    let iv32 = u32::from_le_bytes([stored[0x74], stored[0x75], stored[0x76], stored[0x77]]);
    if ((iv32 >> 30) & 1) == 1 {
        return None;
    }
    let old_item = u16::from_le_bytes([stored[0x0A], stored[0x0B]]);
    if old_item == new_item {
        return Some(old_item);
    }
    stored[0x0A..0x0C].copy_from_slice(&new_item.to_le_bytes());
    let new_chk = pk6_checksum(&stored);
    stored[0x06..0x08].copy_from_slice(&new_chk.to_le_bytes());
    if was_encrypted {
        pk6_encrypt(&mut stored);
    }
    raw_slot[..SIZE_6STORED].copy_from_slice(&stored);
    Some(old_item)
}

/// Converts a 232-byte encrypted stored `PK6` into a full `0x174`-byte live RAM party slot.
pub fn build_live_party_slot_from_stored(
    stored_pk6: &[u8],
    base_stats: [u8; 6],
    growth: u8,
    out_slot: &mut [u8],
) -> Result<(), String> {
    if stored_pk6.len() < SIZE_6STORED {
        return Err("stored PK6 slice too small".to_owned());
    }
    if out_slot.len() < LIVE_PARTY_SLOT_LEN {
        return Err("target live party slot buffer too small".to_owned());
    }
    let mut plain = stored_pk6[..SIZE_6STORED].to_vec();
    let was_encrypted = pk6_is_encrypted(&plain);
    if was_encrypted {
        pk6_decrypt_if_needed(&mut plain);
    }
    let mon = parse_decrypted_stored(1, &plain)
        .ok_or_else(|| "invalid or corrupted stored PK6 checksum".to_owned())?;
    let pv = u32::from_le_bytes([plain[0], plain[1], plain[2], plain[3]]);
    let lv = if mon.is_egg {
        1
    } else {
        level_for_exp(growth, mon.exp)
    };
    let hp_max = calc_party_hp(mon.species, base_stats[0], mon.ivs[0], mon.evs[0], lv);
    let atk = nature_stat_mult(mon.nature, 0, calc_party_stat(base_stats[1], mon.ivs[1], mon.evs[1], lv));
    let def = nature_stat_mult(mon.nature, 1, calc_party_stat(base_stats[2], mon.ivs[2], mon.evs[2], lv));
    let spe = nature_stat_mult(mon.nature, 2, calc_party_stat(base_stats[3], mon.ivs[3], mon.evs[3], lv));
    let spa = nature_stat_mult(mon.nature, 3, calc_party_stat(base_stats[4], mon.ivs[4], mon.evs[4], lv));
    let spd = nature_stat_mult(mon.nature, 4, calc_party_stat(base_stats[5], mon.ivs[5], mon.evs[5], lv));

    let mut enc_tail = [0u8; LIVE_STATS_LEN];
    enc_tail[4] = lv;
    enc_tail[8..10].copy_from_slice(&hp_max.to_le_bytes());
    enc_tail[10..12].copy_from_slice(&hp_max.to_le_bytes());
    enc_tail[12..14].copy_from_slice(&atk.to_le_bytes());
    enc_tail[14..16].copy_from_slice(&def.to_le_bytes());
    enc_tail[16..18].copy_from_slice(&spe.to_le_bytes());
    enc_tail[18..20].copy_from_slice(&spa.to_le_bytes());
    enc_tail[20..22].copy_from_slice(&spd.to_le_bytes());
    crypt_array(&mut enc_tail, pv);

    if was_encrypted {
        out_slot[..SIZE_6STORED].copy_from_slice(&stored_pk6[..SIZE_6STORED]);
    } else {
        pk6_encrypt(&mut plain);
        out_slot[..SIZE_6STORED].copy_from_slice(&plain);
    }
    out_slot[SIZE_6STORED..LIVE_STATS_OFFSET].fill(0);
    out_slot[LIVE_STATS_OFFSET..LIVE_PARTY_SLOT_LEN].copy_from_slice(&enc_tail);
    Ok(())
}

/// Builds the exact encrypted empty-slot core (232B) and party-stats calc (28B) buffers
/// matching XY's `Pokemon::Clear` (`0x39bb18`) + `PokemonAccessor::Encrypt` (`0x1685f0`).
pub fn build_empty_live_party_buffers() -> ([u8; SIZE_6STORED], [u8; LIVE_STATS_LEN]) {
    let mut core = [0u8; SIZE_6STORED];
    pk6_encrypt(&mut core);
    let mut calc = [0u8; LIVE_STATS_LEN];
    crypt_array(&mut calc, 0);
    (core, calc)
}

/// Snapshot of a single move slot before temporarily borrowing a Kalos field move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BorrowedMoveBackup {
    pub pv: u32,
    pub species: u16,
    pub move_idx: usize,
    pub orig_move: u16,
    pub orig_pp: u8,
    pub orig_pp_up: u8,
    pub borrowed_move: u16,
}

/// Temporarily replaces `move_idx` (`0..4`) inside an active party `PK6` slot (preserving
/// personality value, encryption, checksum, and the `+0xE8..+0x174` stats tail). Rejects Eggs.
pub fn patch_live_party_slot_move(
    raw_slot: &mut [u8],
    move_idx: usize,
    new_move: u16,
    new_pp: u8,
) -> Option<BorrowedMoveBackup> {
    if raw_slot.len() < SIZE_6STORED || move_idx >= 4 || new_move == 0 || new_move > 621 {
        return None;
    }
    if raw_slot[..SIZE_6STORED].iter().all(|&b| b == 0) {
        return None;
    }
    let was_encrypted = pk6_is_encrypted(&raw_slot[..SIZE_6STORED]);
    let mut stored = raw_slot[..SIZE_6STORED].to_vec();
    if was_encrypted {
        pk6_decrypt_if_needed(&mut stored);
    }
    let sanity = u16::from_le_bytes([stored[0x04], stored[0x05]]);
    let species = u16::from_le_bytes([stored[0x08], stored[0x09]]);
    let chk = u16::from_le_bytes([stored[0x06], stored[0x07]]);
    if sanity != 0 || species == 0 || species > 721 || chk != pk6_checksum(&stored) {
        return None;
    }
    let iv32 = u32::from_le_bytes([stored[0x74], stored[0x75], stored[0x76], stored[0x77]]);
    if ((iv32 >> 30) & 1) == 1 {
        return None;
    }

    let pv = u32::from_le_bytes([stored[0x00], stored[0x01], stored[0x02], stored[0x03]]);
    let move_off = 0x5A + move_idx * 2;
    let pp_off = 0x62 + move_idx;
    let pp_up_off = 0x66 + move_idx;
    let orig_move = u16::from_le_bytes([stored[move_off], stored[move_off + 1]]);
    let orig_pp = stored[pp_off];
    let orig_pp_up = stored[pp_up_off];

    stored[move_off..move_off + 2].copy_from_slice(&new_move.to_le_bytes());
    stored[pp_off] = new_pp;
    stored[pp_up_off] = 0;

    let new_chk = pk6_checksum(&stored);
    stored[0x06..0x08].copy_from_slice(&new_chk.to_le_bytes());
    if was_encrypted {
        pk6_encrypt(&mut stored);
    }
    raw_slot[..SIZE_6STORED].copy_from_slice(&stored);
    Some(BorrowedMoveBackup {
        pv,
        species,
        move_idx,
        orig_move,
        orig_pp,
        orig_pp_up,
        borrowed_move: new_move,
    })
}

/// Restores a previously borrowed move slot in-place after verifying `pv` matches.
pub fn restore_live_party_slot_move(
    raw_slot: &mut [u8],
    backup: &BorrowedMoveBackup,
) -> bool {
    if raw_slot.len() < SIZE_6STORED || backup.move_idx >= 4 {
        return false;
    }
    if u32::from_le_bytes([raw_slot[0], raw_slot[1], raw_slot[2], raw_slot[3]]) != backup.pv {
        return false;
    }
    let was_encrypted = pk6_is_encrypted(&raw_slot[..SIZE_6STORED]);
    let mut stored = raw_slot[..SIZE_6STORED].to_vec();
    if was_encrypted {
        pk6_decrypt_if_needed(&mut stored);
    }
    let sanity = u16::from_le_bytes([stored[0x04], stored[0x05]]);
    let species = u16::from_le_bytes([stored[0x08], stored[0x09]]);
    let chk = u16::from_le_bytes([stored[0x06], stored[0x07]]);
    if sanity != 0 || species == 0 || species > 721 || chk != pk6_checksum(&stored) {
        return false;
    }
    let move_off = 0x5A + backup.move_idx * 2;
    let pp_off = 0x62 + backup.move_idx;
    let pp_up_off = 0x66 + backup.move_idx;
    stored[move_off..move_off + 2].copy_from_slice(&backup.orig_move.to_le_bytes());
    stored[pp_off] = backup.orig_pp;
    stored[pp_up_off] = backup.orig_pp_up;

    let new_chk = pk6_checksum(&stored);
    stored[0x06..0x08].copy_from_slice(&new_chk.to_le_bytes());
    if was_encrypted {
        pk6_encrypt(&mut stored);
    }
    raw_slot[..SIZE_6STORED].copy_from_slice(&stored);
    true
}

pub fn pk6_checksum(data: &[u8]) -> u16 {
    let mut sum: u16 = 0;
    for chunk in data[8..SIZE_6STORED].chunks_exact(2) {
        sum = sum.wrapping_add(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    sum
}

pub(crate) fn read_utf16_string(slice: &[u8]) -> String {
    let mut units = Vec::with_capacity(slice.len() / 2);
    for ch in slice.chunks_exact(2) {
        let u = u16::from_le_bytes([ch[0], ch[1]]);
        if u == 0 || u == 0xFFFF {
            break;
        }
        let mapped = match u {
            0xE07F => 0x0020,
            0xE08D => 0x2026,
            0xE08E => 0x2642,
            0xE08F => 0x2640,
            other => other,
        };
        units.push(mapped);
    }
    String::from_utf16_lossy(&units).trim().to_owned()
}

#[derive(Debug, Clone, Serialize)]
pub struct PartyMonSummary {
    pub slot: usize,
    pub species: u16,
    pub form: u8,
    pub gender: u8,
    pub friendship: u8,
    pub affection: u8,
    pub fullness: u8,
    pub enjoyment: u8,
    pub tid: u16,
    pub ot_name: String,
    pub ribbon_count: u8,
    pub nickname: String,
    pub level: u8,
    pub exp: u32,
    pub hp: u16,
    pub hp_max: u16,
    pub held_item: u16,
    pub ability: u8,
    pub nature: u8,
    pub moves: [u16; 4],
    pub ivs: [u8; 6],
    pub evs: [u8; 6],
    pub is_shiny: bool,
    pub is_egg: bool,
    pub egg_cycles: u8,
    pub egg_steps: u32,
    pub egg_steps_flame: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DaycareSlotSummary {
    pub slot: usize,
    pub occupied: bool,
    pub exp_gained: u32,
    pub species: u16,
    pub nickname: String,
    pub is_shiny: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PouchCount {
    pub name: &'static str,
    pub used: usize,
    pub capacity: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveSummary {
    pub valid: bool,
    pub invalid_blocks: usize,
    pub game_version: u8,
    pub ot_name: String,
    pub tid: u16,
    pub gender: u8,
    pub played_hours: u16,
    pub played_minutes: u8,
    pub played_seconds: u8,
    pub money: u32,
    pub badges: u8,
    pub bp: u16,
    pub repel_steps: u8,
    pub current_zone: u16,
    pub current_box: u8,
    pub party: Vec<PartyMonSummary>,
    pub daycare: [DaycareSlotSummary; 2],
    pub egg_available: bool,
    pub caught_ids: Vec<u16>,
    pub seen_ids: Vec<u16>,
    pub box_occupied: usize,
    pub box_capacity: usize,
    pub bag_pouches: Vec<PouchCount>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SortReport {
    pub ok: bool,
    pub message: String,
    pub moved_or_total: usize,
}

pub(crate) fn parse_pk6_summary(slot: usize, raw_slice: &[u8], is_party: bool) -> Option<PartyMonSummary> {
    let min_len = if is_party { SIZE_6PARTY } else { SIZE_6STORED };
    if raw_slice.len() < min_len {
        return None;
    }
    if raw_slice[..SIZE_6STORED].iter().all(|&b| b == 0) {
        return None;
    }
    let mut buf = raw_slice[..min_len].to_vec();
    pk6_decrypt_if_needed(&mut buf);
    let sanity = u16::from_le_bytes([buf[0x04], buf[0x05]]);
    let species = u16::from_le_bytes([buf[0x08], buf[0x09]]);
    if sanity != 0 || species == 0 || species > 721 {
        return None;
    }
    let chk = u16::from_le_bytes([buf[0x06], buf[0x07]]);
    if chk != pk6_checksum(&buf) {
        return None;
    }

    let held_item = u16::from_le_bytes([buf[0x0A], buf[0x0B]]);
    let tid = u16::from_le_bytes([buf[0x0C], buf[0x0D]]);
    let sid = u16::from_le_bytes([buf[0x0E], buf[0x0F]]);
    let exp = u32::from_le_bytes([buf[0x10], buf[0x11], buf[0x12], buf[0x13]]);
    let ability = buf[0x14];
    let pid = u32::from_le_bytes([buf[0x18], buf[0x19], buf[0x1A], buf[0x1B]]);
    let tsv = (tid ^ sid) >> 4;
    let psv = (((pid >> 16) as u16) ^ (pid as u16)) >> 4;
    let is_shiny = tsv == psv;
    let nature = buf[0x1C];
    let gender = (buf[0x1D] >> 1) & 0x03;
    let form = buf[0x1D] >> 3;
    let evs = [buf[0x1E], buf[0x1F], buf[0x20], buf[0x21], buf[0x22], buf[0x23]];
    let nickname = read_utf16_string(&buf[0x40..0x5A]);
    let moves = [
        u16::from_le_bytes([buf[0x5A], buf[0x5B]]),
        u16::from_le_bytes([buf[0x5C], buf[0x5D]]),
        u16::from_le_bytes([buf[0x5E], buf[0x5F]]),
        u16::from_le_bytes([buf[0x60], buf[0x61]]),
    ];
    let iv32 = u32::from_le_bytes([buf[0x74], buf[0x75], buf[0x76], buf[0x77]]);
    let ivs = [
        (iv32 & 0x1F) as u8,
        ((iv32 >> 5) & 0x1F) as u8,
        ((iv32 >> 10) & 0x1F) as u8,
        ((iv32 >> 15) & 0x1F) as u8,
        ((iv32 >> 20) & 0x1F) as u8,
        ((iv32 >> 25) & 0x1F) as u8,
    ];
    let is_egg = ((iv32 >> 30) & 1) == 1;
    let handler = buf[0x93];
    let ot_name = read_utf16_string(&buf[0xB0..0xCA]);
    let ribbon_count: u8 = buf[0x30..0x36].iter().map(|b| b.count_ones() as u8).sum();
    let friendship_or_cycles = if handler == 0 { buf[0xCA] } else { buf[0xA2] };
    let affection = if is_egg { 0 } else if handler == 0 { buf[0xCB] } else { buf[0xA3] };
    let fullness = if is_egg { 0 } else { buf[0xAE] };
    let enjoyment = if is_egg { 0 } else { buf[0xAF] };
    let egg_cycles = if is_egg { friendship_or_cycles } else { 0 };
    let friendship = if is_egg { 0 } else { friendship_or_cycles };
    let egg_steps = (egg_cycles as u32) * 256;
    let egg_steps_flame = (egg_cycles as u32) * 128;

    let (level, hp, hp_max) = if is_party {
        (
            buf[0xEC],
            u16::from_le_bytes([buf[0xF0], buf[0xF1]]),
            u16::from_le_bytes([buf[0xF2], buf[0xF3]]),
        )
    } else {
        (0, 0, 0)
    };

    Some(PartyMonSummary {
        slot,
        species,
        form,
        gender,
        friendship,
        affection,
        fullness,
        enjoyment,
        tid,
        ot_name,
        ribbon_count,
        nickname,
        level,
        exp,
        hp,
        hp_max,
        held_item,
        ability,
        nature,
        moves,
        ivs,
        evs,
        is_shiny,
        is_egg,
        egg_cycles,
        egg_steps,
        egg_steps_flame,
    })
}

pub fn inspect_save(raw: &[u8]) -> Result<SaveSummary, String> {
    if raw.len() != SAV6XY_SIZE {
        return Err(format!(
            "expected {SAV6XY_SIZE} byte Gen 6 main save, got {} bytes",
            raw.len()
        ));
    }

    let invalid_blocks = count_invalid_blocks(raw);
    let tid = u16::from_le_bytes([raw[MY_STATUS_OFFSET], raw[MY_STATUS_OFFSET + 1]]);
    let game_version = raw[MY_STATUS_OFFSET + 4];
    let gender = raw[MY_STATUS_OFFSET + 5];
    let ot_name = read_utf16_string(&raw[MY_STATUS_OFFSET + 0x48..MY_STATUS_OFFSET + 0x62]);

    let played_hours = u16::from_le_bytes([raw[PLAY_TIME_OFFSET], raw[PLAY_TIME_OFFSET + 1]]);
    let played_minutes = raw[PLAY_TIME_OFFSET + 2];
    let played_seconds = raw[PLAY_TIME_OFFSET + 3];

    let money = u32::from_le_bytes([
        raw[MISC_OFFSET + 8],
        raw[MISC_OFFSET + 9],
        raw[MISC_OFFSET + 10],
        raw[MISC_OFFSET + 11],
    ]);
    let badges = (raw[MISC_OFFSET + 0x0C].count_ones()) as u8;
    let bp = u16::from_le_bytes([raw[MISC_OFFSET + 0x3C], raw[MISC_OFFSET + 0x3D]]);
    let repel_steps = raw[ENCOUNT_OFFSET + 2];
    let current_zone = u16::from_le_bytes([raw[SITUATION_OFFSET + 2], raw[SITUATION_OFFSET + 3]]);
    let current_box = raw[BOX_LAYOUT_OFFSET + 0x43F].min(30);

    // Zukan6 caught (Owned=0x08 + Foreign=0x368, len 0x60 each) & seen (4x 0x60 starting at 0x68),
    // plus unioning any non-egg Pokémon currently held in Party or PC Boxes.
    let mut caught_flags = [false; 722];
    let mut seen_flags = [false; 722];
    for sp in 1..=721usize {
        let bit_idx = sp - 1;
        let byte_i = bit_idx >> 3;
        let mask = 1u8 << (bit_idx & 7);
        let owned = (raw[ZUKAN_OFFSET + ZUKAN_OWNED_OFF + byte_i] & mask) != 0;
        let foreign = (raw[ZUKAN_OFFSET + ZUKAN_FOREIGN_OFF + byte_i] & mask) != 0;
        if owned || foreign {
            caught_flags[sp] = true;
            seen_flags[sp] = true;
        }
        if !seen_flags[sp] {
            for region in 0..4usize {
                let off = ZUKAN_OFFSET + ZUKAN_SEEN_OFF + region * 0x60 + byte_i;
                if (raw[off] & mask) != 0 {
                    seen_flags[sp] = true;
                    break;
                }
            }
        }
    }

    let party_count = (raw[PARTY_OFFSET + 6 * SIZE_6PARTY] as usize).min(6);
    let mut party = Vec::with_capacity(party_count);
    for slot in 0..party_count {
        let start = PARTY_OFFSET + slot * SIZE_6PARTY;
        if let Some(mon) = parse_pk6_summary(slot + 1, &raw[start..start + SIZE_6PARTY], true) {
            if !mon.is_egg && (1..=721).contains(&mon.species) {
                caught_flags[mon.species as usize] = true;
                seen_flags[mon.species as usize] = true;
            }
            party.push(mon);
        }
    }

    let parse_dc = |slot: usize| -> DaycareSlotSummary {
        let off = DAYCARE_OFFSET + slot * 0xF0;
        let occupied = raw[off] == 1;
        let exp_gained = u32::from_le_bytes([raw[off + 4], raw[off + 5], raw[off + 6], raw[off + 7]]);
        if occupied {
            if let Some(m) = parse_pk6_summary(slot + 1, &raw[off + 8..off + 8 + SIZE_6STORED], false) {
                return DaycareSlotSummary {
                    slot: slot + 1,
                    occupied: true,
                    exp_gained,
                    species: m.species,
                    nickname: m.nickname,
                    is_shiny: m.is_shiny,
                };
            }
        }
        DaycareSlotSummary {
            slot: slot + 1,
            occupied,
            exp_gained,
            species: 0,
            nickname: String::new(),
            is_shiny: false,
        }
    };
    let daycare = [parse_dc(0), parse_dc(1)];
    let egg_available = raw[DAYCARE_OFFSET + 0x1E0] == 1;

    let mut box_occupied = 0usize;
    for slot in 0..TOTAL_BOX_SLOTS {
        let start = BOX_OFFSET + slot * SIZE_6STORED;
        if let Some(mon) = parse_pk6_summary(slot, &raw[start..start + SIZE_6STORED], false) {
            box_occupied += 1;
            if !mon.is_egg && (1..=721).contains(&mon.species) {
                caught_flags[mon.species as usize] = true;
                seen_flags[mon.species as usize] = true;
            }
        }
    }
    let caught_ids: Vec<u16> = (1..=721u16)
        .filter(|&sp| caught_flags[sp as usize])
        .collect();
    let seen_ids: Vec<u16> = (1..=721u16)
        .filter(|&sp| seen_flags[sp as usize])
        .collect();

    let mut bag_pouches = Vec::with_capacity(POUCHES.len());
    for &(name, p_off, cap) in &POUCHES {
        let mut used = 0usize;
        for i in 0..cap {
            let e_off = MY_ITEM_OFFSET + p_off + i * 4;
            let id = u16::from_le_bytes([raw[e_off], raw[e_off + 1]]);
            let count = u16::from_le_bytes([raw[e_off + 2], raw[e_off + 3]]);
            if id != 0 && count != 0 {
                used += 1;
            }
        }
        bag_pouches.push(PouchCount {
            name,
            used,
            capacity: cap,
        });
    }

    Ok(SaveSummary {
        valid: invalid_blocks == 0,
        invalid_blocks,
        game_version,
        ot_name,
        tid,
        gender,
        played_hours,
        played_minutes,
        played_seconds,
        money,
        badges,
        bp,
        repel_steps,
        current_zone,
        current_box,
        party,
        daycare,
        egg_available,
        caught_ids,
        seen_ids,
        box_occupied,
        box_capacity: TOTAL_BOX_SLOTS,
        bag_pouches,
    })
}

/// Losslessly compacts and sorts all 31 PC Boxes (`mode`: 0=NationalDex, 1=EXP Desc, 2=Shiny First, 3=Compact).
/// Preserves every occupied 232-byte encrypted PK6 verbatim and updates Block 53 CRC-16-CCITT.
pub fn sort_pc_boxes(raw: &mut [u8], mode: u8) -> Result<SortReport, String> {
    if raw.len() != SAV6XY_SIZE {
        return Err("invalid Gen 6 save size".to_owned());
    }

    #[derive(Clone)]
    struct BoxSlot {
        raw_pk6: [u8; SIZE_6STORED],
        species: u16,
        form: u8,
        exp: u32,
        is_shiny: bool,
        is_egg: bool,
        orig_idx: usize,
    }

    let mut entries = Vec::new();
    for idx in 0..TOTAL_BOX_SLOTS {
        let start = BOX_OFFSET + idx * SIZE_6STORED;
        let slice = &raw[start..start + SIZE_6STORED];
        if slice.iter().all(|&b| b == 0) {
            continue;
        }
        let mut tmp = [0u8; SIZE_6STORED];
        tmp.copy_from_slice(slice);
        pk6_decrypt_if_needed(&mut tmp);
        let sanity = u16::from_le_bytes([tmp[0x04], tmp[0x05]]);
        let species = u16::from_le_bytes([tmp[0x08], tmp[0x09]]);
        let chk = u16::from_le_bytes([tmp[0x06], tmp[0x07]]);
        if sanity != 0 || species == 0 || species > 721 || chk != pk6_checksum(&tmp) {
            return Err(format!("aborted Box sort: slot {idx} failed PK6 integrity check"));
        }
        let tid = u16::from_le_bytes([tmp[0x0C], tmp[0x0D]]);
        let sid = u16::from_le_bytes([tmp[0x0E], tmp[0x0F]]);
        let exp = u32::from_le_bytes([tmp[0x10], tmp[0x11], tmp[0x12], tmp[0x13]]);
        let pid = u32::from_le_bytes([tmp[0x18], tmp[0x19], tmp[0x1A], tmp[0x1B]]);
        let form = tmp[0x1D] >> 3;
        let iv32 = u32::from_le_bytes([tmp[0x74], tmp[0x75], tmp[0x76], tmp[0x77]]);
        let is_egg = ((iv32 >> 30) & 1) == 1;
        let is_shiny = ((tid ^ sid) >> 4) == ((((pid >> 16) as u16) ^ (pid as u16)) >> 4);

        let mut verbatim = [0u8; SIZE_6STORED];
        verbatim.copy_from_slice(slice);
        entries.push(BoxSlot {
            raw_pk6: verbatim,
            species,
            form,
            exp,
            is_shiny,
            is_egg,
            orig_idx: idx,
        });
    }

    match mode {
        0 => entries.sort_by_key(|e| (e.is_egg, e.species, e.form, std::cmp::Reverse(e.exp), e.orig_idx)),
        1 => entries.sort_by_key(|e| (e.is_egg, std::cmp::Reverse(e.exp), e.species, e.orig_idx)),
        2 => entries.sort_by_key(|e| (!e.is_shiny, e.is_egg, e.species, std::cmp::Reverse(e.exp), e.orig_idx)),
        _ => {} // compact only
    }

    let total = entries.len();
    for i in 0..TOTAL_BOX_SLOTS {
        let start = BOX_OFFSET + i * SIZE_6STORED;
        if let Some(entry) = entries.get(i) {
            raw[start..start + SIZE_6STORED].copy_from_slice(&entry.raw_pk6);
        } else {
            raw[start..start + SIZE_6STORED].fill(0);
        }
    }
    debug_assert_eq!(BOX_LEN, TOTAL_BOX_SLOTS * SIZE_6STORED);
    update_block_checksum(raw, 53)?;

    let label = match mode {
        0 => "National Dex",
        1 => "EXP ↓",
        2 => "Shiny First",
        _ => "Compact",
    };
    Ok(SortReport {
        ok: true,
        message: format!("Sorted {total} Box Pokémon ({label}) & updated Block 53 CRC."),
        moved_or_total: total,
    })
}

/// Losslessly compacts and sorts all 5 Gen 6 Bag pouches (`mode`: 0=ItemID Asc, 1=Quantity Desc, 2=Compact).
/// Updates Block 1 CRC-16-CCITT atomically.
pub fn sort_bag(raw: &mut [u8], mode: u8) -> Result<SortReport, String> {
    if raw.len() != SAV6XY_SIZE {
        return Err("invalid Gen 6 save size".to_owned());
    }

    let mut total_items = 0usize;
    for &(_name, p_off, cap) in &POUCHES {
        let mut items: Vec<(u16, u16, usize)> = Vec::new();
        for i in 0..cap {
            let off = MY_ITEM_OFFSET + p_off + i * 4;
            let id = u16::from_le_bytes([raw[off], raw[off + 1]]);
            let count = u16::from_le_bytes([raw[off + 2], raw[off + 3]]);
            if id != 0 && count != 0 {
                items.push((id, count, i));
            }
        }
        match mode {
            0 => items.sort_by_key(|&(id, _cnt, idx)| (id, idx)),
            1 => items.sort_by_key(|&(id, cnt, idx)| (std::cmp::Reverse(cnt), id, idx)),
            _ => {}
        }
        total_items += items.len();
        for i in 0..cap {
            let off = MY_ITEM_OFFSET + p_off + i * 4;
            if let Some(&(id, cnt, _)) = items.get(i) {
                raw[off..off + 2].copy_from_slice(&id.to_le_bytes());
                raw[off + 2..off + 4].copy_from_slice(&cnt.to_le_bytes());
            } else {
                raw[off..off + 4].fill(0);
            }
        }
    }
    let _ = MY_ITEM_LEN;
    update_block_checksum(raw, 1)?;

    let label = match mode {
        0 => "Item ID",
        1 => "Quantity ↓",
        _ => "Compact",
    };
    Ok(SortReport {
        ok: true,
        message: format!("Sorted {total_items} Bag stacks across 5 pouches ({label}) & updated Block 1 CRC."),
        moved_or_total: total_items,
    })
}

const ALL_XY_MEGA_STONES: [u16; 28] = [
    656, 657, 658, 659, 660, 661, 662, 663, 664, 665, 666, 667, 668, 669, 670, 671, 672, 673, 674,
    675, 676, 677, 678, 679, 680, 681, 682, 683,
];
const X_EXCLUSIVE_MEGA_TARGET: [u16; 6] = [663, 666, 667, 678, 680, 664]; // Y exclusives + Blazikenite
const Y_EXCLUSIVE_MEGA_TARGET: [u16; 6] = [660, 662, 669, 671, 682, 664]; // X exclusives + Blazikenite

/// Grants missing Gen 6 Mega Stones (`656..=683`) into an XY Items pouch slice (4 bytes per slot).
/// Returns the number of newly added Mega Stones.
pub fn grant_mega_stones_in_pouch(
    pouch: &mut [u8],
    slots: usize,
    is_pokemon_y: Option<bool>,
    include_all: bool,
) -> Result<usize, String> {
    if pouch.len() < slots * 4 {
        return Err("Items pouch buffer truncated".to_owned());
    }
    let desired: &[u16] = if include_all {
        &ALL_XY_MEGA_STONES
    } else if is_pokemon_y == Some(true) {
        &Y_EXCLUSIVE_MEGA_TARGET
    } else if is_pokemon_y == Some(false) {
        &X_EXCLUSIVE_MEGA_TARGET
    } else {
        &ALL_XY_MEGA_STONES
    };

    let mut owned = std::collections::HashSet::with_capacity(64);
    for i in 0..slots {
        let off = i * 4;
        let id = u16::from_le_bytes([pouch[off], pouch[off + 1]]);
        let qty = u16::from_le_bytes([pouch[off + 2], pouch[off + 3]]);
        if id > 750 || qty > 999 {
            return Err("Items pouch is not initialized yet".to_owned());
        }
        if id != 0 && qty > 0 {
            owned.insert(id);
        }
    }

    let mut added = 0usize;
    for &stone_id in desired {
        if owned.contains(&stone_id) {
            continue;
        }
        let Some(empty_idx) = (0..slots).find(|&i| {
            let off = i * 4;
            u16::from_le_bytes([pouch[off], pouch[off + 1]]) == 0
                && u16::from_le_bytes([pouch[off + 2], pouch[off + 3]]) == 0
        }) else {
            break;
        };
        let off = empty_idx * 4;
        pouch[off..off + 2].copy_from_slice(&stone_id.to_le_bytes());
        pouch[off + 2..off + 4].copy_from_slice(&1u16.to_le_bytes());
        owned.insert(stone_id);
        added += 1;
    }
    Ok(added)
}

/// Grants missing Gen 6 Mega Stones in `SAV6XY` Block 1 (`MyItem`) and updates its CRC-16-CCITT.
pub fn grant_mega_stones_in_save(
    raw: &mut [u8],
    is_pokemon_y: Option<bool>,
    include_all: bool,
) -> Result<usize, String> {
    if raw.len() != SAV6XY_SIZE {
        return Err("invalid Gen 6 save size".to_owned());
    }
    let (_, items_off, items_cap) = POUCHES[0];
    let byte_start = MY_ITEM_OFFSET + items_off;
    let byte_end = byte_start + items_cap * 4;
    let detected_y = is_pokemon_y.or_else(|| match raw[MY_STATUS_OFFSET + 0x04] {
        24 => Some(false),
        25 => Some(true),
        _ => None,
    });
    let added = grant_mega_stones_in_pouch(
        &mut raw[byte_start..byte_end],
        items_cap,
        detected_y,
        include_all,
    )?;
    if added > 0 {
        update_block_checksum(raw, 1)?;
    }
    Ok(added)
}

/// Extracts `(species, gender, is_shiny, origin_version)` from a valid non-Egg `PK6` record.
pub(crate) fn inspect_pk6_for_zukan(raw_slot: &[u8]) -> Option<(u16, u8, bool, u8)> {
    if raw_slot.len() < SIZE_6STORED || raw_slot[..8].iter().all(|&b| b == 0) {
        return None;
    }
    let mut buf = raw_slot[..SIZE_6STORED].to_vec();
    if pk6_is_encrypted(&buf) {
        pk6_decrypt_if_needed(&mut buf);
    }
    let sanity = u16::from_le_bytes([buf[0x04], buf[0x05]]);
    let species = u16::from_le_bytes([buf[0x08], buf[0x09]]);
    let chk = u16::from_le_bytes([buf[0x06], buf[0x07]]);
    if sanity != 0 || species == 0 || species > 721 || chk != pk6_checksum(&buf) {
        return None;
    }
    let iv32 = u32::from_le_bytes([buf[0x74], buf[0x75], buf[0x76], buf[0x77]]);
    if ((iv32 >> 30) & 1) == 1 {
        return None;
    }
    let tid = u16::from_le_bytes([buf[0x0C], buf[0x0D]]);
    let sid = u16::from_le_bytes([buf[0x0E], buf[0x0F]]);
    let pid = u32::from_le_bytes([buf[0x18], buf[0x19], buf[0x1A], buf[0x1B]]);
    let is_shiny = ((tid ^ sid) >> 4) == ((((pid >> 16) as u16) ^ (pid as u16)) >> 4);
    let gender = (buf[0x1D] >> 1) & 0x03;
    let origin_version = buf[0xDF];
    Some((species, gender, is_shiny, origin_version))
}

/// Registers every valid non-Egg Party and PC Box Pokémon into `ZukanData` (Owned, Foreign if
/// Gen 3-5 origin, Seen, and Displayed) so imported/transferred Pokémon appear as Caught in the
/// native 3DS Pokédex as well, updating Block 20 CRC-16-CCITT.
pub fn sync_pc_and_party_to_zukan(raw: &mut [u8]) -> Result<usize, String> {
    if raw.len() != SAV6XY_SIZE {
        return Err("invalid Gen 6 save size".to_owned());
    }
    let mut mons = Vec::new();
    let party_count = (raw[PARTY_OFFSET + 6 * SIZE_6PARTY] as usize).min(6);
    for slot in 0..party_count {
        let start = PARTY_OFFSET + slot * SIZE_6PARTY;
        if let Some(info) = inspect_pk6_for_zukan(&raw[start..start + SIZE_6STORED]) {
            mons.push(info);
        }
    }
    for slot in 0..TOTAL_BOX_SLOTS {
        let start = BOX_OFFSET + slot * SIZE_6STORED;
        if let Some(info) = inspect_pk6_for_zukan(&raw[start..start + SIZE_6STORED]) {
            mons.push(info);
        }
    }

    let mut newly_caught = 0usize;
    let mut changed = false;
    for (species, gender, is_shiny, origin_version) in mons {
        let bit_idx = (species - 1) as usize;
        let byte_i = bit_idx >> 3;
        let mask = 1u8 << (bit_idx & 7);

        let owned_off = ZUKAN_OFFSET + ZUKAN_OWNED_OFF + byte_i;
        if (raw[owned_off] & mask) == 0 {
            raw[owned_off] |= mask;
            newly_caught += 1;
            changed = true;
        }
        if origin_version > 0 && origin_version < 24 {
            let foreign_off = ZUKAN_OFFSET + ZUKAN_FOREIGN_OFF + byte_i;
            if (raw[foreign_off] & mask) == 0 {
                raw[foreign_off] |= mask;
                changed = true;
            }
        }
        let region = (if is_shiny { 2 } else { 0 }) + (if gender == 1 { 1 } else { 0 });
        let already_seen = (0..4usize).any(|r| {
            (raw[ZUKAN_OFFSET + ZUKAN_SEEN_OFF + r * 0x60 + byte_i] & mask) != 0
        });
        if !already_seen {
            raw[ZUKAN_OFFSET + ZUKAN_SEEN_OFF + region * 0x60 + byte_i] |= mask;
            changed = true;
        }
        let already_disp = (0..4usize).any(|r| {
            (raw[ZUKAN_OFFSET + ZUKAN_DISPLAYED_OFF + r * 0x60 + byte_i] & mask) != 0
        });
        if !already_disp {
            raw[ZUKAN_OFFSET + ZUKAN_DISPLAYED_OFF + region * 0x60 + byte_i] |= mask;
            changed = true;
        }
    }
    if changed {
        update_block_checksum(raw, 20)?;
    }
    Ok(newly_caught)
}

/// Unlocks 3rd Pokémon slots & visited status (`0x3D`) for populated Friend Safari slots in Block 45
/// (`0x1E800`, 100 × 21 bytes) and seeds offline multi-type Safari keys if fewer than 18 exist.
pub fn unlock_friend_safari_slots_in_save(raw: &mut [u8]) -> Result<usize, String> {
    if raw.len() != SAV6XY_SIZE {
        return Err("invalid Gen 6 save size".to_owned());
    }
    let (fs_off, fs_len) = BLOCKS_XY[45];
    let slot_count = fs_len / 21;
    let mut updated = 0usize;
    let mut active = 0usize;
    for i in 0..slot_count {
        let base = fs_off + i * 21;
        let slot = &mut raw[base..base + 21];
        if slot[0..8].iter().any(|&b| b != 0) {
            active += 1;
            if slot[0x14] != 0x3D {
                slot[0x14] = 0x3D;
                updated += 1;
            }
        }
    }
    if active < 18 {
        let mut idx = 0usize;
        for seed in 1u64..=36 {
            while idx < slot_count && raw[fs_off + idx * 21..fs_off + idx * 21 + 8].iter().any(|&b| b != 0) {
                idx += 1;
            }
            if idx >= slot_count || active >= 18 {
                break;
            }
            let base = fs_off + idx * 21;
            let key = 0x0001_0000_0000_0000u64 | seed.wrapping_mul(0x9E37_79B1);
            raw[base..base + 8].copy_from_slice(&key.to_le_bytes());
            raw[base + 8..base + 20].fill(0);
            raw[base + 0x14] = 0x3D;
            active += 1;
            updated += 1;
            idx += 1;
        }
    }
    if updated > 0 {
        update_block_checksum(raw, 45)?;
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pk6(species: u16, exp: u32, tid: u16, pid: u32, egg_cycles: Option<u8>) -> Vec<u8> {
        let mut p = vec![0u8; SIZE_6STORED];
        // Non-zero EncryptionConstant so every shuffle permutation is tested
        let ec = 0x1234_5678u32.wrapping_add(species as u32 * 0x2000);
        p[0..4].copy_from_slice(&ec.to_le_bytes());
        p[0x08..0x0A].copy_from_slice(&species.to_le_bytes());
        p[0x0C..0x0E].copy_from_slice(&tid.to_le_bytes());
        p[0x10..0x14].copy_from_slice(&exp.to_le_bytes());
        p[0x18..0x1C].copy_from_slice(&pid.to_le_bytes());
        if let Some(cyc) = egg_cycles {
            let iv32 = (1u32 << 30) | 31; // IsEgg = true
            p[0x74..0x78].copy_from_slice(&iv32.to_le_bytes());
            p[0xCA] = cyc;
        }
        let nick: Vec<u16> = "Test".encode_utf16().collect();
        for (i, u) in nick.into_iter().enumerate() {
            p[0x40 + i * 2..0x42 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        let chk = pk6_checksum(&p);
        p[0x06..0x08].copy_from_slice(&chk.to_le_bytes());
        pk6_encrypt(&mut p);
        p
    }

    #[test]
    fn crc16_ccitt_matches_standard_vector() {
        assert_eq!(crc16_ccitt(b"123456789"), 0x29B1);
    }

    #[test]
    fn pk6_crypto_roundtrips_and_sorts_boxes_and_bag_losslessly() {
        let mut raw = vec![0u8; SAV6XY_SIZE];
        // Initialize all block CRCs
        for id in 0..BLOCKS_XY.len() {
            update_block_checksum(&mut raw, id).unwrap();
        }
        assert_eq!(count_invalid_blocks(&raw), 0);

        // Put Bulbasaur (#1, shiny!) in slot 5 and Charmander (#4) in slot 1
        let tid = 0x1234u16;
        let shiny_pid = 0x1234_0000u32; // TSV == PSV == 0x123
        let pk_bulba = make_pk6(1, 500, tid, shiny_pid, None);
        let pk_char = make_pk6(4, 1500, tid, 0xFFFF_0000, None);
        raw[BOX_OFFSET + 5 * SIZE_6STORED..BOX_OFFSET + 6 * SIZE_6STORED].copy_from_slice(&pk_bulba);
        raw[BOX_OFFSET + 1 * SIZE_6STORED..BOX_OFFSET + 2 * SIZE_6STORED].copy_from_slice(&pk_char);

        // Egg in party slot 0
        let mut egg = make_pk6(133, 0, tid, 1, Some(10));
        egg.resize(SIZE_6PARTY, 0);
        raw[PARTY_OFFSET + 6 * SIZE_6PARTY] = 1;
        raw[PARTY_OFFSET..PARTY_OFFSET + SIZE_6PARTY].copy_from_slice(&egg);

        // Items in Bag
        raw[MY_ITEM_OFFSET + 8..MY_ITEM_OFFSET + 10].copy_from_slice(&4u16.to_le_bytes());
        raw[MY_ITEM_OFFSET + 10..MY_ITEM_OFFSET + 12].copy_from_slice(&5u16.to_le_bytes());
        raw[MY_ITEM_OFFSET..MY_ITEM_OFFSET + 2].copy_from_slice(&17u16.to_le_bytes());
        raw[MY_ITEM_OFFSET + 2..MY_ITEM_OFFSET + 4].copy_from_slice(&12u16.to_le_bytes());

        // Set Situation zone M=105 & Zukan caught/seen for Bulbasaur (1) and seen-only Fennekin (653)
        raw[SITUATION_OFFSET + 2..SITUATION_OFFSET + 4].copy_from_slice(&105u16.to_le_bytes());
        raw[ZUKAN_OFFSET + 0x08] |= 1 << 0; // species 1 caught
        raw[ZUKAN_OFFSET + 0x68] |= 1 << 0; // species 1 seen
        raw[ZUKAN_OFFSET + 0x68 + 0x60 + ((653 - 1) >> 3)] |= 1 << ((653 - 1) & 7); // species 653 seen female

        for id in 0..BLOCKS_XY.len() {
            update_block_checksum(&mut raw, id).unwrap();
        }

        let sum = inspect_save(&raw).unwrap();
        assert!(sum.valid);
        assert_eq!(sum.current_zone, 105);
        assert_eq!(sum.caught_ids, vec![1, 4]);
        assert_eq!(sum.seen_ids, vec![1, 4, 653]);
        assert_eq!(sum.box_occupied, 2);
        assert_eq!(sum.party.len(), 1);
        assert!(sum.party[0].is_egg);
        assert_eq!(sum.party[0].egg_cycles, 10);
        assert_eq!(sum.party[0].egg_steps, 2560);

        // Sort boxes by EXP desc -> Charmander slot 0, Bulbasaur slot 1
        let r = sort_pc_boxes(&mut raw, 1).unwrap();
        assert_eq!(r.moved_or_total, 2);
        assert_eq!(count_invalid_blocks(&raw), 0);
        assert_eq!(&raw[BOX_OFFSET..BOX_OFFSET + SIZE_6STORED], pk_char.as_slice());
        assert_eq!(
            &raw[BOX_OFFSET + SIZE_6STORED..BOX_OFFSET + 2 * SIZE_6STORED],
            pk_bulba.as_slice()
        );

        // Sort bag by ID asc -> item 4 moves before item 17
        let rb = sort_bag(&mut raw, 0).unwrap();
        assert_eq!(rb.moved_or_total, 2);
        assert_eq!(count_invalid_blocks(&raw), 0);
        assert_eq!(u16::from_le_bytes([raw[MY_ITEM_OFFSET], raw[MY_ITEM_OFFSET + 1]]), 4);
        assert_eq!(u16::from_le_bytes([raw[MY_ITEM_OFFSET + 4], raw[MY_ITEM_OFFSET + 5]]), 17);
    }

    #[test]
    fn clamp_party_pk6_exp_clamps_overcap_and_preserves_checksum() {
        let mut party = make_pk6(653, 5000, 0x1122, 0x3344_5566, None);
        party.resize(SIZE_6PARTY, 0);
        // Set party level 15 & HP 30/30 before encrypting
        let mut plain = party.clone();
        pk6_decrypt_if_needed(&mut plain);
        plain[0xEC] = 15;
        plain[0xF0..0xF2].copy_from_slice(&30u16.to_le_bytes());
        plain[0xF2..0xF4].copy_from_slice(&30u16.to_le_bytes());
        pk6_encrypt(&mut plain);

        assert!(!clamp_party_pk6_exp(&mut plain, 5000, 15));
        assert!(clamp_party_pk6_exp(&mut plain, 1728, 12));
        let summary = parse_pk6_summary(1, &plain, true).expect("valid summary after clamp");
        assert_eq!(summary.species, 653);
        assert_eq!(summary.level, 12);
        assert_eq!(summary.exp, 1728);
        assert_eq!((summary.hp, summary.hp_max), (30, 30));

        // Egg must never be modified
        let mut egg = make_pk6(133, 5000, 0x1122, 1, Some(5));
        egg.resize(SIZE_6PARTY, 0);
        assert!(!clamp_party_pk6_exp(&mut egg, 1000, 12));
    }

    #[test]
    fn builds_and_parses_live_ram_party_slot_at_0x158() {
        let mut stored = make_pk6(292, 125_000, 0x1234, 0xCAFE_BABE, None); // Shedinja (Lv 50 MedFast)
        let mut plain = stored.clone();
        pk6_decrypt_if_needed(&mut plain);
        plain[0x1C] = 3; // Adamant (+Atk, -SpA)
        let chk = pk6_checksum(&plain);
        plain[0x06..0x08].copy_from_slice(&chk.to_le_bytes());
        pk6_encrypt(&mut plain);
        stored.copy_from_slice(&plain);

        let mut live_slot = vec![0u8; LIVE_PARTY_SLOT_LEN];
        let base = [1, 90, 45, 40, 30, 30];
        build_live_party_slot_from_stored(&stored, base, 0, &mut live_slot)
            .expect("build live slot");

        let parsed = parse_live_ram_party_slot(2, &live_slot).expect("parse live slot");
        assert_eq!(parsed.slot, 2);
        assert_eq!(parsed.species, 292);
        assert_eq!(parsed.level, 50);
        assert_eq!((parsed.hp, parsed.hp_max), (1, 1)); // Shedinja always 1 HP

        // Verify live EXP clamping updates +0x158 level and checksummed stored block,
        // and NEVER modifies any bytes inside 0xE8..0x158 even if they resemble a valid tail.
        let gap_sentinel: Vec<u8> = (0..(LIVE_STATS_OFFSET - SIZE_6STORED))
            .map(|i| 0x5Au8.wrapping_add(i as u8))
            .collect();
        live_slot[SIZE_6STORED..LIVE_STATS_OFFSET].copy_from_slice(&gap_sentinel);
        assert!(clamp_live_ram_party_slot_exp(&mut live_slot, 1728, 12));
        assert_eq!(&live_slot[SIZE_6STORED..LIVE_STATS_OFFSET], &gap_sentinel[..]);
        let clamped = parse_live_ram_party_slot(2, &live_slot).expect("clamped live slot");
        assert_eq!(clamped.level, 12);
        assert_eq!(clamped.exp, 1728);
    }

    #[test]
    fn patch_and_restore_live_party_slot_move_roundtrips_byte_for_byte() {
        let stored = make_pk6(653, 1728, 0x1234, 0x5678_9ABC, None);
        let mut live_slot = vec![0u8; LIVE_PARTY_SLOT_LEN];
        build_live_party_slot_from_stored(&stored, [40, 45, 40, 60, 62, 60], 3, &mut live_slot)
            .expect("build live slot");
        let original_slot = live_slot.clone();

        let backup = patch_live_party_slot_move(&mut live_slot, 3, 15, 15).expect("patch Cut");
        assert_eq!(backup.orig_move, 0);
        assert_eq!(backup.borrowed_move, 15);
        assert_eq!(&live_slot[SIZE_6STORED..], &original_slot[SIZE_6STORED..]);

        let patched = parse_live_ram_party_slot(1, &live_slot).expect("valid patched pk6");
        assert_eq!(patched.moves[3], 15);

        // Wrong PV refuses restore
        let mut wrong_pv = backup;
        wrong_pv.pv ^= 1;
        assert!(!restore_live_party_slot_move(&mut live_slot, &wrong_pv));

        // Exact PV restores byte-for-byte identical encrypted PK6
        assert!(restore_live_party_slot_move(&mut live_slot, &backup));
        assert_eq!(live_slot, original_slot);

        // Egg must never be patched
        let mut egg = make_pk6(133, 0, 0x1234, 1, Some(5));
        egg.resize(LIVE_PARTY_SLOT_LEN, 0);
        assert_eq!(patch_live_party_slot_move(&mut egg, 3, 15, 15), None);
    }

    #[test]
    fn heal_and_held_item_patch_preserve_live_slot_checksum_and_stats() {
        let stored = make_pk6(658, 125_000, 0x1234, 0x89AB_CDEF, None);
        let mut live_slot = vec![0u8; LIVE_PARTY_SLOT_LEN];
        build_live_party_slot_from_stored(&stored, [72, 95, 67, 122, 103, 71], 3, &mut live_slot)
            .expect("build live slot");

        // Drop HP to 20 and verify heal restores HP without corrupting PK6
        let pv = u32::from_le_bytes([live_slot[0], live_slot[1], live_slot[2], live_slot[3]]);
        let mut tail = live_slot[LIVE_STATS_OFFSET..LIVE_PARTY_SLOT_LEN].to_vec();
        crypt_array(&mut tail, pv);
        tail[8..10].copy_from_slice(&20u16.to_le_bytes());
        crypt_array(&mut tail, pv);
        live_slot[LIVE_STATS_OFFSET..LIVE_PARTY_SLOT_LEN].copy_from_slice(&tail);

        // Sentinel bytes in 0xE8..0x158 (resembling valid unencrypted +0xE8 stats) must never be modified by heal
        let mut sentinel_gap = vec![0u8; LIVE_STATS_OFFSET - SIZE_6STORED];
        sentinel_gap[4] = 50; // lv
        sentinel_gap[8..10].copy_from_slice(&20u16.to_le_bytes());
        sentinel_gap[10..12].copy_from_slice(&140u16.to_le_bytes());
        live_slot[SIZE_6STORED..LIVE_STATS_OFFSET].copy_from_slice(&sentinel_gap);

        assert!(heal_live_party_slot(&mut live_slot, 50, false, true, false).unwrap());
        assert_eq!(&live_slot[SIZE_6STORED..LIVE_STATS_OFFSET], &sentinel_gap[..]);
        let after_partial = parse_live_ram_party_slot(1, &live_slot).unwrap();
        assert_eq!(after_partial.hp, 70);

        assert!(heal_live_party_slot(&mut live_slot, 0, true, false, false).unwrap());
        let after_full = parse_live_ram_party_slot(1, &live_slot).unwrap();
        assert_eq!(after_full.hp, after_full.hp_max);

        // Give Oran Berry (155), then take back (0)
        assert_eq!(patch_live_party_slot_held_item(&mut live_slot, 155), Some(0));
        let with_item = parse_live_ram_party_slot(1, &live_slot).unwrap();
        assert_eq!(with_item.held_item, 155);
        assert_eq!(with_item.hp, after_full.hp_max);

        assert_eq!(patch_live_party_slot_held_item(&mut live_slot, 0), Some(155));
        assert_eq!(parse_live_party_slot_wrapper(&live_slot), 0);
    }

    fn parse_live_party_slot_wrapper(live_slot: &[u8]) -> u16 {
        parse_live_ram_party_slot(1, live_slot).unwrap().held_item
    }

    #[test]
    fn decodes_amie_affection_fullness_and_enjoyment_for_ot_and_ht() {
        let mut stored_ot = make_pk6(700, 125_000, 0x1234, 0xABCD_0001, None);
        let mut raw_ot = stored_ot.clone();
        pk6_decrypt_if_needed(&mut raw_ot);
        raw_ot[0x93] = 0; // OT
        raw_ot[0xCB] = 255;
        raw_ot[0xAE] = 180;
        raw_ot[0xAF] = 220;
        let chk_ot = pk6_checksum(&raw_ot);
        raw_ot[0x06..0x08].copy_from_slice(&chk_ot.to_le_bytes());
        let pv_ot = u32::from_le_bytes([raw_ot[0], raw_ot[1], raw_ot[2], raw_ot[3]]);
        let sv_ot = ((pv_ot >> 13) & 31) as usize;
        let mut enc_ot = vec![0u8; SIZE_6STORED];
        enc_ot[..8].copy_from_slice(&raw_ot[..8]);
        let inv_ot = BLOCK_POSITION_INVERT[sv_ot] as usize;
        for b in 0..4 {
            let s = BLOCK_POSITION[inv_ot * 4 + b] as usize;
            enc_ot[8 + s * 56..8 + (s + 1) * 56].copy_from_slice(&raw_ot[8 + b * 56..8 + (b + 1) * 56]);
        }
        crypt_array(&mut enc_ot[8..SIZE_6STORED], pv_ot);
        stored_ot = enc_ot;
        let parsed_ot = parse_pk6_summary(1, &stored_ot, false).unwrap();
        assert_eq!((parsed_ot.affection, parsed_ot.fullness, parsed_ot.enjoyment), (255, 180, 220));

        let mut stored_ht = make_pk6(700, 125_000, 0x1234, 0xABCD_0002, None);
        let mut raw_ht = stored_ht.clone();
        pk6_decrypt_if_needed(&mut raw_ht);
        raw_ht[0x93] = 1; // HT
        raw_ht[0xA3] = 155;
        raw_ht[0xAE] = 90;
        raw_ht[0xAF] = 120;
        let chk_ht = pk6_checksum(&raw_ht);
        raw_ht[0x06..0x08].copy_from_slice(&chk_ht.to_le_bytes());
        let pv_ht = u32::from_le_bytes([raw_ht[0], raw_ht[1], raw_ht[2], raw_ht[3]]);
        let sv_ht = ((pv_ht >> 13) & 31) as usize;
        let mut enc_ht = vec![0u8; SIZE_6STORED];
        enc_ht[..8].copy_from_slice(&raw_ht[..8]);
        let inv_ht = BLOCK_POSITION_INVERT[sv_ht] as usize;
        for b in 0..4 {
            let s = BLOCK_POSITION[inv_ht * 4 + b] as usize;
            enc_ht[8 + s * 56..8 + (s + 1) * 56].copy_from_slice(&raw_ht[8 + b * 56..8 + (b + 1) * 56]);
        }
        crypt_array(&mut enc_ht[8..SIZE_6STORED], pv_ht);
        stored_ht = enc_ht;
        let parsed_ht = parse_pk6_summary(2, &stored_ht, false).unwrap();
        assert_eq!((parsed_ht.affection, parsed_ht.fullness, parsed_ht.enjoyment), (155, 90, 120));
    }

    #[test]
    fn grants_mega_stones_and_unlocks_friend_safari_in_save() {
        let mut raw = vec![0u8; SAV6XY_SIZE];
        raw[MY_STATUS_OFFSET + 0x04] = 24; // Pokemon X
        for id in 0..BLOCKS_XY.len() {
            update_block_checksum(&mut raw, id).unwrap();
        }
        let added = grant_mega_stones_in_save(&mut raw, None, false).unwrap();
        assert_eq!(added, 6);
        assert_eq!(count_invalid_blocks(&raw), 0);
        assert_eq!(grant_mega_stones_in_save(&mut raw, None, false).unwrap(), 0);
        assert_eq!(grant_mega_stones_in_save(&mut raw, None, true).unwrap(), 22);
        assert_eq!(count_invalid_blocks(&raw), 0);

        let updated_fs = unlock_friend_safari_slots_in_save(&mut raw).unwrap();
        assert_eq!(updated_fs, 18);
        assert_eq!(count_invalid_blocks(&raw), 0);
        assert_eq!(unlock_friend_safari_slots_in_save(&mut raw).unwrap(), 0);
    }

    #[test]
    fn foreign_and_pc_box_mon_register_caught_in_inspect_and_sync() {
        let mut raw = vec![0u8; SAV6XY_SIZE];

        // 1. Foreign-only bit (0x368) for Mewtwo (#150) without Owned (0x08) must count as caught
        let mewtwo_idx = 150usize - 1;
        raw[ZUKAN_OFFSET + ZUKAN_FOREIGN_OFF + (mewtwo_idx >> 3)] |= 1 << (mewtwo_idx & 7);

        // 2. Imported Gen 5 Pokémon Black (#21) Serperior (#497) placed in Box 1 slot 0 with
        //    only Seen bit set (Owned=0, Foreign=0) — typical PKForge import gap
        let mut pk_serp = make_pk6(497, 125_000, 0x2222, 0x4444_0000, None);
        pk6_decrypt_if_needed(&mut pk_serp);
        pk_serp[0xDF] = 21; // Pokémon Black
        let chk = pk6_checksum(&pk_serp);
        pk_serp[0x06..0x08].copy_from_slice(&chk.to_le_bytes());
        pk6_encrypt(&mut pk_serp);
        raw[BOX_OFFSET..BOX_OFFSET + SIZE_6STORED].copy_from_slice(&pk_serp);
        let serp_idx = 497usize - 1;
        raw[ZUKAN_OFFSET + ZUKAN_SEEN_OFF + (serp_idx >> 3)] |= 1 << (serp_idx & 7);

        for id in 0..BLOCKS_XY.len() {
            update_block_checksum(&mut raw, id).unwrap();
        }

        let before = inspect_save(&raw).unwrap();
        assert_eq!(before.caught_ids, vec![150, 497]);
        assert_eq!(before.seen_ids, vec![150, 497]);

        // Now sync PC Boxes into native ZukanData Block 20 and verify Owned + Foreign + CRC
        let newly = sync_pc_and_party_to_zukan(&mut raw).unwrap();
        assert_eq!(newly, 1); // Serperior newly marked Owned; Mewtwo was not in PC
        assert_eq!(count_invalid_blocks(&raw), 0);
        assert_ne!(
            raw[ZUKAN_OFFSET + ZUKAN_OWNED_OFF + (serp_idx >> 3)] & (1 << (serp_idx & 7)),
            0
        );
        assert_ne!(
            raw[ZUKAN_OFFSET + ZUKAN_FOREIGN_OFF + (serp_idx >> 3)] & (1 << (serp_idx & 7)),
            0
        );
        assert_ne!(
            raw[ZUKAN_OFFSET + ZUKAN_DISPLAYED_OFF + (serp_idx >> 3)] & (1 << (serp_idx & 7)),
            0
        );
        assert_eq!(sync_pc_and_party_to_zukan(&mut raw).unwrap(), 0);
    }

    #[test]
    fn build_empty_live_party_buffers_matches_clear_and_fails_slot_parse() {
        let (core, calc) = build_empty_live_party_buffers();
        assert_ne!(core[8..], [0u8; SIZE_6STORED - 8]);
        assert_ne!(calc, [0u8; LIVE_STATS_LEN]);

        let mut combined = vec![0u8; LIVE_PARTY_SLOT_LEN];
        combined[..SIZE_6STORED].copy_from_slice(&core);
        combined[LIVE_STATS_OFFSET..LIVE_PARTY_SLOT_LEN].copy_from_slice(&calc);
        assert!(parse_live_ram_party_slot(1, &combined).is_none());

        let mut dec_core = core.to_vec();
        pk6_decrypt_if_needed(&mut dec_core);
        assert!(dec_core.iter().all(|&b| b == 0));

        let mut dec_calc = calc;
        crypt_array(&mut dec_calc, 0);
        assert!(dec_calc.iter().all(|&b| b == 0));
    }

    #[test]
    fn restore_live_party_slot_pp_handles_single_all_full_and_noop() {
        // Make a PK6 with Tackle (id=33, base PP=35) and Ember (id=52, base PP=25)
        let mut slot = vec![0u8; LIVE_PARTY_SLOT_LEN];
        let mut pk = make_pk6(4, 1_000, 0x1111, 0x2222_0000, None);
        pk6_decrypt_if_needed(&mut pk);
        pk[0x5A..0x5C].copy_from_slice(&33u16.to_le_bytes());
        pk[0x5C..0x5E].copy_from_slice(&52u16.to_le_bytes());
        pk[0x62] = 20; // Tackle 20/35
        pk[0x63] = 5;  // Ember 5/30 (1 PP Up -> 25 + 5 = 30)
        pk[0x66] = 0;
        pk[0x67] = 1;
        let chk = pk6_checksum(&pk);
        pk[0x06..0x08].copy_from_slice(&chk.to_le_bytes());
        pk6_encrypt(&mut pk);
        slot[..SIZE_6STORED].copy_from_slice(&pk);

        let base_pp = |id: u16| match id {
            33 => 35,
            52 => 25,
            _ => 0,
        };

        // 1. Single-move Ether (+10 PP) restores Tackle 20 -> 30 without touching Ember
        assert!(restore_live_party_slot_pp(&mut slot, 10, false, false, base_pp).unwrap());
        let mut dec = slot[..SIZE_6STORED].to_vec();
        pk6_decrypt_if_needed(&mut dec);
        assert_eq!(dec[0x62], 30);
        assert_eq!(dec[0x63], 5);

        // 2. Elixir (+10 PP all) restores Tackle 30 -> 35 AND Ember 5 -> 15
        assert!(restore_live_party_slot_pp(&mut slot, 10, false, true, base_pp).unwrap());
        let mut dec = slot[..SIZE_6STORED].to_vec();
        pk6_decrypt_if_needed(&mut dec);
        assert_eq!(dec[0x62], 35);
        assert_eq!(dec[0x63], 15);

        // 3. Max Ether (full single) fills Ember 15 -> 30 (respecting PP Up)
        assert!(restore_live_party_slot_pp(&mut slot, 0, true, false, base_pp).unwrap());
        let mut dec = slot[..SIZE_6STORED].to_vec();
        pk6_decrypt_if_needed(&mut dec);
        assert_eq!(dec[0x62], 35);
        assert_eq!(dec[0x63], 30);

        // 4. Already full -> Ok(false)
        assert!(!restore_live_party_slot_pp(&mut slot, 0, true, true, base_pp).unwrap());
    }
}
