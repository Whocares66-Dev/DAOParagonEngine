use super::answer;

use crate::math::Vec3;
use crate::scripting::commands::names::{
    GET_ACTIVE_WEAPON_SET, GET_COMBAT_STATE, GET_COMBATANT_TYPE, GET_CREATURE_CAN_BE_TRACKED, GET_CREATURE_GENDER,
    GET_CREATURE_RACIAL_TYPE, GET_CREATURE_RANK, GET_CREATURE_TREASURE_CATEGORY, GET_GROUP_ID, GET_PACKAGE_AI,
    GET_STEALTH_ENABLED, SET_COMBAT_STATE, SET_CREATURE_CAN_BE_TRACKED, SET_CREATURE_GENDER, SET_CREATURE_PROPERTY,
    SET_CREATURE_RACIAL_TYPE, SET_CREATURE_RANK, SET_GROUP_ID, SET_STEALTH_ENABLED, SHOW_AS_ALLY_ON_MAP,
    SWITCH_WEAPON_SET,
};
use crate::scripting::commands::world::creature_tests_support::tests::{creature_elsewhere, team_world};
use crate::scripting::commands::world::locations::tests::{BENEATH, over};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A getter that finds its object with `GetCreatureById` (0x005D58C0, null for any other kind and for an id naming
/// nothing): its command, its creature's field written, the answer it starts with and pushes for anything else, and
/// what a creature never written answers, where a test reads it.
type CreatureGetter = (u16, fn(&mut World, u32, i32), i32, Option<i32>);

/// Each getter pops one object and pushes one int whatever the object is, the cell under its argument staying under
/// the answer; a creature answers its field as written, raw, 0 written too (a creature holding a treasure category
/// of 0 answers 0), and anything else, the module, an area, a placeable, an item or a trigger, a creature destroyed
/// after its field was written, an id never made and OBJECT_INVALID, answers the getter's start.
#[test]
fn creature_getters_answer_a_creatures_field_and_their_start_for_anything_else() {
    let getters: [CreatureGetter; 9] = [
        // GetActiveWeaponSet (0x0065CD20): the equipment's active set (`ForScript_GetActiveWeaponSet` 0x00797410,
        // +0x10); 0, the start (`XOR EDI, EDI` at 0x0065CD2D), past the `JZ` at 0x0065CD54; pushed at 0x0065CD80.
        (
            GET_ACTIVE_WEAPON_SET,
            |w, c, v| w.creature_data_mut(c).gear.active_weapon_set = v,
            0,
            Some(0),
        ),
        // GetCreatureRank (0x0066BB30): the rank attribute (+0x4B0, read at 0x0066BB74) as it stands (`MOV ESI,
        // EAX` at 0x0066BB79, `PUSH ESI` at 0x0066BB81), no clamp; the 0 ESI holds (0x0066BB45) past the `JZ` at
        // 0x0066BB6C after `GetCreatureById` (CALL 0x005D58C0 at 0x0066BB65).
        (
            GET_CREATURE_RANK,
            |w, c, v| w.creature_data_mut(c).profile.rank = v,
            0,
            Some(0),
        ),
        // GetCombatState (0x0065DDD0): the combat word (`[[+0xC60]]`, read at 0x0065DE14) as SetCombatState stored
        // it; 0 (`XOR ESI, ESI` at 0x0065DDDD) past the `JZ` at 0x0065DE0C; pushed at 0x0065DE1D.
        (
            GET_COMBAT_STATE,
            |w, c, v| {
                let hero = w.hero();
                call(w, hero, SET_COMBAT_STATE, &[O(c), I(v)]);
            },
            0,
            Some(0),
        ),
        // GetCreatureTreasureCategory (0x0065F430, command 315): +0xBD0, read at 0x0065F466; 0 (0x0065F43D) past
        // the `JZ` at 0x0065F464.
        (
            GET_CREATURE_TREASURE_CATEGORY,
            |w, c, v| w.creature_data_mut(c).profile.treasure_category = v,
            0,
            None,
        ),
        // GetPackageAI (0x00661490): +0x7EC; popped at 0x0066149F, pushed at 0x006614D3.
        (
            GET_PACKAGE_AI,
            |w, c, v| w.creature_data_mut(c).profile.package_ai = v,
            0,
            None,
        ),
        // GetCombatantType (0x00664640): +0xBD4; popped at 0x00664657, pushed at 0x0066468B.
        (
            GET_COMBATANT_TYPE,
            |w, c, v| w.creature_data_mut(c).profile.combatant = v,
            0,
            None,
        ),
        // GetCreatureRacialType (0x0065A590): the answer starts at -1 (`OR ESI,-1` at 0x0065A59D) and only a
        // creature (slot +0x10 at 0x0065A5CE non-null) replaces it; an id `GetGameObjectById` (0x005D5840) does not
        // find goes straight to the push (`JZ` at 0x0065A5C5, the push at 0x0065A5E4).
        (
            GET_CREATURE_RACIAL_TYPE,
            |w, c, v| w.creature_data_mut(c).identity.race = v,
            -1,
            Some(0),
        ),
        // GetStealthEnabled and GetCreatureCanBeTracked (cases 0x2F7 and 0x2FD of
        // `ScriptCommand::GetObjectProperty` 0x00668A20), which starts its answer at 0 and reads a creature's alone
        // (the `JZ` at 0x00668A8E to the push); the trackable word 1 until a script says otherwise.
        (
            GET_STEALTH_ENABLED,
            |w, c, v| w.creature_data_mut(c).concealment.stealth_mode = v,
            0,
            None,
        ),
        (
            GET_CREATURE_CAN_BE_TRACKED,
            |w, c, v| w.creature_data_mut(c).concealment.trackable = v,
            0,
            Some(1),
        ),
    ];
    for (getter, write, start, fresh) in getters {
        let (mut w, area) = world();
        let c = creature_elsewhere(&mut w);
        let never = creature_elsewhere(&mut w);
        let gone = creature_elsewhere(&mut w);
        for v in [7, -3, 1000, 0] {
            write(&mut w, c, v);
            assert_eq!(answer(&mut w, getter, c), v, "getter {getter}");
        }
        if let Some(fresh) = fresh {
            assert_eq!(answer(&mut w, getter, never), fresh, "getter {getter}");
        }
        write(&mut w, gone, 7);
        w.destroy(gone);
        let mut others = vec![w.module(), area, gone, gone + 100, OBJECT_INVALID];
        for kind in [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger] {
            others.push(w.add(kind, "o", "o", area, Vec3::ZERO));
        }
        for o in others {
            assert_eq!(answer(&mut w, getter, o), start, "getter {getter} of {o}");
        }
    }
}

/// GetActiveWeaponSet (0x0065CD20): a creature's equipment's active set (`ForScript_GetActiveWeaponSet` 0x00797410,
/// +0x10), the one SwitchWeaponSet made active last. The read (the tail call to `SmartData::Attribute::Get` at
/// 0x00797413) stores nothing, so reading twice answers the same set and the set the last switch stored stays
/// active. A placeable switched to a set answers 0 (`JZ` at 0x0065CD54).
#[test]
fn get_active_weapon_set_answers_the_set_switched_to() {
    let (mut w, area) = team_world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for set in [1, 0, 1] {
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(set)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(set)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(set)]);
        assert_eq!(w.creature_data(c).gear.active_weapon_set, set);
    }
    call(&mut w, c, SWITCH_WEAPON_SET, &[O(p), I(1)]);
    assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(p)]), [I(0)]);
}

/// A creature with a stats object (a property set on it: +0x7C4 not null).
fn creature_with_stats(w: &mut World) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    call(
        w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(crate::game::combat::HEALTH), F(10.0), I(1)],
    );
    assert!(!w.properties(c).unwrap().is_empty());
    c
}

/// `CCCreature::GetRacialType` (0x006A7D90): a creature with a stats object (+0x7C4) answers the stats' racial type
/// (`CCCreatureStats::GetRacialType` 0x00719EA0), one without its appearance record's (+0x7B0, dword +0x54 at
/// 0x006A7DBF), not -1. `SetRacialType` (0x006A7D50 -> 0x00719EB0) writes both places (0x006A7D84), the race passed
/// through unchecked (`PUSH EBX` at 0x006A7D6A and 0x006A7D83): each value set, a number no race table has, a
/// negative one, a change back to an earlier race, is the value read back.
#[test]
fn get_racial_type_reads_back_each_race_set_with_or_without_stats() {
    let mut w = World::default();
    let with = creature_with_stats(&mut w);
    let without = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
    assert!(w.properties(without).unwrap().is_empty());
    for c in [with, without] {
        for race in [3, 1, 4, 0, 1, 250, -7, 2] {
            call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(race)]);
            assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(race)]);
        }
    }
}

/// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600) pops the object first (0x0065A60D) and the int second
/// (0x0065A62C): the race goes to the creature named by the first argument, not to the caller, and
/// `CCCreature::SetRacialType` (0x006A7D50) writes only its own creature's stats (+0x7C4) and appearance (+0x7B0).
#[test]
fn setcreatureracialtype_0x0065a600_writes_the_object_named_alone() {
    let mut w = World::default();
    let caller = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let c = creature_with_stats(&mut w);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    call(&mut w, b, SET_CREATURE_RACIAL_TYPE, &[O(b), I(1)]);
    call(&mut w, caller, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
    assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
    assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(b)]), [I(1)]);
    assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(caller)]), [I(0)]);
}

/// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): the race the creature already has (`CMP` at 0x0065A663,
/// `JZ` 0x0065A665) skips both `SetRacialType` and `SetAppearance`: the LOD class is not touched.
#[test]
fn setcreatureracialtype_0x0065a600_the_same_race_does_nothing() {
    use crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
    w.model_state_mut(c).unwrap().lod_class = LOD_CLASS_PARTY;
    call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
    assert_eq!(w.model_state(c).unwrap().lod_class, LOD_CLASS_PARTY);
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
    // A creature never given a race answers 0 (`GetCreatureRacialType`), so 0 is no change either.
    let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
    w.model_state_mut(d).unwrap().lod_class = LOD_CLASS_PARTY;
    call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(d), I(0)]);
    assert_eq!(w.model_state(d).unwrap().lod_class, LOD_CLASS_PARTY);
}

/// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): an id `GetGameObjectById` (0x005D5840) does not find (`JZ`
/// at 0x0065A646) does nothing: a creature destroyed, an id never made, the invalid id; the caller's race is as it
/// was.
#[test]
fn setcreatureracialtype_0x0065a600_an_id_naming_nothing_does_nothing() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let gone = w.add(ObjectType::Creature, "g", "g", w.module(), Vec3::ZERO);
    w.destroy(gone);
    for o in [gone, gone + 100, OBJECT_INVALID] {
        assert!(
            call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(o), I(3)]).is_empty(),
            "{o}"
        );
    }
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(0)]);
}

/// The shared setters do nothing for a placeable (Party.md, spells_combat.md); a creature's are kept as given, raw.
/// SetGroupId writes any object's group.
#[test]
fn stealth_tracking_and_rank_are_a_creatures_alone() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    for (set, get) in [
        (SET_STEALTH_ENABLED, GET_STEALTH_ENABLED),
        (SET_CREATURE_CAN_BE_TRACKED, GET_CREATURE_CAN_BE_TRACKED),
    ] {
        call(&mut w, c, set, &[O(p), I(3)]);
        assert_eq!(call(&mut w, c, get, &[O(p)]), [I(0)]);
        call(&mut w, c, set, &[O(c), I(3)]);
        assert_eq!(call(&mut w, c, get, &[O(c)]), [I(3)]);
    }
    call(&mut w, c, SET_GROUP_ID, &[O(p), I(5)]);
    assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(p)]), [I(5)]);
}

/// SetCreatureRank (0x00664520): a creature's rank attribute (+0x4B0) takes the int as given through its setter
/// (slot +0x54, CALL at 0x00664588), no flag and no clamp, each call over the last; GetCreatureRank (0x0066BB30)
/// reads it back, the object popped being the one read, not the caller.
#[test]
fn setcreaturerank_0x00664520_stores_the_int_raw_on_a_creature() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let other = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
    for v in [0, 1, 2, 5, -3, 1000, 0] {
        call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(v)]);
        assert_eq!(call(&mut w, other, GET_CREATURE_RANK, &[O(c)]), [I(v)], "{v}");
        assert_eq!(w.creature_data(c).profile.rank, v);
    }
}

/// SetCreatureRank (0x00664520): `GetCreatureById` (0x005D58C0) answers null for anything not a creature, and the
/// `JZ` at 0x00664576 writes nothing; GetCreatureRank answers 0 for it.
#[test]
fn setcreaturerank_0x00664520_writes_nothing_on_a_non_creature() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let others =
        [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger].map(|k| w.add(k, "o", "o", area, Vec3::ZERO));
    for o in others.into_iter().chain([area, w.module()]) {
        call(&mut w, c, SET_CREATURE_RANK, &[O(o), I(4)]);
        assert!(w.creature(o).is_none_or(|c| c.profile.rank == 0), "{o}");
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(o)]), [I(0)], "{o}");
    }
}

/// ShowAsAllyOnMap (0x006665C0) pops the object (0x006665D5) and then the int (0x0066660E), pushes nothing, and
/// leaves what is under them; the flag goes on the object named, not the caller.
#[test]
fn showasallyonmap_0x006665c0_pops_object_then_int_and_pushes_nothing() {
    let mut w = World::default();
    let hero = w.hero();
    let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
    assert_eq!(
        over(&mut w, SHOW_AS_ALLY_ON_MAP, 2, &[O(d), I(1)]),
        Some(vec![I(BENEATH)])
    );
    assert!(w.creature_data(d).ally_marker.show_as_ally_on_map);
    assert!(!w.creature_data(hero).ally_marker.show_as_ally_on_map);
}

/// `CCCreature::GetGender` (0x006A3650): a creature's gender is the one stored on its appearance (the record's byte
/// +0x50, 0x006A3656), answered as stored; `GetCreatureGender` (0x0065A400) reads it, a gender set later too:
/// `SetCreatureGender` (0x0065A470) stores it on the appearance (CAppearance::SetGender, called at 0x0065A52F).
#[test]
fn get_gender_0x006a3650_answers_the_stored_gender() {
    use crate::gui::portrait::GENDER_FEMALE;
    let (mut w, area) = world();
    let hero = w.hero();
    let woman = creature(&mut w, area, 0, Vec3::ZERO);
    w.creature_data_mut(woman).identity.gender = GENDER_FEMALE;
    let man = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    w.creature_data_mut(man).identity.gender = 1;
    assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(woman)]), [I(GENDER_FEMALE)]);
    assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(man)]), [I(1)]);
    call(&mut w, hero, SET_CREATURE_GENDER, &[O(man), I(GENDER_FEMALE)]);
    assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(man)]), [I(GENDER_FEMALE)]);
    call(&mut w, hero, SET_CREATURE_GENDER, &[O(man), I(1)]);
    assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(man)]), [I(1)]);
}
