//! Gen 6 Trainer Wardrobe (`TrainerFashion6`) & Boutique Unlocker (`Fashion6XY`) for Pokémon X/Y.
//! Exact bitfield layout & `AllAccessories` unlock array verified against PKHeX
//! `TrainerFashion6.cs`, `Fashion6XY.cs`, and `MyStatus6XY.cs`.

use crate::pokexy_live::{addr_with_delta, live_ram_delta};
use crate::pokexy_save::{read_utf16_string, update_block_checksum, SAV6XY_SIZE};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};
use zakuro_core::memory::Memory;

pub const MY_STATUS_RAM_V15: u32 = 0x08C7_9C3C;
pub const MY_STATUS_LEN: usize = 0x170;
pub const MY_STATUS_SAVE_OFFSET: usize = 0x14000;
pub const FASHION_SAVE_OFFSET: usize = 0x01A00;
pub const FASHION_BLOCK_ID: usize = 7;
pub const MY_STATUS_BLOCK_ID: usize = 17;
pub const TRAINER_FASHION_OFFSET: usize = 0x30;

/// Exact 108-byte `Fashion6XY.AllAccessories` payload from `kwsch/PKHeX`.
pub const ALL_ACCESSORIES_XY: [u8; 108] = [
    0xFE, 0xFF, 0xFF, 0x7E, 0xFF, 0xFD, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
    0xFF, 0xEF, 0xFF, 0xFF, 0xFF, 0xF9, 0xFF, 0xFB, 0xFF, 0xF7, 0xFF, 0xFF, 0x0F, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFE, 0xFF,
    0xFF, 0x7E, 0xFF, 0xFD, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xEF,
    0xFF, 0xFF, 0xFF, 0xF9, 0xFF, 0xFB, 0xFF, 0xF7, 0xFF, 0xFF, 0x0F, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct FashionFields {
    pub gender: u8,
    pub skin: u8,
    pub hair_color: u8,
    pub hair_style: u8,
    pub hair_front: u8,
    pub hat: u8,
    pub hat_accessory: u8,
    pub top: u8,
    pub bottom: u8,
    pub dress: u8,
    pub socks: u8,
    pub shoes: u8,
    pub bag: u8,
    pub contacts: bool,
    pub contact_color: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct FashionSnapshot {
    pub ok: bool,
    pub trainer_name: String,
    pub gender: u8,
    pub boutique_unlocked: bool,
    pub safe_to_edit: bool,
    pub fields: FashionFields,
}

#[derive(Debug, Clone)]
enum FashionCommand {
    Refresh,
    Apply(FashionFields),
}

static LIVE_FASHION: RwLock<Option<FashionSnapshot>> = RwLock::new(None);
static PENDING_FASHION_CMD: Mutex<Option<FashionCommand>> = Mutex::new(None);
static AUTO_EQUIPPED_ONCE: AtomicBool = AtomicBool::new(false);

/// Exact Pokémon Grayscale Custom Boy outfit preset mapped onto XY Male (`Calem`) `TrainerFashion6`:
/// Forest Green Knit Cap (`hat=18`), Dark Charcoal Hoodie w/ White Drawstrings (`top=19`),
/// Light Skin (`1`), Medium Brown Hair (`hair_style=1`, `hair_front=1` — note `0` is Bald in XY!),
/// Green/Teal Lenses (`3`), Cuffed Blue Jeans (`bottom=5`), Black Skate Sneakers (`shoes=9`), No Bag (`bag=0`).
pub fn grayscale_custom_boy_fields() -> FashionFields {
    FashionFields {
        gender: 0,
        skin: 1,
        hair_color: 1,
        hair_style: 1,
        hair_front: 1,
        hat: 18,
        hat_accessory: 0,
        top: 19,
        bottom: 5,
        dress: 0,
        socks: 1,
        shoes: 9,
        bag: 0,
        contacts: true,
        contact_color: 3,
    }
}

#[inline]
fn get_bits(value: u32, start: u32, bits: u32) -> u32 {
    let mask = ((1u32 << bits) - 1) << start;
    (value & mask) >> start
}

#[inline]
fn set_bits(value: u32, start: u32, bits: u32, bit_val: u32) -> u32 {
    let mask = ((1u32 << bits) - 1) << start;
    let masked = bit_val & ((1u32 << bits) - 1);
    (value & !mask) | (masked << start)
}

/// Decodes a 16-byte `TrainerFashion6` block (`0x30..0x40` inside `MyStatus6XY`).
pub fn decode_fashion(raw16: &[u8], gender: u8) -> FashionFields {
    if raw16.len() < 16 {
        return FashionFields {
            gender,
            ..FashionFields::default()
        };
    }
    let d0 = u32::from_le_bytes([raw16[0], raw16[1], raw16[2], raw16[3]]);
    let d1 = u32::from_le_bytes([raw16[4], raw16[5], raw16[6], raw16[7]]);
    let d2 = u32::from_le_bytes([raw16[8], raw16[9], raw16[10], raw16[11]]);

    if gender == 0 {
        FashionFields {
            gender: 0,
            skin: get_bits(d0, 6, 2) as u8,
            hair_color: get_bits(d0, 8, 3) as u8,
            hat: get_bits(d0, 11, 5) as u8,
            hair_front: get_bits(d0, 16, 3) as u8,
            hair_style: get_bits(d0, 19, 4) as u8,
            top: get_bits(d1, 0, 6) as u8,
            bottom: get_bits(d1, 6, 5) as u8,
            dress: 0,
            socks: get_bits(d1, 11, 3) as u8,
            shoes: get_bits(d1, 14, 5) as u8,
            bag: get_bits(d1, 19, 4) as u8,
            hat_accessory: get_bits(d1, 23, 4) as u8,
            contacts: get_bits(d2, 0, 1) == 1,
            contact_color: get_bits(d2, 4, 3) as u8,
        }
    } else {
        FashionFields {
            gender: 1,
            skin: get_bits(d0, 6, 2) as u8,
            hair_color: get_bits(d0, 8, 3) as u8,
            hat: get_bits(d0, 11, 6) as u8,
            hair_front: get_bits(d0, 17, 3) as u8,
            hair_style: get_bits(d0, 20, 4) as u8,
            top: get_bits(d1, 0, 6) as u8,
            bottom: get_bits(d1, 6, 7) as u8,
            dress: get_bits(d1, 13, 4) as u8,
            socks: get_bits(d1, 17, 5) as u8,
            shoes: get_bits(d1, 22, 6) as u8,
            bag: get_bits(d2, 0, 5) as u8,
            hat_accessory: get_bits(d2, 5, 5) as u8,
            contacts: get_bits(d2, 10, 1) == 1,
            contact_color: get_bits(d2, 19, 3) as u8,
        }
    }
}

/// Encodes `fields` into a 16-byte `TrainerFashion6` block while preserving all unedited bits
/// (`Version`, `Model`, `Face`, `Arms`, makeup, facial hair, freckles, `data3`).
pub fn encode_fashion(existing16: &[u8], fields: &FashionFields) -> [u8; 16] {
    let mut out = [0u8; 16];
    let copy_len = existing16.len().min(16);
    out[..copy_len].copy_from_slice(&existing16[..copy_len]);

    let mut d0 = u32::from_le_bytes([out[0], out[1], out[2], out[3]]);
    let mut d1 = u32::from_le_bytes([out[4], out[5], out[6], out[7]]);
    let mut d2 = u32::from_le_bytes([out[8], out[9], out[10], out[11]]);

    if fields.gender == 0 {
        d0 = set_bits(d0, 6, 2, fields.skin as u32);
        d0 = set_bits(d0, 8, 3, fields.hair_color as u32);
        d0 = set_bits(d0, 11, 5, fields.hat as u32);
        d0 = set_bits(d0, 16, 3, fields.hair_front as u32);
        d0 = set_bits(d0, 19, 4, fields.hair_style as u32);

        d1 = set_bits(d1, 0, 6, fields.top as u32);
        d1 = set_bits(d1, 6, 5, fields.bottom as u32);
        d1 = set_bits(d1, 11, 3, fields.socks as u32);
        d1 = set_bits(d1, 14, 5, fields.shoes as u32);
        d1 = set_bits(d1, 19, 4, fields.bag as u32);
        d1 = set_bits(d1, 23, 4, fields.hat_accessory as u32);

        d2 = set_bits(d2, 0, 1, if fields.contacts { 1 } else { 0 });
        d2 = set_bits(d2, 4, 3, fields.contact_color as u32);
    } else {
        d0 = set_bits(d0, 6, 2, fields.skin as u32);
        d0 = set_bits(d0, 8, 3, fields.hair_color as u32);
        d0 = set_bits(d0, 11, 6, fields.hat as u32);
        d0 = set_bits(d0, 17, 3, fields.hair_front as u32);
        d0 = set_bits(d0, 20, 4, fields.hair_style as u32);

        d1 = set_bits(d1, 0, 6, fields.top as u32);
        d1 = set_bits(d1, 6, 7, fields.bottom as u32);
        d1 = set_bits(d1, 13, 4, fields.dress as u32);
        d1 = set_bits(d1, 17, 5, fields.socks as u32);
        d1 = set_bits(d1, 22, 6, fields.shoes as u32);

        d2 = set_bits(d2, 0, 5, fields.bag as u32);
        d2 = set_bits(d2, 5, 5, fields.hat_accessory as u32);
        d2 = set_bits(d2, 10, 1, if fields.contacts { 1 } else { 0 });
        d2 = set_bits(d2, 19, 3, fields.contact_color as u32);
    }

    out[0..4].copy_from_slice(&d0.to_le_bytes());
    out[4..8].copy_from_slice(&d1.to_le_bytes());
    out[8..12].copy_from_slice(&d2.to_le_bytes());
    out
}

/// Validates a `MyStatus6XY` slice (`>= 0x62` bytes) and returns `(gender, ot_name)`.
pub fn validate_mystatus_slice(buf: &[u8]) -> Option<(u8, String)> {
    if buf.len() < 0x62 {
        return None;
    }
    let gender = buf[0x05];
    let lang = buf[0x2D];
    if gender > 1 || !(1..=8).contains(&lang) {
        return None;
    }
    let ot = read_utf16_string(&buf[0x48..0x62]);
    if ot.is_empty() {
        return None;
    }
    Some((gender, ot))
}

pub fn inspect_save_fashion(raw: &[u8]) -> Result<FashionSnapshot, String> {
    if raw.len() != SAV6XY_SIZE {
        return Err(format!(
            "Unsupported save size {} bytes (expected 415,232)",
            raw.len()
        ));
    }
    let ms = &raw[MY_STATUS_SAVE_OFFSET..MY_STATUS_SAVE_OFFSET + MY_STATUS_LEN];
    let gender = ms[0x05].min(1);
    let mut ot = read_utf16_string(&ms[0x48..0x62]);
    if ot.is_empty() {
        ot = "Calem/Serena".to_owned();
    }
    let boutique_unlocked =
        raw[FASHION_SAVE_OFFSET..FASHION_SAVE_OFFSET + ALL_ACCESSORIES_XY.len()]
            == ALL_ACCESSORIES_XY;
    let fields = decode_fashion(
        &ms[TRAINER_FASHION_OFFSET..TRAINER_FASHION_OFFSET + 16],
        gender,
    );
    Ok(FashionSnapshot {
        ok: true,
        trainer_name: ot,
        gender,
        boutique_unlocked,
        safe_to_edit: true,
        fields,
    })
}

pub fn apply_save_fashion(raw: &mut [u8], fields: &FashionFields) -> Result<(), String> {
    if raw.len() != SAV6XY_SIZE {
        return Err(format!(
            "Unsupported save size {} bytes (expected 415,232)",
            raw.len()
        ));
    }
    let off = MY_STATUS_SAVE_OFFSET + TRAINER_FASHION_OFFSET;
    let gender = raw[MY_STATUS_SAVE_OFFSET + 0x05].min(1);
    let mut normalized = fields.clone();
    normalized.gender = gender;
    let encoded = encode_fashion(&raw[off..off + 16], &normalized);
    raw[off..off + 16].copy_from_slice(&encoded);
    update_block_checksum(raw, MY_STATUS_BLOCK_ID)?;
    Ok(())
}

pub fn unlock_all_boutique_clothes(raw: &mut [u8]) -> Result<(), String> {
    if raw.len() != SAV6XY_SIZE {
        return Err(format!(
            "Unsupported save size {} bytes (expected 415,232)",
            raw.len()
        ));
    }
    raw[FASHION_SAVE_OFFSET..FASHION_SAVE_OFFSET + ALL_ACCESSORIES_XY.len()]
        .copy_from_slice(&ALL_ACCESSORIES_XY);
    update_block_checksum(raw, FASHION_BLOCK_ID)?;
    Ok(())
}

pub fn clear() {
    *PENDING_FASHION_CMD
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    *LIVE_FASHION.write().unwrap_or_else(|e| e.into_inner()) = None;
    AUTO_EQUIPPED_ONCE.store(false, Ordering::Release);
}

/// Automatically equips the Grayscale Custom Boy outfit once per session when `enabled` is true,
/// the save is in a safe overworld zone as Calem (`gender == 0`), and he is still wearing his
/// default post-mirror outfit (`hat` in `2..=4` and `top == 1`, never overriding pajamas intro).
pub fn maybe_auto_equip_grayscale_boy(
    mem: &mut Memory,
    enabled: bool,
    in_battle: bool,
    zone_id: i32,
) -> Option<String> {
    if !enabled || in_battle || zone_id < 0 || AUTO_EQUIPPED_ONCE.load(Ordering::Acquire) {
        return None;
    }
    let base = addr_with_delta(MY_STATUS_RAM_V15, live_ram_delta());
    if !mem.is_readable(base, MY_STATUS_LEN as u32)
        || !mem.is_writable(base + TRAINER_FASHION_OFFSET as u32, 16)
    {
        return None;
    }
    let mut ms = [0u8; MY_STATUS_LEN];
    mem.read_bytes(base, &mut ms);
    let (gender, ot) = validate_mystatus_slice(&ms)?;
    if gender != 0 {
        return None;
    }
    let cur = decode_fashion(&ms[TRAINER_FASHION_OFFSET..TRAINER_FASHION_OFFSET + 16], 0);
    // Auto-repair legacy Grayscale beanie saves that had hair_front/hair_style == 0 (Bald in XY):
    if cur.hat == 18 && (cur.hair_front == 0 || cur.hair_style == 0) {
        let mut repaired = cur;
        if repaired.hair_front == 0 {
            repaired.hair_front = 1;
        }
        if repaired.hair_style == 0 {
            repaired.hair_style = 1;
        }
        let encoded = encode_fashion(&ms[TRAINER_FASHION_OFFSET..TRAINER_FASHION_OFFSET + 16], &repaired);
        mem.write_bytes(base + TRAINER_FASHION_OFFSET as u32, &encoded);
        AUTO_EQUIPPED_ONCE.store(true, Ordering::Release);
        *LIVE_FASHION.write().unwrap_or_else(|e| e.into_inner()) = Some(FashionSnapshot {
            ok: true,
            trainer_name: ot,
            gender: 0,
            boutique_unlocked: false,
            safe_to_edit: true,
            fields: decode_fashion(&encoded, 0),
        });
        return Some("Restored hair under Grayscale beanie! Step through a doorway to refresh 3D model.".to_owned());
    }
    // Only auto-upgrade from default starting outfit (red/blue/black logo cap + starting zipped jacket);
    // skip pajamas (top=10) during Vaniville intro and skip already-customized wardrobes.
    if cur.top != 1 || !(2..=4).contains(&cur.hat) {
        AUTO_EQUIPPED_ONCE.store(true, Ordering::Release);
        return None;
    }
    let target = grayscale_custom_boy_fields();
    let encoded = encode_fashion(&ms[TRAINER_FASHION_OFFSET..TRAINER_FASHION_OFFSET + 16], &target);
    mem.write_bytes(base + TRAINER_FASHION_OFFSET as u32, &encoded);
    AUTO_EQUIPPED_ONCE.store(true, Ordering::Release);
    *LIVE_FASHION.write().unwrap_or_else(|e| e.into_inner()) = Some(FashionSnapshot {
        ok: true,
        trainer_name: ot,
        gender: 0,
        boutique_unlocked: false,
        safe_to_edit: true,
        fields: decode_fashion(&encoded, 0),
    });
    Some("Equipped Pokémon Grayscale Custom Boy outfit! Step through a doorway to update 3D model.".to_owned())
}

/// Returns the latest live RAM `FashionFields`, if available.
pub fn live_fields() -> Option<FashionFields> {
    LIVE_FASHION
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|s| s.fields.clone())
}

pub fn live_fashion_json() -> String {
    let guard = LIVE_FASHION.read().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(snap) => serde_json::to_string(snap).unwrap_or_else(|_| "{}".to_owned()),
        None => serde_json::json!({
            "ok": false,
            "trainer_name": "",
            "gender": 0,
            "boutique_unlocked": false,
            "safe_to_edit": false,
            "fields": FashionFields::default(),
        })
        .to_string(),
    }
}

pub fn request_live_fashion() {
    *PENDING_FASHION_CMD
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(FashionCommand::Refresh);
}

pub fn request_apply_live_fashion(fields: FashionFields) {
    *PENDING_FASHION_CMD
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(FashionCommand::Apply(fields));
}

/// Paused-safe live RAM Wardrobe reader/writer dispatched from `runtime.rs`.
pub fn process_fashion_commands(
    mem: &mut Memory,
    in_battle: bool,
    zone_id: i32,
) -> Option<String> {
    let cmd = PENDING_FASHION_CMD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()?;
    let base = addr_with_delta(MY_STATUS_RAM_V15, live_ram_delta());
    if !mem.is_readable(base, MY_STATUS_LEN as u32) {
        return None;
    }
    let mut ms = [0u8; MY_STATUS_LEN];
    mem.read_bytes(base, &mut ms);
    let Some((gender, ot)) = validate_mystatus_slice(&ms) else {
        *LIVE_FASHION.write().unwrap_or_else(|e| e.into_inner()) = None;
        return None;
    };

    let safe_to_edit = !in_battle && zone_id >= 0;
    match cmd {
        FashionCommand::Refresh => {
            let snap = FashionSnapshot {
                ok: true,
                trainer_name: ot,
                gender,
                boutique_unlocked: false,
                safe_to_edit,
                fields: decode_fashion(
                    &ms[TRAINER_FASHION_OFFSET..TRAINER_FASHION_OFFSET + 16],
                    gender,
                ),
            };
            *LIVE_FASHION.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
            None
        }
        FashionCommand::Apply(mut fields) => {
            if !safe_to_edit {
                return Some("Wardrobe can only be updated in the overworld".to_owned());
            }
            if !mem.is_writable(base + TRAINER_FASHION_OFFSET as u32, 16) {
                return Some("Trainer wardrobe RAM unavailable".to_owned());
            }
            fields.gender = gender;
            let encoded =
                encode_fashion(&ms[TRAINER_FASHION_OFFSET..TRAINER_FASHION_OFFSET + 16], &fields);
            mem.write_bytes(base + TRAINER_FASHION_OFFSET as u32, &encoded);
            let snap = FashionSnapshot {
                ok: true,
                trainer_name: ot,
                gender,
                boutique_unlocked: false,
                safe_to_edit: true,
                fields: decode_fashion(&encoded, gender),
            };
            *LIVE_FASHION.write().unwrap_or_else(|e| e.into_inner()) = Some(snap);
            Some("Outfit updated! Step through a doorway or change zones to refresh your 3D model.".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokexy_save::count_invalid_blocks;

    #[test]
    fn male_and_female_fashion_bitfields_roundtrip_and_preserve_unknown_bits() {
        // Seed arbitrary non-zero bits in Version/Model/Face/Arms/Makeup/data3
        let existing: [u8; 16] = [
            0x29, 0x00, 0x80, 0xFC, // version/model/face/arms/unknown0
            0x00, 0x00, 0x00, 0xE0, // unknown1/unused1
            0x0E, 0xFB, 0x38, 0x67, // facial hair / freckles / makeup
            0x5A, 0x11, 0x22, 0x33, // data3
        ];

        let male = FashionFields {
            gender: 0,
            skin: 2,
            hair_color: 4,
            hair_style: 3,
            hair_front: 1,
            hat: 18,
            hat_accessory: 11,
            top: 29,
            bottom: 14,
            dress: 0,
            socks: 4,
            shoes: 11,
            bag: 6,
            contacts: true,
            contact_color: 3,
        };
        let m_enc = encode_fashion(&existing, &male);
        assert_eq!(decode_fashion(&m_enc, 0), male);
        assert_eq!(&m_enc[12..16], &existing[12..16]);
        // Preserves Version (bits 0..3) and Model (bits 3..6) -> bottom 6 bits 0x29
        assert_eq!(m_enc[0] & 0x3F, 0x29);

        let female = FashionFields {
            gender: 1,
            skin: 1,
            hair_color: 2,
            hair_style: 5,
            hair_front: 2,
            hat: 34,
            hat_accessory: 23,
            top: 31,
            bottom: 38,
            dress: 8,
            socks: 22,
            shoes: 24,
            bag: 15,
            contacts: true,
            contact_color: 4,
        };
        let f_enc = encode_fashion(&existing, &female);
        assert_eq!(decode_fashion(&f_enc, 1), female);
        assert_eq!(&f_enc[12..16], &existing[12..16]);
        assert_eq!(f_enc[0] & 0x3F, 0x29);
    }

    #[test]
    fn mystatus_validation_and_save_fashion_unlock_keep_crcs_valid() {
        let mut ms = vec![0u8; MY_STATUS_LEN];
        assert_eq!(validate_mystatus_slice(&ms), None);

        ms[0x05] = 1; // Female
        ms[0x2D] = 2; // English
        let name: Vec<u16> = "Serena".encode_utf16().collect();
        for (i, u) in name.into_iter().enumerate() {
            ms[0x48 + i * 2..0x4A + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        assert_eq!(validate_mystatus_slice(&ms), Some((1, "Serena".to_owned())));

        ms[0x05] = 7; // invalid gender
        assert_eq!(validate_mystatus_slice(&ms), None);
        ms[0x05] = 1;

        let mut raw = vec![0u8; SAV6XY_SIZE];
        raw[MY_STATUS_SAVE_OFFSET..MY_STATUS_SAVE_OFFSET + MY_STATUS_LEN].copy_from_slice(&ms);
        for id in 0..55 {
            update_block_checksum(&mut raw, id).unwrap();
        }
        assert_eq!(count_invalid_blocks(&raw), 0);

        unlock_all_boutique_clothes(&mut raw).expect("unlock clothes");
        assert_eq!(count_invalid_blocks(&raw), 0);

        let outfit = FashionFields {
            gender: 1,
            skin: 0,
            hair_color: 1,
            hair_style: 4,
            hair_front: 1,
            hat: 27,
            hat_accessory: 18,
            top: 13,
            bottom: 22,
            dress: 0,
            socks: 9,
            shoes: 12,
            bag: 6,
            contacts: true,
            contact_color: 4,
        };
        apply_save_fashion(&mut raw, &outfit).expect("apply save fashion");
        assert_eq!(count_invalid_blocks(&raw), 0);

        let snap = inspect_save_fashion(&raw).expect("inspect fashion");
        assert!(snap.boutique_unlocked);
        assert_eq!(snap.trainer_name, "Serena");
        assert_eq!(snap.gender, 1);
        assert_eq!(snap.fields, outfit);

        let boy = grayscale_custom_boy_fields();
        assert_eq!(boy.hair_front, 1);
        assert_eq!(boy.hair_style, 1);
        assert_eq!(boy.hat, 18);
        assert_eq!(boy.top, 19);
        let raw_boy = encode_fashion(&[0u8; 16], &boy);
        assert_eq!(decode_fashion(&raw_boy, 0), boy);
    }
}
