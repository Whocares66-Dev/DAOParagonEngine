use super::answer;

use crate::math::Vec3;
use crate::scripting::commands::names::{GET_AI_LEVEL, GET_COMBAT_STATE, SET_COMBAT_STATE};
use crate::scripting::commands::world::creature_tests_support::tests::creature_elsewhere;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::resources::CombatBody;
use crate::world::state::object::ObjectType;

/// A creature no level was ever stored on holds the constructor's -1; a placeable, a trigger and an area of effect
/// hold 0 from their making (`AIMaster::SetAILevel(this, 0)` in their constructors) and answer it. A creature
/// pushes the level its CCObject holds at +0x2B0 (0x00659E14), as stored, each level given; a destroyed creature
/// is not found and pushes -1.
#[test]
fn get_ai_level_0x00659de0_answers_the_level_an_object_is_made_with() {
    // An area the hero does not stand in: its objects are not asked their level as they are added.
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(answer(&mut w, GET_AI_LEVEL, c), -1);
    for kind in [ObjectType::Placeable, ObjectType::Trigger, ObjectType::AreaOfEffect] {
        let o = w.add(kind, "o", "o", area, Vec3::ZERO);
        assert_eq!(answer(&mut w, GET_AI_LEVEL, o), 0, "{kind:?}");
    }
    for level in [0, 2, 4] {
        crate::ai::ai_level::ccobject_set_ai_level(&mut w, c, level);
        assert_eq!(answer(&mut w, GET_AI_LEVEL, c), level, "{level}");
    }
    crate::ai::ai_level::ccobject_set_ai_level(&mut w, c, 2);
    w.destroy(c);
    assert_eq!(answer(&mut w, GET_AI_LEVEL, c), -1, "a destroyed creature");
}

/// `SetCombatState` (0x0065DD60, command 525) and `GetCombatState` (0x0065DDD0, 526): GetCreatureById answers null
/// for a placeable (0x0065DDB6, 0x0065DE0C), so nothing is stored and the getter answers 0.
#[test]
fn set_get_combat_state_0x0065dd60_leave_a_non_creature_alone() {
    let (mut w, area) = world();
    let hero = w.hero();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    call(&mut w, hero, SET_COMBAT_STATE, &[O(p), I(1)]);
    assert!(w.creature(p).is_none_or(|c| c.combat.state().is_out()));
    assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(p)]), [I(0)]);
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
    assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(1)]);
}

/// `SetCombatState` (0x006AE0A0) returns at once for the value held (`JZ` at 0x006AE0B0): no `UpdateAILevel`, so a
/// level the state does not choose stays; nor an enter or a leave.
#[test]
fn set_combat_state_0x006ae0a0_runs_nothing_for_the_value_held() {
    let mut w = World::default();
    let hero = w.hero();
    let c = creature_elsewhere(&mut w);
    w.activity_mut(c).unwrap().ai_level.level = 3;
    w.creature_data_mut(c).combat.set_attack_target(Some(7));
    // The state a creature starts with is 0.
    call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(0)]);
    assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(0)]);
    assert_eq!(crate::ai::ai_level::ai_level(&w, c), 3);
    assert_eq!(w.creature_data(c).combat.attack_target(), Some(7));
    assert!(w.ecs().resource::<CombatBody>().0.is_empty());
}

/// SetCombatState (0x0065DD60) pops the object, then the int, and hands the int to `CCCreature::SetCombatState`
/// (CALL 0x006AE0A0 at 0x0065DDBF) as given, pushing nothing (returns 0 at 0x0065DDC4): GetCombatState answers it
/// raw.
#[test]
fn set_combat_state_0x0065dd60_stores_the_int_raw() {
    let mut w = World::default();
    let hero = w.hero();
    let c = creature_elsewhere(&mut w);
    for v in [5, -3, 1, 0, -9, 2] {
        assert!(call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(v)]).is_empty());
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(v)]);
    }
}
