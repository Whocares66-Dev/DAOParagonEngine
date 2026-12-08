//! The creature's requirements: the immortal int (+0x2C0), as IsImmortal answers it and as Engine_SetImmortal and a
//! save's load put it, with the health's minimum it gives.

use super::*;
use crate::game::commands::{ATTACK, DEATHBLOW, WAIT};
use crate::scripting::commands::names::IS_IMMORTAL;

/// IsImmortal of `o`, asked by `by`.
fn immortal(w: &mut World, by: u32, o: u32) -> i32 {
    int(w, by, IS_IMMORTAL, &[O(o)])
}

/// Engine_SetImmortal of `o` to each of `sets`, in order.
fn set_immortal(w: &mut World, o: u32, sets: &[i32]) {
    for &v in sets {
        call(w, o, ENGINE_SET_IMMORTAL, &[O(o), I(v)]);
    }
}

/// When a script asks IsImmortal of an object that is no creature, the creature shall immediately answer the int
/// Engine_SetImmortal last stored on it, as given, and 0 where none was. [IsImmortal 0x00659BE0, slot +0x168 at
/// 0x00659C20; Engine_SetImmortal (slot +0x16C) storing +0x2C0]
#[test]
fn is_immortal_of_an_object_answers_its_stored_int() {
    struct Case {
        name: &'static str,
        kind: ObjectType,
        sets: &'static [i32],
        answer: i32,
    }
    let case = |name, kind, sets, answer| Case {
        name,
        kind,
        sets,
        answer,
    };
    let cases = [
        case("a placeable never set", ObjectType::Placeable, &[], 0),
        case("a placeable set 5", ObjectType::Placeable, &[5], 5),
        case("an item set -3", ObjectType::Item, &[-3], -3),
        case("a trigger set 1", ObjectType::Trigger, &[1], 1),
        case("a trigger set 5 then 0", ObjectType::Trigger, &[5, 0], 0),
    ];
    for c in cases {
        let (mut w, area) = world();
        let asker = creature(&mut w, area, 0, Vec3::ZERO);
        let o = object(&mut w, area, c.kind, "o", Vec3::ZERO);
        set_immortal(&mut w, o, c.sets);
        assert_eq!(immortal(&mut w, asker, o), c.answer, "{}", c.name);
    }
}

/// When a script asks IsImmortal of a creature, the creature shall immediately answer 1 where its immortal int is not 0
/// or its command under way is a deathblow, else 0. [CCCreature::IsImmortal 0x006A3750: 0x006A3758, 0x006A375E,
/// 0x006A376C, 0x006A376F; GetCurrentCommandType 0x0073C600]
#[test]
fn is_immortal_of_a_creature_answers_1_for_its_int_or_a_deathblow_under_way() {
    struct Case {
        name: &'static str,
        sets: &'static [i32],
        under_way: Option<i32>,
        queued: &'static [i32],
        answer: i32,
    }
    let case = |name, sets, under_way, queued, answer| Case {
        name,
        sets,
        under_way,
        queued,
        answer,
    };
    let cases = [
        case("never set", &[], None, &[], 0),
        case("set 5: 1, not 5", &[5], None, &[], 1),
        case("set -1", &[-1], None, &[], 1),
        case("set 7 then 0: the last set", &[7, 0], None, &[], 0),
        case("set 7, 0 then -1", &[7, 0, -1], None, &[], 1),
        case(
            "set 5, an attack under way and a wait queued",
            &[5],
            Some(ATTACK),
            &[WAIT],
            1,
        ),
        case("a deathblow under way", &[0], Some(DEATHBLOW), &[], 1),
        case(
            "a deathblow queued next, nothing under way",
            &[0],
            None,
            &[DEATHBLOW, WAIT],
            0,
        ),
        case("a deathblow behind a queued wait", &[0], None, &[WAIT, DEATHBLOW], 0),
        case(
            "an attack under way, a deathblow queued",
            &[0],
            Some(ATTACK),
            &[DEATHBLOW],
            0,
        ),
        case("a wait queued", &[0], None, &[WAIT], 0),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        set_immortal(&mut w, it, c.sets);
        if let Some(kind) = c.under_way {
            doing(&mut w, it, kind, false);
        }
        for &kind in c.queued {
            queue_command(&mut w, it, kind);
        }
        assert_eq!(immortal(&mut w, it, it), c.answer, "{}", c.name);
    }
}

/// When a script asks IsImmortal of an id that names no object (never made, destroyed, OBJECT_INVALID) or names the
/// module, an area or the party, the creature shall immediately answer 0. [IsImmortal 0x00659BE0: GetObjectById
/// 0x005D5BE0, 0x00659BED, 0x00659C14]
#[test]
fn is_immortal_of_no_object_answers_0() {
    #[derive(Clone, Copy)]
    enum Of {
        Destroyed,
        NeverMade,
        Invalid,
        Module,
        Area,
        Party,
    }
    struct Case {
        name: &'static str,
        of: Of,
    }
    let case = |name, of| Case { name, of };
    let cases = [
        case("a creature destroyed after it was set", Of::Destroyed),
        case("an id never made", Of::NeverMade),
        case("OBJECT_INVALID", Of::Invalid),
        case("the module, its int 5", Of::Module),
        case("an area, its int 5", Of::Area),
        case("the party, its int 5", Of::Party),
    ];
    for c in cases {
        let (mut w, area) = world();
        let asker = creature(&mut w, area, 0, Vec3::ZERO);
        let gone = creature(&mut w, area, 0, Vec3::ZERO);
        set_immortal(&mut w, gone, &[1]);
        w.destroy(gone);
        let o = match c.of {
            Of::Destroyed => gone,
            Of::NeverMade => gone + 100,
            Of::Invalid => OBJECT_INVALID,
            Of::Module => w.module(),
            Of::Area => area,
            Of::Party => w.party(),
        };
        if matches!(c.of, Of::Module | Of::Area | Of::Party) {
            template_field(&mut w, o, "protection.immortal", 5);
        }
        assert_eq!(immortal(&mut w, asker, o), 0, "{}", c.name);
    }
}

/// After Engine_SetImmortal gives a creature an int not 0, the properties shall hold its health's current at 1 or more
/// at each later write, and at 0 or more after an int of 0 or none. [ForScript_Engine_SetImmortal 0x006AD130: FLD1
/// 0x006AD13E, FLDZ 0x006AD142; SetMinimumCurrent 0x0079C490; CreaturePropertyDepletable::SetCurrent 0x0079C8D0]
#[test]
fn an_immortal_creatures_health_is_held_at_1_or_more() {
    struct Case {
        name: &'static str,
        sets: &'static [i32],
        written: f32,
        current: f32,
    }
    let case = |name, sets, written, current| Case {
        name,
        sets,
        written,
        current,
    };
    let cases = [
        case("set 1, a write of 0", &[1], 0.0, 1.0),
        case("set 7, a write of -20", &[7], -20.0, 1.0),
        case("set -1, a write of 0", &[-1], 0.0, 1.0),
        case("set 1, a write of 12 kept", &[1], 12.0, 12.0),
        case("set 1 then 0, a write of -5", &[1, 0], -5.0, 0.0),
        case("never set, a write of -8", &[], -8.0, 0.0),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        set_immortal(&mut w, it, c.sets);
        set(&mut w, it, HEALTH, CURRENT, c.written);
        assert_eq!(get(&mut w, it, HEALTH, CURRENT), c.current, "{}", c.name);
    }
}

/// When Engine_SetImmortal is called on a creature, the properties shall immediately leave its health's current as it
/// was. [ForScript_Engine_SetImmortal 0x006AD130; SetMinimumCurrent 0x0079C490 stores +0x78 alone]
#[test]
fn engine_set_immortal_leaves_the_current_health_as_it_is() {
    struct Case {
        name: &'static str,
        sets: &'static [i32],
    }
    let case = |name, sets| Case { name, sets };
    let cases = [case("set 1", &[1]), case("set 1 then 0", &[1, 0])];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        set_immortal(&mut w, it, c.sets);
        assert_eq!(get(&mut w, it, HEALTH, CURRENT), 50.0, "{}", c.name);
    }
}

/// When a save's load puts back a creature's immortal int, the properties shall leave its health's minimum at 0: a
/// later write of 0 takes its health to 0, where after Engine_SetImmortal(1) it stops at 1. [CCObject::LoadFromStruct
/// 0x00698ED0, the int stored alone; measured in the original: a follower saved immortal goes to 0]
#[test]
fn a_loaded_immortal_keeps_no_health_minimum() {
    let (mut w, area) = world();
    let it = creature(&mut w, area, 0, Vec3::ZERO);
    crate::world::creature::immortal::restore_immortal(&mut w, it, 1);
    assert_eq!(immortal(&mut w, it, it), 1);
    set(&mut w, it, HEALTH, CURRENT, 0.0);
    assert_eq!(get(&mut w, it, HEALTH, CURRENT), 0.0);
    set(&mut w, it, HEALTH, CURRENT, 20.0);
    set_immortal(&mut w, it, &[1]);
    set(&mut w, it, HEALTH, CURRENT, 0.0);
    assert_eq!(get(&mut w, it, HEALTH, CURRENT), 1.0);
}
