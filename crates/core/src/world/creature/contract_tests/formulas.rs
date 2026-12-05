//! The creature's requirements: the engine links, the share of the six attributes' totals a linked property's total
//! takes (`DerivedFunctionality::Evaluate` and its formulas).

use super::*;

/// A property linked to the formula a case names, from -1000 to 1000 so a negative share shows, its base 0.
const LINKED: i32 = 51;
/// The attributes' ids: strength, dexterity, willpower, magic, cunning, constitution.
const WIL: i32 = 3;
const MAG: i32 = 4;
const CUN: i32 = 5;

/// A case of a link's share: the link, STR DEX WIL MAG CUN CON as bases, one attribute's modifier (id 0: none), an
/// attribute with no row (0: none), the share the linked property's total takes.
struct Share {
    name: &'static str,
    link: i32,
    attributes: [f32; 6],
    modified: (i32, f32),
    missing: i32,
    share: f32,
}

fn share(name: &'static str, link: i32, attributes: [f32; 6], modified: (i32, f32), missing: i32, share: f32) -> Share {
    Share {
        name,
        link,
        attributes,
        modified,
        missing,
        share,
    }
}

/// When a script reads the total of a property with an engine link, the properties shall immediately add the link's
/// formula of the six attributes' totals as they are at that read. [`DerivedFunctionality::Evaluate` 0x0079C5B0 (JGE 12
/// at 0x0079C5C1), `Formula_Attack` 0x0079CB30, `Formula_Defense` 0x0079CC90, `Formula_ApBonus` 0x0079CD40,
/// `Formula_SpellPower` 0x0079CDF0, `Formula_Health` 0x0079CEA0, `Formula_ManaStamina` 0x0079CF50,
/// `Formula_ResistanceMind` 0x0079D000, `Formula_ResistancePhysical` 0x0079D0F0]
#[test]
fn an_engine_link_adds_its_formula_of_the_attributes() {
    const TEN: [f32; 6] = [10.0; 6];
    let none = (0, 0.0);
    #[rustfmt::skip]
    let cases = [
        // Attack: half of each of STR and DEX above 10, each term floored at 0.
        share("attack: STR above 10, halved", 1, [14.0, 10.0, 10.0, 10.0, 10.0, 10.0], none, 0, 2.0),
        share("attack: STR and DEX, fractions kept", 1, [14.0, 13.0, 10.0, 10.0, 10.0, 10.0], none, 0, 3.5),
        share("attack: an odd point keeps its half", 1, [11.0, 10.0, 10.0, 10.0, 10.0, 10.0], none, 0, 0.5),
        share("attack: each term floored at 0", 1, [14.0, 6.0, 10.0, 10.0, 10.0, 10.0], none, 0, 2.0),
        share("attack: both below 10", 1, [8.0, 3.0, 10.0, 10.0, 10.0, 10.0], none, 0, 0.0),
        share("attack: a missing STR counts 0", 1, [14.0, 12.0, 10.0, 10.0, 10.0, 10.0], none, STR, 1.0),
        // Defense: DEX above 10, floored at 0.
        share("defense: DEX's total, its modifier in it", 2, [10.0, 12.0, 10.0, 10.0, 10.0, 10.0], (DEX, 3.0), 0, 5.0),
        share("defense: a fraction kept", 2, [10.0, 10.5, 10.0, 10.0, 10.0, 10.0], none, 0, 0.5),
        share("defense: DEX at 10", 2, TEN, none, 0, 0.0),
        share("defense: DEX below 10", 2, [10.0, 9.0, 10.0, 10.0, 10.0, 10.0], none, 0, 0.0),
        share("defense: a negative modifier under 10", 2, [10.0, 12.0, 10.0, 10.0, 10.0, 10.0], (DEX, -5.0), 0, 0.0),
        share("defense: a missing DEX counts 0", 2, [10.0, 15.0, 10.0, 10.0, 10.0, 10.0], none, DEX, 0.0),
        // Link 3 has no formula; 12 and up are past the table.
        share("link 3 adds nothing", 3, [30.0; 6], none, 0, 0.0),
        share("link 12 adds nothing", 12, [30.0; 6], none, 0, 0.0),
        share("link 40 adds nothing", 40, [30.0; 6], none, 0, 0.0),
        // The bonus to attack points: CUN above 10, over 7.
        share("AP bonus: CUN above 10 over 7", 4, [10.0, 10.0, 10.0, 10.0, 20.0, 10.0], (CUN, 4.0), 0, 2.0),
        share("AP bonus: a fraction kept", 4, [10.0, 10.0, 10.0, 10.0, 13.5, 10.0], none, 0, 0.5),
        share("AP bonus: CUN at 10", 4, TEN, none, 0, 0.0),
        share("AP bonus: under 10 by a modifier", 4, [10.0, 10.0, 10.0, 10.0, 17.0, 10.0], (CUN, -10.0), 0, 0.0),
        share("AP bonus: a missing CUN counts 0", 4, [10.0, 10.0, 10.0, 10.0, 31.0, 10.0], none, CUN, 0.0),
        // Spell power: MAG above 10.
        share("spell power: MAG above 10", 5, [10.0, 10.0, 10.0, 14.0, 10.0, 10.0], (MAG, 2.0), 0, 6.0),
        share("spell power: a fraction kept", 5, [10.0, 10.0, 10.0, 10.25, 10.0, 10.0], none, 0, 0.25),
        share("spell power: MAG below 10", 5, [10.0, 10.0, 10.0, 3.0, 10.0, 10.0], none, 0, 0.0),
        share("spell power: a missing MAG counts 0", 5, [10.0, 10.0, 10.0, 31.0, 10.0, 10.0], none, MAG, 0.0),
        // Health: CON above 10, times 5.
        share("health: CON above 10 times 5", 6, [10.0, 10.0, 10.0, 10.0, 10.0, 12.0], (CON, 3.0), 0, 25.0),
        share("health: a fraction kept", 6, [10.0, 10.0, 10.0, 10.0, 10.0, 10.5], none, 0, 2.5),
        share("health: CON below 10", 6, [10.0, 10.0, 10.0, 10.0, 10.0, 3.0], none, 0, 0.0),
        share("health: a missing CON counts 0", 6, [10.0, 10.0, 10.0, 10.0, 10.0, 31.0], none, CON, 0.0),
        // Mana or stamina: WIL above 10, times 5.
        share("mana: WIL above 10 times 5", 7, [10.0, 10.0, 13.0, 10.0, 10.0, 10.0], (WIL, 1.0), 0, 20.0),
        share("mana: a fraction kept", 7, [10.0, 10.0, 10.25, 10.0, 10.0, 10.0], none, 0, 1.25),
        share("mana: WIL below 10", 7, [10.0, 10.0, 3.0, 10.0, 10.0, 10.0], none, 0, 0.0),
        share("mana: a missing WIL counts 0", 7, [10.0, 10.0, 31.0, 10.0, 10.0, 10.0], none, WIL, 0.0),
        // Mind resistance: half of (WIL - 10) + (MAG - 10) + (CUN - 10), neither floored nor kept above 0.
        share("mind: all at 10", 8, TEN, none, 0, 0.0),
        share("mind: MAG 12", 8, [10.0, 10.0, 10.0, 12.0, 10.0, 10.0], none, 0, 1.0),
        share("mind: WIL 12", 8, [10.0, 10.0, 12.0, 10.0, 10.0, 10.0], none, 0, 1.0),
        share("mind: CUN 12", 8, [10.0, 10.0, 10.0, 10.0, 12.0, 10.0], none, 0, 1.0),
        share("mind: MAG 12, WIL 14, CUN 16", 8, [10.0, 10.0, 14.0, 12.0, 16.0, 10.0], none, 0, 6.0),
        share("mind: all at 4, below 0", 8, [10.0, 10.0, 4.0, 4.0, 4.0, 10.0], none, 0, -9.0),
        share("mind: an odd sum keeps its half", 8, [10.0, 10.0, 9.0, 11.0, 9.0, 10.0], none, 0, -0.5),
        share("mind: MAG's total, its modifier in it", 8, [10.0, 10.0, 10.0, 8.0, 10.0, 10.0], (MAG, 4.0), 0, 1.0),
        share("mind: a missing CUN counts 0, not 10", 8, [10.0, 10.0, 10.0, 10.0, 31.0, 10.0], none, CUN, -5.0),
        // The three are summed before the sum is made a float: summed float by float this is a step under 11.55.
        share("mind: the sum is rounded once", 8, [10.0, 10.0, 10.0, 16.0, 27.1, 10.0], none, 0, 11.55),
        // Physical resistance: half of (STR - 10) + (CON - 10) + (DEX - 10), neither floored nor kept above 0.
        share("physical: all at 10", 9, TEN, none, 0, 0.0),
        share("physical: STR 12", 9, [12.0, 10.0, 10.0, 10.0, 10.0, 10.0], none, 0, 1.0),
        share("physical: DEX 12", 9, [10.0, 12.0, 10.0, 10.0, 10.0, 10.0], none, 0, 1.0),
        share("physical: CON 12", 9, [10.0, 10.0, 10.0, 10.0, 10.0, 12.0], none, 0, 1.0),
        share("physical: STR 12, CON 14, DEX 16", 9, [12.0, 16.0, 10.0, 10.0, 10.0, 14.0], none, 0, 6.0),
        share("physical: all at 4, below 0", 9, [4.0, 4.0, 10.0, 10.0, 10.0, 4.0], none, 0, -9.0),
        share("physical: an odd sum keeps its half", 9, [11.0, 9.0, 10.0, 10.0, 10.0, 9.0], none, 0, -0.5),
        share("physical: STR's total, its modifier in it", 9, [8.0, 10.0, 10.0, 10.0, 10.0, 10.0], (STR, 4.0), 0, 1.0),
        share("physical: a missing DEX counts 0, not 10", 9, [10.0, 31.0, 10.0, 10.0, 10.0, 10.0], none, DEX, -5.0),
        // Summed float by float this is a step over 8.4.
        share("physical: the sum is rounded once", 9, [25.9, 10.6, 10.0, 10.0, 10.0, 10.3], none, 0, 8.4),
    ];
    for case in cases {
        let mut changed = vec![(LINKED, Some(row(Kind::Attribute, -1000.0, 1000.0, case.link)))];
        if case.missing != 0 {
            changed.push((case.missing, None));
        }
        let (mut w, area) = world_with(&changed);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        for (id, base) in (1..=6).zip(case.attributes) {
            set(&mut w, c, id, BASE, base);
        }
        if case.modified.0 != 0 {
            set(&mut w, c, case.modified.0, MODIFIER, case.modified.1);
        }
        set(&mut w, c, LINKED, BASE, 0.0);
        assert_eq!(get(&mut w, c, LINKED, TOTAL), case.share, "{}", case.name);
    }

    // Worked out at each read, nothing stored: the attack's share follows STR's modifier.
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, c, STR, BASE, 14.0);
    set(&mut w, c, ATTACK, BASE, 1.0);
    assert_eq!(get(&mut w, c, ATTACK, TOTAL), 3.0);
    set(&mut w, c, STR, MODIFIER, 6.0);
    assert_eq!(get(&mut w, c, ATTACK, TOTAL), 6.0, "at the next read");
}
