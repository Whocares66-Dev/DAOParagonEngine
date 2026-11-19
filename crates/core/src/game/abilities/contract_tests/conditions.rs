//! The gate's requirements: an ability's use conditions (`ForScript_CanUseConditionedAbility` 0x0071C310: the weapons,
//! the appearance's group 0x0071A210, the class, the mode 0x0066DD60) and the script commands over them
//! (CanUseConditionedAbility 0x0066C1F0, GetConditionedAbilities 0x006743A0); and IsConjuring (0x00659CC0), the
//! use-ability command's.

use super::*;
use crate::game::abilities::gate::{
    REASON_APPEARANCE_GROUP, REASON_DUAL, REASON_MELEE, REASON_MODE, REASON_RANGED, REASON_SHIELD, REASON_TWO_HANDED,
    use_conditions,
};
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};
use crate::scripting::commands::names::{
    CAN_USE_CONDITIONED_ABILITY, GET_CONDITIONED_ABILITIES, IS_CONJURING, SET_APPEARANCE_TYPE,
};
use crate::test_support::ANY;

/// The ability every conditions row of this file is.
const CONDITIONED: i32 = 1;
/// The mode the conditioned ability's Condition_Mode names.
const COND_MODE: i32 = 200;
/// The appearance row whose group (0b10) the conditioned ability asks.
const IN_GROUP: i32 = 5;
const OUT_OF_GROUP: i32 = 4;
/// bitm_base rows by Type: a melee weapon, a shield, a staff (no melee), a bow; a two-handed melee weapon.
const SWORD: i32 = 2;
const A_SHIELD: i32 = 3;
const STAFF: i32 = 5;
const BOW: i32 = 6;
const GREATSWORD: i32 = 7;
/// The conditions' bits (abi_base `Conditions`).
const MELEE_BIT: i32 = 0x1;
const SHIELD_BIT: i32 = 0x2;
const RANGED_BIT: i32 = 0x4;
const MODE_BIT: i32 = 0x10;
const DUAL_BIT: i32 = 0x40;
const TWO_HANDED_BIT: i32 = 0x80;
const GROUP_BIT: i32 = 0x100;
/// Every condition asked.
const ALL: i32 = -1;
/// The classes: warrior, mage, rogue, and one of none of the three.
const WARRIOR: i32 = 1;
const MAGE: i32 = 2;
const ROGUE: i32 = 3;
const NO_CLASS: i32 = 4;

/// The conditioned ability's row with `conditions`, its Condition_AppGroup 0b10 and Condition_Mode [`COND_MODE`];
/// apr_base [`IN_GROUP`] in group 0b10, any other row 0b01; bitm_base's bases by Type, the greatsword two-handed.
fn cond_rows(conditions: i32) -> TableRows {
    let mut rows = TableRows::default()
        .int(abi_base::ID, "Conditions", CONDITIONED, conditions)
        .int(abi_base::ID, "Condition_AppGroup", CONDITIONED, 0b10)
        .int(abi_base::ID, "Condition_Mode", CONDITIONED, COND_MODE)
        .int(2, "AppearanceRestrictionGroup", IN_GROUP, 0b10)
        .int(2, "AppearanceRestrictionGroup", ANY, 0b01)
        .int(bitm_base::ID, "Type", GREATSWORD, 2)
        .int(bitm_base::ID, "EquippableSlots", GREATSWORD, 1)
        .int(bitm_base::ID, "EquippableSlots", ANY, 2);
    for base in [SWORD, A_SHIELD, STAFF, BOW] {
        rows = rows.int(bitm_base::ID, "Type", base, base);
    }
    rows
}

/// A creature holding `main` and `off` (`None` an empty hand) in its active set, of appearance [`IN_GROUP`], class
/// `class`, with [`COND_MODE`] on.
fn armed(main: Option<i32>, off: Option<i32>, class: i32) -> (World, u32) {
    let (mut w, c) = scene();
    for (slot, base) in [(SLOT_MAIN, main), (SLOT_OFFHAND, off)] {
        if let Some(base) = base {
            owned_item(&mut w, c, base, -1, "i", Some(slot));
        }
    }
    of_appearance(&mut w, c, IN_GROUP);
    of_class(&mut w, c, class);
    in_modes(&mut w, c, &[COND_MODE]);
    (w, c)
}

/// The use conditions of the conditioned ability for `c`, `mask` asked, with `rows`: whether they hold, and the line
/// left written.
fn conditions_with(w: &mut World, rows: &TableRows, c: u32, mask: i32) -> (bool, Option<i32>) {
    rule_with(w, rows, |f| {
        use_conditions(f.game.world, f.game.tables(), c, CONDITIONED, mask)
    })
}

/// The use conditions of a conditioned ability whose Conditions are `conditions`, `mask` asked.
fn conditions(w: &mut World, c: u32, conditions: i32, mask: i32) -> (bool, Option<i32>) {
    conditions_with(w, &cond_rows(conditions), c, mask)
}

/// When an ability's use conditions are asked with a mask, the gate shall immediately test only Conditions & the mask,
/// none in both passing with no line written. [ForScript_CanUseConditionedAbility 0x0071C310: AND at 0x0071C34A,
/// 0x0071C35A]
#[test]
fn only_the_asked_conditions_are_tested() {
    struct Row {
        case: &'static str,
        conditions: i32,
        mask: i32,
        answer: (bool, Option<i32>),
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "ranged, melee asked: passes", conditions: RANGED_BIT, mask: MELEE_BIT, answer: (true, None) },
        Row { case: "ranged, nothing asked: passes", conditions: RANGED_BIT, mask: 0, answer: (true, None) },
        Row { case: "ranged, ranged asked: refused", conditions: RANGED_BIT, mask: RANGED_BIT, answer: (false, Some(REASON_RANGED)) },
        Row { case: "no Conditions, all asked: passes", conditions: 0, mask: ALL, answer: (true, None) },
    ];
    for row in rows {
        let (mut w, c) = armed(None, None, WARRIOR);
        assert_eq!(
            conditions(&mut w, c, row.conditions, row.mask),
            row.answer,
            "{}",
            row.case
        );
    }
}

/// When an ability's weapon conditions are asked, the gate shall immediately test them in this order: ranged (deciding
/// alone), melee, shield, dual (the last deciding), two-handed (at once), lines kept.
/// [ForScript_CanUseConditionedAbility 0x0071C310: 0x0071C3D0..0x0071C3E6, 0x0071C3FD..0x0071C40F, 0x0071C41D,
/// 0x0071C42E, 0x0071C447..0x0071C44E, IsTwoHanded 0x00A664C0, 0x0071C47A, 0x0071C486, 0x0071C4A4]
#[test]
fn the_weapon_conditions_are_tested_in_their_order() {
    struct Row {
        case: &'static str,
        main: Option<i32>,
        off: Option<i32>,
        conditions: i32,
        answer: (bool, Option<i32>),
    }
    let weapons = RANGED_BIT | MELEE_BIT | SHIELD_BIT | DUAL_BIT | TWO_HANDED_BIT;
    #[rustfmt::skip]
    let rows = [
        Row { case: "ranged: a bow decides alone, every weapon bit asked", main: Some(BOW), off: None, conditions: weapons, answer: (true, None) },
        Row { case: "ranged: a sword and a shield", main: Some(SWORD), off: Some(A_SHIELD), conditions: RANGED_BIT, answer: (false, Some(REASON_RANGED)) },
        Row { case: "ranged: a bow in the off hand", main: None, off: Some(BOW), conditions: RANGED_BIT, answer: (false, Some(REASON_RANGED)) },
        Row { case: "melee: a sword", main: Some(SWORD), off: None, conditions: MELEE_BIT, answer: (true, None) },
        Row { case: "melee: a sword in the off hand", main: Some(STAFF), off: Some(SWORD), conditions: MELEE_BIT, answer: (true, None) },
        Row { case: "melee: an empty main hand, a shield", main: None, off: Some(A_SHIELD), conditions: MELEE_BIT, answer: (true, None) },
        Row { case: "melee: both hands empty", main: None, off: None, conditions: MELEE_BIT, answer: (true, None) },
        Row { case: "melee: a staff", main: Some(STAFF), off: None, conditions: MELEE_BIT, answer: (false, Some(REASON_MELEE)) },
        Row { case: "melee: a bow and a shield", main: Some(BOW), off: Some(A_SHIELD), conditions: MELEE_BIT, answer: (false, Some(REASON_MELEE)) },
        Row { case: "shield: in the off hand", main: Some(SWORD), off: Some(A_SHIELD), conditions: SHIELD_BIT, answer: (true, None) },
        Row { case: "shield: in the main hand", main: Some(A_SHIELD), off: None, conditions: SHIELD_BIT, answer: (false, Some(REASON_SHIELD)) },
        Row { case: "dual: a sword in each hand", main: Some(SWORD), off: Some(SWORD), conditions: DUAL_BIT, answer: (true, None) },
        Row { case: "dual: the main hand alone", main: Some(SWORD), off: None, conditions: DUAL_BIT, answer: (false, Some(REASON_DUAL)) },
        Row { case: "dual: the off hand alone", main: None, off: Some(SWORD), conditions: DUAL_BIT, answer: (false, Some(REASON_DUAL)) },
        Row { case: "dual: a sword and a shield", main: Some(SWORD), off: Some(A_SHIELD), conditions: DUAL_BIT, answer: (false, Some(REASON_DUAL)) },
        Row { case: "two-handed: a greatsword", main: Some(GREATSWORD), off: None, conditions: TWO_HANDED_BIT, answer: (true, None) },
        Row { case: "two-handed after a failed shield: passes, shield's line kept", main: Some(GREATSWORD), off: None, conditions: SHIELD_BIT | TWO_HANDED_BIT, answer: (true, Some(REASON_SHIELD)) },
        Row { case: "two-handed: one-handed", main: Some(SWORD), off: None, conditions: TWO_HANDED_BIT, answer: (false, Some(REASON_TWO_HANDED)) },
        Row { case: "two-handed: a staff, melee asked too", main: Some(STAFF), off: None, conditions: MELEE_BIT | TWO_HANDED_BIT, answer: (false, Some(REASON_TWO_HANDED)) },
        Row { case: "the last decides: melee passes, shield fails", main: Some(SWORD), off: None, conditions: MELEE_BIT | SHIELD_BIT, answer: (false, Some(REASON_SHIELD)) },
        Row { case: "the last decides: shield fails, dual passes", main: Some(SWORD), off: Some(SWORD), conditions: SHIELD_BIT | DUAL_BIT, answer: (true, Some(REASON_SHIELD)) },
        Row { case: "the last decides: shield passes, dual fails", main: Some(SWORD), off: Some(A_SHIELD), conditions: SHIELD_BIT | DUAL_BIT, answer: (false, Some(REASON_DUAL)) },
        Row { case: "melee fails, shield passes: melee's line kept", main: Some(STAFF), off: Some(A_SHIELD), conditions: MELEE_BIT | SHIELD_BIT, answer: (true, Some(REASON_MELEE)) },
    ];
    for row in rows {
        let (mut w, c) = armed(row.main, row.off, WARRIOR);
        assert_eq!(conditions(&mut w, c, row.conditions, ALL), row.answer, "{}", row.case);
    }
}

/// When the appearance group is asked, the gate shall immediately pass exactly when Condition_AppGroup shares a bit
/// with the group of the appearance's row (its low 16 bits), else refuse with 383166.
/// [ForScript_CanUseConditionedAbility 0x0071C310: 0x0071C4B8, 0x0071C4BA; GetRestrictionGroup 0x0071A210: 0x0071A21F,
/// MOVZX; SETAPPEARANCETYPE 0x00674C80]
#[test]
fn the_appearance_group_needs_a_shared_bit() {
    struct Row {
        case: &'static str,
        appearance: i32,
        by_script: bool,
        app_group: i32,
        asked: i32,
        passes: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "row 2 (0b0110), the group 0b0010", appearance: 2, by_script: false, app_group: 0b0010, asked: GROUP_BIT, passes: true },
        Row { case: "row 2, the group 0b1000", appearance: 2, by_script: false, app_group: 0b1000, asked: GROUP_BIT, passes: false },
        Row { case: "row 1 (0b0001), the group 0b0010", appearance: 1, by_script: false, app_group: 0b0010, asked: GROUP_BIT, passes: false },
        Row { case: "row 1, the group 0b1000", appearance: 1, by_script: false, app_group: 0b1000, asked: GROUP_BIT, passes: false },
        Row { case: "row 3 (no group)", appearance: 3, by_script: false, app_group: 0b0010, asked: GROUP_BIT, passes: false },
        Row { case: "row 65538 set by a script: row 2", appearance: 65_536 + 2, by_script: true, app_group: 0b0010, asked: GROUP_BIT, passes: true },
        Row { case: "row 3, the group bit not asked: nothing asked", appearance: 3, by_script: false, app_group: 0b0010, asked: 0, passes: true },
        Row { case: "row 3, melee asked", appearance: 3, by_script: false, app_group: 0b0010, asked: MELEE_BIT, passes: true },
        Row { case: "row 3, the class bits asked", appearance: 3, by_script: false, app_group: 0b0010, asked: 0xE00, passes: true },
    ];
    for row in rows {
        let group_rows = TableRows::default()
            .int(abi_base::ID, "Conditions", CONDITIONED, GROUP_BIT)
            .int(abi_base::ID, "Condition_AppGroup", CONDITIONED, row.app_group)
            .int(2, "AppearanceRestrictionGroup", 1, 0b0001)
            .int(2, "AppearanceRestrictionGroup", 2, 0b0110)
            .int(2, "AppearanceRestrictionGroup", ANY, 0);
        let (mut w, c) = scene();
        if row.by_script {
            of_appearance(&mut w, c, 1);
            run_with(
                &mut w,
                &group_rows,
                c,
                SET_APPEARANCE_TYPE,
                &[O(c), I(row.appearance), I(0)],
            );
        } else {
            of_appearance(&mut w, c, row.appearance);
        }
        let expected = if row.passes {
            (true, None)
        } else {
            (false, Some(REASON_APPEARANCE_GROUP))
        };
        assert_eq!(
            conditions_with(&mut w, &group_rows, c, row.asked),
            expected,
            "{}",
            row.case
        );
    }
    let (mut w, c) = armed(None, None, WARRIOR);
    assert_eq!(
        conditions(&mut w, c, GROUP_BIT, ALL),
        (true, None),
        "the armed creature's own group"
    );
    of_appearance(&mut w, c, OUT_OF_GROUP);
    assert_eq!(
        conditions(&mut w, c, GROUP_BIT, ALL),
        (false, Some(REASON_APPEARANCE_GROUP)),
        "another row"
    );
}

/// When a class bit is asked, the gate shall immediately refuse a warrior, mage or rogue lacking its own bit with its
/// own line (383167, 383168, 383169), any other class passing. [ForScript_CanUseConditionedAbility 0x0071C310:
/// 0x0071C526, 0x0071C566, 0x0071C596]
#[test]
fn a_class_bit_refuses_a_class_without_its_own() {
    struct Row {
        case: &'static str,
        class: i32,
        conditions: i32,
        answer: (bool, Option<i32>),
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a warrior, its own bit", class: WARRIOR, conditions: 0x800, answer: (true, None) },
        Row { case: "a warrior, the others'", class: WARRIOR, conditions: 0x600, answer: (false, Some(0x5D8BF)) },
        Row { case: "a mage, its own bit", class: MAGE, conditions: 0x200, answer: (true, None) },
        Row { case: "a mage, the others'", class: MAGE, conditions: 0xC00, answer: (false, Some(0x5D8C0)) },
        Row { case: "a rogue, its own bit", class: ROGUE, conditions: 0x400, answer: (true, None) },
        Row { case: "a rogue, the others'", class: ROGUE, conditions: 0xA00, answer: (false, Some(0x5D8C1)) },
        Row { case: "another class, a mage's bit", class: NO_CLASS, conditions: 0x200, answer: (true, None) },
    ];
    for row in rows {
        let (mut w, c) = armed(None, None, row.class);
        assert_eq!(conditions(&mut w, c, row.conditions, ALL), row.answer, "{}", row.case);
    }
}

/// When the mode condition is asked, the gate shall immediately pass exactly while Condition_Mode's whole id is
/// anywhere in the modal list, else refuse with 311941. [ForScript_CanUseConditionedAbility 0x0071C310:
/// HasActiveModalAbility 0x0066DD60 at 0x0071C5F2; VectorContains 0x008663A0: 0x008663E0, 0x008663E4..0x008663E9]
#[test]
fn the_mode_condition_needs_the_mode_listed() {
    struct Row {
        case: &'static str,
        listed: &'static [i32],
        passes: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "listed alone", listed: &[COND_MODE], passes: true },
        Row { case: "no mode on", listed: &[], passes: false },
        Row { case: "other modes", listed: &[7, 9], passes: false },
        Row { case: "last of several", listed: &[7, 9, COND_MODE], passes: true },
        Row { case: "among others", listed: &[7, COND_MODE, 9], passes: true },
        Row { case: "ids sharing only its low bits", listed: &[COND_MODE | 0x100, COND_MODE | 0x1_0000, COND_MODE - 256], passes: false },
    ];
    for row in rows {
        let (mut w, c) = armed(None, None, WARRIOR);
        in_modes(&mut w, c, row.listed);
        let expected = if row.passes {
            (true, None)
        } else {
            (false, Some(REASON_MODE))
        };
        assert_eq!(conditions(&mut w, c, MODE_BIT, ALL), expected, "{}", row.case);
    }
}

/// When several kinds of condition fail, the gate shall immediately answer the first in this order: the weapons, the
/// appearance group, the class, the mode; all holding, it passes with no line. [ForScript_CanUseConditionedAbility
/// 0x0071C310: 0x0071C4B0, 0x0071C51E, 0x0071C5BC, 0x0071C34E, 0x0071C609]
#[test]
fn the_first_kind_of_condition_to_fail_answers() {
    struct Row {
        case: &'static str,
        main: Option<i32>,
        off: Option<i32>,
        appearance: i32,
        class: i32,
        mode_on: bool,
        conditions: i32,
        answer: (bool, Option<i32>),
    }
    let all = RANGED_BIT | GROUP_BIT | 0x800 | MODE_BIT;
    let all_but_ranged = MELEE_BIT | SHIELD_BIT | GROUP_BIT | 0x800 | MODE_BIT;
    #[rustfmt::skip]
    let rows = [
        Row { case: "everything failing: the weapons", main: None, off: None, appearance: OUT_OF_GROUP, class: MAGE, mode_on: false, conditions: all, answer: (false, Some(REASON_RANGED)) },
        Row { case: "a bow: the group", main: Some(BOW), off: None, appearance: OUT_OF_GROUP, class: MAGE, mode_on: false, conditions: all, answer: (false, Some(REASON_APPEARANCE_GROUP)) },
        Row { case: "in the group: the class", main: Some(BOW), off: None, appearance: IN_GROUP, class: MAGE, mode_on: false, conditions: all, answer: (false, Some(0x5D8C0)) },
        Row { case: "a warrior: the mode", main: Some(BOW), off: None, appearance: IN_GROUP, class: WARRIOR, mode_on: false, conditions: all, answer: (false, Some(REASON_MODE)) },
        Row { case: "the mode on: passes", main: Some(BOW), off: None, appearance: IN_GROUP, class: WARRIOR, mode_on: true, conditions: all, answer: (true, None) },
        Row { case: "a sword and a shield, every test holding", main: Some(SWORD), off: Some(A_SHIELD), appearance: IN_GROUP, class: WARRIOR, mode_on: true, conditions: all_but_ranged, answer: (true, None) },
    ];
    for row in rows {
        let (mut w, c) = armed(row.main, row.off, row.class);
        of_appearance(&mut w, c, row.appearance);
        if !row.mode_on {
            in_modes(&mut w, c, &[]);
        }
        assert_eq!(conditions(&mut w, c, row.conditions, ALL), row.answer, "{}", row.case);
    }
}

/// When a script calls CanUseConditionedAbility (object, ability, mask), the gate shall immediately leave one int: 1
/// where the asked conditions hold, else 0, and 0 for no creature. [ScriptCommand 0x0066C1F0: 0x0066C265, 0x0066C266,
/// the JZ at 0x0066C24E, 0x0066C26E..0x0066C275]
#[test]
fn can_use_conditioned_ability_answers_the_asked_conditions_of_a_creature() {
    /// Whom the command is asked of.
    #[derive(Clone, Copy)]
    enum Who {
        Creature,
        Placeable,
        Nothing,
    }
    struct Row {
        case: &'static str,
        who: Who,
        bow: bool,
        ability: i32,
        mask: i32,
        answer: i32,
    }
    /// The one ability with Conditions in this test's rows: ranged.
    const RANGED_ONLY: i32 = 50;
    #[rustfmt::skip]
    let rows = [
        Row { case: "ranged asked, no bow", who: Who::Creature, bow: false, ability: RANGED_ONLY, mask: ALL, answer: 0 },
        Row { case: "the arguments swapped: ability -1 has no Conditions", who: Who::Creature, bow: false, ability: ALL, mask: RANGED_ONLY, answer: 1 },
        Row { case: "ranged asked, a bow", who: Who::Creature, bow: true, ability: RANGED_ONLY, mask: ALL, answer: 1 },
        Row { case: "ranged not asked", who: Who::Creature, bow: false, ability: RANGED_ONLY, mask: MELEE_BIT, answer: 1 },
        Row { case: "nothing asked", who: Who::Creature, bow: false, ability: RANGED_ONLY, mask: 0, answer: 1 },
        Row { case: "a placeable: 0 untested", who: Who::Placeable, bow: true, ability: 0, mask: 0, answer: 0 },
        Row { case: "no object: 0", who: Who::Nothing, bow: true, ability: 0, mask: 0, answer: 0 },
    ];
    let rows_of = cond_rows(0).int(abi_base::ID, "Conditions", RANGED_ONLY, RANGED_BIT);
    for row in rows {
        let (mut w, c) = armed(Some(if row.bow { BOW } else { SWORD }), None, WARRIOR);
        let area = area_of(&w, c);
        let asked = match row.who {
            Who::Creature => c,
            Who::Placeable => placeable(&mut w, area),
            Who::Nothing => OBJECT_INVALID,
        };
        let stack = run_with(
            &mut w,
            &rows_of,
            c,
            CAN_USE_CONDITIONED_ABILITY,
            &[O(asked), I(row.ability), I(row.mask)],
        );
        assert_eq!(stack, [I(row.answer)], "{}", row.case);
    }
}

/// When a script asks GetConditionedAbilities, the gate shall immediately leave one int array: the listed modes whose
/// asked conditions fail, in list order, party data or not; empty for no creature. [GetConditionedAbilities 0x006743A0:
/// 0x006743CF, 0x006743FB, the JZ at 0x0067442B, 0x00674433, 0x0067447E; ForScript_GetConditionedAbilities 0x0071DD10:
/// 0x0071DD20, 0x0071DD28, 0x0071DD3B, PUSH EBX at 0x0071DD60, 0x0071DD69]
#[test]
fn get_conditioned_abilities_lists_the_failing_modes_in_order() {
    /// A mode needing [`COND_MODE`] on, and a mode needing a ranged weapon (Rapid Shot's condition).
    const NEEDS_MODE: i32 = 102;
    const NEEDS_BOW: i32 = 115;
    /// Whom the command is asked of.
    #[derive(Clone, Copy)]
    enum Who {
        Creature,
        Placeable,
        Nothing,
        Unknown,
    }
    struct Row {
        case: &'static str,
        who: Who,
        listed: &'static [i32],
        party: bool,
        asked: i32,
        answer: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "no mode on", who: Who::Creature, listed: &[], party: false, asked: ALL, answer: &[] },
        Row { case: "no mode on, the weapon bits asked", who: Who::Creature, listed: &[], party: false, asked: 0xC7, answer: &[] },
        Row { case: "both failing, in list order", who: Who::Creature, listed: &[NEEDS_MODE, NEEDS_BOW], party: false, asked: ALL, answer: &[NEEDS_MODE, NEEDS_BOW] },
        Row { case: "both failing, the other order", who: Who::Creature, listed: &[NEEDS_BOW, NEEDS_MODE], party: false, asked: ALL, answer: &[NEEDS_BOW, NEEDS_MODE] },
        Row { case: "the needed mode on: it drops out, the mode itself fails nothing", who: Who::Creature, listed: &[NEEDS_BOW, NEEDS_MODE, COND_MODE], party: false, asked: ALL, answer: &[NEEDS_BOW] },
        Row { case: "nothing asked: every mode passes", who: Who::Creature, listed: &[NEEDS_MODE, NEEDS_BOW], party: false, asked: 0, answer: &[] },
        Row { case: "the ranged bit not asked", who: Who::Creature, listed: &[NEEDS_BOW], party: false, asked: MELEE_BIT, answer: &[] },
        Row { case: "no bow, no party data", who: Who::Creature, listed: &[NEEDS_BOW], party: false, asked: 0xC7, answer: &[NEEDS_BOW] },
        Row { case: "no bow, party data", who: Who::Creature, listed: &[NEEDS_BOW], party: true, asked: 0xC7, answer: &[NEEDS_BOW] },
        Row { case: "a placeable with a mode listed", who: Who::Placeable, listed: &[NEEDS_BOW], party: false, asked: ALL, answer: &[] },
        Row { case: "no object", who: Who::Nothing, listed: &[], party: false, asked: ALL, answer: &[] },
        Row { case: "an id the world has not", who: Who::Unknown, listed: &[], party: false, asked: ALL, answer: &[] },
    ];
    let mode_rows = TableRows::default()
        .int(abi_base::ID, "AbilityType", NEEDS_MODE, 4)
        .int(abi_base::ID, "Conditions", NEEDS_MODE, MODE_BIT)
        .int(abi_base::ID, "Condition_Mode", NEEDS_MODE, COND_MODE)
        .int(abi_base::ID, "AbilityType", NEEDS_BOW, 1)
        .int(abi_base::ID, "Conditions", NEEDS_BOW, RANGED_BIT);
    /// An object id no object of the test's world has.
    const UNKNOWN: u32 = 0x7777;
    for row in rows {
        let (mut w, c) = scene();
        let area = area_of(&w, c);
        let asked = match row.who {
            Who::Creature => c,
            Who::Placeable => placeable(&mut w, area),
            Who::Nothing => OBJECT_INVALID,
            Who::Unknown => UNKNOWN,
        };
        if asked != OBJECT_INVALID && asked != UNKNOWN {
            in_modes(&mut w, asked, row.listed);
        }
        if row.party {
            party_data(&mut w, c);
        }
        let stack = run_counted(
            &mut w,
            &mode_rows,
            GET_CONDITIONED_ABILITIES,
            &[O(asked), I(row.asked), I(7)],
            2,
        );
        assert_eq!(stack.first(), Some(&I(7)), "{}: the cell below kept", row.case);
        assert_eq!(ints(&stack[1..]), row.answer, "{}", row.case);
    }
}

/// When a script asks IsConjuring, the use-ability command shall immediately leave one int: 1 for a creature in its
/// conjure sub-action, 0 before or after it, and 0 for anything not a creature. [IsConjuring 0x00659CC0:
/// GetCreatureById 0x005D58C0, the jump at 0x00659CF1, the compare at 0x00659CFA; 0x0073C7C7]
#[test]
fn is_conjuring_answers_a_creature_in_its_conjure() {
    /// Where the object stands with its conjure.
    #[derive(Clone, Copy)]
    enum Conjure {
        Never,
        Now,
        Ended,
    }
    /// Whom the command is asked of.
    #[derive(Clone, Copy)]
    enum Who {
        Creature,
        Placeable,
        Nothing,
    }
    struct Row {
        case: &'static str,
        who: Who,
        conjure: Conjure,
        answer: i32,
    }
    /// The ability conjured.
    const CONJURED: i32 = 9;
    #[rustfmt::skip]
    let rows = [
        Row { case: "a creature with no command", who: Who::Creature, conjure: Conjure::Never, answer: 0 },
        Row { case: "a creature in its conjure", who: Who::Creature, conjure: Conjure::Now, answer: 1 },
        Row { case: "a creature past its conjure", who: Who::Creature, conjure: Conjure::Ended, answer: 0 },
        Row { case: "a placeable with a conjure on its list", who: Who::Placeable, conjure: Conjure::Now, answer: 0 },
        Row { case: "no object", who: Who::Nothing, conjure: Conjure::Never, answer: 0 },
        Row { case: "no object, the caller conjuring", who: Who::Nothing, conjure: Conjure::Now, answer: 0 },
    ];
    for row in rows {
        let (mut w, c) = scene();
        let area = area_of(&w, c);
        let asked = match row.who {
            Who::Creature => c,
            Who::Placeable => placeable(&mut w, area),
            Who::Nothing => OBJECT_INVALID,
        };
        let conjured = if asked == OBJECT_INVALID { c } else { asked };
        match row.conjure {
            Conjure::Never => {}
            Conjure::Now => conjure_state(&mut w, conjured, Some(CONJURED)),
            Conjure::Ended => {
                conjure_state(&mut w, conjured, Some(CONJURED));
                conjure_state(&mut w, conjured, None);
            }
        }
        assert_eq!(
            run_with(&mut w, &TableRows::default(), c, IS_CONJURING, &[O(asked)]),
            [I(row.answer)],
            "{}",
            row.case
        );
    }
}
