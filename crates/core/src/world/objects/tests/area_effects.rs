//! Visual effect locations, trap detection, and area-of-effect flags.

use super::{area_with, float, int, location_of, object, run};
use crate::game::commands::Location;
use crate::game::effects::EFFECT;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    APPLY_EFFECT_VISUAL_EFFECT, GET_TRAP_DETECTION_DIFFICULTY, GET_VISUAL_EFFECT_LOCATION, SET_TRAP_DETECTED,
};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::scripting::value::{Engine, Value};
use crate::test_support::call;
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

#[test]
fn a_visual_effects_location_and_the_traps() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::new(1.0, 2.0, 0.0));
    world.place_mut(me).unwrap().orientation = Vec3::new(0.0, 0.6, 0.8);
    // ApplyEffectVisualEffect(me, me, 77, PERMANENT, 0.0, 0); then where it is, with the
    // effect GetEffects finds on it.
    run(
        &mut world,
        me,
        vec![
            int(0),
            float(0.0),
            int(3),
            int(77),
            object(me),
            object(me),
            Op::Action {
                command: APPLY_EFFECT_VISUAL_EFFECT,
                args: 6,
            },
        ],
    );
    let e = world.effects(me).unwrap()[0].clone();
    let handle = Value::Engine(Engine::new(EFFECT, EngineData::Effect(e.clone())));
    let at = run(
        &mut world,
        me,
        vec![
            Op::Const(handle),
            Op::Action {
                command: GET_VISUAL_EFFECT_LOCATION,
                args: 1,
            },
        ],
    );
    let l = location_of(&at[0]);
    assert_eq!((l.area, l.position), (area, Vec3::new(1.0, 2.0, 0.0)));
    // Its holder's +0x130 as it is (0x006647B4), a tilt kept.
    assert_eq!(l.orientation, Some(world.place(me).unwrap().orientation));
    // Held by an area (applied at a location): vectors 0 and 1 as position and orientation (0x00664768 to 0x00664786).
    let placed = Value::Engine(Engine::new(
        EFFECT,
        EngineData::Effect(crate::game::effects::EffectData {
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                objects: vec![area],
                vectors: vec![Vec3::new(3.0, 4.0, 5.0), Vec3::new(0.0, 0.6, 0.8)],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..e.clone()
        }),
    ));
    let at = run(
        &mut world,
        me,
        vec![
            Op::Const(placed),
            Op::Action {
                command: GET_VISUAL_EFFECT_LOCATION,
                args: 1,
            },
        ],
    );
    let l = location_of(&at[0]);
    assert_eq!(
        (l.area, l.position, l.orientation),
        (area, Vec3::new(3.0, 4.0, 5.0), Some(Vec3::new(0.0, 0.6, 0.8)))
    );
    // Not a visual effect: the default location.
    let other = Value::Engine(Engine::new(
        EFFECT,
        EngineData::Effect(crate::game::effects::EffectData { kind: 1013, ..e }),
    ));
    let at = run(
        &mut world,
        me,
        vec![
            Op::Const(other),
            Op::Action {
                command: GET_VISUAL_EFFECT_LOCATION,
                args: 1,
            },
        ],
    );
    assert_eq!(
        location_of(&at[0]),
        Location::empty(),
        "area none, both vectors zero (0x007ABD00)"
    );
    // The trap fields are a placeable's alone.
    let trap = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    let trigger = world.add(ObjectType::Trigger, "g", "g", area, Vec3::ZERO);
    for o in [trap, trigger] {
        if let Some(h) = world.placeable_mut(o) {
            h.trap.checks.detection = 12;
        }
        run(
            &mut world,
            me,
            vec![
                int(3),
                object(o),
                Op::Action {
                    command: SET_TRAP_DETECTED,
                    args: 2,
                },
            ],
        );
    }
    let get = |w: &mut World, o: u32| {
        run(
            w,
            me,
            vec![
                object(o),
                Op::Action {
                    command: GET_TRAP_DETECTION_DIFFICULTY,
                    args: 1,
                },
            ],
        )
    };
    assert_eq!(get(&mut world, trap), [Value::Int(12)]);
    assert_eq!(get(&mut world, trigger), [Value::Int(0)]);
    assert_eq!(world.placeable(trap).unwrap().trap_detected(), 3);
    assert!(world.placeable(trigger).is_none_or(|p| p.trap_detected() == 0));
}

/// GetAOEFlags and SetAOEFlags answer an area of effect alone: on a placeable, SetAOEFlags does nothing and GetAOEFlags
/// answers 0 (DAOLib dev/script_commands/aoe.md).
#[test]
fn aoe_flags_on_what_is_not_an_area_of_effect() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    call(&mut world, c, 335, &[O(chest), I(1)]);
    assert_eq!(call(&mut world, c, 334, &[O(chest)]), [I(0)]);
}
