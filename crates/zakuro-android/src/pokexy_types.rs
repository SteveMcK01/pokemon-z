//! Gen 6 18-type effectiveness chart (Fairy included, Steel neutral to Ghost & Dark),
//! ability modifiers, and Inverse Battle calculation for Pokémon X & Y.

use serde::Serialize;

pub const TYPE_COUNT: usize = 18;

pub const TYPE_NAMES: [&str; TYPE_COUNT] = [
    "Normal", "Fighting", "Flying", "Poison", "Ground", "Rock", "Bug", "Ghost", "Steel",
    "Fire", "Water", "Grass", "Electric", "Psychic", "Ice", "Dragon", "Dark", "Fairy",
];

// Attacking row (0..17) x Defending col (0..17), scaled by 2:
//   0 = 0x (immune), 1 = 0.5x (not very effective), 2 = 1x (neutral), 4 = 2x (super effective).
#[rustfmt::skip]
const CHART_X2: [[u8; TYPE_COUNT]; TYPE_COUNT] = [
    // Nrm Fgt Fly Poi Grd Rck Bug Ghs Stl Fir Wtr Grs Elc Psy Ice Drg Drk Fry
    [   2,  2,  2,  2,  2,  1,  2,  0,  1,  2,  2,  2,  2,  2,  2,  2,  2,  2 ], // Normal
    [   4,  2,  1,  1,  2,  4,  1,  0,  4,  2,  2,  2,  2,  1,  4,  2,  4,  1 ], // Fighting
    [   2,  4,  2,  2,  2,  1,  4,  2,  1,  2,  2,  4,  1,  2,  2,  2,  2,  2 ], // Flying
    [   2,  2,  2,  1,  1,  1,  2,  1,  0,  2,  2,  4,  2,  2,  2,  2,  2,  4 ], // Poison
    [   2,  2,  0,  4,  2,  4,  1,  2,  4,  4,  2,  1,  4,  2,  2,  2,  2,  2 ], // Ground
    [   2,  1,  4,  2,  1,  2,  4,  2,  1,  4,  2,  2,  2,  2,  4,  2,  2,  2 ], // Rock
    [   2,  1,  1,  1,  2,  2,  2,  1,  1,  1,  2,  4,  2,  4,  2,  2,  4,  1 ], // Bug
    [   0,  2,  2,  2,  2,  2,  2,  4,  2,  2,  2,  2,  2,  4,  2,  2,  1,  2 ], // Ghost (Steel=1x)
    [   2,  2,  2,  2,  2,  4,  2,  2,  1,  1,  1,  2,  1,  2,  4,  2,  2,  4 ], // Steel
    [   2,  2,  2,  2,  2,  1,  4,  2,  4,  1,  1,  4,  2,  2,  4,  1,  2,  2 ], // Fire
    [   2,  2,  2,  2,  4,  4,  2,  2,  2,  4,  1,  1,  2,  2,  2,  1,  2,  2 ], // Water
    [   2,  2,  1,  1,  4,  4,  1,  2,  1,  1,  4,  1,  2,  2,  2,  1,  2,  2 ], // Grass
    [   2,  2,  4,  2,  0,  2,  2,  2,  2,  2,  4,  1,  1,  2,  2,  1,  2,  2 ], // Electric
    [   2,  4,  2,  4,  2,  2,  2,  2,  1,  2,  2,  2,  2,  1,  2,  2,  0,  2 ], // Psychic
    [   2,  2,  4,  2,  4,  2,  2,  2,  1,  1,  1,  4,  2,  2,  1,  4,  2,  2 ], // Ice
    [   2,  2,  2,  2,  2,  2,  2,  2,  1,  2,  2,  2,  2,  2,  2,  4,  2,  0 ], // Dragon
    [   2,  1,  2,  2,  2,  2,  2,  4,  2,  2,  2,  2,  2,  4,  2,  2,  1,  1 ], // Dark (Steel=1x)
    [   2,  4,  2,  1,  2,  2,  2,  2,  1,  1,  2,  2,  2,  2,  2,  4,  4,  2 ], // Fairy
];

pub fn type_name(id: u8) -> &'static str {
    TYPE_NAMES.get(id as usize).copied().unwrap_or("Unknown")
}

/// Returns single-type multiplier (`0.0`, `0.5`, `1.0`, `2.0`).
pub fn effectiveness_single(atk: u8, def: u8, inverse: bool) -> f32 {
    if atk as usize >= TYPE_COUNT || def as usize >= TYPE_COUNT {
        return 1.0;
    }
    let raw = CHART_X2[atk as usize][def as usize];
    if inverse {
        match raw {
            0 | 1 => 2.0,
            4 => 0.5,
            _ => 1.0,
        }
    } else {
        raw as f32 * 0.5
    }
}

/// Computes defensive multiplier for a Pokémon with `(def1, def2)` + `ability_id`.
/// Known defensive abilities match PKHeX Gen 6 Ability IDs:
/// - 10 Volt Absorb / 31 Lightning Rod / 78 Motor Drive -> Electric 0x
/// - 11 Water Absorb / 114 Storm Drain -> Water 0x
/// - 87 Dry Skin -> Water 0x, Fire *1.25
/// - 18 Flash Fire -> Fire 0x
/// - 26 Levitate -> Ground 0x
/// - 157 Sap Sipper -> Grass 0x
/// - 47 Thick Fat -> Fire *0.5, Ice *0.5
/// - 85 Heatproof -> Fire *0.5
/// - 111 Filter / 116 Solid Rock -> SE *0.75
/// - 25 Wonder Guard -> non-SE becomes 0x
pub fn defensive_multiplier(
    atk: u8,
    def1: u8,
    def2: Option<u8>,
    ability_id: u16,
    inverse: bool,
) -> f32 {
    let mut mult = effectiveness_single(atk, def1, inverse);
    if let Some(d2) = def2 {
        if d2 != def1 && (d2 as usize) < TYPE_COUNT {
            mult *= effectiveness_single(atk, d2, inverse);
        }
    }

    match ability_id {
        10 | 31 | 78 if atk == 12 => return 0.0,
        11 | 114 if atk == 10 => return 0.0,
        87 if atk == 10 => return 0.0,
        87 if atk == 9 => mult *= 1.25,
        18 if atk == 9 => return 0.0,
        26 if atk == 4 => return 0.0,
        157 if atk == 11 => return 0.0,
        47 if atk == 9 || atk == 14 => mult *= 0.5,
        85 if atk == 9 => mult *= 0.5,
        25 if mult <= 1.0 => return 0.0,
        111 | 116 if mult > 1.0 => mult *= 0.75,
        _ => {}
    }
    mult
}

#[derive(Debug, Clone, Serialize)]
pub struct MatchupEntry {
    pub type_id: u8,
    pub name: &'static str,
    pub multiplier: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DefensiveMatchup {
    pub type1: u8,
    pub type2: Option<u8>,
    pub ability_id: u16,
    pub inverse: bool,
    pub quad_weak: Vec<MatchupEntry>,
    pub weak: Vec<MatchupEntry>,
    pub neutral: Vec<MatchupEntry>,
    pub resist: Vec<MatchupEntry>,
    pub quad_resist: Vec<MatchupEntry>,
    pub immune: Vec<MatchupEntry>,
}

pub fn defensive_matchup(
    def1: u8,
    def2: Option<u8>,
    ability_id: u16,
    inverse: bool,
) -> DefensiveMatchup {
    let d1 = if (def1 as usize) < TYPE_COUNT { def1 } else { 0 };
    let d2 = def2.filter(|&t| (t as usize) < TYPE_COUNT && t != d1);
    let mut out = DefensiveMatchup {
        type1: d1,
        type2: d2,
        ability_id,
        inverse,
        quad_weak: Vec::new(),
        weak: Vec::new(),
        neutral: Vec::new(),
        resist: Vec::new(),
        quad_resist: Vec::new(),
        immune: Vec::new(),
    };

    for atk in 0..(TYPE_COUNT as u8) {
        let m = defensive_multiplier(atk, d1, d2, ability_id, inverse);
        let entry = MatchupEntry {
            type_id: atk,
            name: type_name(atk),
            multiplier: m,
        };
        if m == 0.0 {
            out.immune.push(entry);
        } else if m >= 3.9 {
            out.quad_weak.push(entry);
        } else if m > 1.05 {
            out.weak.push(entry);
        } else if m <= 0.26 {
            out.quad_resist.push(entry);
        } else if m < 0.95 {
            out.resist.push(entry);
        } else {
            out.neutral.push(entry);
        }
    }
    out
}

pub fn type_matchup_json(def1: u8, def2: i32, ability_id: u16, inverse: bool) -> String {
    let d2 = u8::try_from(def2).ok().filter(|&v| (v as usize) < TYPE_COUNT);
    let summary = defensive_matchup(def1, d2, ability_id, inverse);
    serde_json::to_string(&summary).unwrap_or_else(|_| "{}".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gen6_fairy_and_steel_rules() {
        // Steel takes 1x from Ghost (7) and Dark (16) in Gen 6+
        assert_eq!(effectiveness_single(7, 8, false), 1.0);
        assert_eq!(effectiveness_single(16, 8, false), 1.0);
        // Dragon (15) -> Fairy (17) is 0x
        assert_eq!(effectiveness_single(15, 17, false), 0.0);
        // Fairy (17) -> Fighting (1)/Dragon (15)/Dark (16) is 2x
        assert_eq!(effectiveness_single(17, 1, false), 2.0);
        assert_eq!(effectiveness_single(17, 15, false), 2.0);
        assert_eq!(effectiveness_single(17, 16, false), 2.0);
        // Fairy (17) -> Poison (3)/Steel (8)/Fire (9) is 0.5x
        assert_eq!(effectiveness_single(17, 3, false), 0.5);
        assert_eq!(effectiveness_single(17, 8, false), 0.5);
        assert_eq!(effectiveness_single(17, 9, false), 0.5);
    }

    #[test]
    fn dual_type_abilities_and_inverse() {
        // Charizard (Fire 9 / Flying 2): 4x weak to Rock (5)
        assert_eq!(defensive_multiplier(5, 9, Some(2), 0, false), 4.0);
        // Bronzong (Steel 8 / Psychic 13) + Levitate (26): Ground (4) is 0x
        assert_eq!(defensive_multiplier(4, 8, Some(13), 26, false), 0.0);
        // Shedinja (Bug 6 / Ghost 7) + Wonder Guard (25): Normal (0) is 0x, Fire (9) is 2x
        assert_eq!(defensive_multiplier(0, 6, Some(7), 25, false), 0.0);
        assert_eq!(defensive_multiplier(9, 6, Some(7), 25, false), 2.0);
        // Inverse battle flips Dragon (15) -> Fairy (17) to 2x!
        assert_eq!(defensive_multiplier(15, 17, None, 0, true), 2.0);
        // Thick Fat (47) halves Ice (14) and Fire (9)
        assert_eq!(defensive_multiplier(14, 11, None, 47, false), 1.0);
    }
}
