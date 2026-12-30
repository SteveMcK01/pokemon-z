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

/// Computes defensive multiplier for an attack `(atk, move_id)` with attacker `atk_ability`
/// against a Pokémon with `(def1, def2, def3)` and defender `def_ability`.
/// Handles 3rd types (`Forest's Curse` / `Trick-or-Treat`), `Freeze-Dry` (`573`), `Flying Press`
/// (`560`), `Scrappy` (`113`), and `Mold Breaker` (`104`) / `Turboblaze` (`163`) / `Teravolt` (`164`).
pub fn defensive_multiplier_ex(
    atk: u8,
    move_id: u16,
    atk_ability: u16,
    def1: u8,
    def2: Option<u8>,
    def3: Option<u8>,
    def_ability: u16,
    inverse: bool,
) -> f32 {
    let eff_one = |a: u8, d: u8| -> f32 {
        if move_id == 573 && a == 14 && d == 10 {
            return if inverse { 0.5 } else { 2.0 };
        }
        if atk_ability == 113 && (a == 0 || a == 1) && d == 7 && !inverse {
            return 1.0;
        }
        effectiveness_single(a, d, inverse)
    };

    let mut defs = [u8::MAX; 3];
    let mut n = 0usize;
    for candidate in [Some(def1), def2, def3].into_iter().flatten() {
        if (candidate as usize) < TYPE_COUNT && !defs[..n].contains(&candidate) {
            defs[n] = candidate;
            n += 1;
        }
    }
    if n == 0 {
        defs[0] = 0;
        n = 1;
    }

    let mut mult = 1.0f32;
    for &d in &defs[..n] {
        mult *= eff_one(atk, d);
    }
    if move_id == 560 {
        // Flying Press is dual Fighting + Flying effectiveness in Gen 6.
        for &d in &defs[..n] {
            mult *= eff_one(2, d);
        }
    }

    if !matches!(atk_ability, 104 | 163 | 164) {
        match def_ability {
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
    }
    mult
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
    defensive_multiplier_ex(atk, 0, 0, def1, def2, None, ability_id, inverse)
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

    #[test]
    fn extended_effectiveness_handles_litleo_third_type_special_moves_and_breakers() {
        // Bubble (Water=10) vs Litleo (Fire=9, Normal=0) = 2x
        assert_eq!(
            defensive_multiplier_ex(10, 145, 67, 9, Some(0), None, 79, false),
            2.0
        );
        // Bubble (Water=10) vs Psyduck (Water=10) = 0.5x
        assert_eq!(
            defensive_multiplier_ex(10, 145, 67, 10, None, None, 6, false),
            0.5
        );
        // Forest's Curse adds Grass (11) as type3 onto Litleo (Fire=9, Normal=0) -> Bubble is 1.0x
        assert_eq!(
            defensive_multiplier_ex(10, 145, 67, 9, Some(0), Some(11), 0, false),
            1.0
        );
        // Freeze-Dry (#573, Ice=14) vs Water/Flying (Gyarados) = 4.0x
        assert_eq!(
            defensive_multiplier_ex(14, 573, 0, 10, Some(2), None, 0, false),
            4.0
        );
        // Flying Press (#560, Fighting=1) vs Grass (11) = 1x (Fighting) * 2x (Flying) = 2.0x;
        // vs Normal (0) = 2x (Fighting) * 1x (Flying) = 2.0x
        assert_eq!(
            defensive_multiplier_ex(1, 560, 0, 11, None, None, 0, false),
            2.0
        );
        assert_eq!(
            defensive_multiplier_ex(1, 560, 0, 0, None, None, 0, false),
            2.0
        );
        // Scrappy (113) lets Normal/Fighting hit Ghost (7) cleanly (1.0x)
        assert_eq!(
            defensive_multiplier_ex(0, 33, 113, 7, None, None, 0, false),
            1.0
        );
        // Mold Breaker (104) / Turboblaze (163) / Teravolt (164) ignore Levitate (26)
        assert_eq!(
            defensive_multiplier_ex(4, 89, 104, 13, Some(8), None, 26, false),
            2.0
        );
    }

    #[test]
    fn real_rom_bubble_and_litleo_types_yield_two_x() {
        let rom_path = "/mnt/d/Error Logs & Screen Grabs/Pokemon X (USA) (En,Ja,Fr,De,Es,It,Ko).3ds";
        if !std::path::Path::new(rom_path).exists() {
            return;
        }
        let title = zakuro_fs::Title::load(rom_path).expect("load Pokemon X ROM");
        let gametext = title.read_romfs_file("a/0/7/4").expect("English gametext");
        let personal = title.read_romfs_file("a/2/1/8").expect("personal GARC");
        let evolution = title.read_romfs_file("a/2/1/5").expect("evolution GARC");
        let levelup = title.read_romfs_file("a/2/1/4").expect("levelup GARC");
        let moves = title.read_romfs_file("a/2/1/2").expect("moves GARC");
        let raw = crate::pokexy_dex::RawRomGarcs {
            gametext: &gametext,
            personal: &personal,
            evolution: &evolution,
            levelup: &levelup,
            moves: &moves,
            encdata: None,
            pokedex: None,
            a007_entry0: None,
        };
        let dex = crate::pokexy_dex::extract_dex_cache_from_buffers(
            title.program_id(),
            1,
            &crate::pokexy_config::PokeZConfig::default(),
            &raw,
        )
        .expect("extract dex cache");

        let bubble = dex.moves.iter().find(|m| m.id == 145).expect("Bubble (#145)");
        assert_eq!(bubble.t, 10, "Bubble must be Water (10)");
        let litleo = dex.species.iter().find(|s| s.id == 667).expect("Litleo (#667)");
        assert_eq!((litleo.t1, litleo.t2), (9, 0), "Litleo must be Fire (9) / Normal (0)");
        assert_eq!(
            defensive_multiplier_ex(
                bubble.t,
                bubble.id,
                67,
                litleo.t1,
                (litleo.t2 < 18).then_some(litleo.t2),
                None,
                79,
                false,
            ),
            2.0
        );
    }
}
