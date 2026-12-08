use super::{ObjectType, Vec3, World, all_lists, hero_area, living_placeable};
use crate::ai::ai_level::{
    ai_level, chosen_ai_level, clear_ai_level, request_ai_level_update, set_current, store_ai_level, update_ai_level,
    update_all_ai_levels, updated,
};
use crate::game::party::membership::ACTIVE;
use crate::game::party::tests_support::{OTHER_AREA, banded_creature};
use crate::rendering::lod_band::set_band;
use crate::scripting::commands::names::{GET_AI_LEVEL, SET_AI_LEVEL, SET_COMBAT_STATE, SET_FOLLOWER_STATE};
use crate::scripting::value::{Value::Int as I, Value::Object as O};
use crate::test_support::call;

#[test]
fn updating_all_levels_appends_in_id_order_for_saved_ids() {
    let mut w = World::default();
    let here = hero_area(&w);
    let mut ids = Vec::new();
    for id in [900, 700, 800] {
        let id = w.add_as(Some(id), ObjectType::Creature, "", "", here, Vec3::ZERO);
        clear_ai_level(&mut w, id);
        ids.push(id);
    }
    update_all_ai_levels(&mut w);
    let listed: Vec<_> = w
        .slice()
        .list(1)
        .iter()
        .copied()
        .filter(|id| ids.contains(id))
        .collect();
    assert_eq!(listed, [700, 800, 900]);
}

/// `CCArea::SetCurrent` (0x006880E0) walks the area's list (+0x694): by current x, as every `OnPositionChanged`
/// (0x00697AE0) re-sorts it with `ResortObjectByX` (0x0067F660), and of equal x the later joiner first, as
/// `AddToObjectLists` (0x00682450) inserts it by `FindObjectIndexByX` (0x006824AB); the area is not in its own
/// list.
#[test]
fn set_current_0x006880e0_walks_the_area_list_in_its_order() {
    /// Fixture: the x the first two joiners share.
    const SHARED_X: f32 = 5.0;
    /// Fixture: where the third joins, past the others.
    const FAR_X: f32 = 9.0;
    /// Fixture: where the third then moves, before the others and behind the hero (at 0).
    const NEAR_X: f32 = 1.0;
    let (mut w, area) = crate::test_support::world();
    let first = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(SHARED_X, 0.0, 0.0));
    let second = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(SHARED_X, 3.0, 0.0));
    let moved = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(FAR_X, 0.0, 0.0));
    for placeable in [first, second, moved] {
        w.placeable_mut(placeable).unwrap().durability.health = 1;
    }
    set_current(&mut w, area);
    assert_eq!(w.slice().list(1), [second, first, moved]);
    for placeable in [first, second, moved] {
        store_ai_level(&mut w, placeable, 0);
    }
    w.place_mut(moved).unwrap().position = Vec3::new(NEAR_X, 0.0, 0.0);
    set_current(&mut w, area);
    assert_eq!(w.slice().list(1), [moved, second, first]);
}

/// The levels in the exe's order (0x006A53E0, PARTY.md:519-526): controlled 4, combat 2 + band before the party and
/// the area, a member 3, the area 1 + band, else -1; SetAILevel pins until a -1.
#[test]
fn ai_levels_in_the_exes_order() {
    let mut w = World::default();
    let hero = w.hero();
    let here = hero_area(&w);
    let near = w.add(ObjectType::Creature, "n", "", here, Vec3::ZERO);
    let far = w.add(ObjectType::Creature, "f", "", OTHER_AREA, Vec3::ZERO);
    let member = w.add(ObjectType::Creature, "m", "", here, Vec3::ZERO);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(member), I(ACTIVE)]);
    assert_eq!(ai_level(&w, hero), 4);
    assert_eq!(ai_level(&w, near), 1);
    assert_eq!(ai_level(&w, far), -1);
    assert_eq!(ai_level(&w, member), 3);
    assert!(updated(&w, near) && !updated(&w, far));
    // The band adds 2 (0) or 1 (2) and is handed at once to the level.
    set_band(&mut w, near, Some(0));
    assert_eq!(ai_level(&w, near), 3);
    set_band(&mut w, near, Some(2));
    assert_eq!(ai_level(&w, near), 2);
    set_band(&mut w, near, Some(3));
    assert_eq!(ai_level(&w, near), 1);
    // Combat comes before the party and the area tests: a member 2..4, a creature of another area not -1.
    call(&mut w, hero, SET_COMBAT_STATE, &[O(member), I(1)]);
    assert_eq!(ai_level(&w, member), 2);
    set_band(&mut w, member, Some(0));
    assert_eq!(ai_level(&w, member), 4);
    call(&mut w, hero, SET_COMBAT_STATE, &[O(far), I(1)]);
    assert_eq!(ai_level(&w, far), 2);
    // Out of combat again, band 0: 1 + 2.
    call(&mut w, hero, SET_COMBAT_STATE, &[O(near), I(0)]);
    set_band(&mut w, near, Some(0));
    assert_eq!(call(&mut w, hero, GET_AI_LEVEL, &[O(near)]), [I(3)]);
    // A pin holds against the events, -1 chooses again.
    call(&mut w, hero, SET_AI_LEVEL, &[O(near), I(0)]);
    set_band(&mut w, near, Some(2));
    assert_eq!(ai_level(&w, near), 0);
    call(&mut w, hero, SET_AI_LEVEL, &[O(near), I(-1)]);
    assert_eq!(ai_level(&w, near), 2);
}

/// 0x007C49B0(creature, base), for a creature of the hero's area, alive or dead, in combat (base 2) or not (base
/// 1), drawn at a band's level (none is the level -1, which the model holds for no band with no level free,
/// 0x00A5D5D0).
#[test]
fn adjust_ai_level_for_band_0x007c49b0() {
    struct Case {
        name: &'static str,
        dead: bool,
        in_combat: bool,
        band: Option<i32>,
        level: i32,
    }
    let case = |name, dead, in_combat, band, level| Case {
        name,
        dead,
        in_combat,
        band,
        level,
    };
    let mut cases = Vec::new();
    // 0x007C49C8 / 0x007C49E9: a dead creature is one under its base, whatever its band (the JNZ at 0x007C49C8
    // jumps past the holder's slot 0x64 call at 0x007C49D3).
    for band in [None, Some(0), Some(2), Some(3)] {
        cases.push(case("dead is base less one", true, true, band, 1));
    }
    cases.extend([
        // 0x007C49D8 -> 0x007C49E4: a living creature drawn at level 0 is two over its base.
        case("level zero adds two", false, false, Some(0), 3),
        // 0x007C49DA..0x007C49DF: a living creature drawn at level 2 is one over its base.
        case("level two adds one", false, false, Some(2), 2),
        case("level two adds one in combat", false, true, Some(2), 3),
        // 0x007C49DD: any other level (3, or none: -1) adds nothing.
        case("level three adds nothing", false, false, Some(3), 1),
        case("no level adds nothing", false, false, None, 1),
        case("level three adds nothing in combat", false, true, Some(3), 2),
        case("no level adds nothing in combat", false, true, None, 2),
        // 0x007C49EE..0x007C49F7: a result at or under 0 is 0; a dead creature at base 1 is at 0, not -1 (which
        // would be "never updated").
        case("floors at zero", true, false, Some(0), 0),
        case("floors at zero with no level", true, false, None, 0),
        // 0x007C49F9..0x007C49FF: a result of 4 or more is 4; a living creature in combat (base 2) at level 0 is
        // at 4.
        case("caps at four", false, true, Some(0), 4),
    ]);
    for case in cases {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        w.set_dead_for_test(c, case.dead);
        if case.in_combat {
            w.creature_data_mut(c)
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        }
        if case.band.is_none() {
            w.model_state_mut(c).unwrap().unavailable_levels = crate::rendering::model_lod_level::MODEL_LEVELS;
        }
        set_band(&mut w, c, case.band);
        assert_eq!(chosen_ai_level(&w, c), case.level, "{} {:?}", case.name, case.band);
    }
}

/// The level is stored and changes only where the engine runs UpdateAILevel: a state written behind its back is not
/// seen until one of them.
#[test]
fn the_stored_level_changes_at_the_events() {
    let mut w = World::default();
    let here = hero_area(&w);
    let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
    assert_eq!(ai_level(&w, c), 1);
    w.put_in_area(c, OTHER_AREA);
    assert_eq!(ai_level(&w, c), 1);
    update_ai_level(&mut w, c);
    assert_eq!(ai_level(&w, c), -1);
}

/// `CCPlaceable::UpdateAILevel` (0x0074D840): a dead placeable (`ForScript_IsDead` 0x00695300, health at or below
/// 0; the JNZ at 0x0074D879) in the controlled creature's area is at level 0, not 1.
#[test]
fn update_ai_level_0x0074d840_a_dead_placeable_in_the_controlled_area_is_at_0() {
    let mut w = World::default();
    let here = hero_area(&w);
    let plate = living_placeable(&mut w, here);
    w.placeable_mut(plate).unwrap().durability.health = 0;
    crate::world::objects::placeables::update_ai_level(&mut w, plate);
    assert_eq!(ai_level(&w, plate), 0);
}

/// `CCPlaceable::UpdateAILevel` (0x0074D840): an inactive placeable (IsActive false, 0x0074D86C) keeps the -1 set
/// at 0x0074D847, alive and in the controlled creature's area though it is; `ForScript_SetAILevel` takes it off its
/// level.
#[test]
fn update_ai_level_0x0074d840_an_inactive_placeable_is_at_minus_1() {
    let mut w = World::default();
    let here = hero_area(&w);
    let plate = living_placeable(&mut w, here);
    crate::world::objects::placeables::update_ai_level(&mut w, plate);
    assert_eq!(ai_level(&w, plate), 1);
    w.activity_mut(plate).unwrap().active = false;
    crate::world::objects::placeables::update_ai_level(&mut w, plate);
    assert_eq!(ai_level(&w, plate), -1);
}

/// `CCPlaceable::UpdateAILevel` (0x0074D840) is a placeable's own: `GetPlaceableById` of the object's id must give
/// the object back (0x0074D85B), so a creature handed to it keeps the level it holds.
#[test]
fn update_ai_level_0x0074d840_leaves_anything_but_a_placeable() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", OTHER_AREA, Vec3::ZERO);
    let before = ai_level(&w, c);
    crate::world::objects::placeables::update_ai_level(&mut w, c);
    assert_eq!(ai_level(&w, c), before);
}

/// `CCObject::RequestAILevelUpdate` (0x00695170) on a creature runs its slot 0x154 (`CALL EDX` at 0x00695178),
/// `CCCreature::UpdateAILevel` 0x006A53E0: a creature of the controlled creature's area, no band, takes level 1.
#[test]
fn request_ai_level_update_0x00695170_a_creature_takes_its_chosen_level() {
    let mut w = World::default();
    let here = hero_area(&w);
    let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
    w.activity_mut(c).unwrap().ai_level.level = 3;
    request_ai_level_update(&mut w, c);
    assert_eq!(ai_level(&w, c), 1);
    assert_eq!(ai_level(&w, c), chosen_ai_level(&w, c));
}

/// `CCObject::RequestAILevelUpdate` (0x00695170) on a placeable runs `CCPlaceable::UpdateAILevel` 0x0074D840 (as
/// `SetLocation` does, 0x00697042): 1 in the controlled creature's area (the answer the CALL at 0x0074D8AE hands
/// `ForScript_SetAILevel`), 0 in another, a script's lock (+0x2B4) kept.
#[test]
fn request_ai_level_update_0x00695170_a_placeable_takes_1_here_and_0_elsewhere() {
    let (mut w, here) = crate::test_support::world();
    let p = living_placeable(&mut w, here);
    w.activity_mut(p).unwrap().ai_level.level = 0;
    request_ai_level_update(&mut w, p);
    assert_eq!(ai_level(&w, p), 1);
    w.put_in_area(p, OTHER_AREA);
    request_ai_level_update(&mut w, p);
    assert_eq!(ai_level(&w, p), 0);
    w.activity_mut(p).unwrap().ai_level.lock = true;
    w.put_in_area(p, here);
    request_ai_level_update(&mut w, p);
    assert_eq!(ai_level(&w, p), 0, "the lock holds");
}

/// `CCObject::RequestAILevelUpdate` (0x00695170) on any other object: its slot 0x154 is `Stub::NoOp` (0x005BDCF0),
/// so a trigger keeps its level and no list changes.
#[test]
fn request_ai_level_update_0x00695170_another_object_changes_nothing() {
    let mut w = World::default();
    let here = hero_area(&w);
    let t = w.add(ObjectType::Trigger, "t", "", here, Vec3::ZERO);
    w.activity_mut(t).unwrap().ai_level.level = 2;
    let before = all_lists(&w);
    request_ai_level_update(&mut w, t);
    assert_eq!(ai_level(&w, t), 2);
    assert_eq!(all_lists(&w), before);
}

/// `CCArea::SetCurrent` (0x006880E0) asks each object of the area through slot 0xA4 (`RequestAILevelUpdate`
/// 0x00695170): the area's placeable has its level chosen again as well as its creature. `RequestAILevelUpdate`
/// reads nothing of its argument (`RET 0x4`), so `SetCurrent` does the same for the new area's `true` and the old
/// one's `false`: asking an area again changes nothing.
#[test]
fn set_current_0x006880e0_updates_the_areas_placeables_too_whatever_the_flag() {
    let (mut w, here) = crate::test_support::world();
    let p = living_placeable(&mut w, here);
    let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
    w.activity_mut(p).unwrap().ai_level.level = 0;
    w.activity_mut(c).unwrap().ai_level.level = 3;
    set_current(&mut w, here);
    assert_eq!(ai_level(&w, p), 1);
    assert_eq!(ai_level(&w, c), 1);
    let once = (ai_level(&w, p), ai_level(&w, c), all_lists(&w));
    set_current(&mut w, here);
    assert_eq!((ai_level(&w, p), ai_level(&w, c), all_lists(&w)), once);
}
