//! Visual effect locations and object-specific script properties.

use super::{area_with, location_of};
use crate::game::effects::EFFECT;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    APPLY_EFFECT_VISUAL_EFFECT, GET_AOE_FLAGS, GET_TRAP_DETECTION_DIFFICULTY, GET_VISUAL_EFFECT_LOCATION, SET_AOE_FLAGS,
};
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::scripting::value::{Engine, Value};
use crate::test_support::call;
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// EFFECTVISUALEFFECT (0x0065D300) records the target. GETVISUALEFFECTLOCATION (0x006646B0)
/// looks up that object's current place and raw orientation even after it moves.
#[test]
fn an_applied_visual_effect_follows_the_target() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let caster = world.hero();
    let target = world.add(ObjectType::Creature, "target", "", area, Vec3::new(1.0, 2.0, 0.0));
    call(
        &mut world,
        caster,
        APPLY_EFFECT_VISUAL_EFFECT,
        &[O(caster), O(target), I(77), I(3), F(0.0), I(0)],
    );
    let effect = world.effects(target).unwrap()[0].clone();
    let handle = Value::Engine(Engine::new(EFFECT, EngineData::Effect(effect)));
    let place = world.place_mut(target).unwrap();
    place.position = Vec3::new(3.0, 4.0, 5.0);
    place.orientation = Vec3::new(0.0, 0.6, 0.8);
    let stack = call(&mut world, caster, GET_VISUAL_EFFECT_LOCATION, &[handle]);
    let l = location_of(&stack[0]);
    assert_eq!(
        (l.area, l.position, l.vector()),
        (area, Vec3::new(3.0, 4.0, 5.0), Vec3::new(0.0, 0.6, 0.8))
    );
}

/// GetObjectProperty (0x00668A20) reads trap difficulty only from placeables and flags only from
/// areas of effect. SetObjectProperty (0x0066BE50) likewise ignores flags for other objects.
#[test]
fn trap_difficulty_and_area_effect_flags_are_specific_to_the_object_kind() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let caller = world.hero();
    let trap = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    let trigger = world.add(ObjectType::Trigger, "g", "g", area, Vec3::ZERO);
    let effect = world.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::ZERO);
    world.insert_part(effect, crate::game::combat::aoe::AoeData::default());
    world.placeable_mut(trap).unwrap().trap.checks.detection = 12;
    for (id, difficulty, flags) in [(trap, 12, 0), (trigger, 0, 0), (effect, 0, 1)] {
        assert_eq!(call(&mut world, caller, SET_AOE_FLAGS, &[O(id), I(1)]), []);
        assert_eq!(call(&mut world, caller, GET_AOE_FLAGS, &[O(id)]), [I(flags)]);
        assert_eq!(
            call(&mut world, caller, GET_TRAP_DETECTION_DIFFICULTY, &[O(id)]),
            [I(difficulty)]
        );
    }
}
