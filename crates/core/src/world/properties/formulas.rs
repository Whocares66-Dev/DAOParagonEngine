//! The engine's share of a property's total: what the six attributes add to attack, defense, armour penetration,
//! spellpower, health, mana or stamina and the two resistances, worked out on every read so nothing derived is stored.
//!
//! What happens: a property's row names an engine link (properties.gda's EngineLink); `DerivedFunctionality::Evaluate`
//! (0x0079C5B0) calls the link's formula from the table at 0x00C0F604 with the property's own set, and each formula reads
//! the attributes' totals (1 STR, 2 DEX, 3 WIL, 4 MAG, 5 CUN, 6 CON) through it. A link of 0, 3, 10 or 11, or of 12 or
//! more, shares nothing. A property of no set (the party-wide ones) has no formula: its link is never evaluated
//! (`Evaluate`'s owner test, 0x0079C5B9). The re-entry guard (0x0079C5CD) never trips: the formulas read the attributes,
//! whose rows have no link.

const STRENGTH: i32 = 1;
const DEXTERITY: i32 = 2;
const WILLPOWER: i32 = 3;
const MAGIC: i32 = 4;
const CUNNING: i32 = 5;
const CONSTITUTION: i32 = 6;

/// The attribute total the formulas count from.
const BASELINE: f32 = 10.0;

/// The engine link's share of a total, `total` answering an attribute's total in the same set (0 for one the set lacks,
/// as the routing getters answer). The formulas: 1 `Formula_Attack` 0x0079CB30, 2 `Formula_Defense` 0x0079CC90, 4
/// `Formula_ApBonus` 0x0079CD40, 5 `Formula_SpellPower` 0x0079CDF0, 6 `Formula_Health` 0x0079CEA0, 7
/// `Formula_ManaStamina` 0x0079CF50, 8 `Formula_ResistanceMind` 0x0079D000, 9 `Formula_ResistancePhysical` 0x0079D0F0.
pub(crate) fn share(link: i32, total: impl Fn(i32) -> f32) -> f32 {
    // An attribute's total above the baseline, not below 0.
    let above = |attribute| (total(attribute) - BASELINE).max(0.0);
    match link {
        1 => above(STRENGTH) * 0.5 + above(DEXTERITY) * 0.5,
        2 => above(DEXTERITY),
        4 => above(CUNNING) / 7.0,
        5 => above(MAGIC),
        6 => above(CONSTITUTION) * 5.0,
        7 => above(WILLPOWER) * 5.0,
        // The resistances: three attributes each less the baseline, summed in the exe's order and halved, not floored
        // (0x0079D0B1 to 0x0079D0D4; 0x0079D1A1 to 0x0079D1C2).
        8 => ((total(WILLPOWER) - BASELINE) + (total(MAGIC) - BASELINE) + total(CUNNING) - BASELINE) * 0.5,
        9 => ((total(CONSTITUTION) - BASELINE) + (total(STRENGTH) - BASELINE) + (total(DEXTERITY) - BASELINE)) * 0.5,
        _ => 0.0,
    }
}
