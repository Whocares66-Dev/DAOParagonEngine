//! Character creation's requirements: the script commands that start creation (`StartCharGen` 0x0066B0E0, command 746)
//! and read a background's defaults row (`GetBackgroundDefaultsIndex` 0x0066C500, command 637).

use super::*;
use crate::scripting::commands::names::{GET_BACKGROUND_DEFAULTS_INDEX, START_CHAR_GEN};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::call;
use crate::world::properties::BASE;

/// The stats properties the background's defaults read: the class (27) and the background (37), their base values.
const CLASS: i32 = 27;
const BACKGROUND: i32 = 37;

/// When a script starts character creation for a creature, the script commands shall immediately ask the interface to
/// start it with that creature and the mode given; for an id of no creature, nothing. [StartCharGen 0x0066B0E0,
/// 0x0066B1BD]
#[test]
fn start_char_gen_asks_for_creation_only_for_a_creature() {
    let mut w = world();
    let hero = w.hero();
    call(&mut w, hero, START_CHAR_GEN, &[O(OBJECT_INVALID), I(0), I(1)]);
    assert_eq!(w.interface().start_chargen, None, "no creature");
    call(&mut w, hero, START_CHAR_GEN, &[O(hero), I(0), I(1)]);
    assert_eq!(w.interface().start_chargen, Some((hero, 0)));
}

/// When a script asks a creature's background defaults row, the script commands shall immediately answer race * 1000 +
/// class * 100 + background, or -1 for a creature without stats or an id of no creature. Every creature is made with
/// its stats (`CCCreature::InitMembers` news its `CCCreatureStats`), so one whose stats nothing has written yet answers
/// its row of zeroes, 0, and only one with no stats object at all answers -1. [GetBackgroundDefaultsIndex 0x0066C500:
/// 0x0066C50C, GetCreatureById 0x005D58C0, 0x0066C539, 0x0066C548, ForScript_GetBackgroundDefaultsIndex 0x0071BE90 at
/// 0x0066C54C, 0x0066C55A]
#[test]
fn the_background_defaults_row_is_race_class_and_background_or_minus_1() {
    struct Case<'a> {
        case: &'a str,
        o: u32,
        answer: i32,
    }
    fn row<'a>(case: &'a str, o: u32, answer: i32) -> Case<'a> {
        Case { case, o, answer }
    }

    let mut w = world();
    let hero = w.hero();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let fresh = w.add(ObjectType::Creature, "fresh", "fresh", area, Vec3::ZERO);
    let bare = w.add(ObjectType::Creature, "bare", "bare", area, Vec3::ZERO);
    // The creature's stats object taken away: the null `CCCreatureStats*` the command tests at 0x0066C548.
    assert!(
        w.remove_part::<crate::world::properties::set::CreatureProperties>(bare)
            .is_some()
    );
    let made = w.add(ObjectType::Creature, "made", "made", area, Vec3::ZERO);
    let thing = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [made, thing] {
        if let Some(c) = w.creature_mut(o) {
            c.identity.race = 3;
        }
        let p = w.properties_mut(o).unwrap();
        p.store(CLASS, BASE, 2.0);
        p.store(BACKGROUND, BASE, 5.0);
    }

    let cases = [
        row("a creature with stats", made, 3_205),
        row("a creature whose stats nothing has written", fresh, 0),
        row("a creature without stats", bare, -1),
        row("a placeable with the properties", thing, -1),
        row("no object", OBJECT_INVALID, -1),
    ];
    for Case { case, o, answer } in cases {
        assert_eq!(
            call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(o)]),
            [I(answer)],
            "{case}"
        );
    }
}
