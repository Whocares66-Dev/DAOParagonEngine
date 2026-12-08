use super::answer;

use crate::math::Vec3;
use crate::scripting::commands::names::{
    ENGINE_SET_IMMORTAL, GET_AI_LEVEL, GET_CREATURE_RACIAL_TYPE, GET_GROUP_ID, GET_OBJECT_INTERACTIVE, GET_TEAM_ID,
    IS_IMMORTAL, IS_PLOT, SET_CREATURE_CAN_BE_TRACKED, SET_OBJECT_ALWAYS_VISIBLE, SET_OBJECT_INTERACTIVE, SET_PLOT,
    SET_TEAM_ID,
};
use crate::scripting::commands::world::creature_tests_support::tests::{regenerating_creature, team, team_world};
use crate::scripting::commands::world::locations::tests::over;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;
use crate::world::creature::tests_support::{health_thirty_of_fifty, set_health_current};
use crate::world::state::object::ObjectType;

/// A getter that finds its object with `GetObjectById` (0x005D5BE0: any object, none for an area, the module or the
/// party): its command, the field written, a value to write, the answer it starts with and pushes where none is
/// found, what an object never written answers, where a test reads it, and the kinds of object read.
type ObjectGetter = (
    u16,
    fn(&mut World, u32, i32),
    i32,
    i32,
    Option<i32>,
    &'static [ObjectType],
);

/// Each getter answers the field of any object it finds as it stands, whoever wrote it; an area, the module and the
/// party, though their state holds one, an object destroyed after it was written, an id never made and
/// OBJECT_INVALID answer the getter's start.
#[test]
fn object_getters_answer_any_objects_field_and_their_start_where_none_is_found() {
    use ObjectType::{AreaOfEffect, Creature, Item, Placeable, Trigger};
    let getters: [ObjectGetter; 5] = [
        // GetGroupId (0x0065BAA0): +0x3C0 of whatever `GetObjectById` finds (0x0065BAD4), the constructor's -1
        // (0x00699670) never written; -1 (`OR ESI, -1` at 0x0065BAC8) past the `JZ` at 0x0065BAD2.
        (
            GET_GROUP_ID,
            |w, o, v| w.standing_mut(o).unwrap().allegiance.group = v,
            4,
            -1,
            Some(-1),
            &[Creature, Placeable, Item, Trigger],
        ),
        // GetTeamId (0x0065BCD0): the current team (+0x3C4, read at 0x0065BD0F, not the original +0x3C8), the
        // constructor's -1 never written; the -1 loaded at 0x0065BCF9 past the `JZ` at 0x0065BD0D (`GetObjectById`
        // CALL 0x005D5BE0 at 0x0065BD06); pushed at 0x0065BD1C.
        (
            GET_TEAM_ID,
            |w, o, v| w.standing_mut(o).unwrap().allegiance.team = v,
            6,
            -1,
            Some(-1),
            &[Creature, Placeable],
        ),
        // IsPlot (0x00659B10, 0x00659B43): the plot byte (+0x2C4), a template's loaded too; 0 (0x00659B38,
        // 0x00659B41) where `GetObjectById` (CALL at 0x00659B3A) finds none.
        (
            IS_PLOT,
            |w, o, v| w.standing_mut(o).unwrap().protection.plot = v != 0,
            1,
            0,
            Some(0),
            &[Creature, Placeable, Item, Trigger],
        ),
        // GetAILevel (0x00659DE0): the level a CCObject holds at +0x2B0 (0x00659E14), as stored; -1 (`OR ESI, -1`
        // at 0x00659E08) past the `JZ` at 0x00659E12 after `GetObjectById` (CALL 0x005D5BE0 at 0x00659E0B).
        (
            GET_AI_LEVEL,
            crate::ai::ai_level::ccobject_set_ai_level,
            3,
            -1,
            None,
            &[Creature, Placeable, Trigger, AreaOfEffect],
        ),
        // GetObjectInteractive (case 0x2A5 of `ScriptCommand::GetObjectProperty` 0x00668A20, over
        // `CCObject::GetObjectInteractive` 0x0069A020): the byte +0x42C, the constructor's 1 (0x00699670) never
        // written; the answer's 0 set before the lookup, the `JZ` at 0x00668A8E to the push.
        (
            GET_OBJECT_INTERACTIVE,
            |w, o, v| w.standing_mut(o).unwrap().interaction.interactive = v != 0,
            0,
            0,
            Some(1),
            &[Creature, Placeable],
        ),
    ];
    for (getter, write, value, start, fresh, kinds) in getters {
        let (mut w, area) = world();
        let party = w.party();
        w.put_in_area(party, area);
        let objects: Vec<u32> = kinds.iter().map(|&k| w.add(k, "o", "o", area, Vec3::ZERO)).collect();
        if let Some(fresh) = fresh {
            for &o in &objects {
                assert_eq!(answer(&mut w, getter, o), fresh, "getter {getter} of {o}");
            }
        }
        let gone = w.add(Placeable, "g", "g", area, Vec3::ZERO);
        let none = [area, w.module(), party, gone];
        for o in objects.iter().chain(&none).copied() {
            write(&mut w, o, value);
        }
        for &o in &objects {
            assert_eq!(answer(&mut w, getter, o), value, "getter {getter} of {o}");
        }
        w.destroy(gone);
        for o in none.into_iter().chain([gone + 100, OBJECT_INVALID]) {
            assert_eq!(answer(&mut w, getter, o), start, "getter {getter} of {o}");
        }
    }
}

/// A value that is not an object fails StackPopObject and the command, -639 (-0x27F): GetAILevel (0x00659DF4),
/// GetCreatureRacialType (`JNZ` at 0x0065A5A7 not taken, 0x0065A5A9), GetGroupId (`JNZ` at 0x0065BAB2 not taken,
/// 0x0065BAB4).
#[test]
fn object_getters_fail_on_a_cell_that_is_no_object() {
    let mut w = World::default();
    for getter in [GET_AI_LEVEL, GET_CREATURE_RACIAL_TYPE, GET_GROUP_ID] {
        for bad in [I(2), F(2.0)] {
            assert!(over(&mut w, getter, 1, &[bad]).is_none(), "getter {getter}");
        }
    }
}

/// `ScriptCommand::SETTEAMID` (0x0065BC30) and `GETTEAMID` (0x0065BCD0) find their object with `GetObjectById`
/// (0x005D5BE0), which answers none for the party: nothing is stored on it, though it stands in an area, and
/// its team reads -1.
#[test]
fn set_team_id_0x0065bc30_stores_nothing_on_the_party() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let party = w.party();
    w.put_in_area(party, area);
    assert!(call(&mut w, c, SET_TEAM_ID, &[O(party), I(4)]).is_empty());
    assert_eq!(w.standing(party).unwrap().allegiance.team, -1);
    assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(party)]), [I(-1)]);
}

/// SetTeamID (0x0065BC30): an object in an area has the int stored raw as its team (+0x3C4, 0x0065BCB6), and the
/// handler pushes nothing; GetTeamId answers the last team given.
#[test]
fn set_team_id_stores_the_team_raw() {
    let (mut w, area) = team_world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.standing_mut(c).unwrap().allegiance.team = 3;
    for team in [-7, 12, i32::MIN, 0] {
        assert!(call(&mut w, c, SET_TEAM_ID, &[O(c), I(team)]).is_empty());
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(team)]);
    }
}

/// SetTeamID (0x0065BC30): with no area found (slot 0xA0 null, `JZ` at 0x0065BC94) nothing is removed, added or
/// stored: the object keeps its team and takes no place in a team's list.
#[test]
fn set_team_id_writes_only_in_an_area() {
    let (mut w, area) = team_world();
    let inside = w.add(ObjectType::Creature, "in", "in", area, Vec3::ZERO);
    let outside = w.add(ObjectType::Creature, "out", "out", w.module(), Vec3::ZERO);
    w.standing_mut(outside).unwrap().allegiance.team = 3;
    call(&mut w, inside, SET_TEAM_ID, &[O(inside), I(7)]);
    call(&mut w, outside, SET_TEAM_ID, &[O(outside), I(7)]);
    assert_eq!(call(&mut w, inside, GET_TEAM_ID, &[O(inside)]), [I(7)]);
    assert_eq!(call(&mut w, outside, GET_TEAM_ID, &[O(outside)]), [I(3)]);
    let module = w.module();
    assert!(
        w.area_lists(module)
            .is_none_or(|a| a.team(ObjectType::Creature.type_byte(), 7).is_empty())
    );
}

/// When an object's read gives it a TeamId, the object shall hold it as its team and its original team; a team a
/// save then gives it and SetTeamId's shall change its team alone, so the original stays the read one.
/// [CCObject::ReadFields 0x0069AAD0: 0x0069B154, 0x0069B15A; CCObject::LoadFromStruct 0x00698ED0: +0x3C4 alone at
/// 0x006993BC; SETTEAMID 0x0065BC30: +0x3C4 alone]
#[test]
fn a_reads_team_is_the_original_that_a_save_and_set_team_id_leave() {
    let (mut w, area) = team_world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let read = crate::world::area::InstanceValues {
        team: Some(3),
        ..Default::default()
    };
    for (key, v) in crate::world::area::instance_state(&read, ObjectType::Creature) {
        w.set_object_field(c, key, crate::world::state::record::Value::Int(v));
    }
    assert_eq!(w.standing(c).unwrap().allegiance.original_team, 3);
    w.set_object_field(c, "allegiance.team", crate::world::state::record::Value::Int(5));
    call(&mut w, c, SET_TEAM_ID, &[O(c), I(6)]);
    let side = &w.standing(c).unwrap().allegiance;
    assert_eq!((side.team, side.original_team), (6, 3));
}

/// SetTeamID (0x0065BC30) with -1: `AddObjectToTeam` returns at once for team -1 (`CMP EBP, -1` at 0x006879AB), so
/// the object is in no list, while -1 is stored as its team.
#[test]
fn set_team_id_minus_one_is_no_team() {
    let (mut w, area) = team_world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    call(&mut w, c, SET_TEAM_ID, &[O(c), I(7)]);
    call(&mut w, c, SET_TEAM_ID, &[O(c), I(-1)]);
    assert!(team(&mut w, 7).is_empty());
    assert!(team(&mut w, -1).is_empty());
    assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(-1)]);
}

/// IsImmortal, Engine_SetImmortal, IsPlot, SetPlot and SetObjectAlwaysVisible (DAOLib
/// dev/script_commands/objects.md): a placeable's immortal int as stored, a creature's 0 or 1
/// and 1 in a deathblow; the flags kept as 0 or 1; nothing for an area.
#[test]
fn immortal_plot_and_always_visible_flags() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(p), I(5)]);
    assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(p)]), [I(5)]);
    call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(5)]);
    assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
    call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
    assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    w.orders_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::DEATHBLOW,
        ..Default::default()
    });
    assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
    for o in [area, w.module()] {
        let before = w.object_records(o).unwrap();
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]);
        call(&mut w, c, SET_PLOT, &[O(o), I(1)]);
        call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(o), I(1)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(0)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)]);
        assert_eq!(w.object_records(o).unwrap(), before);
    }
    call(&mut w, c, SET_PLOT, &[O(p), I(9)]);
    assert_eq!(call(&mut w, c, IS_PLOT, &[O(p)]), [I(1)]);
    call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(p), I(9)]);
    assert!(w.model_state(p).unwrap().scene.always_visible);
}

/// `CreaturePropertyDepletable::SetMinimumCurrent` (0x0079C490): only the minimum is stored (`FSTP [ECX + 0x78]` at
/// 0x0079C494), so a current already below the new minimum of 1 stays below it; only a later set of the current is
/// clamped up to it.
#[test]
fn set_minimum_current_0x0079c490_a_current_below_the_new_minimum_stays_until_set() {
    let mut w = World::default();
    let c = health_thirty_of_fifty(&mut w);
    assert_eq!(set_health_current(&mut w, c, 0.0), 0.0);
    call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
    assert_eq!(
        w.property(c, crate::game::combat::HEALTH, crate::world::properties::CURRENT),
        0.0
    );
    assert_eq!(set_health_current(&mut w, c, 0.0), 1.0);
}

/// The immortal int an object holds, 0 where none was stored.
fn stored_immortal(w: &World, o: u32) -> i32 {
    w.standing(o).unwrap().protection.immortal
}

/// `ScriptCommand::SETIMMORTAL` (0x00659C50) pops the object first (0x00659C5D) and the int second (0x00659C7C), so
/// the value goes to the object named by the first argument, not to the caller running the script. On a found
/// object that is not a creature, slot +0x16C (0x00659CAF) stores the int as given, each call over the last, so
/// IsImmortal reads back exactly that value, not cut to 0 or 1; it returns 0 with nothing pushed (0x00659CB1).
#[test]
fn setimmortal_0x00659c50_an_object_stores_the_int_as_given() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    for kind in [ObjectType::Placeable, ObjectType::Item] {
        let o = w.add(kind, "o", "o", area, Vec3::ZERO);
        for v in [5, -3, 1, 0] {
            assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(v)]).is_empty());
            assert_eq!(stored_immortal(&w, o), v, "{v}");
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(v)], "{v}");
        }
    }
    assert_eq!(stored_immortal(&w, c), 0);
    assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
}

/// `ScriptCommand::SETIMMORTAL` (0x00659C50) on a creature (slot +0x16C, 0x006AD130): a non-zero int makes it
/// immortal (IsImmortal 1) and its Health's minimum 1, so a set of its current to 0 stops at 1; zero clears both,
/// and the same set then takes it to 0. It returns 0 with nothing pushed (0x00659CB1) for a creature too.
#[test]
fn setimmortal_0x00659c50_a_creature_is_made_immortal_or_mortal() {
    let mut w = World::default();
    let c = health_thirty_of_fifty(&mut w);
    assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(3)]).is_empty());
    assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
    assert_eq!(set_health_current(&mut w, c, 0.0), 1.0);
    call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
    assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    assert_eq!(set_health_current(&mut w, c, 0.0), 0.0);
}

/// `ScriptCommand::SETIMMORTAL` (0x00659C50): an id `GetObjectById` (0x005D5BE0) does not find skips the call (`JZ`
/// at 0x00659C99): the module, an area and the party keep no state, and an id naming nothing (destroyed, never
/// made, the invalid id) changes no other object. It returns 0 with nothing pushed (0x00659CB1), whether the object
/// is found or not: the stack is left empty.
#[test]
fn setimmortal_0x00659c50_an_id_not_found_stores_nothing() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
    for o in [w.module(), area, party] {
        let before = w.object_records(o).unwrap();
        assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]).is_empty(), "{o}");
        assert_eq!(w.object_records(o).unwrap(), before, "{o}");
    }
    let gone = w.add(ObjectType::Placeable, "g", "g", area, Vec3::ZERO);
    w.destroy(gone);
    for o in [gone, gone + 100, OBJECT_INVALID] {
        assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]).is_empty(), "{o}");
    }
    assert_eq!(stored_immortal(&w, c), 0);
    assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
}

/// `ScriptCommand::SETIMMORTAL` (0x00659C50): a failed pop of the object (0x00659C64) or of the int (0x00659C83)
/// fails the command (-639, 0x00659C66) before anything is found, so nothing is stored.
#[test]
fn setimmortal_0x00659c50_a_failed_pop_fails_and_stores_nothing() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for cells in [[I(1), I(1)], [O(p), F(1.0)], [O(c), F(1.0)]] {
        assert!(over(&mut w, ENGINE_SET_IMMORTAL, 2, &cells).is_none(), "{cells:?}");
    }
    assert_eq!(stored_immortal(&w, p), 0);
    assert_eq!(stored_immortal(&w, c), 0);
    assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
}

/// SetPlot (0x00659B70) hands slot +0x164 the int != 0 (SETNZ at 0x00659BC5), stored as the plot byte (+0x2C4),
/// which IsPlot (0x00659B10) reads back: on a creature (`CCCreature::ForScript_SetPlot` 0x006AD1A0, 0x006AD1A5), a
/// placeable, a trigger or an item (`CCObject::ForScript_SetPlot` 0x00699FD0) any non-zero int, negative or large,
/// stores 1, and 0 stores 0. IsPlot (0x00659B10) reads a creature's plot byte as any object's, 1 set and 0 not, and
/// only its own: another creature's stays 0.
#[test]
fn set_plot_0x00659b70_stores_whether_the_int_is_not_0() {
    let (mut w, c) = regenerating_creature();
    let area = w.place(c).unwrap().area;
    let other = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
    let mut objects = vec![c];
    for kind in [ObjectType::Placeable, ObjectType::Trigger, ObjectType::Item] {
        objects.push(w.add(kind, "o", "o", area, Vec3::ZERO));
    }
    for o in objects {
        for v in [3, 0, 1, -2, 0, 256, 0] {
            call(&mut w, c, SET_PLOT, &[O(o), I(v)]);
            assert_eq!(w.standing(o).unwrap().protection.plot, v != 0, "{o} {v}");
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I((v != 0).into())], "{o} {v}");
        }
    }
    call(&mut w, c, SET_PLOT, &[O(c), I(1)]);
    assert_eq!(call(&mut w, c, IS_PLOT, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PLOT, &[O(other)]), [I(0)], "another creature's byte");
}

/// `CCObject::ForScript_SetPlot` (0x00699FD0) is a single byte store: setting 0 on a plot object makes IsPlot
/// answer 0 again, and nothing else of the object changes.
#[test]
fn for_script_set_plot_replaces_the_flag_and_nothing_else() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    call(&mut w, c, SET_PLOT, &[O(p), I(1)]);
    // The records but the plot byte's own (the immortal word beside it asked on its own).
    let others = |w: &World| {
        let mut rest = w.object_records(p).unwrap();
        rest.retain(|(name, _)| *name != "protection");
        (rest, w.standing(p).unwrap().protection.immortal)
    };
    let before = others(&w);
    call(&mut w, c, SET_PLOT, &[O(p), I(0)]);
    assert_eq!(call(&mut w, c, IS_PLOT, &[O(p)]), [I(0)]);
    assert_eq!(others(&w), before);
    call(&mut w, c, SET_PLOT, &[O(p), I(1)]);
    assert_eq!(call(&mut w, c, IS_PLOT, &[O(p)]), [I(1)]);
}

/// SetPlot finds its object with `GetObjectById` (0x005D5BE0, null for the module, an area and the party; the JZ at
/// 0x00659BB6): none of the three is set, its state left empty, and IsPlot answers 0.
#[test]
fn set_plot_0x00659b70_sets_nothing_on_the_module_an_area_or_the_party() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
    for o in [w.module(), area, party] {
        let before = w.object_records(o).unwrap();
        call(&mut w, c, SET_PLOT, &[O(o), I(1)]);
        assert_eq!(w.object_records(o).unwrap(), before, "{o}");
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)], "{o}");
    }
}

/// `CCObject::GetObjectInteractive` (0x0069A020) answers the object's interactive byte (+0x42C) as it stands: the
/// constructor's 1 (0x00699670) on any object not yet set, a creature or a placeable alike, then what was last set,
/// whether the int is not 0 (`ScriptCommand::SetObjectProperty` 0x0066BE50, case 0x2A4, `SETNZ` at 0x0066C172). One
/// object's flag set leaves another's at its own.
#[test]
fn get_object_interactive_0x0069a020_answers_the_flag_last_set_default_1() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    for o in [c, p] {
        assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]), [I(1)]);
        for v in [0, 1, 0, 5, 0, -3] {
            call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(o), I(v)]);
            assert_eq!(
                call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]),
                [I((v != 0).into())],
                "{v}"
            );
        }
    }
    call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(p), I(0)]);
    assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(c)]), [I(1)]);
}

/// An id `GetObjectById` (0x005D5BE0, `JZ` at 0x0066BEA9) does not answer, an area, the module or the party, is
/// given nothing by any case.
#[test]
fn set_object_property_0x0066be50_an_area_the_module_or_the_party_is_set_nothing() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    for o in [area, w.module(), w.party()] {
        call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(o), I(0)]);
        call(&mut w, c, SET_CREATURE_CAN_BE_TRACKED, &[O(o), I(0)]);
        let held = |key: &str| w.object_field(o, key).and_then(|v| v.word());
        assert_eq!(held("interaction.interactive"), Some(1), "{o}");
        assert_eq!(held("creature.concealment.trackable"), None, "{o}");
    }
}

/// `CCObject::SetObjectInteractive` (0x0069BA70): after the byte, a living creature's slot 0x94
/// (`ShouldShowInteractiveEffect` 0x006BA840: dead, interactive and with loot) answers no, so its innate type 2
/// effects are removed (0x0069B830 at 0x0069BA96), even when it is made interactive.
#[test]
fn set_object_interactive_0x0069ba70_strips_the_sparkle_where_none_is_shown() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    crate::test_support::set_health(&mut w, c, 10.0);
    w.set_money(c, 10);
    for on in [1, 0] {
        *w.effects_mut(c).unwrap() = vec![crate::game::effects::EffectData {
            id: 1,
            kind: crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER,
            duration_type: crate::game::effects::DURATION_INNATE,
            ..Default::default()
        }]
        .into();
        call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(c), I(on)]);
        assert!(w.effects(c).unwrap().iter().all(|e| e.invalid), "{on}");
    }
}

/// A dead creature with loot shows the sparkle while interactive: made interactive it is given one innate type 2
/// effect (`AddInteractiveEffect` 0x0069B900 at 0x0069BA8D), made not interactive it loses it.
#[test]
fn set_object_interactive_0x0069ba70_adds_the_sparkle_to_a_lootable_corpse() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    crate::test_support::set_health(&mut w, c, 0.0);
    w.set_money(c, 10);
    let sparkles = |w: &World| {
        w.effects(c)
            .unwrap()
            .iter()
            .filter(|e| {
                e.kind == crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER
                    && e.duration_type == crate::game::effects::DURATION_INNATE
                    && !e.invalid
            })
            .count()
    };
    call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(c), I(1)]);
    assert_eq!(sparkles(&w), 1);
    call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(c), I(0)]);
    assert_eq!(sparkles(&w), 0);
}
