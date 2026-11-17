//! Tests of effects: their script functions, applying and removing them, their animations, death and projectiles.

use super::animation::{
    PARALYZE_FLAGS, PARALYZE_PRIORITY, TYPE_PARALYZE, animation_priority, effect_start_row, update_execute_effect,
};
use super::apply::{ALL_ATTRIBUTES, EVENT_APPLY, EVENT_REMOVE};
use super::death::{SPAWN_DEAD, SPAWNED_DEAD_MARK, TYPE_SIMULATE_DEATH, death_shown, play_death};
use super::functions::null_effect;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    APPLY_EFFECT_MODIFY_PROPERTY, APPLY_EFFECT_VISUAL_EFFECT, EFFECT as EFFECT_COMMAND, EFFECT_AREA_OF_EFFECT,
    EFFECT_DAMAGE, EFFECT_IMPACT, EFFECT_MODIFY_PROPERTY, EFFECT_MODIFY_PROPERTY_HOSTILE,
    ENGINE_APPLY_EFFECT_ON_OBJECT, ENGINE_APPLY_EFFECT_ON_PARTY, FIRE_HOMING_PROJECTILE, FIRE_PROJECTILE,
    GET_CURRENT_EFFECT, GET_CURRENT_EVENT, GET_EFFECT_CREATOR, GET_EFFECT_ID, GET_EFFECT_INTEGER, GET_EFFECT_TYPE,
    GET_EFFECTS, GET_EVENT_CREATOR, GET_EVENT_TYPE, GET_GRAPHICS_DETAIL_LEVEL, GET_HAS_EFFECTS, IS_EFFECT_VALID,
    PRINT_INTEGER, PRINT_OBJECT, REMOVE_EFFECT, REMOVE_EFFECT_MODIFY_PROPERTY, SET_EFFECT_ENGINE_VECTOR,
    SET_EFFECT_FLAGS, SET_EFFECT_INTEGER, SET_EFFECT_OBJECT, SET_IS_CURRENT_EFFECT_VALID,
};
use std::sync::Arc;

use super::*;
use crate::game::commands::EXECUTE_EFFECT;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::effects_holder::HolderEffects;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// Runs a script for a caller and returns what it left on the stack.
fn run(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, &mut Functions::new(world)).unwrap();
    machine.stack().to_vec()
}

fn effect(world: &World, v: &Value) -> EffectData {
    match v {
        Value::Engine(Engine { kind: EFFECT, id }) => match world.engine(*id) {
            Some(EngineData::Effect(e)) => e.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The row an effect shows (0x0079FC10): engine int 2, valid and above 0, of a visual effect, a scripted type, or
/// type 5 or 8; none of another native type's.
#[test]
fn an_effects_visual_is_its_engine_int_2() {
    const TYPE_DOT: i32 = 1017;
    const TYPE_CONECASTING: i32 = 1030;
    let with = |kind: i32, row: i32| EffectData {
        kind,
        engine: EngineArguments {
            ints: vec![0, 0, row],
            ..Default::default()
        },
        ..Default::default()
    };
    // _EffectDOT's fire crust, EffectConeCasting's cone, a visual effect's row.
    assert_eq!(with(TYPE_DOT, 10).visual_row(), Some(10));
    assert_eq!(with(TYPE_CONECASTING, 90139).visual_row(), Some(90139));
    assert_eq!(with(TYPE_VISUAL_EFFECT, 3006).visual_row(), Some(3006));
    // Below the detail level's cut (no SetEffectEngineInteger), invalid, or a native type's: none.
    assert_eq!(with(TYPE_DOT, 0).visual_row(), None);
    assert_eq!(
        EffectData {
            kind: TYPE_DOT,
            ..Default::default()
        }
        .visual_row(),
        None
    );
    assert_eq!(
        EffectData {
            invalid: true,
            ..with(TYPE_DOT, 10)
        }
        .visual_row(),
        None
    );
    assert_eq!(with(2, 10).visual_row(), None);
    // A death's (type 7: its handler raises APPLY_EFFECT, 0x007A1371) with an engine int 2 shows it.
    assert_eq!(with(TYPE_DEATH, 10).visual_row(), Some(10));
    // A movement rate's (type 9: spell_cone's SLOW_VFX) never reaches 0x0079FC10.
    assert_eq!(with(9, 90163).visual_row(), None);
    // Paralysis' handler (type 8) and type 5's draw theirs too.
    assert_eq!(with(8, 90162).visual_row(), Some(90162));
    assert_eq!(with(5, 10).visual_row(), Some(10));
}

/// GetGraphicsDetailLevel (851) answers the host's option, 3 until it sets one; _EffectDOT gives its crust above 0.
#[test]
fn the_graphics_detail_level_is_the_options() {
    let mut world = World::default();
    let me = world.module();
    assert_eq!(
        run(
            &mut world,
            me,
            vec![
                Op::Action {
                    command: GET_GRAPHICS_DETAIL_LEVEL,
                    args: 0
                },
                Op::Retn
            ]
        ),
        [Value::Int(3)]
    );
    world.interface.graphics_detail_level = 0;
    assert_eq!(
        run(
            &mut world,
            me,
            vec![
                Op::Action {
                    command: GET_GRAPHICS_DETAIL_LEVEL,
                    args: 0
                },
                Op::Retn
            ]
        ),
        [Value::Int(0)]
    );
}

#[test]
fn visual_effects_kept_handed_over_and_taken_at_death() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    // creature_core's ApplyEffectVisualEffect(self, self, 3006, EFFECT_DURATION_TYPE_INNATE,
    // 0.0), then an impact's ApplyEffectVisualEffect(self, self, 1514, INSTANT, 0.0, 200254).
    let call = |vfx: i32, duration_type: i32, ability: i32| {
        vec![
            Op::Const(Value::Int(ability)),
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Int(duration_type)),
            Op::Const(Value::Int(vfx)),
            Op::Const(Value::Object(c)),
            Op::Const(Value::Object(c)),
            Op::Action {
                command: APPLY_EFFECT_VISUAL_EFFECT,
                args: 6,
            },
        ]
    };
    let mut ops = call(3006, DURATION_INNATE, 0);
    ops.extend(call(1514, DURATION_INSTANT, 200_254));
    ops.push(Op::Retn);
    run(&mut world, c, ops);
    // The holder's age drops the instant one, listed meanwhile; its visual was handed over to play once.
    world.get_mut(c).unwrap().state.insert("ai_level", 0);
    expire(&mut world);
    let kept: Vec<_> = world
        .get(c)
        .unwrap()
        .effects
        .iter()
        .map(|e| (e.kind, e.ints.clone()))
        .collect();
    assert_eq!(kept, [(TYPE_VISUAL_EFFECT, vec![3006])]);
    assert_eq!(world.instant_visuals.len(), 1);
    assert_eq!(world.instant_visuals[0].1.ints, [1514]);
    assert_eq!(world.instant_visuals[0].1.ability, 200_254);

    // Death stops the crust (kept, valid), and a script's innate apply on the corpse is listed all the same: the command
    // (0x0065D300) has no death test, and AddEffect (0x007A1A20) lists what it is given.
    Functions::new(&mut world).apply_death_natively(c, c);
    expire(&mut world);
    assert_eq!(world.get(c).unwrap().effects.len(), 1);
    assert!(world.get(c).unwrap().effects[0].visual_stopped);
    let mut again = call(3006, DURATION_INNATE, 0);
    again.push(Op::Retn);
    run(&mut world, c, again);
    let listed: Vec<_> = world
        .get(c)
        .unwrap()
        .effects
        .iter()
        .map(|e| (e.kind, e.duration_type, e.ints.clone()))
        .collect();
    assert_eq!(
        listed,
        [
            (TYPE_VISUAL_EFFECT, DURATION_INNATE, vec![3006]),
            (TYPE_VISUAL_EFFECT, DURATION_INNATE, vec![3006])
        ]
    );
}

#[test]
fn engine_constructors_fill_the_scripts_fields() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    let weapon = world.add(ObjectType::Item, "w", "w", world.module(), Vec3::ZERO);
    // EffectDamage(12.5, 3, 4, 5); EffectImpact(7.0, weapon, 8, 9, 2);
    // EffectAreaOfEffect(11, R"aoe_test", 0); EffectModifyPropertyHostile(5, 1.0, 0, 2.0, 6, 3.0).
    let stack = run(
        &mut world,
        c,
        vec![
            Op::Const(Value::Int(5)),
            Op::Const(Value::Int(4)),
            Op::Const(Value::Int(3)),
            Op::Const(Value::Float(12.5)),
            Op::Action {
                command: EFFECT_DAMAGE,
                args: 4,
            },
            Op::Const(Value::Int(2)),
            Op::Const(Value::Int(9)),
            Op::Const(Value::Int(8)),
            Op::Const(Value::Object(weapon)),
            Op::Const(Value::Float(7.0)),
            Op::Action {
                command: EFFECT_IMPACT,
                args: 5,
            },
            Op::Const(Value::Int(0)),
            Op::Const(Value::Resource(Arc::from("aoe_test"))),
            Op::Const(Value::Int(11)),
            Op::Action {
                command: EFFECT_AREA_OF_EFFECT,
                args: 3,
            },
            Op::Const(Value::Float(3.0)),
            Op::Const(Value::Int(6)),
            Op::Const(Value::Float(2.0)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Float(1.0)),
            Op::Const(Value::Int(5)),
            Op::Action {
                command: EFFECT_MODIFY_PROPERTY_HOSTILE,
                args: 6,
            },
            Op::Retn,
        ],
    );
    let damage = effect(&world, &stack[0]);
    assert_eq!((damage.kind, damage.creator), (TYPE_DAMAGE, c));
    assert_eq!(
        (damage.floats.as_slice(), damage.ints.as_slice()),
        (&[12.5][..], &[3, 4, 5][..])
    );
    let impact = effect(&world, &stack[1]);
    assert_eq!(impact.kind, TYPE_IMPACT);
    assert_eq!(
        (
            impact.floats.as_slice(),
            impact.objects.as_slice(),
            impact.ints.as_slice()
        ),
        (&[7.0][..], &[weapon][..], &[8, 9, 2][..])
    );
    let aoe = effect(&world, &stack[2]);
    assert_eq!((aoe.kind, aoe.ints.as_slice()), (TYPE_AOE, &[11][..]));
    assert_eq!(aoe.strings, ["aoe_test"]);
    // The second pair's property is 0: it and the third are not taken.
    let hostile = effect(&world, &stack[3]);
    assert_eq!(hostile.kind, TYPE_DECREASE_PROPERTY);
    assert_eq!(
        (hostile.ints.as_slice(), hostile.floats.as_slice()),
        (&[5][..], &[1.0][..])
    );
}

/// EffectAreaOfEffect(1, script, 0) on a creature and the script name its effect keeps in string 0: the name lower-cased,
/// then ECString::ReplaceFirst (0x004C2FC0, called at 0x00662765 with ".ncs", "" and start 0) on it.
fn aoe_script_kept(script: &str) -> String {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    let stack = run(
        &mut world,
        c,
        vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Resource(Arc::from(script))),
            Op::Const(Value::Int(1)),
            Op::Action {
                command: EFFECT_AREA_OF_EFFECT,
                args: 3,
            },
            Op::Retn,
        ],
    );
    let e = effect(&world, &stack[0]);
    assert_eq!(e.strings.len(), 1);
    e.strings[0].clone()
}

/// ReplaceFirst finds the pattern from the start (0x004C2FCF) and replaces it with "" (0x004C2FE7): the ".ncs" goes.
#[test]
fn replace_first_removes_the_ncs_of_an_aoe_script() {
    assert_eq!(aoe_script_kept("aoe_fire.ncs"), "aoe_fire");
}

/// One find and one replace, no loop: a second ".ncs" stays.
#[test]
fn replace_first_replaces_only_the_first_occurrence() {
    assert_eq!(aoe_script_kept("a.ncs.ncs"), "a.ncs");
}

/// The cut is the pattern's length (its size, [EBX+0x14] at 0x004C2FDF): what follows the match is kept whole, and a
/// ".ncs" anywhere in the name is found, not only at its end.
#[test]
fn replace_first_cuts_exactly_the_patterns_length() {
    assert_eq!(aoe_script_kept("x.ncsy"), "xy");
    assert_eq!(aoe_script_kept(".ncsaoe"), "aoe");
}

/// No occurrence: find answers -1 and the replace is skipped (JZ 0x004C2FF4), the name kept as given.
#[test]
fn replace_first_leaves_a_name_without_the_pattern() {
    assert_eq!(aoe_script_kept("aoe_test"), "aoe_test");
    assert_eq!(aoe_script_kept(""), "");
}

/// The match is the whole pattern in order: ".nc", "ncs" or ". ncs" alone is not it.
#[test]
fn replace_first_matches_only_the_whole_pattern() {
    assert_eq!(aoe_script_kept("aoe.nc"), "aoe.nc");
    assert_eq!(aoe_script_kept("aoencs"), "aoencs");
    assert_eq!(aoe_script_kept("aoe. ncs"), "aoe. ncs");
}

/// The caller lower-cases first (String::ToLowerAscii, 0x0066271C), so ReplaceFirst's exact search finds an upper-case
/// ".NCS" too, and the name is kept lower-cased.
#[test]
fn replace_first_runs_on_the_lower_cased_name() {
    assert_eq!(aoe_script_kept("AOE_Fire.NCS"), "aoe_fire");
    assert_eq!(aoe_script_kept("AOE.Ncs.NCS"), "aoe.ncs");
}

#[test]
fn modify_property_applied_and_removed() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    world.get_mut(c).unwrap().properties.insert((5, VALUE_BASE), 10.0);
    // e = EffectModifyProperty(5, 2.0, -1000, 1.5, 0, 0.0); ApplyEffectModifyProperty(e).
    let stack = run(
        &mut world,
        c,
        vec![
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Float(1.5)),
            Op::Const(Value::Int(-1000)),
            Op::Const(Value::Float(2.0)),
            Op::Const(Value::Int(5)),
            Op::Action {
                command: EFFECT_MODIFY_PROPERTY,
                args: 6,
            },
            Op::CpTopSp { offset: -4, size: 4 },
            Op::Action {
                command: APPLY_EFFECT_MODIFY_PROPERTY,
                args: 1,
            },
            Op::Retn,
        ],
    );
    // -1000 is above 0 for none: the constructor keeps the first pair alone, as the exe does.
    assert_eq!(effect(&world, &stack[0]).ints, [5]);
    let o = world.get(c).unwrap();
    let total = crate::game::combat::property(o, 5, VALUE_TOTAL);
    assert_eq!((o.properties[&(5, VALUE_MODIFIER)], total), (2.0, 12.0));
    // Applying the attributes' change by hand: every attribute's modifier moves.
    let mut all = effect(&world, &stack[0]);
    all.ints.push(ALL_ATTRIBUTES);
    all.floats.push(1.5);
    let all = Value::Engine(Engine {
        kind: EFFECT,
        id: world.keep(EngineData::Effect(all)),
    });
    run(
        &mut world,
        c,
        vec![
            Op::Const(all.clone()),
            Op::Action {
                command: APPLY_EFFECT_MODIFY_PROPERTY,
                args: 1,
            },
            Op::Retn,
        ],
    );
    let p = &world.get(c).unwrap().properties;
    assert_eq!(
        (
            p[&(5, VALUE_MODIFIER)],
            p[&(1, VALUE_MODIFIER)],
            p[&(6, VALUE_MODIFIER)]
        ),
        (5.5, 1.5, 1.5)
    );
    // And removed, both: back where they were.
    run(
        &mut world,
        c,
        vec![
            Op::Const(all),
            Op::Action {
                command: REMOVE_EFFECT_MODIFY_PROPERTY,
                args: 1,
            },
            Op::Const(stack[0].clone()),
            Op::Action {
                command: REMOVE_EFFECT_MODIFY_PROPERTY,
                args: 1,
            },
            Op::Retn,
        ],
    );
    let o = world.get(c).unwrap();
    let p = &o.properties;
    assert_eq!(
        (
            p[&(5, VALUE_MODIFIER)],
            crate::game::combat::property(o, 5, VALUE_TOTAL),
            p[&(1, VALUE_MODIFIER)]
        ),
        (0.0, 10.0, 0.0)
    );
}

#[test]
fn applied_on_the_party() {
    let mut world = World::default();
    let hero = world.hero();
    // Engine_ApplyEffectOnParty(EFFECT_DURATION_TYPE_PERMANENT, Effect(1013), 0.0, OBJECT_SELF,
    // 0, FALSE), by a creature not in the party.
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    run(
        &mut world,
        c,
        vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            Op::SelfObject,
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Int(1013)),
            Op::Action {
                command: EFFECT_COMMAND,
                args: 1,
            },
            Op::Const(Value::Int(3)),
            Op::Action {
                command: ENGINE_APPLY_EFFECT_ON_PARTY,
                args: 6,
            },
            Op::Retn,
        ],
    );
    let on = &world.get(hero).unwrap().effects;
    assert_eq!((on.len(), on[0].kind, on[0].creator, on[0].id), (1, 1013, c, 1));
    assert!(effect_on(&world, c).is_empty());
}

use crate::game::combat::tests::call;
use Value::{Float as F, Int as I, Object as O};

/// The effects a script sees on an object: those not invalid (`CollectMatchingEffects` 0x00A64950, includeInvalid 0). An
/// ended one stays listed, invalid, until its holder's next update (`EndEffect` 0x007A0A90 answers 3).
fn effect_on(world: &World, o: u32) -> Vec<EffectData> {
    let listed = &world.get(o).unwrap().effects;
    listed.iter().filter(|e| !e.invalid).cloned().collect()
}

#[test]
fn every_active_member_one_id_the_creator_left_out() {
    let mut w = World::default();
    let hero = w.hero();
    let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
    let pooled = w.add(ObjectType::Creature, "p", "", w.module(), Vec3::ZERO);
    call(&mut w, hero, 706, &[O(a), I(1)]);
    call(&mut w, hero, 706, &[O(pooled), I(2)]);
    let e = call(&mut w, hero, 19, &[I(1013)]).remove(0);
    // Duration type 0 is made PERMANENT (Prepare); the hero, the creator, left out.
    call(&mut w, hero, 148, &[I(0), e.clone(), F(9.0), O(hero), I(7), I(1)]);
    assert!(effect_on(&w, hero).is_empty() && effect_on(&w, pooled).is_empty());
    let on = effect_on(&w, a);
    assert_eq!((on[0].duration_type, on[0].duration, on[0].ability), (3, 0.0, 7));
    // Not left out: the hero too, the same id.
    call(&mut w, hero, 148, &[I(2), e, F(9.0), O(hero), I(7), I(0)]);
    let (h, a2) = (effect_on(&w, hero), effect_on(&w, a));
    assert_eq!((h[0].id, a2[1].id, h[0].duration), (a2[0].id, h[0].id, 9.0));
}

#[test]
fn ids_validity_and_the_engines_arguments() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let e = call(&mut w, c, 19, &[I(1013)]).remove(0);
    let e2 = call(&mut w, c, 19, &[I(1013)]).remove(0);
    let none = call(&mut w, c, 19, &[I(0)]).remove(0);
    assert_eq!(call(&mut w, c, 614, std::slice::from_ref(&e)), [I(1)]);
    assert_eq!(call(&mut w, c, 614, &[e2]), [I(2)]);
    assert_eq!(call(&mut w, c, 614, std::slice::from_ref(&none)), [I(0)]);
    assert_eq!(call(&mut w, c, 595, &[none]), [I(0)]);
    assert_eq!(call(&mut w, c, 595, std::slice::from_ref(&e)), [I(1)]);
    // The engine's int 2 apart from the script's; a copy keeps the id.
    let e = call(&mut w, c, 684, &[e, I(2), I(5)]).remove(0);
    let e = call(&mut w, c, 655, &[e, I(2), I(9)]).remove(0);
    let d = effect(&w, &e);
    assert_eq!(
        (d.id, d.ints.as_slice(), d.engine.ints.as_slice()),
        (1, &[0, 0, 5][..], &[0, 0, 9][..])
    );
    assert_eq!(call(&mut w, c, 683, &[e.clone(), I(2)]), [I(5)]);
    // Index -1 empties the list, the write lost; -2 changes nothing.
    let e = call(&mut w, c, 684, &[e, I(-2), I(1)]).remove(0);
    assert_eq!(effect(&w, &e).ints, [0, 0, 5]);
    let e = call(&mut w, c, 684, &[e, I(-1), I(1)]).remove(0);
    assert!(effect(&w, &e).ints.is_empty());
    // A vector is three floats on the stack, one argument.
    let mut ops = [F(1.0), F(2.0), F(3.0), I(1), e].map(Op::Const).to_vec();
    ops.extend([
        Op::Action {
            command: SET_EFFECT_ENGINE_VECTOR,
            args: 3,
        },
        Op::Retn,
    ]);
    let e = run(&mut w, c, ops).remove(0);
    assert_eq!(effect(&w, &e).engine.vectors, [Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0)]);
    // Marked invalid (as a removal marks it): not valid, not seen by GetHasEffects nor
    // GetEffectsFlags.
    let mut d = effect(&w, &e);
    d.invalid = true;
    d.flags = 4;
    d.ability = 3;
    let id = w.keep(EngineData::Effect(d.clone()));
    let invalid = Value::Engine(Engine { kind: EFFECT, id });
    assert_eq!(call(&mut w, c, 595, &[invalid]), [I(0)]);
    w.get_mut(c).unwrap().effects.push(d.clone());
    assert_eq!(call(&mut w, c, 177, &[O(c), I(0), I(-1)]), [I(0)]);
    assert_eq!(call(&mut w, c, 192, &[O(c)]), [I(0)]);
    d.invalid = false;
    w.get_mut(c).unwrap().effects = vec![d].into();
    assert_eq!(call(&mut w, c, 177, &[O(c), I(0), I(-1)]), [I(1)]);
    assert_eq!(call(&mut w, c, 177, &[O(c), I(0), I(4)]), [I(0)]);
    assert_eq!(call(&mut w, c, 192, &[O(c)]), [I(4)]);
    // EffectImpact's creator: OBJECT_SELF where it is an object.
    let args = [F(1.0), O(OBJECT_INVALID), I(0), I(0), I(0)];
    let e = call(&mut w, 0x7777, 834, &args).remove(0);
    assert_eq!(effect(&w, &e).creator, OBJECT_INVALID);
    let e = call(&mut w, c, 834, &args).remove(0);
    assert_eq!(effect(&w, &e).creator, c);
}

fn held(kind: i32, duration_type: i32, ability: i32, creator: u32, id: i32) -> EffectData {
    EffectData {
        id,
        kind,
        duration_type,
        ability,
        creator,
        ..EffectData::default()
    }
}

#[test]
fn removals_leave_equipped_innate_death_and_as_asked() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let far = w.add(ObjectType::Creature, "f", "", elsewhere, Vec3::ZERO);
    let kinds = |w: &World, o: u32| effect_on(w, o).iter().map(|e| e.id).collect::<Vec<_>>();
    let all = |c: u32| {
        vec![
            held(1013, 3, 0, c, 1),
            held(1013, 4, 0, c, 2),
            held(1013, 5, 0, c, 3),
            held(1013, 6, 0, c, 4),
            held(1013, 2, 500_050, c, 5),
            held(1013, 3, -5, c, 6),
        ]
    };
    w.get_mut(c).unwrap().effects = all(c).into();
    // RemoveAllEffects, injuries kept.
    call(&mut w, c, 594, &[O(c), I(1), I(0)]);
    assert_eq!(kinds(&w, c), [2, 3, 4, 5]);
    call(&mut w, c, 594, &[O(c), I(0), I(0)]);
    assert_eq!(kinds(&w, c), [2, 3, 4]);
    // RemoveEffectsByParameters: a negative ability is any.
    w.get_mut(c).unwrap().effects = all(c).into();
    call(&mut w, c, 593, &[O(c), I(0), I(-5), O(u32::MAX)]);
    assert_eq!(kinds(&w, c), [2, 3, 4]);
    // RemoveEffectsByCreator: a negative ability is a filter; only in the creator's area.
    w.get_mut(c).unwrap().effects = all(c).into();
    w.get_mut(far).unwrap().effects = all(c).into();
    call(&mut w, c, 139, &[O(c), I(-5)]);
    assert_eq!(kinds(&w, c), [1, 2, 3, 4, 5]);
    call(&mut w, c, 139, &[O(c), I(0)]);
    assert_eq!(kinds(&w, c), [2, 3, 4]);
    assert_eq!(kinds(&w, far).len(), 6);
}

/// RemoveEffectsByCreator (0x00674690) walks the area's list (+0x690 at 0x0067471F) in its x order, not the order the objects
/// were made in: each holder's removal stops its visual as it goes (`RaiseRemoveEffect` 0x007A0840 into 0x007A0150), so the
/// host is handed the stops holder by holder, the lower x first.
#[test]
fn remove_effects_by_creator_0x00674690_walks_the_area_list_in_x_order() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::new(9.0, 0.0, 0.0));
    let right = w.add(ObjectType::Creature, "r", "", area, Vec3::new(5.0, 0.0, 0.0));
    let left = w.add(ObjectType::Creature, "l", "", area, Vec3::new(1.0, 0.0, 0.0));
    for (holder, id) in [(right, FIRST_ID), (left, SECOND_ID)] {
        let mut e = held(SCRIPTED_TYPE, DURATION_PERMANENT, 0, c, id);
        e.engine.ints = vec![0, 0, START_ROW];
        w.get_mut(holder).unwrap().effects.push(e);
    }
    call(
        &mut w,
        c,
        crate::scripting::commands::names::REMOVE_EFFECTS_BY_CREATOR,
        &[O(c), I(0)],
    );
    assert_eq!(w.pictures.stops, [(left, SECOND_ID, false), (right, FIRST_ID, false)]);
    assert!(effect_on(&w, left).is_empty() && effect_on(&w, right).is_empty());
}

/// GetEffectsByCreator (0x00673FB0, collecting by 0x00A64950): the creator's area alone, valid effects only, an
/// ability of 0 any and any other value (a negative too) exactly.
#[test]
fn effects_by_creator_come_from_the_creators_area_and_its_valid_effects() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let far = w.add(ObjectType::Creature, "f", "", elsewhere, Vec3::ZERO);
    let mut gone = held(1013, 3, 0, c, 9);
    gone.invalid = true;
    w.get_mut(c).unwrap().effects = vec![
        held(1013, 3, 0, c, 1),
        held(1013, 3, 7, c, 2),
        held(1013, 3, -1, c, 3),
        gone,
    ]
    .into();
    w.get_mut(far).unwrap().effects = vec![held(1013, 3, 0, c, 4)].into();
    let ids = |w: &mut World, ability: i32| {
        let v = call(w, c, 713, &[O(c), I(ability), I(0)]);
        let [Value::Array(_, handles)] = &v[..] else {
            panic!("{v:?}")
        };
        handles.to_vec().iter().map(|h| effect(w, h).id).collect::<Vec<_>>()
    };
    assert_eq!(ids(&mut w, 0), [1, 2, 3]);
    assert_eq!(ids(&mut w, 7), [2]);
    assert_eq!(ids(&mut w, -1), [3]);
}

/// The ids `GetEffects` gives back for one holder, its filters in the order the script command pops them: type, ability,
/// creator, duration type, id (`EffectsHolder::CollectMatchingEffects` 0x00A64D10 into `EffectList::CollectMatchingEffects`
/// 0x00A64950, includeInvalid 0).
fn collected(w: &mut World, o: u32, kind: i32, ability: i32, creator: u32, duration_type: i32, id: i32) -> Vec<i32> {
    let v = call(
        w,
        o,
        GET_EFFECTS,
        &[O(o), I(kind), I(ability), O(creator), I(duration_type), I(id)],
    );
    let [Value::Array(_, handles)] = &v[..] else {
        panic!("{v:?}")
    };
    handles.to_vec().iter().map(|h| effect(w, h).id).collect()
}

/// A creature in its own area holding the given effects.
fn holding(effects: Vec<EffectData>) -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.get_mut(c).unwrap().effects = effects.into();
    (w, c)
}

/// A visual effect of the ability whose engine int 2 and script int 0 are the given rows.
fn visual(id: i32, ability: i32, engine_row: i32, script_row: i32) -> EffectData {
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, ability, OBJECT_INVALID, id);
    e.engine.ints = vec![0, 0, engine_row];
    e.ints = vec![script_row];
    e
}

/// `EffectMatcher::AbilityIs` (0x006517F0): an effect matches when its ability word (+0x44) equals the ability asked
/// (0x006517F4 load, 0x006517F9 CMP, 0x006517FD SETZ). A use's end (0x00746BA0) takes off only the visual of its own
/// ability: another ability's visual of the same row stays, and so does the asked ability's visual of another row.
#[test]
fn effect_matcher_ability_is_0x006517f0_matches_only_the_asked_ability() {
    let (mut w, c) = holding(vec![visual(1, 7, 12, 0), visual(2, 8, 12, 0), visual(3, 7, 13, 0)]);
    let ids = |w: &World| effect_on(w, c).iter().map(|e| e.id).collect::<Vec<_>>();
    remove_visual_effects(&mut Functions::new(&mut w), c, 12, 7);
    assert_eq!(ids(&w), [2, 3]);
    remove_visual_effects(&mut Functions::new(&mut w), c, 12, 9);
    assert_eq!(ids(&w), [2, 3], "an ability no effect has matches none");
}

/// `EffectMatcher::AbilityIs` (0x006517F0) compares plain 32-bit integers with no case of its own (no branch before the
/// SETZ at 0x006517FD): ability 0 is no wildcard, matching only an effect of ability 0, and a negative one only its own.
#[test]
fn effect_matcher_ability_is_0x006517f0_compares_zero_and_negative_abilities_plainly() {
    let (mut w, c) = holding(vec![visual(1, 0, 12, 0), visual(2, 7, 12, 0), visual(3, -1, 12, 0)]);
    let ids = |w: &World| effect_on(w, c).iter().map(|e| e.id).collect::<Vec<_>>();
    remove_visual_effects(&mut Functions::new(&mut w), c, 12, 0);
    assert_eq!(ids(&w), [2, 3]);
    remove_visual_effects(&mut Functions::new(&mut w), c, 12, -1);
    assert_eq!(ids(&w), [2]);
}

/// `EffectMatcher::VfxIs` (0x00742D10): an effect matches when `CDataArrays::GetInteger(2)` on its engine arguments
/// (+0x54, 0x00742D16) equals the row (`CMP` at 0x00742D20, `SETZ` at 0x00742D24); one of another engine int 2 stays.
#[test]
fn effect_matcher_vfx_is_0x00742d10_matches_only_the_engine_int_2_equal_to_the_row() {
    let (mut w, c) = holding(vec![visual(1, 7, 12, 12), visual(2, 7, 13, 13), visual(3, 7, 12, 12)]);
    remove_visual_effects(&mut Functions::new(&mut w), c, 12, 7);
    assert_eq!(effect_on(&w, c).iter().map(|e| e.id).collect::<Vec<_>>(), [2]);
}

/// `EffectMatcher::VfxIs` (0x00742D10) reads the engine arguments' int 2 (`ADD ECX,0x54` at 0x00742D16, `PUSH 0x2` at
/// 0x00742D14), not the script's int 0: a script int 0 equal to the row does not match, an engine int 2 equal to it
/// does whatever the script int 0 holds.
#[test]
fn effect_matcher_vfx_is_0x00742d10_reads_the_engine_int_2_not_the_script_int_0() {
    let (mut w, c) = holding(vec![visual(1, 7, 13, 12), visual(2, 7, 12, 99)]);
    remove_visual_effects(&mut Functions::new(&mut w), c, 12, 7);
    assert_eq!(effect_on(&w, c).iter().map(|e| e.id).collect::<Vec<_>>(), [1]);
}

/// The ids a holder lists.
fn listed_ids(w: &World, o: u32) -> Vec<i32> {
    w.get(o).unwrap().effects.iter().map(|e| e.id).collect()
}

/// `EffectsManager::AgeEffect` (0x007A0B10): an effect listed invalid (+0x48 == 1, 0x007A0B28) is answered 1 and taken off the
/// list silently: no REMOVE_EFFECT reaches the holder's script.
#[test]
fn age_effect_0x007a0b10_drops_an_invalid_effect_without_its_remove_effect() {
    let mut w = World::default();
    let c = creature(&mut w, "keeper");
    let mut gone = held(TYPE_DAMAGE, DURATION_PERMANENT, 0, c, 1);
    gone.invalid = true;
    w.get_mut(c).unwrap().effects = vec![gone, held(TYPE_DAMAGE, DURATION_PERMANENT, 0, c, 2)].into();
    let log = expire(&mut w);
    assert_eq!(listed_ids(&w, c), [2]);
    assert!(log.is_empty(), "no event: {log:?}");
}

/// `AgeEffect` (0x007A0B10): an INSTANT effect (+0x28 == 1) is started by its first age (+0x50 set, 0x007A0B71) and so
/// answered 1 (0x007A0C02..0x007A0C0B): gone after its holder's first age.
#[test]
fn age_effect_0x007a0b10_drops_an_instant_effect_at_its_first_age() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = vec![held(TYPE_DAMAGE, DURATION_INSTANT, 0, c, 1)].into();
    expire(&mut w);
    assert!(listed_ids(&w, c).is_empty());
}

/// `AgeEffect` (0x007A0B10) answers 3 (0x007A0C0D) for a valid effect that is not a started instant: a permanent, an innate
/// and a temporary one whose time is not up all stay listed, valid.
#[test]
fn age_effect_0x007a0b10_keeps_a_valid_effect_that_is_not_instant() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    let mut running = held(TYPE_DAMAGE, DURATION_TEMPORARY, 0, c, 3);
    running.ends = Some(w.now + 10.0);
    w.get_mut(c).unwrap().effects = vec![
        held(TYPE_DAMAGE, DURATION_PERMANENT, 0, c, 1),
        held(TYPE_DAMAGE, DURATION_INNATE, 0, c, 2),
        running,
    ]
    .into();
    expire(&mut w);
    assert_eq!(listed_ids(&w, c), [1, 2, 3]);
    assert!(w.get(c).unwrap().effects.iter().all(|e| !e.invalid));
}

/// `AgeEffect` (0x007A0B10): a temporary effect whose elapsed time has reached its duration (+0x2C - +0x30 <= 0, `JG` at
/// 0x007A0BA6) is ended by `EndEffect` (CALL 0x007A0A90 at 0x007A0BAC), its REMOVE_EFFECT raised on the holder; one whose time
/// is not up stays.
#[test]
fn age_effect_0x007a0b10_ends_a_temporary_effect_once_its_time_is_up() {
    let mut w = World::default();
    let c = creature(&mut w, "keeper");
    let mut due = held(TYPE_DAMAGE, DURATION_TEMPORARY, 0, c, 1);
    due.ends = Some(w.now);
    let mut running = held(TYPE_DAMAGE, DURATION_TEMPORARY, 0, c, 2);
    running.ends = Some(w.now + 1.0);
    w.get_mut(c).unwrap().effects = vec![due, running].into();
    let log = expire(&mut w);
    assert_eq!(listed_ids(&w, c), [2]);
    assert_eq!(log.first().map(String::as_str), Some(EVENT_REMOVE.to_string().as_str()));
    assert_eq!(log.get(1).map(String::as_str), Some(TYPE_DAMAGE.to_string().as_str()));
}

/// A type 2 effect (the loot shimmer) with its visual made: its own int 0 and engine int 2 the row.
fn shimmer(c: u32, id: i32) -> EffectData {
    let mut e = held(super::apply::TYPE_2, DURATION_INNATE, 0, c, id);
    e.ints = vec![super::apply::TYPE_2_ROW];
    e.engine.ints = vec![0, 0, super::apply::TYPE_2_ROW];
    e
}

/// `AgeEffect` (0x007A0B10): a type 2 effect (+0x24 == 2, 0x007A0BB1) has its visual stopped (`RemoveVisualEffect`, CALL
/// 0x007A0150 at 0x007A0BF1) at each age with the LootShimmer option off (0x007A0BD4), or in game mode 5, a cutscene, or 4, a
/// conversation (0x007A0BD8, 0x007A0BDD); it stays listed and valid, and the host is handed the stop.
#[test]
fn age_effect_0x007a0b10_stops_a_type_2_visual_with_the_option_off_or_in_a_conversation() {
    // Mode 5 is not aged here: the world's pass that ages a holder does not run in a cutscene (`World::update_held`,
    // `GameModeController::Update` 0x00641F90), whose enter stopped the visual already (0x007F2FF0).
    for (shimmer_on, mode) in [
        (false, crate::gui::GameMode::Explore),
        (true, crate::gui::GameMode::Dialog),
    ] {
        let mut w = World::default();
        let c = creature(&mut w, "");
        w.interface.loot_shimmer = shimmer_on;
        w.interface.game_mode = mode;
        w.get_mut(c).unwrap().effects = vec![shimmer(c, 1)].into();
        expire(&mut w);
        let e = &w.get(c).unwrap().effects[0];
        assert!(e.visual_stopped && !e.invalid, "option {shimmer_on}, {mode:?}");
        assert_eq!(w.pictures.stops, [(c, 1, false)], "option {shimmer_on}, {mode:?}");
        assert!(w.applied_visuals.is_empty());
    }
}

/// `AgeEffect` (0x007A0B10): with the LootShimmer option on and the mode neither a cutscene nor a conversation, a type 2
/// effect whose visual is not made has it made (`ApplyVisualEffect`, CALL 0x007A00A0 at 0x007A0BE6: its int 0 into engine int 2,
/// the visual handed to the host); one made already is left as it is (the answer 3, 0x007A00B4), so the next age hands
/// nothing more. A visual of another type stopped stays stopped: the step is type 2's alone.
#[test]
fn age_effect_0x007a0b10_makes_a_stopped_type_2_visual_again_and_only_type_2() {
    use super::apply::TYPE_2_ROW;
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.interface.loot_shimmer = true;
    w.interface.game_mode = crate::gui::GameMode::Explore;
    let mut stopped = shimmer(c, 1);
    stopped.visual_stopped = true;
    let mut other = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, 2);
    other.ints = vec![77];
    other.engine.ints = vec![0, 0, 77];
    other.visual_stopped = true;
    w.get_mut(c).unwrap().effects = vec![stopped, other].into();
    expire(&mut w);
    let effects = &w.get(c).unwrap().effects;
    assert!(!effects[0].visual_stopped);
    assert_eq!(effects[0].engine.ints.get(2), Some(&TYPE_2_ROW));
    assert!(effects[1].visual_stopped, "a type 4 is not touched");
    assert_eq!(std::mem::take(&mut w.applied_visuals), [(c, 1, TYPE_2_ROW)]);
    expire(&mut w);
    assert!(w.applied_visuals.is_empty(), "made already: nothing more");
    assert!(w.pictures.stops.is_empty());
}

/// `AgeEffect` (0x007A0B10) asks for a type 2 effect's visual at every age while its handle is -1 (`ApplyVisualEffect`, CALL at
/// 0x007A0BE6, `CMP [ESI+0x74],-1` at 0x007A00B0), so a holder whose graphics are placed or that is made active after the
/// visual was asked for still gets it: the made visual is one of the pictures its holder holds, by its row. With the
/// LootShimmer option off none is made (0x007A0BD4), though the effect's int 0 holds the row, and a stopped one holds none.
#[test]
fn age_effect_0x007a0b10_keeps_a_made_type_2_visual_among_its_holders_pictures() {
    use super::apply::{TYPE_2, TYPE_2_ROW};
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.interface.game_mode = crate::gui::GameMode::Explore;
    // Applied with the option off: the row in its int 0, no visual made.
    let mut unmade = held(TYPE_2, DURATION_INNATE, 0, c, 1);
    unmade.ints = vec![TYPE_2_ROW];
    w.get_mut(c).unwrap().effects = vec![unmade].into();
    w.interface.loot_shimmer = false;
    expire(&mut w);
    assert!(
        crate::game::effects::held_pictures(&w, c).is_empty(),
        "the option off: none made"
    );
    w.interface.loot_shimmer = true;
    expire(&mut w);
    assert_eq!(crate::game::effects::held_pictures(&w, c), [(1, i64::from(TYPE_2_ROW))]);
    w.interface.game_mode = crate::gui::GameMode::Dialog;
    expire(&mut w);
    assert!(
        crate::game::effects::held_pictures(&w, c).is_empty(),
        "stopped in a conversation"
    );
}

/// Holds a type 2 effect of the duration given, its int 0 the script's 77, on `c` with the LootShimmer option as given, and
/// answers it as listed.
fn type_2_held(w: &mut World, c: u32, duration_type: i32, shimmer_on: bool) -> EffectData {
    w.interface.loot_shimmer = shimmer_on;
    let mut e = held(super::apply::TYPE_2, duration_type, 0, c, FIRST_ID);
    e.ints = vec![77];
    Functions::new(w).hold_effect(c, e);
    w.get(c).unwrap().effects.last().unwrap().clone()
}

/// `ApplyEffectType2` (0x007A01A0): `SetInteger(0, 0x47B)` on the effect (CALL at 0x007A01B5) before the option is read:
/// its int 0 is the shimmer's row, whatever was there, with the option on or off.
#[test]
fn apply_effect_type_2_0x007a01a0_writes_its_row_into_int_0_either_way() {
    for shimmer_on in [false, true] {
        let mut w = World::default();
        let c = creature(&mut w, "");
        let e = type_2_held(&mut w, c, DURATION_INNATE, shimmer_on);
        assert_eq!(e.ints.first(), Some(&super::apply::TYPE_2_ROW), "option {shimmer_on}");
    }
}

/// `ApplyEffectType2` (0x007A01A0) with the LootShimmer byte 0 (the `JZ` at 0x007A01CD to 0x007A01E1): it answers 0 and
/// makes no visual; the effect is listed valid.
#[test]
fn apply_effect_type_2_0x007a01a0_starts_no_visual_with_the_option_off() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    let e = type_2_held(&mut w, c, DURATION_INNATE, false);
    assert!(!e.invalid);
    assert_eq!(e.engine.ints.get(2).copied().unwrap_or(0), 0);
    assert!(w.applied_visuals.is_empty());
    assert!(crate::game::effects::held_pictures(&w, c).is_empty());
}

/// `ApplyEffectType2` (0x007A01A0) with the option on answers `ApplyVisualEffect`'s (CALL 0x007A00A0 at 0x007A01D7): the
/// visual of the row made on the holder (engine int 2 the row) and handed to the host; the effect valid.
#[test]
fn apply_effect_type_2_0x007a01a0_starts_its_visual_with_the_option_on() {
    use super::apply::TYPE_2_ROW;
    let mut w = World::default();
    let c = creature(&mut w, "");
    let e = type_2_held(&mut w, c, DURATION_INNATE, true);
    assert!(!e.invalid);
    assert_eq!(e.engine.ints.get(2), Some(&TYPE_2_ROW));
    assert_eq!(w.applied_visuals, [(c, FIRST_ID, TYPE_2_ROW)]);
}

/// `ApplyEffectType2` (0x007A01A0) answers `ApplyVisualEffect`'s refusal, 1 (0x007A00E4: an instant visual its holder's
/// far model level does not start), and `EffectsManager::AddEffect` (0x007A1920) lists the effect invalid on a 1. With the
/// option off the visual is not asked, the answer is 0 and the effect is valid.
#[test]
fn apply_effect_type_2_0x007a01a0_a_refused_visual_makes_the_effect_invalid() {
    for (shimmer_on, invalid) in [(true, true), (false, false)] {
        let mut w = World::default();
        let c = creature(&mut w, "");
        w.model_levels.insert(c, FAR_LEVEL);
        let e = type_2_held(&mut w, c, DURATION_INSTANT, shimmer_on);
        assert_eq!(e.invalid, invalid, "option {shimmer_on}");
        assert!(w.applied_visuals.is_empty(), "option {shimmer_on}");
    }
}

/// 0x00A64950 walks the list from its first entry to its last, appending each match once, in the list's order.
#[test]
fn collect_matching_effects_keeps_the_list_order() {
    let (mut w, c) = holding(vec![
        held(1013, 3, 0, 5, 30),
        held(1013, 3, 0, 5, 10),
        held(1013, 3, 0, 5, 20),
    ]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [30, 10, 20]);
}

/// includeInvalid 0 (both callers' value): an effect whose invalid word (+0x48) is set is left out (0x00A649A8).
#[test]
fn collect_matching_effects_leaves_out_invalid_effects() {
    let mut gone = held(1013, 3, 0, 5, 2);
    gone.invalid = true;
    let (mut w, c) = holding(vec![held(1013, 3, 0, 5, 1), gone, held(1013, 3, 0, 5, 3)]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 3]);
}

/// Type 0 is any; any other type (+0x24) exactly (0x00A649B9).
#[test]
fn collect_matching_effects_type_zero_is_any_else_exact() {
    let (mut w, c) = holding(vec![held(1013, 3, 0, 5, 1), held(1014, 3, 0, 5, 2)]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
    assert_eq!(collected(&mut w, c, 1014, 0, OBJECT_INVALID, 0, -1), [2]);
    assert!(collected(&mut w, c, 1015, 0, OBJECT_INVALID, 0, -1).is_empty());
}

/// Creator -1 is any; any other creator (+0x40) exactly (0x00A649D1).
#[test]
fn collect_matching_effects_creator_invalid_is_any_else_exact() {
    let (mut w, c) = holding(vec![held(1013, 3, 0, 5, 1), held(1013, 3, 0, 6, 2)]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
    assert_eq!(collected(&mut w, c, 0, 0, 6, 0, -1), [2]);
    assert!(collected(&mut w, c, 0, 0, 7, 0, -1).is_empty());
}

/// Ability 0 is any; any other (+0x44) exactly, a negative one too (0x00A649EA). GetEffects turns a -1 into 0 before
/// (0x00673DD0), so -2 is the negative asked here.
#[test]
fn collect_matching_effects_ability_zero_is_any_else_exact() {
    let (mut w, c) = holding(vec![
        held(1013, 3, 0, 5, 1),
        held(1013, 3, 7, 5, 2),
        held(1013, 3, -2, 5, 3),
    ]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2, 3]);
    assert_eq!(collected(&mut w, c, 0, 7, OBJECT_INVALID, 0, -1), [2]);
    assert_eq!(collected(&mut w, c, 0, -2, OBJECT_INVALID, 0, -1), [3]);
}

/// Id -1 is any; any other id (+0x20) exactly (0x00A64A02).
#[test]
fn collect_matching_effects_id_minus_one_is_any_else_exact() {
    let (mut w, c) = holding(vec![held(1013, 3, 0, 5, 0), held(1013, 3, 0, 5, 4)]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [0, 4]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, 0), [0]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, 4), [4]);
}

/// Duration type 0 is any; any other (+0x28) exactly (0x00A64A17).
#[test]
fn collect_matching_effects_duration_type_zero_is_any_else_exact() {
    let (mut w, c) = holding(vec![
        held(1013, DURATION_TEMPORARY, 0, 5, 1),
        held(1013, DURATION_PERMANENT, 0, 5, 2),
    ]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, DURATION_PERMANENT, -1), [2]);
}

/// Every filter must pass together (the ANDs into 0x00A64A29): one failing leaves the effect out.
#[test]
fn collect_matching_effects_needs_every_filter_to_pass() {
    let (mut w, c) = holding(vec![
        held(1013, DURATION_PERMANENT, 7, 6, 1),
        held(1014, DURATION_PERMANENT, 7, 6, 2),
        held(1013, DURATION_TEMPORARY, 7, 6, 3),
        held(1013, DURATION_PERMANENT, 8, 6, 4),
        held(1013, DURATION_PERMANENT, 7, 5, 5),
    ]);
    assert_eq!(collected(&mut w, c, 1013, 7, 6, DURATION_PERMANENT, -1), [1]);
    assert!(collected(&mut w, c, 1013, 7, 6, DURATION_PERMANENT, 2).is_empty());
}

/// `EffectsHolder::CollectMatchingEffects` (0x00A64D10) asks with includeInvalid 0 (`PUSH 0x0` at 0x00A64D39): an invalid effect
/// is never given back, even one that every filter asked for exactly matches.
#[test]
fn holder_collect_never_gives_back_an_invalid_effect() {
    let mut gone = held(1013, DURATION_PERMANENT, 7, 6, 1);
    gone.invalid = true;
    let (mut w, c) = holding(vec![gone, held(1013, DURATION_PERMANENT, 7, 6, 2)]);
    assert_eq!(collected(&mut w, c, 1013, 7, 6, DURATION_PERMANENT, -1), [2]);
    assert!(collected(&mut w, c, 1013, 7, 6, DURATION_PERMANENT, 1).is_empty());
}

/// 0x00A64D10 hands its five filters to 0x00A64950 each in its own place (0x00A64D1B-0x00A64D3B): an effect matching one
/// filter's value in another's field is not taken, and the matches come in the holder's order.
#[test]
fn holder_collect_passes_each_filter_in_its_own_place() {
    // Effect 1 is what is asked; the others carry the asked values crossed between fields.
    let (mut w, c) = holding(vec![
        held(3, 2, 6, 7, 5),
        held(7, DURATION_PERMANENT, 3, 6, 1),
        held(6, DURATION_PERMANENT, 7, 3, 1),
        held(7, DURATION_PERMANENT, 3, 6, 9),
        held(7, DURATION_PERMANENT, 3, 6, 1),
    ]);
    // Type 7, ability 3, creator 6, duration type permanent, id 1.
    let ids = collected(&mut w, c, 7, 3, 6, DURATION_PERMANENT, 1);
    assert_eq!(ids, [1, 1]);
    assert!(collected(&mut w, c, 3, 7, 6, DURATION_PERMANENT, 1).is_empty());
    assert_eq!(collected(&mut w, c, 7, 3, 6, DURATION_PERMANENT, -1).len(), 3);
}

/// A holder with no effect list (slot +0x8 answers 0, JZ at 0x00A64D19) collects nothing: an object not in the world gives
/// back an empty list.
#[test]
fn holder_collect_without_a_list_gives_back_nothing() {
    let (mut w, c) = holding(vec![held(1013, 3, 0, 5, 1)]);
    assert!(collected(&mut w, 0x7777, 0, 0, OBJECT_INVALID, 0, -1).is_empty());
    assert_eq!(collected(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1]);
}

/// `CCCreature::HasParalyzeEffect` (0x006B9050) asks through 0x00A64D10, so a paralysis listed invalid does not count.
#[test]
fn holder_collect_paralysis_listed_invalid_is_not_held() {
    let mut gone = held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, 5, 1);
    gone.invalid = true;
    let (mut w, c) = holding(vec![gone]);
    assert!(!crate::world::creature::effect_queries::has_paralyze_effect(&w, c));
    w.get_mut(c).unwrap().effects[0].invalid = false;
    assert!(crate::world::creature::effect_queries::has_paralyze_effect(&w, c));
}

/// An effects table answering `IgnoreDeath` 1 for type 1014 alone, and other cells elsewhere that must not be read for it.
struct IgnoreDeathRows;
impl crate::world::game::Data for IgnoreDeathRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (TABLE_EFFECTS, "IgnoreDeath", 1014) => Some(1),
            (TABLE_EFFECTS, "BConsiderHostile", 1013) => Some(1),
            (_, "IgnoreDeath", 1013) if table != TABLE_EFFECTS => Some(1),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `RemoveAllEffects` (594) with bDeath 1 on `c`, the effects table read through `GetIgnoreDeath` (0x00A653A0 into
/// `CGameEffect::GetEffectsTableInt` 0x00A65260); the ids left on `c`.
fn left_after_death_removal(w: &mut World, c: u32, data: Option<&dyn crate::world::game::Data>) -> Vec<i32> {
    let ops = vec![
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(0)),
        Op::Const(Value::Object(c)),
        Op::Action {
            command: crate::scripting::commands::names::REMOVE_ALL_EFFECTS,
            args: 3,
        },
        Op::Retn,
    ];
    run_with_data(w, c, ops, data);
    effect_on(w, c).iter().map(|e| e.id).collect()
}

/// 0x00A65260 reads the effects table (0x88) at the row of the effect's own type (+0x24) in the column asked: an effect of
/// type 1014 ignores death and stays; one of type 1013 does not, though its ability is 1014 and its row has another column
/// set, and another table answers `IgnoreDeath` for it.
#[test]
fn effects_table_int_is_the_effect_types_row_in_the_asked_column() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = vec![
        held(1013, DURATION_PERMANENT, 1014, c, 1),
        held(1014, DURATION_PERMANENT, 0, c, 2),
    ]
    .into();
    assert_eq!(left_after_death_removal(&mut w, c, Some(&IgnoreDeathRows)), [2]);
}

/// With no rules or no effects table (JZ at 0x00A6526A and 0x00A6527B) the caller's default is returned; GetIgnoreDeath's is 0,
/// so with no tables at hand every effect is taken by a death's removal.
#[test]
fn effects_table_int_without_tables_is_the_default() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = vec![
        held(1013, DURATION_PERMANENT, 0, c, 1),
        held(1014, DURATION_PERMANENT, 0, c, 2),
    ]
    .into();
    assert!(left_after_death_removal(&mut w, c, None).is_empty());
}

/// A cell the table does not hold leaves the default in place (its address passed at 0x00A65282, read back at 0x00A65294):
/// a type with no `IgnoreDeath` in the table reads 0 and is removed.
#[test]
fn effects_table_int_missing_cell_is_the_default() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = vec![
        held(1015, DURATION_PERMANENT, 0, c, 1),
        held(1014, DURATION_PERMANENT, 0, c, 2),
    ]
    .into();
    assert_eq!(left_after_death_removal(&mut w, c, Some(&IgnoreDeathRows)), [2]);
}

/// An effects table whose `IgnoreDeath` is -1 for type 1016, 2 for 1017 and 0 for 1018.
struct IgnoreDeathValues;
impl crate::world::game::Data for IgnoreDeathValues {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (TABLE_EFFECTS, "IgnoreDeath", 1016) => Some(-1),
            (TABLE_EFFECTS, "IgnoreDeath", 1017) => Some(2),
            (TABLE_EFFECTS, "IgnoreDeath", 1018) => Some(0),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `EffectMatcher::IgnoreDeathIs` (0x00651830) compares `GetIgnoreDeath` (0x00A653A0) for equality (SETZ at 0x0065183F) with
/// the 0 RemoveAllEffects asks (0x00673B75): a death's removal takes an IgnoreDeath of exactly 0 alone; -1 and 2 stay.
#[test]
fn ignore_death_any_value_but_zero_spares_the_effect() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = vec![
        held(1016, DURATION_PERMANENT, 0, c, 1),
        held(1017, DURATION_PERMANENT, 0, c, 2),
        held(1018, DURATION_PERMANENT, 0, c, 3),
    ]
    .into();
    assert_eq!(left_after_death_removal(&mut w, c, Some(&IgnoreDeathValues)), [1, 2]);
}

/// An effects table whose `IgnoreDeath` is 0 for type 1020 and 1 for 1021.
struct IgnoreDeathZeroOne;
impl crate::world::game::Data for IgnoreDeathZeroOne {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (TABLE_EFFECTS, "IgnoreDeath", 1020) => Some(0),
            (TABLE_EFFECTS, "IgnoreDeath", 1021) => Some(1),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `EffectMatcher::IgnoreDeathIs` (0x00651830): true exactly where IgnoreDeath equals the value asked (SETZ at 0x0065183F);
/// with the 0 a death's removal asks, a cell of 0 matches and is removed, a cell of 1 does not and stays.
#[test]
fn ignore_death_is_0x00651830_matches_the_value_asked_exactly() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = vec![
        held(1020, DURATION_PERMANENT, 0, c, 1),
        held(1021, DURATION_PERMANENT, 0, c, 2),
    ]
    .into();
    assert_eq!(left_after_death_removal(&mut w, c, Some(&IgnoreDeathZeroOne)), [2]);
}

/// Without bDeath, RemoveAllEffects adds no IgnoreDeathIs matcher (`CMP [ESP+0x8],0` / JZ at 0x00673B66): an effect that
/// ignores death is removed with the rest.
#[test]
fn ignore_death_is_asked_only_for_a_deaths_removal() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = vec![
        held(1016, DURATION_PERMANENT, 0, c, 1),
        held(1017, DURATION_PERMANENT, 0, c, 2),
    ]
    .into();
    let ops = vec![
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(0)),
        Op::Const(Value::Object(c)),
        Op::Action {
            command: crate::scripting::commands::names::REMOVE_ALL_EFFECTS,
            args: 3,
        },
        Op::Retn,
    ];
    run_with_data(&mut w, c, ops, Some(&IgnoreDeathValues));
    assert!(effect_on(&w, c).is_empty());
}

/// `RemoveAllEffects` (594) on a creature holding one permanent effect (type 1013, id = its index + 1) of each ability,
/// with bIgnoreInjuries as given and bDeath 0; the ids left.
fn left_after_remove_all(abilities: &[i32], ignore_injuries: bool) -> Vec<i32> {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = abilities
        .iter()
        .zip(1..)
        .map(|(&a, id)| held(1013, DURATION_PERMANENT, a, c, id))
        .collect();
    let ops = vec![
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(ignore_injuries.into())),
        Op::Const(Value::Object(c)),
        Op::Action {
            command: crate::scripting::commands::names::REMOVE_ALL_EFFECTS,
            args: 3,
        },
        Op::Retn,
    ];
    run_with_data(&mut w, c, ops, None);
    effect_on(&w, c).iter().map(|e| e.id).collect()
}

/// `EffectMatcher::AbilityIsInjury` (0x00651850): an ability (+0x44) inside 500001..=500099 is an injury, spared by
/// bIgnoreInjuries.
#[test]
fn ability_is_injury_0x00651850_spares_an_injury_ability() {
    assert_eq!(left_after_remove_all(&[500_050, 7], true), [1]);
}

/// JLE at 0x0065185C: 500000 is not an injury, 500001 is.
#[test]
fn ability_is_injury_0x00651850_lower_bound_is_exclusive() {
    assert_eq!(left_after_remove_all(&[500_000, 500_001], true), [2]);
}

/// JGE at 0x00651863: 500100 (0x7A184) is not an injury, 500099 is.
#[test]
fn ability_is_injury_0x00651850_upper_bound_is_exclusive() {
    assert_eq!(left_after_remove_all(&[500_100, 500_099], true), [2]);
}

/// The compares are signed: a negative ability, -1 or 0 is no injury and goes.
#[test]
fn ability_is_injury_0x00651850_negative_and_zero_are_not_injuries() {
    assert!(left_after_remove_all(&[-500_050, -1, 0, i32::MIN], true).is_empty());
}

/// The ability is read, not the type: an effect of type 500050 with ability 7 is no injury and goes; one of type 1013 with
/// ability 500050 stays.
#[test]
fn ability_is_injury_0x00651850_reads_the_ability_not_the_type() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = vec![
        held(500_050, DURATION_PERMANENT, 7, c, 1),
        held(1013, DURATION_PERMANENT, 500_050, c, 2),
    ]
    .into();
    let ops = vec![
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(1)),
        Op::Const(Value::Object(c)),
        Op::Action {
            command: crate::scripting::commands::names::REMOVE_ALL_EFFECTS,
            args: 3,
        },
        Op::Retn,
    ];
    run_with_data(&mut w, c, ops, None);
    assert_eq!(effect_on(&w, c).iter().map(|e| e.id).collect::<Vec<_>>(), [2]);
}

/// Without bIgnoreInjuries no AbilityIsInjury matcher is added: an injury goes with the rest.
#[test]
fn ability_is_injury_0x00651850_asked_only_with_ignore_injuries() {
    assert!(left_after_remove_all(&[500_050, 500_001, 7], false).is_empty());
}

/// Both flags (0x00673B75 and 0x00673BAC push into one vector, ANDed by `MatchesAll` 0x00A64770): an effect goes only when it
/// is no injury and its type's IgnoreDeath is 0; an injury stays, and so does a type that ignores death.
#[test]
fn remove_all_effects_0x00673ab0_both_flags_must_let_an_effect_go() {
    let mut w = World::default();
    let c = creature(&mut w, "");
    w.get_mut(c).unwrap().effects = vec![
        held(1013, DURATION_PERMANENT, 500_050, c, 1),
        held(1014, DURATION_PERMANENT, 7, c, 2),
        held(1013, DURATION_PERMANENT, 7, c, 3),
        held(1014, DURATION_PERMANENT, 500_050, c, 4),
    ]
    .into();
    let ops = vec![
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(1)),
        Op::Const(Value::Object(c)),
        Op::Action {
            command: crate::scripting::commands::names::REMOVE_ALL_EFFECTS,
            args: 3,
        },
        Op::Retn,
    ];
    run_with_data(&mut w, c, ops, Some(&IgnoreDeathRows));
    assert_eq!(effect_on(&w, c).iter().map(|e| e.id).collect::<Vec<_>>(), [1, 2, 4]);
}

#[test]
fn at_a_location_on_its_area() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let far = w.add(ObjectType::Creature, "f", "", elsewhere, Vec3::ZERO);
    let e = call(&mut w, c, 19, &[I(1013)]).remove(0);
    let at = |w: &mut World| {
        let l = crate::game::commands::Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 90.0,
            orientation: None,
        };
        Functions::new(w).keep_location(l)
    };
    // A creator in another area: dropped.
    let l = at(&mut w);
    call(&mut w, c, 596, &[I(3), e.clone(), l, F(0.0), O(far), I(0)]);
    assert!(effect_on(&w, area).is_empty());
    // None: the area is the creator.
    let l = at(&mut w);
    call(&mut w, c, 596, &[I(3), e.clone(), l, F(0.0), O(OBJECT_INVALID), I(4)]);
    let on = effect_on(&w, area);
    assert_eq!((on[0].creator, on[0].ability), (area, 4));
    // Vector 1 is the location's orientation vector (0x0065C9AF), here a facing of 90's (-1, 0, 0).
    assert_eq!(on[0].vectors[0], Vec3::new(1.0, 2.0, 3.0));
    let v = on[0].vectors[1];
    assert!((v.x + 1.0).abs() < 1e-5 && v.y.abs() < 1e-5 && v.z == 0.0, "{v:?}");
}

#[test]
fn a_visual_effect_on_any_object() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "wp", "", area, Vec3::new(4.0, 5.0, 0.0));
    // On a waypoint (no Prepare: duration type 258's low byte, 2).
    call(&mut w, c, 635, &[O(c), O(wp), I(77), I(258), F(3.0), I(9)]);
    let on = effect_on(&w, wp);
    assert_eq!(
        (on[0].kind, on[0].duration_type, on[0].ints.as_slice()),
        (4, 2, &[77][..])
    );
    assert_eq!(
        (on[0].objects.as_slice(), on[0].engine.ints.get(2)),
        (&[wp][..], Some(&77))
    );
    // Not on an area.
    call(&mut w, c, 635, &[O(c), O(area), I(77), I(3), F(0.0), I(0)]);
    assert!(effect_on(&w, area).is_empty());
    // An innate one on a creature whose death effect is in place is listed all the same: the command (0x0065D300) has no
    // death test and AddEffect (0x007A1A20) lists what it is given; only the type-4 handler's picture is withheld.
    w.get_mut(c).unwrap().effects.push(held(7, 6, 0, c, 99));
    call(&mut w, c, 635, &[O(c), O(c), I(77), I(5), F(0.0), I(0)]);
    let on = effect_on(&w, c);
    assert_eq!(on.len(), 2);
    assert_eq!(
        (on[1].kind, on[1].duration_type, on[1].ints.as_slice()),
        (4, 5, &[77][..])
    );
}

struct Table(std::collections::HashMap<String, Arc<Script>>);

impl crate::scripting::events::Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// An object's event script: prints its event's type, the current effect's type, integer 0
/// and id, and whether OBJECT_SELF has any effect (`GetHasEffects`); with `reject`, it then
/// marks the effect invalid (`SetIsCurrentEffectValid(FALSE)`).
fn handler(reject: bool) -> Arc<Script> {
    let int = |i| Op::Const(Value::Int(i));
    let print = |mut get: Vec<Op>| {
        let mut ops = vec![int(0)];
        ops.append(&mut get);
        ops.push(Op::Action {
            command: PRINT_INTEGER,
            args: 2,
        });
        ops
    };
    let current = Op::Action {
        command: GET_CURRENT_EFFECT,
        args: 0,
    };
    let mut ops = Vec::new();
    ops.extend(print(vec![
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
    ]));
    ops.extend(print(vec![
        current.clone(),
        Op::Action {
            command: GET_EFFECT_TYPE,
            args: 1,
        },
    ]));
    ops.extend(print(vec![
        int(0),
        current.clone(),
        Op::Action {
            command: GET_EFFECT_INTEGER,
            args: 2,
        },
    ]));
    ops.extend(print(vec![
        current,
        Op::Action {
            command: GET_EFFECT_ID,
            args: 1,
        },
    ]));
    ops.extend(print(vec![
        int(0),
        int(0),
        Op::SelfObject,
        Op::Action {
            command: GET_HAS_EFFECTS,
            args: 3,
        },
    ]));
    if reject {
        ops.extend([
            int(0),
            Op::Action {
                command: SET_IS_CURRENT_EFFECT_VALID,
                args: 1,
            },
        ]);
    }
    ops.push(Op::Retn);
    Arc::new(Script::assemble("handler", ops))
}

fn table() -> Table {
    Table(
        [("keeper", handler(false)), ("rejecter", handler(true))]
            .into_iter()
            .map(|(n, s)| (n.to_string(), s))
            .collect(),
    )
}

/// `ApplyEffectOnObject(duration_type, e, target, duration)` by `caller`, `e` an `Effect(kind)`
/// with integer 0 42; what the scripts printed.
fn apply(world: &mut World, caller: u32, target: u32, kind: i32, duration_type: i32, duration: f32) -> Vec<String> {
    apply_with_data(world, caller, target, kind, duration_type, duration, None)
}

fn apply_with_data(
    world: &mut World,
    caller: u32,
    target: u32,
    kind: i32,
    duration_type: i32,
    duration: f32,
    data: Option<&dyn crate::world::game::Data>,
) -> Vec<String> {
    let ops = vec![
        Op::Const(Value::Int(0)),
        Op::SelfObject,
        Op::Const(Value::Float(duration)),
        Op::Const(Value::Object(target)),
        Op::Const(Value::Int(42)),
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: EFFECT_COMMAND,
            args: 1,
        },
        Op::Action {
            command: SET_EFFECT_INTEGER,
            args: 3,
        },
        Op::Const(Value::Int(duration_type)),
        Op::Action {
            command: ENGINE_APPLY_EFFECT_ON_OBJECT,
            args: 6,
        },
        Op::Retn,
    ];
    run_with_data(world, caller, ops, data)
}

fn run_with(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<String> {
    run_with_data(world, caller, ops, None)
}

fn run_with_data(
    world: &mut World,
    caller: u32,
    ops: Vec<Op>,
    data: Option<&dyn crate::world::game::Data>,
) -> Vec<String> {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    functions.data = data;
    machine.run(&script, &mut functions).unwrap();
    functions.log
}

fn expire(world: &mut World) -> Vec<String> {
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    expire_effects(&mut functions);
    functions.log
}

fn creature(world: &mut World, script: &str) -> u32 {
    // The hero in the same area: the creature is at an AI level, so its update runs and ages its effects.
    let (hero, module) = (world.hero(), world.module());
    world.get_mut(hero).unwrap().area = module;
    let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    world.get_mut(c).unwrap().script = script.into();
    c
}

/// effects.gda's knockdown, overwhelm rows and the giant spider's syncabilityanimations row (Distance 2.1).
struct SyncRows;

impl crate::world::game::Data for SyncRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (136, "Priority", 1014) => Some(981),
            (136, "Animation", 1014) => Some(148),
            (136, "Priority", 1042 | 1043) => Some(10),
            (136, "Animation", 1042) => Some(2055),
            (136, "Animation", 1043) => Some(2019),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, row, column) {
            (101, 90133, "Percentage") => Some(0.1),
            (101, 90133, "Distance") => Some(2.1),
            _ => None,
        }
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// ApplyEffectOnObject(duration type, SetEffectObject(Effect(kind), 1, victim), target, duration, OBJECT_SELF, ability).
fn apply_sync(world: &mut World, caller: u32, target: u32, kind: i32, victim: u32, duration_type: i32) -> Vec<String> {
    let ops = vec![
        Op::Const(Value::Int(90133)),
        Op::Const(Value::Object(caller)),
        Op::Const(Value::Float(10.0)),
        Op::Const(Value::Object(target)),
        Op::Const(Value::Object(victim)),
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: EFFECT_COMMAND,
            args: 1,
        },
        Op::Action {
            command: SET_EFFECT_OBJECT,
            args: 3,
        },
        Op::Const(Value::Int(duration_type)),
        Op::Action {
            command: ENGINE_APPLY_EFFECT_ON_OBJECT,
            args: 6,
        },
        Op::Retn,
    ];
    run_with_data(world, caller, ops, Some(&SyncRows))
}

#[test]
fn a_sync_effect_shown_over_is_refused_and_ends_its_makers() {
    // A giant spider's Overwhelm (monster_talent_overwhelm.nss): OVERWHELMING on itself at the first impact, then
    // OVERWHELMED on its prey; the prey knocked down (981) shows more than the overwhelm (10), so the apply refuses
    // it (0x007A0E30 at 0x007A0F65) and removes the spider's own effect of the ability.
    let mut world = World::default();
    let spider = creature(&mut world, "keeper");
    let hero = creature(&mut world, "keeper");
    world.get_mut(hero).unwrap().position = Vec3::new(0.0, 2.0, 0.0);
    apply_sync(&mut world, spider, spider, 1043, hero, DURATION_TEMPORARY);
    assert_eq!(world.get(spider).unwrap().effects.len(), 1);
    apply_with_data(&mut world, spider, hero, 1014, DURATION_TEMPORARY, 5.0, Some(&SyncRows));
    let log = apply_sync(&mut world, spider, hero, 1042, hero, DURATION_PERMANENT);
    assert!(log.iter().any(|l| l.contains("refused")), "{log:?}");
    // Refused: it does not hold (listed invalid until the prey's next age, 0x007A1920).
    assert!(
        world
            .get(hero)
            .unwrap()
            .effects
            .iter()
            .all(|e| e.kind != 1042 || e.invalid)
    );
    assert!(effect_on(&world, spider).is_empty());
    // Standing, within Distance and a metre, the prey is overwhelmed.
    world.get_mut(hero).unwrap().effects.clear();
    apply_sync(&mut world, spider, spider, 1043, hero, DURATION_TEMPORARY);
    apply_sync(&mut world, spider, hero, 1042, hero, DURATION_PERMANENT);
    assert!(world.get(hero).unwrap().effects.iter().any(|e| e.kind == 1042));
    // Too far (3.2 m against 2.1 + 1): refused.
    world.get_mut(hero).unwrap().effects.clear();
    world.get_mut(hero).unwrap().position = Vec3::new(0.0, 3.2, 0.0);
    apply_sync(&mut world, spider, hero, 1042, hero, DURATION_PERMANENT);
    assert!(world.get(hero).unwrap().effects.iter().all(|e| e.invalid));
}

/// effects.gda's knockdown (priority 981, animation 148) and damage rows; the clip of row 148 is 7/6 s in appearance 27's tree
/// (Eluvian read it on the Harrowing's demon) and 1.367 s in the others'.
struct KnockdownRows;

impl crate::world::game::Data for KnockdownRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (136, "Priority", 1014) => Some(981),
            (136, "Animation", 1014) => Some(148),
            // The stun: priority 1, the looping 'dazed' (anim_base 271, Type 1).
            (136, "Priority", 1027) => Some(1),
            (136, "Animation", 1027) => Some(271),
            (0, "Type", 271) => Some(1),
            (104, "Type", 148) => Some(4096),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn animation_length(&self, appearance: i32, _gender: i32, row: i32) -> Option<f32> {
        (row == 148).then(|| if appearance == 27 { 7.0 / 6.0 } else { 1.367 })
    }
}

/// effects.gda's EFFECT_TYPE_OVERWHELMING (1043: Priority 10, Animation 2019 `talent_overwhelm`, a one-shot of 3.567 s in
/// the shadow werewolf's tree, `c_shka.tal_ovlm_en_w`) beside the knockdown's and the stun's rows.
struct OverwhelmRows;

const OVERWHELMING: i32 = 1043;

impl crate::world::game::Data for OverwhelmRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (136, "Priority", OVERWHELMING) => Some(10),
            (136, "Animation", OVERWHELMING) => Some(2019),
            (104, "Type", 2019) => Some(4096),
            _ => KnockdownRows.m2da_int(table, column, row, ""),
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn animation_length(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
        if row == 2019 {
            return Some(3.567);
        }
        KnockdownRows.animation_length(appearance, gender, row)
    }
}

#[test]
fn an_effect_with_an_animation_priority_queues_execute_effect_and_clears_the_use() {
    // monster_talent_overwhelm's first impact applies EFFECT_TYPE_OVERWHELMING to the caster, TEMPORARY for 2.0 s: the
    // apply lengthens it by its clip (AnimationLength 0x00A5F7A0, one clip, at 0x007A1244-0x007A1255, skipped when
    // 0x00A5E940 holds: 2.0 + 3.567 s), then its slot 0x1C (0x006977C0) queues ExecuteEffect
    // (0x00695F20) at the front, static, by commands.gda's add behaviour 2, so the use under way ends
    // COMMAND_FAILED_COMMAND_CLEARED and what was queued is dropped, as vanilla's casters' do (the werewolf lair, #213).
    let mut world = World::default();
    let caster = creature(&mut world, "keeper");
    let rows = OverwhelmRows;
    let o = world.get_mut(caster).unwrap();
    o.current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::USE_ABILITY,
        ints: vec![90129],
        ..Default::default()
    });
    o.commands.push_back(crate::game::commands::CommandData {
        kind: crate::game::commands::WAIT,
        ..Default::default()
    });
    apply_with_data(
        &mut world,
        caster,
        caster,
        OVERWHELMING,
        DURATION_TEMPORARY,
        2.0,
        Some(&rows),
    );
    let o = world.get(caster).unwrap();
    assert!(o.current.is_none());
    assert_eq!(o.commands.len(), 1);
    let execute = &o.commands[0];
    assert_eq!(execute.kind, EXECUTE_EFFECT);
    assert!(execute.is_static);
    // Not an INSTANT effect: the command carries nothing (0x00695F71).
    assert!(execute.ints.is_empty() && execute.objects.is_empty());
    assert_eq!(
        o.previous.as_ref().map(|c| c.kind),
        Some(crate::game::commands::USE_ABILITY)
    );
    assert!(o.effects[0].ends.is_some_and(|t| (t - world.now - 5.567).abs() < 1e-5));
    let (_, q) = world.next_due_to().unwrap();
    assert_eq!(q.event.kind, crate::game::commands::COMMAND_COMPLETE);
    assert_eq!(
        q.event.ints,
        [
            crate::game::commands::USE_ABILITY,
            crate::game::commands::CLEARED,
            90129
        ]
    );
    // A second effect with a priority, not INSTANT, while ExecuteEffect waits queues no other (0x0073C650(0x20)).
    apply_with_data(&mut world, caster, caster, 1027, DURATION_TEMPORARY, 2.0, Some(&rows));
    let o = world.get(caster).unwrap();
    assert_eq!(o.commands.iter().filter(|c| c.kind == EXECUTE_EFFECT).count(), 1);
    // Taken as current, the 32 is static: a hard clear (a command queued in front with add behaviour 2) leaves it (ClearCurrentCommand 0x0073C730).
    world.start_next(caster);
    let wait = crate::game::commands::CommandData {
        kind: crate::game::commands::WAIT,
        ..Default::default()
    };
    crate::game::commands::queue::queue_command_front(&mut world, caster, wait, 2);
    assert_eq!(
        world.get(caster).unwrap().current.as_ref().map(|c| c.kind),
        Some(EXECUTE_EFFECT)
    );
}

/// The knockdown's rows with the clip node's own flag given: `loops` as the tree answers it, none for no model.
struct NodeFlag(Option<bool>);

impl crate::world::game::Data for NodeFlag {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        KnockdownRows.m2da_int(table, column, row, "")
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        // The row has a name, so with a model the tree decides (0x00A5E966).
        (table == 0 && column == "AnimName").then(|| format!("anim{row}"))
    }
    fn animation_length(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
        KnockdownRows.animation_length(appearance, gender, row)
    }
    fn clip_loops(&self, _: i32, _: i32, _: i32) -> crate::animation::ClipNodeLoops {
        self.0.map(Some)
    }
}

#[test]
fn a_clip_that_plays_once_lengthens_a_temporary_effect_and_a_looping_one_does_not() {
    // AnimBase::IsAnimationLooping 0x00A5E940 answers by the clip node's own flag (flag 1: plays once), and with no model the
    // Animations table's Type bit 0 decides (the knockdown's Type is 4096, no loop). The apply lengthens a TEMPORARY effect by its clip unless the clip loops (0x007A1244).
    let ends_after = |loops: Option<bool>| {
        let mut world = World::default();
        let keeper = creature(&mut world, "keeper");
        apply_with_data(
            &mut world,
            keeper,
            keeper,
            1014,
            DURATION_TEMPORARY,
            0.5,
            Some(&NodeFlag(loops)),
        );
        world.get(keeper).unwrap().effects[0].ends.map(|t| t - world.now)
    };
    let length = 1.367;
    // A one-shot: 0.5 s and the clip.
    assert!(ends_after(Some(false)).is_some_and(|t| (t - (0.5 + length)).abs() < 1e-5));
    // A looping clip: the script's duration alone, whatever the table says.
    assert!(ends_after(Some(true)).is_some_and(|t| (t - 0.5).abs() < 1e-5));
    // No model: the table's bit 0 (clear for the knockdown) says it plays once.
    assert!(ends_after(None).is_some_and(|t| t > 0.5 + 1e-3));
}

/// effects.gda's EFFECT_TYPE_CONECASTING (1030: Priority 2, Animation 258 `ua_dcast_loop`, anim_base Type 4097: a loop;
/// read in the GOG install through Eluvian's GetM2DAInt, 2026-10-30).
struct ConeRows;

impl crate::world::game::Data for ConeRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (136, "Priority", 1030) => Some(2),
            (136, "Animation", 1030) => Some(258),
            (0, "Type", 258) => Some(4097),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn animation_length(&self, _: i32, _: i32, _: i32) -> Option<f32> {
        Some(0.8)
    }
}

#[test]
fn a_cones_casting_effect_queues_execute_effect_and_clears_the_use() {
    // spell_cone.nss applies EffectConeCasting (1030) on the caster, TEMPORARY for 1.5 s, at the impact. Its row has a
    // priority (2) and a looping animation, so slot 0x1C (0x006977C0) queues ExecuteEffect (0x00695F20) and the use under
    // way ends COMMAND_FAILED_COMMAND_CLEARED; the loop is not added to the duration (0x00695390). Eluvian, 2026-10-30
    // (Cone of Cold at a ground point): impact, the effect applied, the UseAbility cleared 44 ms later, the 32 started in
    // the same frame, the effect removed 1.49 s after its apply and the 32 ended at 2.31 s.
    let mut world = World::default();
    let caster = creature(&mut world, "keeper");
    let o = world.get_mut(caster).unwrap();
    o.current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::USE_ABILITY,
        ints: vec![13002],
        ..Default::default()
    });
    apply_with_data(
        &mut world,
        caster,
        caster,
        1030,
        DURATION_TEMPORARY,
        1.5,
        Some(&ConeRows),
    );
    let o = world.get(caster).unwrap();
    assert!(o.current.is_none());
    assert_eq!(o.commands.len(), 1);
    assert_eq!(o.commands[0].kind, EXECUTE_EFFECT);
    assert!(o.commands[0].is_static);
    assert!(o.effects[0].ends.is_some_and(|t| (t - world.now - 1.5).abs() < 1e-5));
    let (_, q) = world.next_due_to().unwrap();
    assert_eq!(
        q.event.ints,
        [
            crate::game::commands::USE_ABILITY,
            crate::game::commands::CLEARED,
            13002
        ]
    );
}

#[test]
fn an_instant_effect_that_ranks_with_the_top_queues_another_with_its_data() {
    // 0x006977E1-0x006977FA: a creature already in ExecuteEffect gets another for an INSTANT effect whose priority is not
    // below its top effect's, with the effect's animation, priority and creator (0x00695F7F-0x00695FA9). The apply makes
    // an INSTANT effect with a clip TEMPORARY first (0x007A1202), so the INSTANT branch is tested on the queuer itself.
    let mut world = World::default();
    let target = creature(&mut world, "keeper");
    let rows = OverwhelmRows;
    apply_with_data(&mut world, target, target, 1027, DURATION_TEMPORARY, 4.0, Some(&rows));
    world.start_next(target);
    let mut f = Functions::new(&mut world);
    f.data = Some(&rows);
    let mut knock = f.new_effect(1014, 77);
    knock.duration_type = DURATION_INSTANT;
    f.execute_effect(target, &knock);
    let o = world.get(target).unwrap();
    assert_eq!(o.current.as_ref().map(|c| c.kind), Some(EXECUTE_EFFECT));
    assert_eq!(o.commands.len(), 1);
    assert_eq!(o.commands[0].ints, [0, 148, 981]);
    assert_eq!(o.commands[0].objects, [OBJECT_INVALID, 77]);
}

#[test]
fn a_creature_in_execute_effect_keeps_its_queue_as_it_dies() {
    // The death handler's slot 0x1C (0x007A13EC) finds a 32 already and the death not INSTANT: nothing is queued and so
    // nothing cleared; the 32 under way shows the death (999 tops).
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let victim = creature(&mut world, "keeper");
    let rows = OverwhelmRows;
    apply_with_data(&mut world, victim, victim, 1027, DURATION_TEMPORARY, 4.0, Some(&rows));
    world.start_next(victim);
    world.add_command(
        victim,
        crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..Default::default()
        },
    );
    apply_with_data(&mut world, killer, victim, TYPE_DEATH, 3, 0.0, Some(&rows));
    expire(&mut world);
    let o = world.get(victim).unwrap();
    assert!(world.is_dead(victim));
    assert_eq!(o.current.as_ref().map(|c| c.kind), Some(EXECUTE_EFFECT));
    assert_eq!(o.commands.len(), 1);
    assert_eq!(o.commands[0].kind, crate::game::commands::WAIT);
}

#[test]
fn effects_without_an_animation_priority_queue_nothing() {
    let mut world = World::default();
    let target = creature(&mut world, "keeper");
    let rows = OverwhelmRows;
    world.get_mut(target).unwrap().current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::WAIT,
        ..Default::default()
    });
    // A damage effect: no row, no priority.
    apply_with_data(
        &mut world,
        target,
        target,
        TYPE_DAMAGE,
        DURATION_TEMPORARY,
        3.0,
        Some(&rows),
    );
    let o = world.get(target).unwrap();
    assert_eq!(o.current.as_ref().map(|c| c.kind), Some(crate::game::commands::WAIT));
    assert!(o.commands.is_empty());
    // A placeable queues one too: every object has the effects list (`CCObject::CCObject` 0x00699A13, tested at 0x006977C3).
    let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    world.get_mut(p).unwrap().script = "keeper".into();
    apply_with_data(&mut world, p, p, OVERWHELMING, DURATION_TEMPORARY, 2.0, Some(&rows));
    let q = world.get(p).unwrap();
    assert!(
        q.current
            .iter()
            .chain(q.commands.iter())
            .any(|c| c.kind == crate::game::commands::EXECUTE_EFFECT)
    );
}

#[test]
fn an_update_queues_execute_effect_again_while_the_effect_stands() {
    // CCCreature::Update (0x006BE6FF-0x006BE720): a 32 ended under a standing effect comes back; none while one is current
    // or queued, nor with no effect to show.
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let rows = OverwhelmRows;
    assert!(!update_execute_effect(&mut world, c));
    apply_with_data(&mut world, c, c, 1027, DURATION_TEMPORARY, 4.0, Some(&rows));
    assert!(!update_execute_effect(&mut world, c));
    world.start_next(c);
    world.get_mut(c).unwrap().current = None;
    world.add_command(
        c,
        crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..Default::default()
        },
    );
    assert!(update_execute_effect(&mut world, c));
    let o = world.get(c).unwrap();
    assert_eq!(o.commands.len(), 1, "the Wait dropped by the add behaviour's clear");
    assert!(o.commands[0].kind == EXECUTE_EFFECT && o.commands[0].is_static);
    assert!(!update_execute_effect(&mut world, c));
}

#[test]
fn animation_priority_as_0x00a65380_answers() {
    let of = |kind: i32, duration_type: i32, animation: i32, priority: i32| EffectData {
        kind,
        duration_type,
        animation,
        priority,
        ..EffectData::default()
    };
    // The stored priority (+0x38), the constructor's read of the row for a type of 12 and up.
    assert_eq!(animation_priority(&of(OVERWHELMING, DURATION_TEMPORARY, 2019, 10)), 10);
    assert_eq!(animation_priority(&of(1014, DURATION_TEMPORARY, 148, 981)), 981);
    // Type 12 and up with no animation: 0, whatever the stored priority.
    assert_eq!(animation_priority(&of(1014, DURATION_TEMPORARY, 0, 981)), 0);
    // The death's duration type: 999 whatever is stored; the paralysis's handler stored 998 and a native type none.
    assert_eq!(animation_priority(&of(TYPE_DEATH, DURATION_DEATH, 250, 0)), 999);
    assert_eq!(animation_priority(&of(TYPE_PARALYZE, DURATION_TEMPORARY, 0, 998)), 998);
    assert_eq!(animation_priority(&of(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, 0, 0)), 0);
}

#[test]
fn an_instant_effect_with_an_animation_becomes_temporary_for_the_clip() {
    // The bear's slam applies EffectKnockdown INSTANT (0x007A0E30, DAOLib COMBAT.md "An instant effect with an animation
    // becomes temporary"): TEMPORARY for the animation's length in the target's tree, the script's duration ignored.
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    world.get_mut(keeper).unwrap().appearance = 27;
    let rows = KnockdownRows;
    apply_with_data(&mut world, keeper, keeper, 1014, DURATION_INSTANT, 5.0, Some(&rows));
    let held = &world.get(keeper).unwrap().effects;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].duration_type, DURATION_TEMPORARY);
    assert!(held[0].ends.is_some_and(|t| (t - world.now - 7.0 / 6.0).abs() < 1e-6));
    // One already held: the new instant one is made invalid (0x007A11F0), listed until the holder's next age, and does not
    // hold.
    apply_with_data(&mut world, keeper, keeper, 1014, DURATION_INSTANT, 0.0, Some(&rows));
    let held = &world.get(keeper).unwrap().effects;
    assert_eq!(held.iter().filter(|e| !e.invalid).count(), 1);
    // A human's tree is longer; a knockdown given a TEMPORARY duration is lengthened by the clip (the 0.5 s knockdown's
    // get-up came at 1.85 s in Eluvian).
    let human = creature(&mut world, "keeper");
    apply_with_data(&mut world, keeper, human, 1014, DURATION_TEMPORARY, 0.5, Some(&rows));
    let held = &world.get(human).unwrap().effects;
    assert!(held[0].ends.is_some_and(|t| (t - world.now - 1.867).abs() < 1e-4));
    // A looping clip adds nothing: a 2 s stun stays 2 s.
    apply_with_data(&mut world, keeper, human, 1027, DURATION_TEMPORARY, 2.0, Some(&rows));
    let stun = world
        .get(human)
        .unwrap()
        .effects
        .iter()
        .find(|x| x.kind == 1027)
        .unwrap()
        .ends;
    assert!(stun.is_some_and(|t| (t - world.now - 2.0).abs() < 1e-4));
    // An effect with no animation or priority stays instant: listed, and gone with the invalid one at the holder's next age.
    apply_with_data(
        &mut world,
        keeper,
        keeper,
        TYPE_DAMAGE,
        DURATION_INSTANT,
        0.0,
        Some(&rows),
    );
    let instant = world.get(keeper).unwrap().effects.last().unwrap();
    assert_eq!((instant.kind, instant.duration_type), (TYPE_DAMAGE, DURATION_INSTANT));
    expire(&mut world);
    assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
}

#[test]
fn applied_through_the_targets_script() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    let rejecter = creature(&mut world, "rejecter");
    // Valid: the APPLY_EFFECT handler sees the effect, not yet on the list, and it is kept.
    let log = apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
    assert_eq!(log, ["33", "1013", "42", "1", "0"]);
    assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
    // Marked invalid: it does not hold, listed invalid until the holder's next age (0x007A1920, 0x007A0B10). Ids are the
    // game's, one counter (effect_access.md).
    let log = apply(&mut world, keeper, rejecter, TYPE_DAMAGE, 3, 0.0);
    assert_eq!(log, ["33", "1013", "42", "2", "0"]);
    assert!(world.get(rejecter).unwrap().effects.iter().all(|e| e.invalid));
    // Instant: its APPLY_EFFECT runs; it is listed, and the holder's next age drops it.
    let log = apply(&mut world, keeper, keeper, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
    assert_eq!(log, ["33", "1013", "42", "3", "1"]);
    assert_eq!(world.get(keeper).unwrap().effects.len(), 2);
    expire(&mut world);
    assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
    assert!(world.get(rejecter).unwrap().effects.is_empty());
    // A native type (a visual effect, 4): no event, kept.
    assert!(apply(&mut world, keeper, keeper, 4, 3, 0.0).is_empty());
    assert_eq!(world.get(keeper).unwrap().effects.len(), 2);
    // Not a creature, placeable or item: dropped.
    let module = world.module();
    assert!(apply(&mut world, keeper, module, TYPE_DAMAGE, 3, 0.0).is_empty());
    assert!(world.get(module).unwrap().effects.is_empty());
    // A target with no script: kept, nothing run.
    let bare = creature(&mut world, "");
    assert!(apply(&mut world, keeper, bare, TYPE_DAMAGE, 3, 0.0).is_empty());
    assert_eq!(world.get(bare).unwrap().effects.len(), 1);
    // GetCurrentEffect outside an effect's event: the null effect, whose type reads -1.
    let log = run_with(
        &mut world,
        keeper,
        vec![
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EFFECT,
                args: 0,
            },
            Op::Action {
                command: GET_EFFECT_TYPE,
                args: 1,
            },
            Op::Action {
                command: PRINT_INTEGER,
                args: 2,
            },
            Op::Retn,
        ],
    );
    assert_eq!(log, ["-1"]);
}

/// An empty effect variable is the null handle (RSADD of an effect pushes null, effect_access.md "The factory returns
/// null"): IsEffectValid 0, GetEffectType, GetEffectID and GetEffectInteger -1, GetEffectCreator OBJECT_INVALID, a
/// setter gives the null back; Effect() makes a type-0 object, whose type reads 0.
#[test]
fn an_empty_effect_variable_is_null() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let null = Op::RsAdd(crate::scripting::value::Kind::Engine(EFFECT));
    let stack = run(
        &mut world,
        c,
        vec![
            null.clone(),
            Op::Action {
                command: IS_EFFECT_VALID,
                args: 1,
            },
            null.clone(),
            Op::Action {
                command: GET_EFFECT_TYPE,
                args: 1,
            },
            null.clone(),
            Op::Action {
                command: GET_EFFECT_ID,
                args: 1,
            },
            null.clone(),
            Op::Action {
                command: GET_EFFECT_CREATOR,
                args: 1,
            },
            Op::Const(Value::Int(0)),
            null.clone(),
            Op::Action {
                command: GET_EFFECT_INTEGER,
                args: 2,
            },
            Op::Const(Value::Int(5)),
            null,
            Op::Action {
                command: SET_EFFECT_FLAGS,
                args: 2,
            },
            Op::Const(Value::Int(0)),
            Op::Action {
                command: EFFECT_COMMAND,
                args: 1,
            },
            Op::Action {
                command: GET_EFFECT_TYPE,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(
        stack,
        [
            Value::Int(0),
            Value::Int(-1),
            Value::Int(-1),
            Value::Object(OBJECT_INVALID),
            Value::Int(-1),
            null_effect(),
            Value::Int(0),
        ]
    );
}

#[test]
fn removed_and_expired_through_the_holders_script() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
    // RemoveEffect(keeper, the effect): REMOVE_EFFECT runs while it is still on, then it goes;
    // marked invalid as its removal begins, GetHasEffects passes over it (effect_access.md).
    let handle = Value::Engine(Engine {
        kind: EFFECT,
        id: world.keep(EngineData::Effect(EffectData {
            id: 1,
            ..EffectData::default()
        })),
    });
    let log = run_with(
        &mut world,
        keeper,
        vec![
            Op::Const(handle),
            Op::Const(Value::Object(keeper)),
            Op::Action {
                command: REMOVE_EFFECT,
                args: 2,
            },
            Op::Retn,
        ],
    );
    assert_eq!(log, ["34", "1013", "42", "1", "0"]);
    assert!(effect_on(&world, keeper).is_empty());
    // The keeper's update drops the ended effect from its list, silently.
    assert!(expire(&mut world).is_empty());
    assert!(world.get(keeper).unwrap().effects.is_empty());
    // Temporary, 5 s: kept until its time is up, then REMOVE_EFFECT and gone.
    world.now = 10.0;
    apply(&mut world, keeper, keeper, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    assert_eq!(world.get(keeper).unwrap().effects[0].ends, Some(15.0));
    world.now = 14.9;
    assert!(expire(&mut world).is_empty());
    world.now = 15.0;
    assert_eq!(expire(&mut world), ["34", "1013", "42", "2", "0"]);
    assert!(world.get(keeper).unwrap().effects.is_empty());
}

/// RemoveEffect (0x00674590) leaves an effect whose handle's duration type is innate (5) or death (6).
#[test]
fn remove_effect_skips_innate_and_death_handles() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
    for duration_type in [DURATION_INNATE, DURATION_DEATH] {
        let handle = Value::Engine(Engine {
            kind: EFFECT,
            id: world.keep(EngineData::Effect(EffectData {
                id: 1,
                duration_type,
                ..EffectData::default()
            })),
        });
        let log = run_with(
            &mut world,
            keeper,
            vec![
                Op::Const(handle),
                Op::Const(Value::Object(keeper)),
                Op::Action {
                    command: REMOVE_EFFECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        assert!(log.is_empty());
        assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
    }
}

/// RemoveEffect's holder walk (0x007A0C90 with flag 0) never takes an equipped item's effect (duration type 4),
/// whatever the handle says: the death's Effects_RemoveAllEffects, which removes each of GetEffects' copies, leaves
/// a dead hero its items' properties (#305); the permanent effect beside it goes.
#[test]
fn remove_effect_leaves_an_equipped_items_effect() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
    let permanent = world.get(keeper).unwrap().effects[0].id;
    let equipped = permanent + 100;
    world.get_mut(keeper).unwrap().effects.push(EffectData {
        id: equipped,
        kind: TYPE_DAMAGE,
        duration_type: DURATION_EQUIPPED,
        ..EffectData::default()
    });
    for (id, duration_type) in [(equipped, DURATION_EQUIPPED), (permanent, 3)] {
        let handle = Value::Engine(Engine {
            kind: EFFECT,
            id: world.keep(EngineData::Effect(EffectData {
                id,
                duration_type,
                ..EffectData::default()
            })),
        });
        run_with(
            &mut world,
            keeper,
            vec![
                Op::Const(handle),
                Op::Const(Value::Object(keeper)),
                Op::Action {
                    command: REMOVE_EFFECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
    }
    let left: Vec<i32> = effect_on(&world, keeper).iter().map(|e| e.id).collect();
    assert_eq!(left, [equipped]);
}

#[test]
fn death_kills_and_hands_the_death_on() {
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let victim = creature(&mut world, "keeper");
    world.now = 1.0;
    // What it was doing and had queued (a wait under way, another queued) is dropped.
    for _ in 0..2 {
        let wait = crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            floats: vec![1.0],
            ..Default::default()
        };
        world.add_command(victim, wait);
    }
    world.start_next(victim);
    // Immortal: the death effect makes it mortal first (dev/COMBAT.md, corrected).
    world.get_mut(victim).unwrap().state.insert("immortal", 1);
    let log = apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0);
    assert_eq!(log, ["33", "7", "42", "1", "0"]);
    let o = world.get(victim).unwrap();
    // The death command is ExecuteEffect, queued in front, static (0x007A13EC -> 0x006977C0 -> 0x00695F20), its add
    // behaviour clearing the rest; a death (duration type 6) carries no data (0x00695F71 fills it for INSTANT only).
    assert!(o.current.is_none());
    assert_eq!(o.commands.len(), 1);
    let death = &o.commands[0];
    assert!(death.kind == EXECUTE_EFFECT && death.is_static && death.ints.is_empty() && death.objects.is_empty());
    assert_eq!(o.state.get("immortal"), Some(&0));
    // The apply writes no health (0x007A12E0): the death command's first update does (0x007AAC10, 0x007AB313), the flag 0.
    assert!(!world.is_dead(victim));
    assert!(expire(&mut world).is_empty());
    assert!(world.is_dead(victim));
    assert_eq!(
        crate::game::combat::property(
            world.get(victim).unwrap(),
            crate::game::combat::HEALTH,
            crate::game::combat::CURRENT
        ),
        0.0
    );
    let o = world.get(victim).unwrap();
    // Made a death effect, and kept.
    assert_eq!((o.effects.len(), o.effects[0].duration_type), (1, DURATION_DEATH));
    assert_eq!(
        world.dying,
        [crate::world::state::death_effect::Dying {
            creature: victim,
            killer,
            due: Some(1.0 + DEATH_DELAY)
        }]
    );
    // An unsync death (int 1 is 0) with no tables at all: 0x005CA740 answers 0 (`g_rules` null, 0x005CA751), not Die.
    assert_eq!(death_shown(&world, victim), Some((0, false)));
    // Left to the default: DEATH runs on the creature's script after DEATH_DELAY, the killer
    // its creator; no effect is current in it.
    world.now = 2.9;
    assert!(expire(&mut world).is_empty());
    world.now = 3.0;
    assert_eq!(expire(&mut world), ["4", "-1", "-1", "-1", "1"]);
    assert!(world.dying.is_empty());
    // A death whose animation the host plays (3.5 s from 4.0) is finished when it ends.
    let other = creature(&mut world, "keeper");
    world.now = 4.0;
    apply(&mut world, killer, other, TYPE_DEATH, 3, 0.0);
    play_death(&mut world, other, 3.5);
    world.now = 7.4;
    assert!(expire(&mut world).is_empty());
    world.now = 7.5;
    assert_eq!(expire(&mut world), ["4", "-1", "-1", "-1", "1"]);
    // A death its script marks invalid kills no one.
    let spared = creature(&mut world, "rejecter");
    apply(&mut world, killer, spared, TYPE_DEATH, 3, 0.0);
    let o = world.get(spared).unwrap();
    assert!(!world.is_dead(spared) && o.effects.iter().all(|e| e.invalid) && world.dying.is_empty());
}

/// A placeable's death is the creature's: its death command (ExecuteEffect, every `CCObject` has the effects list, 0x00699A13) queued, its
/// health written at that command's tick (0x007AB31D-0x007AB33B, not at the apply) and DEATH raised once its time is out (0x007AB313 on).
#[test]
fn a_placeables_death_is_queued_written_at_the_tick_and_raised_once() {
    /// Fixture: a placeable's health before the death.
    const HEALTH_BEFORE: i32 = 10;
    /// Fixture: the clock when the death effect is applied.
    const APPLIED_AT: f64 = 1.0;
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    world.get_mut(p).unwrap().script = "keeper".into();
    world.get_mut(p).unwrap().state.insert("health", HEALTH_BEFORE);
    world.now = APPLIED_AT;
    apply(&mut world, killer, p, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    let o = world.get(p).unwrap();
    assert!(o.commands.iter().any(|c| c.kind == EXECUTE_EFFECT && c.is_static));
    assert_eq!(world.health_of(p), HEALTH_BEFORE, "the apply writes no health");
    assert!(expire(&mut world).is_empty());
    assert_eq!(world.health_of(p), 0, "the command's tick writes it");
    world.now = APPLIED_AT + DEATH_DELAY;
    assert_eq!(expire(&mut world), ["4", "-1", "-1", "-1", "1"]);
    assert!(expire(&mut world).is_empty(), "DEATH is raised once");
}

/// An unsync death is played through `Play` (slot 0xB0), unplaced: the type-7 handler sets the effect's engine int 3 for it, which
/// `SyncEffectPlacement`'s record (0x007A6DA0) never reaches (`PlayEffectOneShotPlaced` 0x007A7290 is the sync death's).
#[test]
fn an_unsync_death_is_not_placed() {
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let victim = creature(&mut world, "keeper");
    assert_eq!(
        super::death::death_placement(&world, &DeathRows, victim),
        None,
        "no death effect"
    );
    apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0);
    assert_eq!(super::death::death_placement(&world, &DeathRows, victim), None);
}

/// A death with no clip to play has a step of 0 (`AnimationStepLength` 0x006957A0 is 0 with no animation base): the host gives
/// [`play_death`] 0 seconds and DEATH is raised at the next tick (0x007AB417), not after [`DEATH_DELAY`].
#[test]
fn a_death_with_no_clip_is_due_at_the_next_tick() {
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let victim = creature(&mut world, "keeper");
    world.now = 1.0;
    apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0);
    play_death(&mut world, victim, 0.0);
    assert_eq!(world.dying[0].due, Some(1.0), "due now");
    assert_eq!(expire(&mut world), ["4", "-1", "-1", "-1", "1"]);
}

/// Table 102's row 3 (React 321, CastAnim 107) and table 103's row 1 (React 260): the death animations 0x005CA740 reads.
/// Each table has the other's row too (102's row 1, 103's row 3), so a read of the wrong table shows.
struct DeathRows;

impl crate::world::game::Data for DeathRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (102, "React", 3) => Some(321),
            (102, "CastAnim", 3) => Some(107),
            (102, "React", 1) => Some(322),
            (103, "React", 1) => Some(260),
            (103, "React", 3) => Some(261),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// A deathblow's kill (0x00745E10 at 0x007461C3-0x00746234): a death effect on the target at the blow's start, its
/// creator the attacker, its ints the row and 1, its animation the row's sync React (not its CastAnim: the cast byte 0 at
/// 0x007A134A) and a sync death; the APPLY_EFFECT run and the target dead, its death handed on with the attacker its killer.
/// A second is passed over (0x007A1920); with no row, ints 1 and 0, table 103's React at row 1 and an unsync death (engine
/// int 3 set).
#[test]
fn a_deathblow_kills_at_its_start_with_a_sync_death_effect() {
    let mut world = World::default();
    let attacker = creature(&mut world, "");
    let target = creature(&mut world, "keeper");
    let plain = creature(&mut world, "keeper");
    world.now = 5.0;
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    f.data = Some(&DeathRows);
    f.deathblow_death(attacker, target, 3, 0);
    assert_eq!(f.log.first().map(String::as_str), Some("33"));
    f.deathblow_death(attacker, target, 3, 0);
    f.deathblow_death(attacker, plain, 0, 0);
    assert!(!world.is_dead(target));
    // The second death effect is refused (0x007A1920, a valid duration type 6 held already): listed, marked invalid, until
    // the target's next age drops it (0x007A0B10).
    let o = world.get(target).unwrap();
    assert_eq!(o.effects.len(), 2);
    assert!(!o.effects[0].invalid && o.effects[1].invalid);
    expire(&mut world);
    let o = world.get(target).unwrap();
    assert!(world.is_dead(target));
    assert_eq!(o.effects.len(), 1);
    let e = &o.effects[0];
    assert_eq!(
        (e.kind, e.duration_type, e.creator, e.ints.clone(), e.animation),
        (TYPE_DEATH, DURATION_DEATH, attacker, vec![3, 1], 321)
    );
    assert_eq!(death_shown(&world, target), Some((321, true)));
    assert_eq!(
        world.dying[0],
        crate::world::state::death_effect::Dying {
            creature: target,
            killer: attacker,
            due: Some(5.0 + DEATH_DELAY)
        }
    );
    let e = &world.get(plain).unwrap().effects[0];
    assert_eq!(
        (e.ints.clone(), e.animation, e.engine.ints.get(3)),
        (vec![1, 0], 260, Some(&1))
    );
    assert_eq!(death_shown(&world, plain), Some((260, false)));
    assert!(world.is_dead(plain));
    // A death effect kept from before the handler set engine int 3 (an older save): unsync by its int 1.
    let kept = creature(&mut world, "keeper");
    world.get_mut(kept).unwrap().effects.push(EffectData {
        kind: TYPE_DEATH,
        ints: vec![1],
        animation: 250,
        ..EffectData::default()
    });
    assert_eq!(death_shown(&world, kept), Some((250, false)));
}

/// A death effect on an immortal creature makes it mortal before it is prepared (0x0065CA20).
#[test]
fn a_death_effect_makes_an_immortal_creature_mortal() {
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let victim = creature(&mut world, "keeper");
    crate::world::creature::immortal::set_immortal(&mut world, victim, 1);
    apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0);
    assert_eq!(crate::world::creature::immortal::is_immortal(&world, victim), 0);
    assert_eq!(
        world.get(victim).unwrap().state[crate::world::creature::immortal::HEALTH_MINIMUM],
        0
    );
}

/// CREATURE_SPAWN_DEAD as 0x006BF710 reads it (lib-agent-2-spawndead.md, -deadpose.md): 1 dead
/// by health and its own death effect, and a revive clears it; 2 one permanent SimulateDeath, not doubled on a
/// second read; -1 every SimulateDeath off.
#[test]
fn creatures_placed_dead_or_playing_dead() {
    let mut world = World::default();
    let corpse = creature(&mut world, "pre200cr_dead_1");
    let faker = creature(&mut world, "faker");
    let set = |w: &mut World, o: u32, v: i32| _ = w.get_mut(o).unwrap().locals.ints.insert(SPAWN_DEAD.into(), v);
    set(&mut world, corpse, 1);
    set(&mut world, faker, 2);
    for o in [corpse, faker, faker] {
        Functions::new(&mut world).spawn_dead(o);
    }
    // Dead the ordinary way: its own death effect, so it dies as a death in play does.
    assert!(world.creature_dead(corpse) && !world.creature_dead(faker));
    assert!(world.dying.iter().any(|d| d.creature == corpse));
    let simulated = |w: &World| {
        w.get(faker)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.kind == TYPE_SIMULATE_DEATH && !e.invalid && e.marks.get(SPAWNED_DEAD_MARK) == Some(&1))
            .count()
    };
    assert_eq!(simulated(&world), 1);
    set(&mut world, faker, -1);
    Functions::new(&mut world).spawn_dead(faker);
    assert_eq!(simulated(&world), 0);
    // Brought back: no longer placed dead.
    Functions::new(&mut world).set_property(
        corpse,
        crate::game::combat::HEALTH,
        crate::world::properties::CURRENT,
        20.0,
    );
    assert!(!world.creature_dead(corpse));
    assert_eq!(world.get(corpse).unwrap().locals.ints[SPAWN_DEAD], 0);
}

/// prj_base's row 3: 10 m/s, no acceleration.
struct Projectiles;

use crate::game::combat::ability::PROJECTILES_TABLE;

impl crate::world::game::Data for Projectiles {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        // Row 5 is ballistic, swept; row 3 straight.
        matches!(
            (table, column, row),
            (1006, "Simulation" | "StaticCollisions", 5 | 6) | (1006, "DynamicCollisions", 7)
        )
        .then_some(1)
        .or_else(|| (table == PROJECTILES_TABLE && column == "DynamicCollisions" && row == WIDE_ROW).then_some(1))
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (1006, "InitialSpeed" | "TopSpeed", 3 | 7) => Some(10.0),
            (1006, "Acceleration" | "Mass", 3 | 7) => Some(0.0),
            (PROJECTILES_TABLE, "InitialSpeed" | "TopSpeed", WIDE_ROW) => Some(WIDE_SPEED),
            (PROJECTILES_TABLE, "Acceleration" | "Mass", WIDE_ROW) => Some(0.0),
            (1006, "Mass", 5) => Some(1.0),
            (1006, "InitialSpeed", 5) => Some(40.0),
            (1006, "InitialSpeed", 6) => Some(10.0),
            (1006, "Mass", 6) => Some(1.0),
            _ => None,
        }
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        (projectile == WIDE_ROW).then_some(WIDE)
    }
    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        Some(projectile != BROKEN_ROW)
    }
}

/// Fixture: the prj_base row whose model does not load.
const BROKEN_ROW: i32 = 9;

/// `CProjectile::LoadModel` (0x007E7390): a row whose model does not load (`AnimBase::LoadModel` false, the branch at
/// 0x007E746D) marks the projectile for removal (`MarkForRemoval` 0x007E6850, +0x444 = 2): it is made, and taken away at
/// the manager's next update with no flight and no impact.
#[test]
fn load_model_0x007e7390_marks_a_projectile_whose_model_fails_for_removal() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Projectiles);
    let p = f.fire_projectile(
        BROKEN_ROW,
        Vec3::ZERO,
        Vec3::new(0.0, 1.0, 0.0),
        OBJECT_INVALID,
        0,
        false,
        me,
    );
    assert!(world.get(p).unwrap().projectile.as_ref().unwrap().marked_for_removal);
    // The manager's next update, in a frame with game time (`ClientAIMaster::Update` 0x0064A4DB).
    world.now += 0.05;
    crate::game::effects::projectiles::fly_projectiles(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
    assert!(world.get(p).is_none());
    assert!(world.next_due().is_none(), "no impact");
}

/// `CProjectile::MarkForRemoval` (0x007E6850, +0x444 = 2): a marked projectile is not in flight and is not drawn, where one
/// of a row whose model loads, fired the same way, is.
#[test]
fn mark_for_removal_0x007e6850_a_marked_projectile_is_not_in_flight() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Projectiles);
    let fire = |f: &mut Functions<'_>, row: i32| {
        f.fire_projectile(row, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), OBJECT_INVALID, 0, false, me)
    };
    let broken = fire(&mut f, BROKEN_ROW);
    let good = fire(&mut f, 3);
    let flying = |w: &World, id: u32| w.get(id).unwrap().projectile.as_ref().unwrap().in_flight();
    assert!(!flying(&world, broken));
    assert!(crate::game::effects::projectiles::drawn_projectile(world.get(broken).unwrap(), None).is_none());
    assert!(flying(&world, good));
    assert!(crate::game::effects::projectiles::drawn_projectile(world.get(good).unwrap(), None).is_some());
}

/// Fixture for `CProjectile::LoadModel` (0x007E7390): prj_base's rows 0, `MEASURED_ROW` and `BROKEN_ROW`, each flying at
/// 10 m/s. The measured row's model loads with a box 0.9 long and 0.2 wide; the others' models do not load and have no box.
struct ModelRows;

/// Fixture: the row whose model loads and is measured.
const MEASURED_ROW: i32 = 4;

impl crate::world::game::Data for ModelRows {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
        (table == PROJECTILES_TABLE && matches!(column, "InitialSpeed" | "TopSpeed")).then_some(10.0)
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn projectile_length(&self, projectile: i32) -> Option<f32> {
        (projectile == MEASURED_ROW).then_some(0.9)
    }
    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        (projectile == MEASURED_ROW).then_some(0.2)
    }
    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        Some(projectile == MEASURED_ROW)
    }
}

/// Fires a projectile of `row` from a placeable in an area, with [`ModelRows`] at hand.
fn fire_model_row(world: &mut World, row: i32) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let mut f = Functions::new(world);
    f.data = Some(&ModelRows);
    f.fire_projectile(row, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), OBJECT_INVALID, 0, false, me)
}

/// `CProjectile::LoadModel` (0x007E7390): a row whose model loads is not marked for removal (the success path at 0x007E7494
/// calls no `MarkForRemoval`). The projectile keeps the model box's length (+0x46C, 0x007E7610) and width (+0x470,
/// 0x007E7633) in its flight.
#[test]
fn load_model_0x007e7390_a_loaded_model_keeps_its_length_and_width() {
    let mut world = World::default();
    let p = fire_model_row(&mut world, MEASURED_ROW);
    let projectile = world.get(p).unwrap().projectile.as_ref().unwrap();
    assert!(!projectile.marked_for_removal);
    assert!(projectile.in_flight());
    let flight = projectile.flight.as_ref().unwrap();
    assert_eq!(flight.length, 0.9);
    assert_eq!(flight.width, 0.2);
}

/// `CProjectile::LoadModel` (0x007E7390): a failed load jumps past the measurement (the branch at 0x007E746D), so the length
/// and the width keep the constructor's 0, and the projectile is marked for removal.
#[test]
fn load_model_0x007e7390_a_failed_model_leaves_length_and_width_zero() {
    let mut world = World::default();
    let p = fire_model_row(&mut world, BROKEN_ROW);
    let projectile = world.get(p).unwrap().projectile.as_ref().unwrap();
    assert!(projectile.marked_for_removal);
    let flight = projectile.flight.as_ref().unwrap();
    assert_eq!(flight.length, 0.0);
    assert_eq!(flight.width, 0.0);
}

/// `CProjectile::LoadModel` (0x007E7390): row 0 loads nothing and marks nothing (the `JZ` at 0x007E73D9). No projectile of
/// row 0 is made either: the script's fire returns none and adds no object, although row 0's model would not load.
#[test]
fn load_model_0x007e7390_row_0_makes_and_marks_nothing() {
    let mut world = World::default();
    let p = fire_model_row(&mut world, 0);
    assert_eq!(p, OBJECT_INVALID);
    assert!(
        world
            .ids()
            .into_iter()
            .all(|id| world.get(id).unwrap().kind != ObjectType::Projectile)
    );
}

/// A projectile's model is drawn while it flies (+0x448 2: launched, not landed, not marked for removal), in its own area
/// only while that is shown (its start puts the model in that area's scene, `AddModelToArea` 0x007E69B0); one in no area (a
/// script's fired with no creature controlled in an area, a host with no areas) is drawn wherever the area shown is.
#[test]
fn a_projectile_is_drawn_while_it_flies_in_no_area_or_the_one_shown() {
    /// Fixture: a prj_base row (none is read: no tables at hand).
    const ROW: i32 = 5;
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let other = world.add(ObjectType::Area, "b", "b", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let mut f = Functions::new(&mut world);
    let scripts = f.fire_projectile(ROW, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), OBJECT_INVALID, 0, false, me);
    let placeables = f.add_projectile(ROW, area, Vec3::ZERO, |p| p.launched = true);
    let held = f.add_projectile(ROW, area, Vec3::ZERO, |_| {});
    let drawn = |w: &World, id: u32, shown: Option<u32>| {
        crate::game::effects::projectiles::drawn_projectile(w.get(id).unwrap(), shown).is_some()
    };
    for shown in [None, Some(area), Some(other)] {
        assert!(drawn(&world, scripts, shown), "a script's, in no area: {shown:?}");
    }
    assert!(drawn(&world, placeables, Some(area)));
    assert!(!drawn(&world, placeables, Some(other)), "another area's");
    assert!(!drawn(&world, held, Some(area)), "held until its launch");
    world.get_mut(placeables).unwrap().projectile.as_mut().unwrap().landed = true;
    assert!(!drawn(&world, placeables, Some(area)), "landed");
    assert!(!drawn(&world, me, Some(area)), "no projectile");
}

/// A world with two areas and the hero controlled, in the area `hero_in` indexes (in none for `None`).
fn start_world(hero_in: Option<usize>) -> (World, [u32; 2]) {
    let mut w = World::default();
    let areas = [
        w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO),
        w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO),
    ];
    let hero = w.hero();
    w.party_state.selection = vec![hero];
    w.get_mut(hero).unwrap().area = hero_in.map_or(OBJECT_INVALID, |i| areas[i]);
    (w, areas)
}

/// `CProjectile::Start` (0x007E8700): a projectile started with an area is in it (+0x254 at 0x007E8728), not the controlled
/// creature's.
#[test]
fn start_0x007e8700_puts_the_projectile_in_the_area_given() {
    let (mut w, [a, b]) = start_world(Some(1));
    assert_eq!(crate::game::party::player::controlled_area(&w), b);
    let id = Functions::new(&mut w).add_projectile(5, a, Vec3::ZERO, |_| {});
    assert_eq!(w.get(id).unwrap().area, a);
}

/// 0x007E8711..0x007E8728: with no area given the start takes the controlled creature's (`GetControlledCreatureArea`
/// 0x005D6B30): a script's projectile (FireProjectile gives AddProjectile none) and a placeable's in no area alike.
#[test]
fn start_0x007e8700_takes_the_controlled_creatures_area_where_none_is_given() {
    let (mut w, [_, b]) = start_world(Some(1));
    let mut f = Functions::new(&mut w);
    let script = f.fire_projectile(
        5,
        Vec3::ZERO,
        Vec3::new(0.0, 1.0, 0.0),
        OBJECT_INVALID,
        0,
        false,
        OBJECT_INVALID,
    );
    let given_none = f.add_projectile(5, OBJECT_INVALID, Vec3::ZERO, |_| {});
    assert_eq!(w.get(script).unwrap().area, b, "a script's");
    assert_eq!(w.get(given_none).unwrap().area, b);
}

/// 0x007E871E: with no area given and the controlled creature in none, the store is skipped: the projectile stays in no area.
#[test]
fn start_0x007e8700_leaves_the_projectile_in_no_area_where_the_controlled_creature_has_none() {
    let (mut w, _) = start_world(None);
    let id = Functions::new(&mut w).add_projectile(5, OBJECT_INVALID, Vec3::ZERO, |_| {});
    assert_eq!(w.get(id).unwrap().area, OBJECT_INVALID);
    w.party_state.selection.clear();
    let none_controlled = Functions::new(&mut w).add_projectile(5, OBJECT_INVALID, Vec3::ZERO, |_| {});
    assert_eq!(w.get(none_controlled).unwrap().area, OBJECT_INVALID, "none controlled");
}

/// 0x007E8728 writes the area's id and nothing puts the projectile on the area's lists (`CCArea::AddObject` 0x0068BF90, the
/// one caller of `AddToObjectLists` 0x00682450, is not called): the area's list by x holds the area's other objects and no
/// projectile, one given the area or one that took the controlled creature's.
#[test]
fn start_0x007e8700_puts_the_projectile_on_no_areas_object_list() {
    let (mut w, [_, b]) = start_world(Some(1));
    let hero = w.hero();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", b, Vec3::new(1.0, 0.0, 0.0));
    let mut f = Functions::new(&mut w);
    let given = f.add_projectile(5, b, Vec3::new(0.5, 0.0, 0.0), |_| {});
    let taken = f.add_projectile(5, OBJECT_INVALID, Vec3::new(2.0, 0.0, 0.0), |_| {});
    assert_eq!(w.get(given).unwrap().area, b);
    assert_eq!(w.get(taken).unwrap().area, b);
    assert_eq!(crate::world::creature::nearest::area_by_x(&w, b), [hero, chest]);
}

/// `CProjectile::ComputeStuckPosition` (0x007E6A80) draws the C runtime's `rand` (0x008E6A8E, the call at 0x007E6A90), once a
/// stop: the stop moves that stream one draw on and leaves the script's `Random` and every other stream where it stood. A
/// step nothing stops draws nothing.
#[test]
fn compute_stuck_position_draws_the_c_runtimes_rand_and_no_other_stream() {
    use crate::game::combat::projectile::Struck;
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Projectiles);
    // Row 5 is swept (StaticCollisions).
    let p = f.fire_projectile(5, Vec3::ZERO, Vec3::new(0.0, 20.0, 0.0), OBJECT_INVALID, 0, false, me);
    let landed = |w: &World| w.get(p).unwrap().projectile.as_ref().unwrap().landed;
    let before = world.random;
    // The launch, then a step through clear air.
    for _ in 0..2 {
        world.now += 0.05;
        crate::game::effects::projectiles::fly_projectiles(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| {
            Vec::new()
        });
    }
    assert!(!landed(&world));
    assert_eq!(world.random, before, "no stop, no draw");
    // A wall stops the next step.
    world.now += 0.05;
    crate::game::effects::projectiles::fly_projectiles(
        &mut world,
        &mut |_, to, _| Some((to, Struck::Wall { surface: None })),
        &mut |_, _, _, _| Vec::new(),
    );
    assert!(landed(&world));
    let mut after = before;
    after.crt_rand();
    assert_eq!(
        world.random, after,
        "one draw of the C runtime's rand, nothing else moved"
    );
}

/// `ClientAIMaster::Update` (0x0064A2D0) updates the projectile manager (app +0x104, slot +0xC, `CProjectileManager::Update`
/// 0x00679D20) only when the world timer's frame delta (app +0xD4 slot 8) is above 0 (`FCOM`/`TEST AH, 0x41` at
/// 0x0064A4D2-0x0064A4DB), and not in a pause (the return at 0x0064A314): a projectile marked for removal waits through a
/// frame of no game time and through a paused frame, and is taken away at the next frame with time.
#[test]
fn client_update_0x0064a2d0_takes_no_marked_projectile_away_until_a_frame_with_game_time() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Projectiles);
    let broken = f.fire_projectile(
        BROKEN_ROW,
        Vec3::ZERO,
        Vec3::new(0.0, 1.0, 0.0),
        OBJECT_INVALID,
        0,
        false,
        me,
    );
    // The update's last step, as the host runs it with the frame's game seconds.
    let frame = |world: &mut World, secs: f32| {
        world.now += f64::from(secs);
        if world.projectile_update_secs(secs).is_some() {
            crate::game::effects::projectiles::fly_projectiles(world, &mut |_, _, _| None, &mut |_, _, _, _| {
                Vec::new()
            });
        }
    };
    frame(&mut world, 0.0);
    assert!(world.get(broken).is_some(), "no game time: the manager is not updated");
    assert!(world.set_paused(true));
    frame(&mut world, 0.05);
    assert!(
        world.get(broken).is_some(),
        "paused: the paused branch returns before it"
    );
    assert!(world.set_paused(false));
    frame(&mut world, 0.05);
    assert!(world.get(broken).is_none(), "taken away at the update");
}

/// Fixture: the prj_base row of a model wider than the side rays' limit.
const WIDE_ROW: i32 = 8;
/// Fixture: that model's width, m.
const WIDE: f32 = 2.0;
/// Fixture: that row's speed, m/s.
const WIDE_SPEED: f32 = 10.0;
/// Fixture: the least squared length a segment's step is divided by, so a point has no direction.
const MIN_SPAN: f32 = 1e-9;
/// Fixture: how near a segment passes the test scene's shape of a creature for the scene to report it, m.
const SHAPE_RADIUS: f32 = 0.5;

/// The host's `RaycastObjectIds` over a test scene of one round shape for each creature of `world` (alive or not): the ids of
/// those a segment passes within [`SHAPE_RADIUS`] of in the plane, nearest the start first, and the masks and segments asked.
fn creature_shapes(
    asked: &std::cell::RefCell<Vec<(Vec3, Vec3, u32)>>,
) -> impl FnMut(&World, Vec3, Vec3, u32) -> Vec<u32> {
    move |world, from, to, mask| {
        let shapes: Vec<(u32, Vec3)> = world
            .ids()
            .into_iter()
            .filter_map(|id| {
                world
                    .get(id)
                    .filter(|o| o.kind == ObjectType::Creature)
                    .map(|o| (id, o.position))
            })
            .collect();
        asked.borrow_mut().push((from, to, mask));
        let mut met: Vec<(f32, u32)> = shapes
            .iter()
            .filter_map(|&(id, at)| {
                let d = [to.x - from.x, to.y - from.y];
                let along = (((at.x - from.x) * d[0] + (at.y - from.y) * d[1])
                    / (d[0] * d[0] + d[1] * d[1]).max(MIN_SPAN))
                .clamp(0.0, 1.0);
                let nearest = [from.x + d[0] * along, from.y + d[1] * along];
                ((nearest[0] - at.x).hypot(nearest[1] - at.y) <= SHAPE_RADIUS).then_some((along, id))
            })
            .collect();
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        met.into_iter().map(|(_, id)| id).collect()
    }
}

/// FireProjectile and FireHomingProjectile (objects.md): none for nType 0; a projectile that
/// lands when its flight ends and sends ATTACK_IMPACT, or the custom event, to its event target
/// alone; nothing without one.
#[test]
fn projectiles_fired_land_on_their_event_target() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let v = |x: f32| Value::Float(x);
    let fire = |w: &mut World, kind: i32, target: u32| {
        let ops = vec![
            Op::Const(Value::Object(target)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            Op::Const(v(0.0)),
            Op::Const(v(20.0)),
            Op::Const(v(0.0)),
            Op::Const(v(0.0)),
            Op::Const(v(0.0)),
            Op::Const(v(0.0)),
            Op::Const(Value::Int(kind)),
            Op::Action {
                command: FIRE_PROJECTILE,
                args: 6,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = me;
        let mut f = Functions::new(w);
        f.data = Some(&Projectiles);
        machine.run(&script, &mut f).unwrap();
        match machine.stack() {
            [Value::Object(id)] => *id,
            other => panic!("{other:?}"),
        }
    };
    // The host's frames: the game time moves by 0.05 s, the projectiles fly and no ray meets anything.
    let frames = |w: &mut World, to: f64| {
        while w.now + 0.05 < to {
            w.now += 0.05;
            crate::game::effects::projectiles::fly_projectiles(w, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
        }
        w.now = to;
        crate::game::effects::projectiles::fly_projectiles(w, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
    };
    assert_eq!(fire(&mut world, 0, me), OBJECT_INVALID);
    // 20 m at 10 m/s: two seconds, after the frame of the launch (0x007E80E0 moves nothing).
    let p = fire(&mut world, 3, me);
    assert_eq!(call(&mut world, me, 207, &[O(p)]), [I(256)]);
    // In no area: AddProjectile (0x00679EA0) is given none and the start (0x007E8711) finds no controlled creature in one.
    assert_eq!(world.get(p).unwrap().area, OBJECT_INVALID);
    assert_eq!(world.get(p).unwrap().position, Vec3::ZERO);
    frames(&mut world, 1.0);
    assert!(world.next_due().is_none());
    assert!((world.get(p).unwrap().position.y - 9.5).abs() < 0.01);
    frames(&mut world, 1.9);
    assert!(world.next_due().is_none());
    frames(&mut world, 2.1);
    let impact = world.next_due().unwrap().event;
    assert_eq!((impact.kind, impact.creator, impact.target), (29, p, me));
    // A landing has no hit list: object 1 is the record's target, born -1 (`CProjectile::RaiseAttackImpact` 0x007E88A8).
    assert_eq!(
        (impact.objects.as_slice(), impact.ints.as_slice()),
        (&[me, OBJECT_INVALID][..], &[0, -1, 0][..])
    );
    assert_eq!(impact.locations[0].position, Vec3::new(0.0, 20.0, 0.0));
    // Location 1 is the model's Y axis: it flew along +y (0x007E87C0, GetYAxis 0x004CBD30).
    let flight = impact.locations[1].orientation.unwrap();
    assert!((flight.y - 1.0).abs() < 1e-3 && flight.x.abs() < 1e-3);
    assert!(world.get(p).is_none());
    // No event target: nothing sent.
    fire(&mut world, 3, OBJECT_INVALID);
    frames(&mut world, 10.0);
    assert!(world.next_due().is_none());
    // A custom event in the default's place.
    let p = fire(&mut world, 3, me);
    let custom = call(&mut world, me, 106, &[I(1234)]);
    call(&mut world, me, 371, &[O(p), custom[0].clone()]);
    frames(&mut world, 20.0);
    let impact = world.next_due().unwrap().event;
    assert_eq!((impact.kind, impact.creator), (1234, p));
    // Homing: at the target where it stands, (0, 0, 0) its point.
    let target = world.add(ObjectType::Creature, "t", "t", area, Vec3::new(3.0, 4.0, 0.0));
    let ops = vec![
        Op::Const(O(me)),
        Op::Const(I(0)),
        Op::Const(O(target)),
        Op::Const(v(0.0)),
        Op::Const(v(0.0)),
        Op::Const(v(0.0)),
        Op::Const(I(3)),
        Op::Action {
            command: FIRE_HOMING_PROJECTILE,
            args: 5,
        },
        Op::Retn,
    ];
    let got = run(&mut world, me, ops);
    let [O(h)] = got[..] else { panic!("{got:?}") };
    assert_eq!(world.get(h).unwrap().projectile.as_ref().unwrap().target, target);
    frames(&mut world, 30.0);
    let impact = world.next_due().unwrap().event;
    assert_eq!(impact.locations[0].position, Vec3::new(3.0, 4.0, 0.0));
    // A ballistic row (row 5, 40 m/s) flies the arc solved at its launch onto its point and lands there.
    let shot = fire(&mut world, 5, me);
    frames(&mut world, 40.0);
    let impact = world.next_due().unwrap().event;
    assert_eq!((impact.kind, impact.creator), (29, shot));
    let at = impact.locations[0].position;
    assert!(
        at.x.abs() < 1e-3 && (at.y - 20.0).abs() < 1e-3 && at.z.abs() < 1e-3,
        "{at:?}"
    );
    // One too slow to reach its point (row 6, 10 m/s: 10.2 m of range) is removed at its launch, with no impact.
    let weak = fire(&mut world, 6, me);
    frames(&mut world, 41.0);
    assert!(world.get(weak).is_none() && world.next_due().is_none());
}

/// Pushes `v` as a script does a vector: x, y, z, so the VM's pop takes z first (`StackPopVector` 0x00A2F460).
fn push_vector(ops: &mut Vec<Op>, v: Vec3) {
    ops.extend([v.x, v.y, v.z].map(|c| Op::Const(Value::Float(c))));
}

/// A script calling FireProjectile (0xC1) with these arguments: pushed last to first, so nType is popped first.
fn fire_projectile_ops(kind: i32, source: Vec3, point: Vec3, crust: i32, wide: i32, event_target: u32) -> Vec<Op> {
    let mut ops = vec![
        Op::Const(Value::Object(event_target)),
        Op::Const(Value::Int(wide)),
        Op::Const(Value::Int(crust)),
    ];
    push_vector(&mut ops, point);
    push_vector(&mut ops, source);
    ops.extend([
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: FIRE_PROJECTILE,
            args: 6,
        },
        Op::Retn,
    ]);
    ops
}

/// A script calling FireHomingProjectile (0x172) with these arguments, nType popped first.
fn fire_homing_ops(kind: i32, source: Vec3, target: u32, crust: i32, event_target: u32) -> Vec<Op> {
    let mut ops = vec![
        Op::Const(Value::Object(event_target)),
        Op::Const(Value::Int(crust)),
        Op::Const(Value::Object(target)),
    ];
    push_vector(&mut ops, source);
    ops.extend([
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: FIRE_HOMING_PROJECTILE,
            args: 5,
        },
        Op::Retn,
    ]);
    ops
}

/// Runs `ops` for `caller` and gives the one object it leaves, and that object's projectile.
fn fired(world: &mut World, caller: u32, ops: Vec<Op>) -> (u32, Option<super::projectiles::Projectile>) {
    let got = run(world, caller, ops);
    let [Value::Object(id)] = got[..] else {
        panic!("{got:?}")
    };
    (id, world.get(id).and_then(|o| o.projectile.clone()))
}

/// A world with an area, a placeable in it that fires, and a creature in it to aim at.
fn firing_world() -> (World, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let them = world.add(ObjectType::Creature, "t", "t", area, Vec3::new(3.0, 4.0, 0.0));
    (world, me, them)
}

/// 0x00661C70 case 0xC1: nType, vSourcePosition, vTargetPosition, nCrustEffectId, bWideAngle and oEventTarget are popped in
/// that order (0x00661C8D, 0x00661CBD, 0x00661CEA, 0x00661D25, 0x00661D49, 0x00661D65), and the projectile's id is pushed
/// (0x00661E33): every argument lands in its own field.
#[test]
fn fire_projectile_0x00661c70_pops_its_six_arguments_in_order_and_pushes_the_projectile() {
    let (mut world, me, _) = firing_world();
    let ops = fire_projectile_ops(7, Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0), 9, 1, me);
    let (id, p) = fired(&mut world, me, ops);
    assert_eq!(world.get(id).unwrap().kind, ObjectType::Projectile);
    let p = p.unwrap();
    assert_eq!(p.kind, 7);
    assert_eq!(p.flying.at, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(p.point, Vec3::new(4.0, 5.0, 6.0));
    assert_eq!(p.crust, 9);
    assert!(p.wide_angle);
    assert_eq!(p.event_target, me);
}

/// 0x00661C70 case 0x172: nType, vSourcePosition, oTarget (0x00661D0D), nCrustEffectId and oEventTarget are popped in that
/// order, no target vector nor wide angle, and the projectile's id is pushed.
#[test]
fn fire_projectile_0x00661c70_homing_pops_its_five_arguments_in_order_and_pushes_the_projectile() {
    let (mut world, me, them) = firing_world();
    let ops = fire_homing_ops(7, Vec3::new(1.0, 2.0, 3.0), them, 9, me);
    let (id, p) = fired(&mut world, me, ops);
    assert_eq!(world.get(id).unwrap().kind, ObjectType::Projectile);
    let p = p.unwrap();
    assert_eq!(p.kind, 7);
    assert_eq!(p.flying.at, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(p.target, them);
    assert_eq!(p.crust, 9);
    assert_eq!(p.event_target, me);
}

/// 0x00661D72: nType 0 skips the making and pushes EBX, -1 since 0x00661CF3: OBJECT_INVALID, and no projectile, for both
/// commands.
#[test]
fn fire_projectile_0x00661c70_type_0_makes_none_and_pushes_object_invalid() {
    let (mut world, me, them) = firing_world();
    let (a, _) = fired(
        &mut world,
        me,
        fire_projectile_ops(0, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 9, 1, me),
    );
    let (b, _) = fired(&mut world, me, fire_homing_ops(0, Vec3::ZERO, them, 9, me));
    assert_eq!((a, b), (OBJECT_INVALID, OBJECT_INVALID));
    assert!(
        world
            .ids()
            .into_iter()
            .all(|id| world.get(id).unwrap().kind != ObjectType::Projectile)
    );
}

/// 0x00661D9D..0x00661DB4: the type at +0x4A4, the source at +0x4D0 and the target point at +0x4E0, the popped vector for
/// 0xC1 and the (0, 0, 0) it was zeroed to (0x00661CC6..0x00661CD9) for 0x172; the projectile starts at its source.
#[test]
fn fire_projectile_0x00661c70_writes_the_type_source_and_target_point() {
    let (mut world, me, them) = firing_world();
    let source = Vec3::new(1.0, 2.0, 3.0);
    let (a, p) = fired(
        &mut world,
        me,
        fire_projectile_ops(7, source, Vec3::new(4.0, 5.0, 6.0), 0, 0, me),
    );
    let p = p.unwrap();
    assert_eq!((p.kind, p.point), (7, Vec3::new(4.0, 5.0, 6.0)));
    assert_eq!(world.get(a).unwrap().position, source);
    let (h, p) = fired(&mut world, me, fire_homing_ops(8, source, them, 0, me));
    let p = p.unwrap();
    assert_eq!((p.kind, p.point), (8, Vec3::ZERO));
    assert_eq!(world.get(h).unwrap().position, source);
}

/// 0x00661DC1: +0x4C0 is the popped object for 0x172, any id as given (not checked), and for 0xC1 the -1 it was set to at
/// 0x00661CFC: OBJECT_INVALID.
#[test]
fn fire_projectile_0x00661c70_writes_the_target_object_for_homing_alone() {
    let (mut world, me, them) = firing_world();
    let (_, p) = fired(
        &mut world,
        me,
        fire_projectile_ops(7, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 0, 0, me),
    );
    assert_eq!(p.unwrap().target, OBJECT_INVALID);
    let (_, p) = fired(&mut world, me, fire_homing_ops(7, Vec3::ZERO, them, 0, me));
    assert_eq!(p.unwrap().target, them);
    let (_, p) = fired(&mut world, me, fire_homing_ops(7, Vec3::ZERO, 12345, 0, me));
    assert_eq!(p.unwrap().target, 12345, "not checked");
}

/// 0x00661DCB..0x00661DE3: the crust effect at +0x4AC and the event target at +0x4C4 as popped; the wide angle at +0x4B9 is
/// `bWideAngle != 0` (`SETNZ` at 0x00661DD6) for 0xC1, and false for 0x172, whose value stays the 0 of 0x00661D38.
#[test]
fn fire_projectile_0x00661c70_writes_crust_wide_angle_and_event_target() {
    let (mut world, me, them) = firing_world();
    let (_, p) = fired(
        &mut world,
        me,
        fire_projectile_ops(7, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 9, 2, them),
    );
    let p = p.unwrap();
    assert_eq!((p.crust, p.wide_angle, p.event_target), (9, true, them));
    let (_, p) = fired(
        &mut world,
        me,
        fire_projectile_ops(7, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 9, 0, them),
    );
    assert!(!p.unwrap().wide_angle);
    let (_, p) = fired(
        &mut world,
        me,
        fire_projectile_ops(7, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 9, -1, them),
    );
    assert!(p.unwrap().wide_angle, "any non-zero");
    let (_, p) = fired(&mut world, me, fire_homing_ops(7, Vec3::ZERO, them, 11, me));
    let p = p.unwrap();
    assert_eq!((p.crust, p.wide_angle, p.event_target), (11, false, me));
}

/// 0x00661E22: +0x448 = 2 after the add, so the projectile is flying from its making, for both commands.
#[test]
fn fire_projectile_0x00661c70_launches_the_projectile() {
    let (mut world, me, them) = firing_world();
    let (_, p) = fired(
        &mut world,
        me,
        fire_projectile_ops(7, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 0, 0, me),
    );
    let p = p.unwrap();
    assert!(p.launched && p.in_flight());
    let (_, p) = fired(&mut world, me, fire_homing_ops(7, Vec3::ZERO, them, 0, me));
    let p = p.unwrap();
    assert!(p.launched && p.in_flight());
}

/// 0x00661DF4..0x00661E18: the target's area (`GetItemById`, slot 0xA0) and the controlled creature's are looked up and
/// thrown away; `AddProjectile` is given none (`PUSH 0` at 0x00661E18), so the projectile is in the controlled creature's
/// area, not its target's, nor its caller's.
#[test]
fn fire_projectile_0x00661c70_gives_add_projectile_no_area() {
    let (mut w, [a, b]) = start_world(Some(1));
    let me = w.add(ObjectType::Placeable, "catapult", "c", a, Vec3::ZERO);
    let them = w.add(ObjectType::Creature, "t", "t", a, Vec3::ZERO);
    let (homing, _) = fired(&mut w, me, fire_homing_ops(7, Vec3::ZERO, them, 0, me));
    let (plain, _) = fired(
        &mut w,
        me,
        fire_projectile_ops(7, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 0, 0, me),
    );
    assert_eq!(w.get(homing).unwrap().area, b);
    assert_eq!(w.get(plain).unwrap().area, b);
}

/// `SetIndividualImpactAOEEvent` (0x0065C580): caster, target, ability, location and nBaseDelay popped in that order
/// (0x0065C5BF-0x0065C631), nothing pushed: the 7 under them is left alone.
#[test]
fn set_individual_impact_aoe_event_0x0065c580_pops_five_and_pushes_nothing() {
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let l = Functions::new(&mut world).keep_location(crate::game::commands::Location {
        area,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    });
    let args = [O(me), O(me), I(12), l, I(0)];
    let mut ops = vec![Op::Const(I(7))];
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command: crate::scripting::commands::names::SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        args: 5,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = me;
    machine.run(&script, &mut Functions::new(&mut world)).unwrap();
    assert_eq!(machine.stack(), [I(7)]);
}

/// `SetIndividualImpactAOEEvent` (0x0065C580) queues to OBJECT_SELF (0x0065C71E/0x0065C71F), not to the target or
/// caster it names: the event is delivered to the caller.
#[test]
fn set_individual_impact_aoe_event_0x0065c580_is_delivered_to_object_self() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let caster = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let them = world.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
    let l = Functions::new(&mut world).keep_location(crate::game::commands::Location {
        area,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    });
    call(
        &mut world,
        me,
        crate::scripting::commands::names::SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        &[O(caster), O(them), I(12), l, I(0)],
    );
    world.now = 0.15;
    let (to, q) = world.next_due_to().unwrap();
    assert_eq!((to, q.event.kind, q.event.creator), (me, 1066, me));
    assert_eq!(q.event.objects[..2], [caster, them]);
}

/// The delay is nBaseDelay + rand() % 150 milliseconds (0x0065C720-0x0065C72F): with 1000 it is not due before 1 s,
/// and due by 1.15 s.
#[test]
fn set_individual_impact_aoe_event_0x0065c580_is_due_base_delay_plus_under_150_ms() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let l = Functions::new(&mut world).keep_location(crate::game::commands::Location {
        area,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    });
    let start = world.now;
    call(
        &mut world,
        me,
        crate::scripting::commands::names::SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        &[O(me), O(me), I(12), l, I(1000)],
    );
    world.now = start + 0.999;
    assert!(world.next_due().is_none(), "not before nBaseDelay");
    world.now = start + 1.15;
    assert_eq!(world.next_due().map(|q| q.event.kind), Some(1066));
}

#[test]
fn an_individual_impact_runs_the_calling_script() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let them = world.add(ObjectType::Creature, "them", "them", area, Vec3::ZERO);
    let l = Functions::new(&mut world).keep_location(crate::game::commands::Location {
        area,
        position: Vec3::new(1.0, 2.0, 3.0),
        facing: 0.0,
        orientation: None,
    });
    call(&mut world, me, 845, &[O(me), O(them), I(12), l, I(0)]);
    world.now = 0.15;
    let q = world.next_due().unwrap();
    assert_eq!((q.event.kind, q.event.creator, q.event.target), (1066, me, me));
    assert_eq!(q.event.ints, [12]);
    assert_eq!(q.event.objects, [me, them, area]);
    assert_eq!(q.event.floats, [1.0, 2.0, 3.0]);
    assert_eq!(
        (q.event.strings.as_slice(), q.script.as_deref()),
        (&["test".to_owned()][..], Some("test"))
    );
}

/// `SetIndividualImpactAOEEvent` (0x0065C580) queues its event as the engine's type 0x1D (`PUSH 0x1d` at 0x0065C71C), the
/// one `CCObject::EventHandler` (0x00698A50, `CMP EAX, 0x1d` at 0x00698B2D) runs the event's own script for; a save
/// writes it by that id with its base fields alone (`CAIEvent::WriteToSave` 0x0079BF10: data for 10 and 24 only).
#[test]
fn event_handler_0x00698a50_is_sent_the_individual_impact_as_a_named_script_event() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let l = Functions::new(&mut world).keep_location(crate::game::commands::Location {
        area,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    });
    call(&mut world, me, 845, &[O(me), O(me), I(12), l, I(0)]);
    let written = world.write_event_queue();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].id, crate::world::state::ai_master::NAMED_SCRIPT_EVENT);
    assert!(!written[0].script_template && written[0].data.is_none());
    world.now = 0.15;
    let q = world
        .next_due()
        .expect("it is not spent as a plain event with no handler");
    assert_eq!(q.event.plain, Some(crate::world::state::ai_master::NAMED_SCRIPT_EVENT));
}

/// 845's due time is the world timer plus the delay (0x00A35B90): a negative delay is due at once while the time of
/// day stays at or above 0, and carried into the next day (none here) when it does not.
#[test]
fn a_negative_individual_impact_delay_is_due_at_once_within_the_day() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let l = Functions::new(&mut world).keep_location(crate::game::commands::Location {
        area,
        position: Vec3::new(1.0, 2.0, 3.0),
        facing: 0.0,
        orientation: None,
    });
    let early = -2 * 150;
    call(&mut world, me, 845, &[O(me), O(me), I(12), l.clone(), I(early)]);
    assert_eq!(world.next_due().map(|q| q.event.kind), Some(1066));
    let (day, _) = world.world_timer();
    world.set_clocks(day, 0, 0.0);
    call(&mut world, me, 845, &[O(me), O(me), I(12), l, I(early)]);
    world.now += 1000.0;
    assert!(world.next_due().is_none());
}

/// Scripts by name, from a table.
struct ScriptTable(std::collections::HashMap<String, Arc<Script>>);

impl crate::scripting::events::Scripts for ScriptTable {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// APPLY_EFFECT and REMOVE_EFFECT are made by the CScriptEvent constructor (0x0069BAC0): creator OBJECT_INVALID,
/// whoever the effect's creator is (0x0079FE90, 0x007A0840).
#[test]
fn the_apply_and_remove_events_carry_no_creator() {
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let c = creature(&mut world, "ev");
    // PrintObject(GetEventCreator(GetCurrentEvent()), 0)
    let ev = Script::assemble(
        "ev",
        vec![
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_CREATOR,
                args: 1,
            },
            Op::Action {
                command: PRINT_OBJECT,
                args: 2,
            },
            Op::Retn,
        ],
    );
    let mut scripts = ScriptTable([("ev".to_owned(), Arc::new(ev))].into_iter().collect());
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    let mut e = f.new_effect(TYPE_VISUAL_EFFECT, killer);
    e.id = 9;
    for kind in [EVENT_APPLY, EVENT_REMOVE] {
        f.log.clear();
        f.raise_effect_event(kind, c, &e);
        assert_eq!(f.log, [format!("{OBJECT_INVALID:x}")], "event {kind}");
    }
}

/// A scripted effect (type 1013, permanent) by `holder` with `row` in its engine int 2 (`EFFECT_INTEGER_VFX`), held through
/// the add (0x007A1920 -> 0x007A0E30 -> `RaiseApplyEffect` 0x0079FE90) with the holder's events byte on; the scripts' log.
fn hold_scripted(world: &mut World, holder: u32, row: i32) -> Vec<String> {
    let mut scripts = table();
    let mut f = Functions::new(world);
    f.scripts = Some(&mut scripts);
    let mut e = f.new_effect(TYPE_DAMAGE, holder);
    e.duration_type = DURATION_PERMANENT;
    e.engine.ints = vec![0, 0, row];
    f.hold_effect(holder, e);
    std::mem::take(&mut f.log)
}

/// `RaiseApplyEffect` (0x0079FE90) with the events byte on: APPLY_EFFECT (0x21, at 0x007A005A) runs on the holder's own script
/// (slot 0x28, 0x007A006E), the effect its current effect.
#[test]
fn raise_apply_effect_0x0079fe90_runs_apply_effect_on_the_holders_script() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let log = hold_scripted(&mut world, c, 0);
    assert_eq!(log.first(), Some(&EVENT_APPLY.to_string()));
    assert_eq!(log.get(1), Some(&TYPE_DAMAGE.to_string()), "the effect is the event's");
}

/// Then `StartEffectVisual` (0x0079FC10, CALL at 0x007A0078): a valid effect's engine int 2 above 0 is made on the holder.
#[test]
fn raise_apply_effect_0x0079fe90_starts_the_visual_after_the_event() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let log = hold_scripted(&mut world, c, 10);
    assert_eq!(log.first(), Some(&EVENT_APPLY.to_string()));
    let e = world.get(c).unwrap().effects[0].clone();
    assert!(!e.invalid);
    assert_eq!(e.engine.ints.get(2), Some(&10));
    assert_eq!(world.applied_visuals, [(c, e.id, 10)]);
}

/// The visual start comes after the event whatever the script made of the effect: one its APPLY_EFFECT marked invalid has its
/// engine int 2 written 0 (0x0079FC55, 0x0079FCD5) and no visual made.
#[test]
fn raise_apply_effect_0x0079fe90_clears_the_visual_row_of_an_effect_the_script_refused() {
    let mut world = World::default();
    let c = creature(&mut world, "rejecter");
    let log = hold_scripted(&mut world, c, 10);
    assert_eq!(log.first(), Some(&EVENT_APPLY.to_string()));
    let e = &world.get(c).unwrap().effects[0];
    assert!(e.invalid);
    assert_eq!(e.engine.ints.get(2), Some(&0));
    assert!(world.applied_visuals.is_empty());
}

/// With the events byte off (JZ at 0x0079FED9, as `ApplyAllEffects` 0x007A17D0 sets it) no APPLY_EFFECT is raised, but the
/// visual's start still runs (0x007A0070): a row of 0 or less is written 0, a row above 0 made again.
#[test]
fn raise_apply_effect_0x0079fe90_with_the_events_off_raises_nothing_and_still_starts_the_visual() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let d = creature(&mut world, "keeper");
    hold_scripted(&mut world, c, 10);
    hold_scripted(&mut world, d, 0);
    world.get_mut(d).unwrap().effects[0].engine.ints[2] = -5;
    world.applied_visuals.clear();
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    super::apply_all_effects(&mut f, c, false);
    super::apply_all_effects(&mut f, d, false);
    assert!(f.log.is_empty(), "no event: {:?}", f.log);
    let id = world.get(c).unwrap().effects[0].id;
    assert_eq!(world.applied_visuals, [(c, id, 10)]);
    assert_eq!(world.get(d).unwrap().effects[0].engine.ints.get(2), Some(&0));
}

/// Runs `RaiseRemoveEffect` (0x007A0840) on `holder`'s listed effect `id` with the holder's events byte `events`; the scripts' log.
fn raise_remove(world: &mut World, holder: u32, id: i32, events: bool) -> Vec<String> {
    let e = world
        .get(holder)
        .and_then(|o| o.effects.iter().find(|e| e.id == id))
        .cloned()
        .unwrap();
    let mut scripts = table();
    let mut f = Functions::new(world);
    f.scripts = Some(&mut scripts);
    f.raise_remove_effect(holder, &e, events);
    std::mem::take(&mut f.log)
}

/// `RaiseRemoveEffect` (0x007A0840) with the events byte (+4) on: REMOVE_EFFECT (0x22, at 0x007A08A6) runs on the holder's own
/// script (slot 0x28, 0x007A08BA), the effect its effect 0 (`SetEffect(0, effect)` 0x007A08AD).
#[test]
fn raise_remove_effect_0x007a0840_runs_remove_effect_on_the_holders_script() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
    let log = raise_remove(&mut world, c, FIRST_ID, true);
    assert_eq!(log.len(), 5, "one event: {log:?}");
    assert_eq!(log[0], EVENT_REMOVE.to_string());
    assert_eq!(log[1], SCRIPTED_TYPE.to_string(), "the effect is the event's");
    assert_eq!(log[3], FIRST_ID.to_string());
}

/// With the events byte clear (JZ at 0x007A0878) no REMOVE_EFFECT is raised: the holder's script does not run.
#[test]
fn raise_remove_effect_0x007a0840_with_the_events_off_raises_nothing() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
    let log = raise_remove(&mut world, c, FIRST_ID, false);
    assert!(log.is_empty(), "no event: {log:?}");
}

/// Events or not, `RemoveVisualEffect` (0x007A0150, CALL at 0x007A08C0) follows: the visual made is stopped and handed to the host,
/// and the effect stays listed and valid.
#[test]
fn raise_remove_effect_0x007a0840_stops_the_visual_with_the_events_on_or_off() {
    for events in [true, false] {
        let mut world = World::default();
        let c = creature(&mut world, "keeper");
        hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
        raise_remove(&mut world, c, FIRST_ID, events);
        assert_eq!(world.pictures.stops, [(c, FIRST_ID, false)], "events {events}");
        let effects = &world.get(c).unwrap().effects;
        assert_eq!(effects.len(), 1);
        assert!(effects[0].visual_stopped && !effects[0].invalid);
    }
}

/// An effect with no visual made (+0x74 -1, JZ at 0x007A0162) has nothing stopped; its event is still raised.
#[test]
fn raise_remove_effect_0x007a0840_leaves_an_effect_with_no_visual_made() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let mut e = held(SCRIPTED_TYPE, DURATION_PERMANENT, 0, c, FIRST_ID);
    e.engine.ints = vec![0, 0, 0];
    world.get_mut(c).unwrap().effects.push(e);
    let log = raise_remove(&mut world, c, FIRST_ID, true);
    assert_eq!(log.first(), Some(&EVENT_REMOVE.to_string()));
    assert!(world.pictures.stops.is_empty());
    assert!(!world.get(c).unwrap().effects[0].visual_stopped);
}

/// `RemoveAllEffects` (0x007A1710: events off, keep byte on) runs `RemoveEffect` (0x007A08E0) on a scripted type, which reaches
/// `RaiseRemoveEffect` (0x007A0975): no event, but its visual is stopped at once (keep byte, 0x007A0169) and the effect stays.
#[test]
fn raise_remove_effect_0x007a0840_remove_all_effects_stops_a_scripted_visual_at_once() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    f.remove_all_effects_keep(c);
    assert!(f.log.is_empty(), "no event: {:?}", f.log);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, true)]);
    let effects = &world.get(c).unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert!(effects[0].visual_stopped && !effects[0].invalid);
}

/// `RemoveAllEffects` (0x007A1710) sets the events byte back to 1 (0x007A172C) and the keep byte to 0 (0x007A1730) after its
/// walk: an effect removed from the holder afterwards raises REMOVE_EFFECT again, and its visual's stop is not immediate.
#[test]
fn remove_all_effects_0x007a1710_puts_the_events_on_and_the_keep_off_after_its_walk() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
    Functions::new(&mut world).remove_all_effects_keep(c);
    world.pictures.stops.clear();
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, SECOND_ID);
    let log = remove_logged(&mut world, c, SECOND_ID);
    assert_eq!(log.first(), Some(&EVENT_REMOVE.to_string()), "events on: {log:?}");
    assert_eq!(world.pictures.stops, [(c, SECOND_ID, false)]);
}

/// An effect ended (`EndEffect` 0x007A0A90 -> `RemoveEffect` 0x007A08E0 -> `RaiseRemoveEffect`): the raise stops its visual and puts
/// the handle back to -1, so the removal's own stop finds none: the host is handed one stop, after the event.
#[test]
fn raise_remove_effect_0x007a0840_an_ended_effects_visual_is_stopped_once() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    f.remove_effect(c, FIRST_ID);
    assert_eq!(f.log.first(), Some(&EVENT_REMOVE.to_string()));
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, false)]);
    assert!(effect_on(&world, c).is_empty());
}

/// `CCObject::RunEventScript`adjustor{112}'` (0x0069A130, the holder's slot 0x28): an effect event raised through an object's
/// effects holder runs on the object that owns the holder (ADD ECX, -0x70, then `RunEventScript` 0x00698960), on that object's
/// own script and not on the effect creator's. The event goes on unchanged, its effect 0 the effect.
#[test]
fn run_event_script_adjustor_0x0069a130_runs_the_event_on_the_holders_own_script() {
    let mut world = World::default();
    let creator = creature(&mut world, "theirs");
    let holder = creature(&mut world, "mine");
    // PrintInteger(GetEffectID(GetCurrentEffect()), 0)
    let mine = Script::assemble(
        "mine",
        vec![
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EFFECT,
                args: 0,
            },
            Op::Action {
                command: GET_EFFECT_ID,
                args: 1,
            },
            Op::Action {
                command: PRINT_INTEGER,
                args: 2,
            },
            Op::Retn,
        ],
    );
    // PrintInteger(-1, 0)
    let theirs = Script::assemble(
        "theirs",
        vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(-1)),
            Op::Action {
                command: PRINT_INTEGER,
                args: 2,
            },
            Op::Retn,
        ],
    );
    let mut scripts = ScriptTable(
        [
            ("mine".to_owned(), Arc::new(mine)),
            ("theirs".to_owned(), Arc::new(theirs)),
        ]
        .into_iter()
        .collect(),
    );
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    let mut e = f.new_effect(TYPE_VISUAL_EFFECT, creator);
    e.id = 9;
    for kind in [EVENT_APPLY, EVENT_REMOVE] {
        f.log.clear();
        assert!(
            f.raise_effect_event(kind, holder, &e),
            "the script left the effect valid"
        );
        assert_eq!(f.log, ["9"], "event {kind}");
    }
}

/// The death effect's apply stops the effects that are innate AND visual AND valid (0x00A64770 over the matchers of
/// 0x007A137D-0x007A13D2; callback 0x007A0C50 returns 3): they stay listed and valid, stopped; an invalid one and a
/// non-innate one are untouched.
#[test]
fn the_death_stops_an_innate_visual_effect_and_keeps_it_listed() {
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let c = creature(&mut world, "");
    let mut stale = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 2);
    stale.invalid = true;
    let temporary = held(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, 0, c, 3);
    // Its visual made (the row in engine int 2, `ApplyVisualEffect` 0x007A00A0): `RemoveVisualEffect` stops only a made one (0x007A0162).
    let mut crust = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 1);
    crust.engine.ints = vec![0, 0, 77];
    world.get_mut(c).unwrap().effects = vec![crust, stale, temporary].into();
    Functions::new(&mut world).apply_death_natively(c, killer);
    let stopped: Vec<_> = world
        .get(c)
        .unwrap()
        .effects
        .iter()
        .map(|e| (e.id, e.invalid, e.visual_stopped))
        .collect();
    assert_eq!(stopped, [(1, false, true), (2, true, false), (3, false, false)]);
}

/// A death effect (type 7) with `ints` added to `c` through `EffectsManager::AddEffect` (0x007A1920), so the native handler
/// `ApplyDeathEffectHandler` (0x007A12E0) runs on it, with the death tables of [`DeathRows`]: what the scripts printed.
fn apply_death(world: &mut World, c: u32, ints: Vec<i32>) -> Vec<String> {
    let mut scripts = table();
    let mut f = Functions::new(world);
    f.scripts = Some(&mut scripts);
    f.data = Some(&DeathRows);
    let mut e = f.new_effect(TYPE_DEATH, c);
    e.duration_type = DURATION_PERMANENT;
    e.priority = 5;
    e.ints = ints;
    f.hold_effect(c, e);
    std::mem::take(&mut f.log)
}

/// The listed death effect of `c`.
fn listed_death(world: &World, c: u32) -> &EffectData {
    world
        .get(c)
        .unwrap()
        .effects
        .iter()
        .find(|e| e.kind == TYPE_DEATH)
        .unwrap()
}

/// An innate visual effect whose visual is made (its row in engine int 2, `ApplyVisualEffect` 0x007A00A0), so a stop has
/// something to stop (`RemoveVisualEffect` 0x007A0162).
fn made_visual(kind: i32, duration_type: i32, c: u32, id: i32) -> EffectData {
    let mut e = held(kind, duration_type, 0, c, id);
    e.engine.ints = vec![0, 0, 77];
    e
}

/// `RemoveEffectKeep` (0x007A0C50) on a visual effect (type 4): `RemoveEffect` (CALL 0x007A08E0) hands it to its handler,
/// `RemoveVisualEffect` (0x007A0150), whose visual is stopped while the effect stays listed and valid (the answer 3).
#[test]
fn remove_effect_keep_stops_a_visual_effects_visual_and_keeps_it_listed() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.get_mut(c).unwrap().effects = vec![made_visual(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, c, 1)].into();
    Functions::new(&mut world).remove_all_effects_keep(c);
    let kept: Vec<_> = world
        .get(c)
        .unwrap()
        .effects
        .iter()
        .map(|e| (e.id, e.invalid, e.visual_stopped))
        .collect();
    assert_eq!(kept, [(1, false, true)]);
}

/// The death effect's apply (0x007A12E0) walks its innate visual effects with the callback `RemoveEffectKeep` (0x007A0C50),
/// whose answer 1 from `RemoveVisualEffect` (0x007A018C) has the holder's slot 0x34 run (CALL EDX at 0x007A0C70): the
/// creature's effects are dirty, the innate visual stopped and still listed and valid. With no innate visual, no callback
/// runs and the creature stays clean.
#[test]
fn the_deaths_stop_of_an_innate_visual_marks_the_creatures_effects_dirty() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let o = world.get_mut(c).unwrap();
    o.effects = vec![made_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1)].into();
    o.creature.timers.effects_dirty = false;
    super::death::stop_innate_visuals(&mut world, c);
    let o = world.get(c).unwrap();
    assert!(o.creature.timers.effects_dirty);
    assert_eq!(
        o.effects
            .iter()
            .map(|e| (e.id, e.invalid, e.visual_stopped))
            .collect::<Vec<_>>(),
        [(1, false, true)]
    );

    let mut world = World::default();
    let c = creature(&mut world, "");
    let o = world.get_mut(c).unwrap();
    o.effects = vec![made_visual(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, c, 1)].into();
    o.creature.timers.effects_dirty = false;
    super::death::stop_innate_visuals(&mut world, c);
    assert!(!world.get(c).unwrap().creature.timers.effects_dirty);
}

/// `ApplyDeathEffectHandler` (0x007A12E0): the effect is made duration type 6 (0x007A131F) and priority 999 (0x007A1326),
/// whatever it was given.
#[test]
fn the_death_handler_makes_the_effect_duration_6_and_priority_999() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    apply_death(&mut world, c, vec![3, 1]);
    let e = listed_death(&world, c);
    assert_eq!(
        (e.duration_type, e.priority),
        (DURATION_DEATH, super::animation::DEATH_PRIORITY)
    );
}

/// `ApplyDeathEffectHandler` (0x007A12E0): its animation is `GetDeathAnimation(int 0, int 1 == 0, 0)` (0x007A132D-0x007A1358):
/// React of table 102 for a sync death (int 1 not 0), of table 103 for an unsync one, Die where the row has no cell.
#[test]
fn the_death_handler_reads_its_animation_from_the_sync_or_unsync_table() {
    for (ints, animation) in [
        (vec![3, 1], 321),
        (vec![3, 0], 261),
        (vec![1, 2], 322),
        (vec![5, 0], super::death::DIE_ANIMATION),
    ] {
        let mut world = World::default();
        let c = creature(&mut world, "keeper");
        apply_death(&mut world, c, ints.clone());
        assert_eq!(listed_death(&world, c).animation, animation, "ints {ints:?}");
    }
}

/// `ApplyDeathEffectHandler` (0x007A12E0): an unsync death (int 1 is 0, a missing one reading 0: `GetInteger` 0x00A5A220)
/// has its engine int 3 set to 1 (`SetInteger(3, 1)` on +0x54, 0x007A135D); a sync one has none written (JZ 0x007A1369).
#[test]
fn the_death_handler_marks_an_unsync_death_in_engine_int_3() {
    for (ints, int3) in [(vec![3, 0], Some(1)), (vec![3], Some(1)), (vec![3, 1], None)] {
        let mut world = World::default();
        let c = creature(&mut world, "keeper");
        apply_death(&mut world, c, ints.clone());
        assert_eq!(
            listed_death(&world, c).engine.ints.get(3).copied(),
            int3,
            "ints {ints:?}"
        );
    }
}

/// `ApplyDeathEffectHandler` (0x007A12E0): its APPLY_EFFECT (event 33) is raised on the holder's script (`RaiseApplyEffect`
/// 0x0079FE90 at 0x007A1371), the script reading the death effect as current.
#[test]
fn the_death_handler_raises_apply_effect_on_the_holder() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let log = apply_death(&mut world, c, vec![3, 1]);
    assert_eq!(log[..3], ["33", "7", "3"]);
}

/// `ApplyDeathEffectHandler` (0x007A12E0): a death its script leaves invalid (+0x48, JNZ at 0x007A137B) answers 1 at once:
/// no innate visual is stopped and the holder's slot 0x1C is not reached, so no death command is queued.
#[test]
fn a_death_its_script_leaves_invalid_stops_nothing_and_queues_no_death() {
    let mut world = World::default();
    let c = creature(&mut world, "rejecter");
    world.get_mut(c).unwrap().effects = vec![made_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 101)].into();
    apply_death(&mut world, c, vec![3, 1]);
    let o = world.get(c).unwrap();
    assert!(listed_death(&world, c).invalid);
    assert!(!o.effects[0].visual_stopped);
    assert!(!o.commands.iter().any(|x| x.kind == EXECUTE_EFFECT));
    assert!(world.dying.is_empty());
}

/// `ApplyDeathEffectHandler` (0x007A12E0): a death left valid stops the holder's innate visuals (DurationTypeIs 5, TypeIs 4,
/// InvalidWordIs 0 at 0x007A137D-0x007A13D2; callback `RemoveEffectKeep` 0x007A0C50): each stays listed and valid.
#[test]
fn a_valid_death_stops_the_innate_visuals_and_keeps_them_listed() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    world.get_mut(c).unwrap().effects = vec![
        made_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 101),
        made_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 102),
    ]
    .into();
    apply_death(&mut world, c, vec![3, 1]);
    let crust: Vec<_> = world.get(c).unwrap().effects[..2]
        .iter()
        .map(|e| (e.id, e.invalid, e.visual_stopped))
        .collect();
    assert_eq!(crust, [(101, false, true), (102, false, true)]);
}

/// `ApplyDeathEffectHandler` (0x007A12E0): the three matchers are ANDed (0x00A64770): a type 4 of another duration type, an
/// innate effect of another type and an innate visual already invalid are left as they were.
#[test]
fn a_valid_death_stops_only_innate_valid_visual_effects() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let mut stale = made_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 103);
    stale.invalid = true;
    world.get_mut(c).unwrap().effects = vec![
        made_visual(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, c, 101),
        made_visual(1014, DURATION_INNATE, c, 102),
        stale,
    ]
    .into();
    apply_death(&mut world, c, vec![3, 1]);
    let left: Vec<_> = world.get(c).unwrap().effects[..3]
        .iter()
        .map(|e| (e.id, e.invalid, e.visual_stopped))
        .collect();
    assert_eq!(left, [(101, false, false), (102, false, false), (103, true, false)]);
}

/// `ApplyDeathEffectHandler` (0x007A12E0): a death left valid has the holder's slot 0x1C run on it (0x007A13EC), queuing the
/// death's ExecuteEffect (static) and the creature's dying; it answers 0, so the death is listed valid.
#[test]
fn a_valid_death_queues_the_death_command_and_is_listed_valid() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    apply_death(&mut world, c, vec![3, 1]);
    let o = world.get(c).unwrap();
    assert!(!listed_death(&world, c).invalid);
    assert!(o.commands.iter().any(|x| x.kind == EXECUTE_EFFECT && x.is_static));
    assert!(world.dying.iter().any(|d| d.creature == c));
}

/// A conversation's start stops the visuals of the area's type 2 effects and no others (`ClearType2EffectVisualsInArea`
/// 0x007F2FF0, from dialogue mode's enter): the creature there keeps its type 4 crust.
#[test]
fn a_conversations_start_stops_the_type_2_visuals_of_the_area() {
    let mut world = World::default();
    // A lootable corpse, whose slot 0x94 (0x006BA840) answers true: a live creature's answers false and keeps its visuals.
    let creature = creature(&mut world, "");
    let area = world.get(creature).unwrap().area;
    let c = world.add(ObjectType::Creature, "dead", "dead", area, Vec3::ZERO);
    world.set_dead_for_test(c, true);
    world.set_money(c, 5);
    // Each visual made (the row in engine int 2, `ApplyVisualEffect` 0x007A00A0), but the last type 2's.
    let mut two = held(2, DURATION_TEMPORARY, 0, c, 1);
    two.engine.ints = vec![0, 0, 77];
    let mut crust = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 2);
    crust.engine.ints = vec![0, 0, 77];
    let unmade = held(2, DURATION_TEMPORARY, 0, c, 3);
    world.get_mut(c).unwrap().effects = vec![two, crust, unmade].into();
    world.clear_type2_effect_visuals_in_area(area);
    let stopped: Vec<_> = world.get(c).unwrap().effects.iter().map(|e| e.visual_stopped).collect();
    // `RemoveVisualEffect` (0x007A0150, through 0x007A07F0): the made type 2 visual alone, its stop the host's, not immediate.
    assert_eq!(stopped, [true, false, false]);
    assert_eq!(world.pictures.stops, [(c, 1, false)]);
}

/// `StopEffectVisualsMatching` (0x007F30E3, from `ClearType2EffectVisualsInArea` 0x007F2FF0) adds `InvalidWordIs` to the matchers:
/// an invalid type 2 effect keeps its visual.
#[test]
fn a_conversations_start_leaves_an_invalid_type_2_effect_alone() {
    let mut world = World::default();
    let living = creature(&mut world, "");
    let area = world.get(living).unwrap().area;
    // A lootable corpse, whose slot 0x94 (0x006BA840) answers true: the walk reaches its effects.
    let c = world.add(ObjectType::Creature, "dead", "dead", area, Vec3::ZERO);
    world.set_dead_for_test(c, true);
    world.set_money(c, 5);
    let mut stale = held(2, DURATION_TEMPORARY, 0, c, 1);
    stale.invalid = true;
    stale.engine.ints = vec![0, 0, 77]; // its visual made
    world.get_mut(c).unwrap().effects = vec![stale].into();
    world.clear_type2_effect_visuals_in_area(area);
    assert!(!world.get(c).unwrap().effects[0].visual_stopped);
    assert!(world.pictures.stops.is_empty());
}

/// `SEffectsHolder::RemoveEffectById` (0x007A1740): includeProtected false (0x007A179C), so an equipped, innate or death
/// effect of the id stays and a timed one goes.
#[test]
fn remove_effect_by_id_0x007a1740_spares_the_protected_durations() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    /// Fixture: the timed effect's id.
    const TIMED_ID: i32 = 1;
    /// Fixture: the equipped effect's id.
    const EQUIPPED_ID: i32 = 2;
    /// Fixture: the innate effect's id.
    const INNATE_ID: i32 = 3;
    /// Fixture: the death effect's id.
    const DEATH_ID: i32 = 4;
    world.get_mut(c).unwrap().effects = vec![
        held(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, 0, c, TIMED_ID),
        held(TYPE_VISUAL_EFFECT, DURATION_EQUIPPED, 0, c, EQUIPPED_ID),
        held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, INNATE_ID),
        held(TYPE_VISUAL_EFFECT, DURATION_DEATH, 0, c, DEATH_ID),
    ]
    .into();
    let mut f = Functions::new(&mut world);
    for id in [TIMED_ID, EQUIPPED_ID, INNATE_ID, DEATH_ID] {
        super::apply::remove_effect_by_id(&mut f, c, id);
    }
    let left: Vec<_> = world
        .get(c)
        .unwrap()
        .effects
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect();
    assert_eq!(left, [EQUIPPED_ID, INNATE_ID, DEATH_ID]);
}

/// The death effect's removal (0x007A1410) applies again only the effects its three matchers take (0x007A1460..0x007A14BC):
/// duration type 5, type 4, not invalid. A revived creature has its crust back; an invalid innate visual, a visual of another
/// duration type and an innate effect of another type (2, its visual made by its own handler with the loot shimmer on) are
/// not applied again.
#[test]
fn the_deaths_removal_restarts_the_valid_innate_visual_effects() {
    let mut world = World::default();
    world.interface.loot_shimmer = true;
    let c = creature(&mut world, "");
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 1);
    vfx.ints = vec![77];
    vfx.visual_stopped = true;
    let mut stale = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 2);
    stale.visual_stopped = true;
    stale.invalid = true;
    let mut other = held(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, 0, c, 3);
    other.visual_stopped = true;
    let mut shimmer = held(2, DURATION_INNATE, 0, c, 5);
    shimmer.ints = vec![78];
    shimmer.visual_stopped = true;
    let death = held(TYPE_DEATH, DURATION_DEATH, 0, c, 4);
    world.get_mut(c).unwrap().effects = vec![vfx, stale, other, shimmer, death].into();
    Functions::new(&mut world).remove_effect(c, 4);
    let o = world.get(c).unwrap();
    // The others, the ended death (listed invalid until the creature's update) left out.
    const DEATH_ID: i32 = 4;
    let others = o.effects.iter().filter(|e| e.id != DEATH_ID);
    let state: Vec<_> = others.map(|e| (e.id, e.visual_stopped)).collect();
    assert_eq!(state, [(1, false), (2, true), (3, true), (5, true)]);
    assert_eq!(o.effects[0].engine.ints.get(2), Some(&77));
    assert_eq!(world.applied_visuals, [(c, 1, 77)]);
}

/// The death effect's removal raises its REMOVE_EFFECT on the holder's script (CALL 0x007A0840 at 0x007A1442), the effect
/// reading invalid in it (`GetHasEffects` on itself 0, the death its only effect: EndEffect set +0x48 first, 0x007A0AA7). It
/// comes before the crust is applied again (the walk at 0x007A14CE): both are done by the removal's return.
#[test]
fn the_deaths_removal_raises_its_remove_effect_then_restarts_the_crust() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let death = held(TYPE_DEATH, DURATION_DEATH, 0, c, 4);
    world.get_mut(c).unwrap().effects = vec![death].into();
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    f.remove_effect(c, 4);
    let log = f.log;
    assert_eq!(log.len(), 5, "one event: {log:?}");
    assert_eq!(
        (log[0].as_str(), log[1].as_str(), log[3].as_str(), log[4].as_str()),
        (
            EVENT_REMOVE.to_string().as_str(),
            TYPE_DEATH.to_string().as_str(),
            "4",
            "0"
        )
    );
    assert!(effect_on(&world, c).is_empty());
    // With the crust held, the same removal makes its visual again after the event.
    let mut crust = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 1);
    crust.ints = vec![77];
    crust.visual_stopped = true;
    world.get_mut(c).unwrap().effects = vec![crust, held(TYPE_DEATH, DURATION_DEATH, 0, c, 6)].into();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    f.remove_effect(c, 6);
    assert_eq!(
        f.log.first().map(String::as_str),
        Some(EVENT_REMOVE.to_string().as_str())
    );
    assert_eq!(world.applied_visuals, [(c, 1, 77)]);
}

/// A quiet removal (`RemoveAllEffectsAndDropQuiet` 0x007A16F0, the holder's events byte off) runs the death's handler with no
/// REMOVE_EFFECT (RaiseRemoveEffect tests +4, 0x007A0852).
#[test]
fn a_quiet_removal_of_a_death_raises_no_remove_effect() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    world.get_mut(c).unwrap().effects = vec![held(TYPE_DEATH, DURATION_DEATH, 0, c, 4)].into();
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    f.remove_all_effects_and_drop_quiet(c);
    assert!(f.log.is_empty());
    assert!(effect_on(&world, c).is_empty());
}

/// The handler's walk applies the crust with the holder's events byte as it stands (0x007A0E30 reads +4): in a quiet removal
/// the crust is made again and no event is raised, neither the death's REMOVE_EFFECT nor any APPLY_EFFECT.
#[test]
fn a_quiet_removal_restarts_the_crust_with_the_events_off() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let mut crust = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 1);
    crust.ints = vec![77];
    crust.visual_stopped = true;
    world.get_mut(c).unwrap().effects = vec![held(TYPE_DEATH, DURATION_DEATH, 0, c, 4), crust].into();
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    f.remove_all_effects_and_drop_quiet(c);
    assert!(f.log.is_empty(), "no event: {:?}", f.log);
    assert_eq!(world.applied_visuals, [(c, 1, 77)]);
}

/// The death's handler run for a death that stays (`RemoveAllEffectsKeep` 0x007A15E0, callback 0x007A0C50): the death still
/// valid and on top, the walk's apply makes no innate visual (`HasTopDeathEffect` 0x0079F4A0 at 0x007A00CF), and with the
/// events byte off no REMOVE_EFFECT is raised.
#[test]
fn a_kept_deaths_handler_makes_no_crust_under_the_death() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let mut crust = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 1);
    crust.ints = vec![77];
    crust.visual_stopped = true;
    world.get_mut(c).unwrap().effects = vec![crust, held(TYPE_DEATH, DURATION_DEATH, 0, c, 4)].into();
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    f.remove_all_effects_keep(c);
    assert!(f.log.is_empty());
    let o = world.get(c).unwrap();
    assert_eq!(o.effects.len(), 2);
    assert!(o.effects[0].visual_stopped && !o.effects[1].invalid);
    assert!(world.applied_visuals.is_empty());
}

/// A death-duration effect (type 6, `DURATION_DEATH`), its validity and its flag 3 as given.
fn death_of(invalid: bool, flag3: Option<i32>) -> EffectData {
    let mut e = EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        invalid,
        ..EffectData::default()
    };
    if let Some(v) = flag3 {
        e.marks = vec![0; super::death::DEATH_RAISED_MARK + 1];
        e.marks[super::death::DEATH_RAISED_MARK] = v;
    }
    e
}

/// Whether `HasTopDeathEffect(require_flag3)` holds for a creature holding `effects`, in that order.
fn top_death(effects: Vec<EffectData>, require_flag3: bool) -> bool {
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.get_mut(c).unwrap().effects = effects.into();
    super::has_top_death_effect(world.get(c).unwrap(), require_flag3)
}

/// `HasTopDeathEffect` (0x0079F4A0): no top effect (the list's top null, JZ at 0x0079F4B4) answers no: an empty list, or one
/// whose effects all have animation priority 0.
#[test]
fn has_top_death_effect_0x0079f4a0_answers_no_with_no_top() {
    for flag in [false, true] {
        assert!(!top_death(Vec::new(), flag));
        let plain = EffectData {
            kind: TYPE_VISUAL_EFFECT,
            duration_type: DURATION_TEMPORARY,
            ..EffectData::default()
        };
        assert!(!top_death(vec![plain], flag));
    }
}

/// A top effect whose duration type (+0x28) is not 6 answers no (0x0079F4B6), even a valid death-type effect.
#[test]
fn has_top_death_effect_0x0079f4a0_needs_the_death_duration() {
    let mut e = death_of(false, Some(1));
    e.duration_type = DURATION_TEMPORARY;
    e.priority = 999;
    for flag in [false, true] {
        assert!(!top_death(vec![e.clone()], flag));
    }
}

/// An invalid top (+0x48 not 0, 0x0079F4BC) answers no, though an earlier valid death effect is held: the latest of equal
/// priority is the top, invalid or not.
#[test]
fn has_top_death_effect_0x0079f4a0_answers_no_for_an_invalid_top_over_a_valid_death() {
    assert!(!top_death(vec![death_of(true, Some(1))], false));
    assert!(!top_death(
        vec![death_of(false, Some(1)), death_of(true, Some(1))],
        false
    ));
    assert!(!top_death(
        vec![death_of(false, Some(1)), death_of(true, Some(1))],
        true
    ));
}

/// Without the flag argument a valid death top answers yes whatever its flags (MOV AL,1 and the JZ at 0x0079F4C9).
#[test]
fn has_top_death_effect_0x0079f4a0_without_the_flag_answers_yes_for_a_valid_death_top() {
    for flag3 in [None, Some(0), Some(1), Some(2)] {
        assert!(top_death(vec![death_of(false, flag3)], false), "{flag3:?}");
    }
}

/// With the flag argument the top's flag 3 must be exactly 1 (`GetFlag(3) == 1`, 0x0079F4D5): 0 or 2 answer no, and a flag
/// array too short for index 3 reads 0 (`CDataArrays::GetFlag` 0x00A5A2A9).
#[test]
fn has_top_death_effect_0x0079f4a0_with_the_flag_needs_flag_3_to_be_1() {
    assert!(top_death(vec![death_of(false, Some(1))], true));
    assert!(!top_death(vec![death_of(false, Some(0))], true));
    assert!(!top_death(vec![death_of(false, Some(2))], true));
    assert!(!top_death(vec![death_of(false, None)], true));
    let mut short = death_of(false, None);
    short.marks = vec![1; super::death::DEATH_RAISED_MARK];
    assert!(!top_death(vec![short], true));
}

/// Only the top counts: a later death effect of equal priority decides over an earlier one, and an effect of higher
/// animation priority on top hides a valid death.
#[test]
fn has_top_death_effect_0x0079f4a0_reads_the_top_alone() {
    assert!(top_death(vec![death_of(true, None), death_of(false, Some(1))], true));
    assert!(!top_death(
        vec![death_of(false, Some(1)), death_of(false, Some(0))],
        true
    ));
    let above = EffectData {
        kind: TYPE_PARALYZE,
        duration_type: DURATION_TEMPORARY,
        priority: 1000,
        ..EffectData::default()
    };
    assert!(!top_death(vec![death_of(false, Some(1)), above], false));
}

/// GetEffectsFlags adds the appearance's base flags (0x006A9000; the column DefaultEffectFlags, 0x00748434), for a
/// creature only; the spawned-dead mark is not in the flags word.
#[test]
fn effects_flags_take_the_appearances_base_and_not_the_spawned_dead_mark() {
    struct Base;
    impl crate::world::game::Data for Base {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 2 && column == "DefaultEffectFlags" && row == 10).then_some(3)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.get_mut(c).unwrap().appearance = 10;
    let mut stun = held(1014, 3, 0, c, 1);
    stun.flags = FLAG_DISABLE_SPELLS;
    world.get_mut(c).unwrap().effects = vec![stun].into();
    assert_eq!(effects_flags(&world, None, c), FLAG_DISABLE_SPELLS);
    assert_eq!(effects_flags(&world, Some(&Base), c), FLAG_DISABLE_SPELLS | 3);
    // Placed dead (CREATURE_SPAWN_DEAD 2): its SimulateDeath has the mark at index 4 and flags 0.
    let faker = creature(&mut world, "");
    world.get_mut(faker).unwrap().locals.ints.insert(SPAWN_DEAD.into(), 2);
    Functions::new(&mut world).spawn_dead(faker);
    let e = &world.get(faker).unwrap().effects[0];
    assert_eq!((e.kind, e.marks.get(4).copied()), (TYPE_SIMULATE_DEATH, Some(1)));
    assert_eq!(effects_flags(&world, None, faker), 0);
}

/// GetCommonEffectFlags (0x0062FFC0): the AND of the selected creatures' flags from all ones, so the attack cursor's bit 4 is
/// set only when every one has combat disabled, and when nobody is selected.
#[test]
fn common_effect_flags_are_the_selections_and_over_all_ones() {
    let mut world = World::default();
    world.party_state.selection.clear();
    assert_eq!(common_effect_flags(&world, None), -1, "nobody selected: all ones");
    let a = creature(&mut world, "");
    let b = creature(&mut world, "");
    let mut stun = held(1014, 3, 0, a, 1);
    stun.flags = FLAG_DISABLE_COMBAT | FLAG_DISABLE_SPELLS;
    world.get_mut(a).unwrap().effects = vec![stun].into();
    world.party_state.selection = vec![a];
    assert_eq!(
        common_effect_flags(&world, None) & FLAG_DISABLE_COMBAT,
        FLAG_DISABLE_COMBAT
    );
    // A second selected creature with nothing on it clears the bit: the attack cursor stays.
    world.party_state.selection = vec![a, b];
    assert_eq!(common_effect_flags(&world, None), 0);
    let mut also = held(1014, 3, 0, b, 2);
    also.flags = FLAG_DISABLE_COMBAT;
    world.get_mut(b).unwrap().effects = vec![also].into();
    assert_eq!(common_effect_flags(&world, None), FLAG_DISABLE_COMBAT);
}

/// Fixture: an appearance row whose `DefaultEffectFlags` word is the creature's base flags (0x006A9000, the record's +0xA0).
const FLAGS_APPEARANCE: i32 = 10;

struct DefaultFlags(i32);

impl crate::world::game::Data for DefaultFlags {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == TABLE_APPEARANCE && column == "DefaultEffectFlags" && row == FLAGS_APPEARANCE).then_some(self.0)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// An effect of the given flags, valid or not.
fn flagged(id: i32, flags: i32, invalid: bool) -> EffectData {
    EffectData {
        flags,
        invalid,
        ..held(1014, 3, 0, OBJECT_INVALID, id)
    }
}

/// A creature of the fixture's appearance holding `effects`.
fn flagged_creature(world: &mut World, effects: Vec<EffectData>) -> u32 {
    let c = creature(world, "");
    let o = world.get_mut(c).unwrap();
    o.appearance = FLAGS_APPEARANCE;
    o.effects = effects.into();
    c
}

/// `EffectsHolder::GetEffectsFlags` (0x00A64740): with no effects, a creature answers its base, the appearance's
/// DefaultEffectFlags (vslot 0xC at 0x00A64749, 0x006A9000).
#[test]
fn get_effects_flags_0x00a64740_no_effects_is_the_appearance_base() {
    let mut world = World::default();
    let c = flagged_creature(&mut world, vec![]);
    assert_eq!(
        effects_flags(&world, Some(&DefaultFlags(FLAG_DISABLE_INPUT)), c),
        FLAG_DISABLE_INPUT
    );
}

/// 0x006A901B: the record's +0xA0 is returned whole, unmasked: bits outside the known flags, the sign bit too, reach
/// the caller, ORed with the effects'.
#[test]
fn get_default_effect_flags_0x006a9000_returns_the_whole_word() {
    let mut world = World::default();
    let c = flagged_creature(&mut world, vec![]);
    let word = i32::MIN | 0x0012_3400;
    assert_eq!(effects_flags(&world, Some(&DefaultFlags(word)), c), word);
    world.get_mut(c).unwrap().effects = vec![flagged(1, 1, false)].into();
    assert_eq!(effects_flags(&world, Some(&DefaultFlags(word)), c), word | 1);
}

/// 0x006A900A: no appearance record, or no cell in its row: a base of 0, the effects alone.
#[test]
fn get_effects_flags_0x00a64740_no_appearance_word_is_a_base_of_0() {
    let mut world = World::default();
    let c = flagged_creature(&mut world, vec![flagged(1, FLAG_DISABLE_ITEMS, false)]);
    assert_eq!(effects_flags(&world, None, c), FLAG_DISABLE_ITEMS);
    world.get_mut(c).unwrap().appearance = FLAGS_APPEARANCE + 1;
    assert_eq!(
        effects_flags(&world, Some(&DefaultFlags(FLAG_DISABLE_INPUT)), c),
        FLAG_DISABLE_ITEMS
    );
}

/// 0x00A64761 `OR`: a bit from the base or an effect is set; one from both is set once, not added.
#[test]
fn get_effects_flags_0x00a64740_ors_the_effects_onto_the_base() {
    let mut world = World::default();
    let c = flagged_creature(
        &mut world,
        vec![flagged(1, FLAG_DISABLE_COMBAT | FLAG_DISABLE_TALENTS, false)],
    );
    let base = DefaultFlags(FLAG_DISABLE_COMBAT | FLAG_DISABLE_SKILLS);
    assert_eq!(
        effects_flags(&world, Some(&base), c),
        FLAG_DISABLE_COMBAT | FLAG_DISABLE_TALENTS | FLAG_DISABLE_SKILLS
    );
}

/// `EffectList::GetEffectFlags` (0x00A646E0, `OR` at 0x00A64730): several effects' bits together, overlapping ones once.
#[test]
fn get_effects_flags_0x00a64740_ors_several_effects() {
    let mut world = World::default();
    let c = flagged_creature(
        &mut world,
        vec![
            flagged(1, FLAG_DISABLE_SPELLS, false),
            flagged(2, FLAG_DISABLE_SPELLS | FLAG_DISABLE_ITEMS, false),
            flagged(3, FLAG_DISABLE_INPUT, false),
        ],
    );
    assert_eq!(
        effects_flags(&world, None, c),
        FLAG_DISABLE_SPELLS | FLAG_DISABLE_ITEMS | FLAG_DISABLE_INPUT
    );
}

/// 0x00A64725: an effect whose invalid word (+0x48) is set adds nothing, though still listed; the base stays.
#[test]
fn get_effects_flags_0x00a64740_skips_an_invalid_effect() {
    let mut world = World::default();
    let c = flagged_creature(
        &mut world,
        vec![
            flagged(1, FLAG_DISABLE_COMBAT, true),
            flagged(2, FLAG_DISABLE_SKILLS, false),
        ],
    );
    assert_eq!(effects_flags(&world, None, c), FLAG_DISABLE_SKILLS);
    assert_eq!(
        effects_flags(&world, Some(&DefaultFlags(FLAG_DISABLE_INPUT)), c),
        FLAG_DISABLE_SKILLS | FLAG_DISABLE_INPUT
    );
}

/// `EffectList::GetEffectFlags` (0x00A646E0, 0 at 0x00A646E3): no effects, or only invalid ones, add nothing.
#[test]
fn get_effect_flags_0x00a646e0_empty_or_all_invalid_is_0() {
    let mut world = World::default();
    let c = flagged_creature(&mut world, vec![]);
    assert_eq!(effects_flags(&world, None, c), 0);
    world.get_mut(c).unwrap().effects = vec![
        flagged(1, FLAG_DISABLE_COMBAT, true),
        flagged(2, FLAG_DISABLE_SKILLS, true),
    ]
    .into();
    assert_eq!(effects_flags(&world, None, c), 0);
}

/// A holder that is no creature has a base of 0, whatever its appearance row holds: its valid effects' flags alone.
#[test]
fn get_effects_flags_0x00a64740_a_placeable_has_no_base() {
    let mut world = World::default();
    let module = world.module();
    let p = world.add(ObjectType::Placeable, "p", "p", module, Vec3::ZERO);
    let o = world.get_mut(p).unwrap();
    o.appearance = FLAGS_APPEARANCE;
    o.effects = vec![
        flagged(1, FLAG_DISABLE_TALENTS, false),
        flagged(2, FLAG_DISABLE_COMBAT, true),
    ]
    .into();
    assert_eq!(
        effects_flags(&world, Some(&DefaultFlags(FLAG_DISABLE_INPUT)), p),
        FLAG_DISABLE_TALENTS
    );
}

/// An object that is not there answers 0.
#[test]
fn get_effects_flags_0x00a64740_no_object_is_0() {
    let world = World::default();
    assert_eq!(
        effects_flags(&world, Some(&DefaultFlags(FLAG_DISABLE_INPUT)), OBJECT_INVALID),
        0
    );
}

/// The effect counter a save keeps is the id the next effect takes; a load puts it back, so new effects number on from the
/// restored ones (SavegameEffectStartingID 16626).
#[test]
fn the_effect_counter_is_kept_across_a_save() {
    let mut world = World::default();
    assert_eq!(effect_counter(&world), 1);
    let first = Functions::new(&mut world).new_effect(1014, 77).id;
    let second = Functions::new(&mut world).new_effect(1014, 77).id;
    assert_eq!((first, second), (1, 2));
    assert_eq!(effect_counter(&world), 3);
    let mut loaded = World::default();
    restore_effect_counter(&mut loaded, 3);
    assert_eq!(Functions::new(&mut loaded).new_effect(1014, 77).id, 3);
    // A save with no counter (0) numbers from 1.
    restore_effect_counter(&mut loaded, 0);
    assert_eq!(Functions::new(&mut loaded).new_effect(1014, 77).id, 1);
}

/// The revive branch of the health handler (0x006BC586): the hard clear of the commands (the static ExecuteEffect stays),
/// the dead time back to 0, the innate type-2 effects removed, the AI level raised; a held SimulateDeath skips the
/// OnRevive part (the AI level).
#[test]
fn a_revive_clears_commands_and_resets_the_dead_time() {
    use crate::game::commands::CommandData;
    let revive = |simulate: bool| {
        let mut world = World::default();
        let c = creature(&mut world, "");
        let o = world.get_mut(c).unwrap();
        o.current = Some(CommandData {
            kind: EXECUTE_EFFECT,
            is_static: true,
            ..CommandData::default()
        });
        o.commands.push_back(CommandData::default());
        o.creature.decay.dead_ms = 5000.0;
        o.effects = vec![
            held(2, DURATION_INNATE, 0, c, 1),
            held(2, DURATION_TEMPORARY, 0, c, 2),
            held(4, DURATION_INNATE, 0, c, 3),
        ]
        .into();
        if simulate {
            o.effects.push(held(TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0, c, 4));
        }
        o.state.insert("ai_level", 7);
        world.set_dead_for_test(c, true);
        Functions::new(&mut world).set_property(c, 7, crate::game::combat::CURRENT, 1.0);
        (world, c)
    };
    let (world, c) = revive(false);
    let o = world.get(c).unwrap();
    assert!(!world.creature_dead(c));
    assert!(o.current.as_ref().is_some_and(|c| c.is_static) && o.commands.is_empty());
    assert_eq!(o.creature.decay.dead_ms, 0.0);
    let ids: Vec<_> = o.effects.iter().filter(|e| !e.invalid).map(|e| e.id).collect();
    assert_eq!(ids, [2, 3]);
    assert_ne!(o.state["ai_level"], 7);
    let (world, c) = revive(true);
    assert_eq!(world.get(c).unwrap().state["ai_level"], 7);
}

/// The upkeep sum (0x007A1114, 0x007A09B2): float 0 of the held upkeep effects, handed to `AbilityUpkeepCost` after an apply
/// or a removal of one; a refused apply still counts its own.
#[test]
fn the_upkeep_cost_is_the_sum_of_the_held_upkeep_effects() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let upkeep = |id: i32, cost: f32| {
        let mut e = held(TYPE_UPKEEP, DURATION_PERMANENT, 0, c, id);
        e.floats = vec![cost];
        e
    };
    let cost = |w: &World| w.get(c).unwrap().creature.ability_upkeep_cost;
    Functions::new(&mut world).hold_effect(c, upkeep(1, -20.0));
    assert_eq!(cost(&world), -20.0);
    Functions::new(&mut world).hold_effect(c, upkeep(2, -30.0));
    assert_eq!(cost(&world), -50.0);
    // Another type changes nothing.
    Functions::new(&mut world).hold_effect(c, held(1014, DURATION_PERMANENT, 0, c, 3));
    assert_eq!(cost(&world), -50.0);
    Functions::new(&mut world).remove_effect(c, 1);
    assert_eq!(cost(&world), -30.0);
    // The removal's sum (0x007A09B2) leaves out the removed effect's id alone and tests no validity, and the first ended
    // effect is listed until the holder's update: after that update the second removal's sum is over nothing.
    expire(&mut world);
    Functions::new(&mut world).remove_effect(c, 2);
    assert_eq!(cost(&world), 0.0);
}

/// A trap's or ballista's bolt (prj_base DynamicCollisions) strikes a creature it passes through though no static shape stops it,
/// once, and not one beside its path (`CProjectile::SweepCollision` 0x007E8C10, part 2): the impact event names it.
#[test]
fn a_trap_bolt_hurts_a_creature_it_passes_through_without_a_static_hit() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.hero();
    world.get_mut(hero).unwrap().area = area;
    world.get_mut(hero).unwrap().position = Vec3::new(100.0, 100.0, 0.0);
    let trap = world.add(ObjectType::Placeable, "trap", "t", area, Vec3::ZERO);
    let in_way = world.add(ObjectType::Creature, "w", "w", area, Vec3::new(0.0, 10.0, 0.0));
    let aside = world.add(ObjectType::Creature, "s", "s", area, Vec3::new(5.0, 10.0, 0.0));
    let mut f = Functions::new(&mut world);
    f.data = Some(&Projectiles);
    f.fire_projectile(7, Vec3::ZERO, Vec3::new(0.0, 20.0, 0.0), OBJECT_INVALID, 0, false, trap);
    let asked = std::cell::RefCell::new(Vec::new());
    while world.now < 3.0 {
        world.now += 0.05;
        let mut objects = creature_shapes(&asked);
        crate::game::effects::projectiles::fly_projectiles(&mut world, &mut |_, _, _| None, &mut objects);
    }
    let mut struck = Vec::new();
    while let Some(q) = world.next_due() {
        // The landing's object 1 is the record's target, -1 (0x007E88A8), not one struck.
        struck.extend(q.event.objects.iter().skip(1).copied().filter(|&o| o != OBJECT_INVALID));
    }
    assert_eq!(struck, [in_way], "{aside} stands beside the path");
}

/// The sweep's dynamic part drops the object at +0x4C0 (the projectile's target) from the ids it found, as the static part
/// ignores it (`CProjectile::SweepCollision` 0x007E8C10, `VectorRemoveValue` at 0x007E8FE4): a bolt fired at a creature it
/// passes through does not strike it on the way, only on arrival.
#[test]
fn sweep_collision_drops_the_projectiles_own_target_from_the_creatures_it_passes() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.hero();
    world.get_mut(hero).unwrap().area = area;
    world.get_mut(hero).unwrap().position = Vec3::new(100.0, 100.0, 0.0);
    let trap = world.add(ObjectType::Placeable, "trap", "t", area, Vec3::ZERO);
    let target = world.add(ObjectType::Creature, "w", "w", area, Vec3::new(0.0, 10.0, 0.0));
    let mut f = Functions::new(&mut world);
    f.data = Some(&Projectiles);
    f.fire_projectile(7, Vec3::ZERO, Vec3::new(0.0, 20.0, 0.0), target, 0, false, trap);
    let asked = std::cell::RefCell::new(Vec::new());
    world.now += 0.05;
    let mut objects = creature_shapes(&asked);
    crate::game::effects::projectiles::fly_projectiles(&mut world, &mut |_, _, _| None, &mut objects);
    while world.now < 1.5 {
        world.now += 0.05;
        let mut objects = creature_shapes(&asked);
        crate::game::effects::projectiles::fly_projectiles(&mut world, &mut |_, _, _| None, &mut objects);
    }
    while let Some(q) = world.next_due() {
        assert!(!q.event.objects.iter().skip(1).any(|&o| o == target), "{:?}", q.event);
    }
}

/// A sync effect refused for its partner's distance ends the partner's effects of its ability and creator, not the creator's
/// (`EffectsManager::ApplyEffect` 0x007A0E30 at 0x007A1096, the object of `SyncPartner`): the spider's OVERWHELMING too far
/// from its prey takes the prey's OVERWHELMED off.
#[test]
fn a_sync_effect_refused_for_distance_ends_its_partners_effect_of_the_ability() {
    let mut world = World::default();
    let spider = creature(&mut world, "keeper");
    let hero = creature(&mut world, "keeper");
    world.get_mut(hero).unwrap().position = Vec3::new(0.0, 2.0, 0.0);
    apply_sync(&mut world, spider, hero, 1042, hero, DURATION_PERMANENT);
    assert!(world.get(hero).unwrap().effects.iter().any(|e| e.kind == 1042));
    world.get_mut(hero).unwrap().position = Vec3::new(0.0, 3.2, 0.0);
    apply_sync(&mut world, spider, spider, 1043, hero, DURATION_TEMPORARY);
    assert!(effect_on(&world, hero).is_empty());
    // The refused OVERWHELMING does not hold: listed invalid until the spider's next age.
    assert!(world.get(spider).unwrap().effects.iter().all(|e| e.invalid));
}

/// `Functions::remove_effect` (`EndEffect` 0x007A0A90) on the holder's effect `id`, the handler scripts on: what they printed.
fn remove_logged(world: &mut World, holder: u32, id: i32) -> Vec<String> {
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    functions.remove_effect(holder, id);
    functions.log
}

/// A listed effect of `kind` whose visual is made (engine int 2 above 0, the handle +0x74 not -1).
fn listed_with_visual(kind: i32, creator: u32, id: i32) -> EffectData {
    let mut e = held(kind, DURATION_PERMANENT, 0, creator, id);
    e.engine.ints = vec![0, 0, 7];
    e
}

/// `InitHandlerTables` (0x007A1820) leaves entries 0 and 3 zero (0x007A1840..0x007A1859) and has 12 entries (0x30 bytes): a
/// type 3 or a scripted type has no handler, so its apply raises APPLY_EFFECT and its removal REMOVE_EFFECT.
#[test]
fn init_handler_tables_0x007a1820_types_3_and_above_11_raise_their_events() {
    for kind in [3, 1015] {
        let mut world = World::default();
        let c = creature(&mut world, "keeper");
        let log = hold_logged(&mut world, c, held(kind, DURATION_PERMANENT, 0, c, 1), None);
        assert_eq!(log.first(), Some(&EVENT_APPLY.to_string()), "type {kind}");
        let log = remove_logged(&mut world, c, 1);
        assert_eq!(log.first(), Some(&EVENT_REMOVE.to_string()), "type {kind}");
    }
}

/// Types 1, 2 and 4..11 have both an apply and a remove handler (0x007A185D..0x007A190C): neither event is raised for them.
/// The death (7) is left out, its own handler raising both itself (0x007A1371, 0x007A1410); the area of effect (5) makes an
/// area, tested at its handler.
#[test]
fn init_handler_tables_0x007a1820_handled_types_raise_no_event() {
    for kind in [1, 2, 4, 6, 8, 9, 10, 11] {
        let mut world = World::default();
        let c = creature(&mut world, "keeper");
        let log = hold_logged(&mut world, c, held(kind, DURATION_TEMPORARY, 0, c, 1), None);
        assert!(log.is_empty(), "type {kind} applied: {log:?}");
        let log = remove_logged(&mut world, c, 1);
        assert!(log.is_empty(), "type {kind} removed: {log:?}");
        assert!(effect_on(&world, c).is_empty(), "type {kind}");
    }
}

/// Type 1's apply is `ReturnZero` (0x007A185D) and its remove `ReturnTrue` (0x007A1867): the effect holds, valid, with
/// nothing done (no visual, no command), and is removed with nothing done.
#[test]
fn init_handler_tables_0x007a1820_type_1_is_held_and_removed_with_nothing_done() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    world.applied_visuals.clear();
    hold_logged(&mut world, c, held(1, DURATION_PERMANENT, 0, c, 1), None);
    let o = world.get(c).unwrap();
    assert!(!o.effects[0].invalid);
    assert!(o.current.is_none() && o.commands.is_empty());
    assert!(world.applied_visuals.is_empty());
    remove_logged(&mut world, c, 1);
    assert!(effect_on(&world, c).is_empty());
    assert!(world.pictures.stops.is_empty());
}

/// The remove handlers of types 2 (0x007A0200, a jump to 0x007A0150, stored at 0x007A187A) and 4 (0x007A0150, at 0x007A188D)
/// stop the visual: removed and kept (`RemoveAllEffects` 0x007A1710, keep byte on), the visual is stopped at once and the
/// effect stays listed and valid.
#[test]
fn init_handler_tables_0x007a1820_types_2_and_4_stop_their_visual_when_kept() {
    for kind in [2, TYPE_VISUAL_EFFECT] {
        let mut world = World::default();
        let c = creature(&mut world, "");
        world.get_mut(c).unwrap().effects.push(listed_with_visual(kind, c, 1));
        Functions::new(&mut world).remove_all_effects_keep(c);
        assert_eq!(world.pictures.stops, [(c, 1, true)], "type {kind}");
        let e = &world.get(c).unwrap().effects[0];
        assert!(e.visual_stopped && !e.invalid, "type {kind}");
    }
}

/// The area of effect's remover (`RemoveAreaOfEffect` 0x007A0520, stored at 0x007A18A0, CALL 0x007A0150 at 0x007A0598) and the
/// paralysis's (`RemoveParalyze` 0x007A05F0, stored at 0x007A18D9, CALL at 0x007A05FA) stop the visual as well, kept or not.
#[test]
fn init_handler_tables_0x007a1820_area_of_effect_and_paralysis_stop_their_visual_when_kept() {
    for kind in [TYPE_AOE, TYPE_PARALYZE] {
        let mut world = World::default();
        let c = creature(&mut world, "");
        world.get_mut(c).unwrap().effects.push(listed_with_visual(kind, c, 1));
        Functions::new(&mut world).remove_all_effects_keep(c);
        assert_eq!(world.pictures.stops, [(c, 1, true)], "type {kind}");
        let e = &world.get(c).unwrap().effects[0];
        assert!(e.visual_stopped && !e.invalid, "type {kind}");
    }
}

/// Type 6's remover is `ReturnTrue` (0x007A18B3), and 9, 10 and 11's only recompute the numbers (0x007A0690, 0x0079FA30): kept,
/// none of them stops anything, whatever engine int 2 holds.
#[test]
fn init_handler_tables_0x007a1820_shake_movement_and_alpha_stop_no_visual() {
    for kind in [6, 9, 10, 11] {
        let mut world = World::default();
        let c = creature(&mut world, "");
        world.get_mut(c).unwrap().effects.push(listed_with_visual(kind, c, 1));
        Functions::new(&mut world).remove_all_effects_keep(c);
        assert!(world.pictures.stops.is_empty(), "type {kind}");
        assert!(!world.get(c).unwrap().effects[0].visual_stopped, "type {kind}");
    }
}

/// Type 7's entries are the death's own handlers (`ApplyDeathEffectHandler` 0x007A12E0 stored at 0x007A18BC,
/// `RemoveDeathEffectHandler` 0x007A1410 at 0x007A18C6), the one handled type whose events are raised: its apply raises
/// APPLY_EFFECT and its removal REMOVE_EFFECT, from the handler.
#[test]
fn init_handler_tables_0x007a1820_the_deaths_handlers_raise_both_events() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let log = hold_logged(&mut world, c, held(TYPE_DEATH, DURATION_PERMANENT, 0, c, 1), None);
    assert_eq!(log.first(), Some(&EVENT_APPLY.to_string()), "{log:?}");
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    world
        .get_mut(c)
        .unwrap()
        .effects
        .push(held(TYPE_DEATH, DURATION_DEATH, 0, c, 1));
    let log = remove_logged(&mut world, c, 1);
    assert_eq!(log.first(), Some(&EVENT_REMOVE.to_string()), "{log:?}");
}

/// Types 9 and 11 share `ApplyMovementRate` (0x007A0610, stored at 0x007A18E7 and 0x007A18F7) and `RemoveMovementRate`
/// (0x007A0690, at 0x007A18F2 and 0x007A18FD): the rate is the product of the engine floats 1 over both types, and the removal
/// of either recomputes it without that one.
#[test]
fn init_handler_tables_0x007a1820_movement_rate_types_share_one_product() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let rate = |id: i32, kind: i32, f: f32| {
        let mut e = held(kind, DURATION_PERMANENT, 0, c, id);
        e.engine.floats = vec![0.0, f];
        e
    };
    Functions::new(&mut world).hold_effect(c, rate(1, 9, 0.5));
    Functions::new(&mut world).hold_effect(c, rate(2, 11, 0.25));
    assert_eq!(world.get(c).unwrap().creature.speed_multiplier, Some(0.125));
    Functions::new(&mut world).remove_effect(c, 1);
    assert_eq!(world.get(c).unwrap().creature.speed_multiplier, Some(0.25));
}

/// `EffectsManager::AddEffect` (0x007A1920): a death-duration effect (6, 0x007A1978) given to a holder that lists a valid one
/// (`CollectMatchingEffects` 0x00A64950 at 0x007A19A3 found one) is not applied: no APPLY_EFFECT, marked invalid (0x007A19F0),
/// and listed all the same (0x007A19FA).
#[test]
fn add_effect_0x007a1920_a_second_death_duration_effect_is_refused_and_listed() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    world
        .get_mut(c)
        .unwrap()
        .effects
        .push(held(1014, DURATION_DEATH, 0, c, 1));
    let log = hold_logged(&mut world, c, held(1015, DURATION_DEATH, 0, c, 2), None);
    assert!(log.is_empty(), "{log:?}");
    let listed: Vec<(i32, bool)> = world
        .get(c)
        .unwrap()
        .effects
        .iter()
        .map(|e| (e.id, e.invalid))
        .collect();
    assert_eq!(listed, [(1, false), (2, true)]);
}

/// The death check reads the duration the caller gave (+0x28 at 0x007A1975): an effect of another duration is applied though
/// the holder lists a valid death effect.
#[test]
fn add_effect_0x007a1920_another_duration_is_applied_beside_a_death_effect() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    world
        .get_mut(c)
        .unwrap()
        .effects
        .push(held(1014, DURATION_DEATH, 0, c, 1));
    let log = hold_logged(&mut world, c, held(1015, DURATION_PERMANENT, 0, c, 2), None);
    assert_eq!(log.first(), Some(&EVENT_APPLY.to_string()));
    assert!(!world.get(c).unwrap().effects[1].invalid);
}

/// Every effect given is listed (`EffectList::AddEffect` 0x00A64900 at 0x007A19FA), but one invalid as it is listed is not made
/// the top animation effect (0x00A6492B); a valid one of the same priority is.
#[test]
fn add_effect_0x007a1920_an_effect_listed_invalid_is_not_made_the_top() {
    let shown = |c: u32, id: i32, invalid: bool| EffectData {
        priority: 50,
        animation: 1,
        invalid,
        ..held(1014, DURATION_PERMANENT, 0, c, id)
    };
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_logged(&mut world, c, shown(c, 1, true), None);
    let o = world.get(c).unwrap();
    assert_eq!(o.effects.len(), 1);
    assert!(super::animation::top_animation_effect(o).is_none());
    hold_logged(&mut world, c, shown(c, 2, false), None);
    let o = world.get(c).unwrap();
    assert_eq!(super::animation::top_animation_effect(o).map(|e| e.id), Some(2));
}

/// After the listing the holder's slot 0x34 runs (0x007A1A06, `CCCreature::MarkEffectsDirty` 0x0069EB30), for an effect the
/// script refused and one refused as a second death too.
#[test]
fn add_effect_0x007a1920_marks_the_holders_effects_dirty_for_a_refused_effect_too() {
    let mut world = World::default();
    let rejecter = creature(&mut world, "rejecter");
    world.get_mut(rejecter).unwrap().creature.timers.effects_dirty = false;
    hold_logged(
        &mut world,
        rejecter,
        held(1014, DURATION_PERMANENT, 0, rejecter, 1),
        None,
    );
    assert!(world.get(rejecter).unwrap().effects[0].invalid);
    assert!(world.get(rejecter).unwrap().creature.timers.effects_dirty);
    let dead = creature(&mut world, "keeper");
    world
        .get_mut(dead)
        .unwrap()
        .effects
        .push(held(1014, DURATION_DEATH, 0, dead, 2));
    world.get_mut(dead).unwrap().creature.timers.effects_dirty = false;
    hold_logged(&mut world, dead, held(1015, DURATION_DEATH, 0, dead, 3), None);
    assert!(world.get(dead).unwrap().creature.timers.effects_dirty);
}

/// `EffectsManager::AddEffect`'s apply of one effect, the handler scripts on and `data` given: what the scripts printed.
fn hold_logged(
    world: &mut World,
    target: u32,
    e: EffectData,
    data: Option<&dyn crate::world::game::Data>,
) -> Vec<String> {
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    functions.data = data;
    functions.hold_effect(target, e);
    functions.log
}

/// `ApplyAllEffects` over a holder with the events byte given, the handler scripts on: what they printed.
fn apply_all_logged(world: &mut World, holder: u32, events: bool) -> Vec<String> {
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    super::apply_all_effects(&mut functions, holder, events);
    functions.log
}

/// Whether an ExecuteEffect (the holder's slot 0x1C, `QueueExecuteEffect` 0x00695F20) is current or queued on the object.
fn execute_effect_queued(world: &World, o: u32) -> bool {
    let o = world.get(o).unwrap();
    o.current
        .iter()
        .chain(o.commands.iter())
        .any(|c| c.kind == EXECUTE_EFFECT)
}

/// effects.gda's CameraFollow, set on rows 1014 and 10.
struct FollowRows;

impl crate::world::game::Data for FollowRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 136 && column == "CameraFollow" && matches!(row, 1014 | 10)).then_some(1)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `EffectsManager::ApplyEffect` (0x007A0E30) at 0x007A0E74..0x007A0E85: an effect of type 0 is marked invalid
/// (`SetInvalidWord(1)` at 0x007A0E80) and answers 3. No APPLY_EFFECT is raised, and nothing is queued even under the death
/// duration whose priority (999) would queue any other effect's ExecuteEffect.
#[test]
fn apply_effect_0x007a0e30_type_0_is_marked_invalid_and_applied_in_no_part() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let log = hold_logged(&mut world, c, held(0, DURATION_DEATH, 0, c, 1), None);
    assert!(log.is_empty(), "{log:?}");
    assert!(world.get(c).unwrap().effects[0].invalid);
    assert!(!execute_effect_queued(&world, c));
}

/// 0x007A0E6F: an effect already invalid goes straight to the answer 3 (0x007A0E85): no APPLY_EFFECT, no ExecuteEffect.
#[test]
fn apply_effect_0x007a0e30_an_invalid_effect_is_applied_in_no_part() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let e = EffectData {
        invalid: true,
        ..held(1014, DURATION_DEATH, 0, c, 1)
    };
    let log = hold_logged(&mut world, c, e, None);
    assert!(log.is_empty(), "{log:?}");
    assert!(world.get(c).unwrap().effects[0].invalid);
    assert!(!execute_effect_queued(&world, c));
}

/// A row with CameraFollow (`CRules::GetBool` at 0x007A0EAA) puts the holder's id on the explore camera's follow list
/// (`SetObjectFollowed(id, true)` at 0x007A0ED7) and sets the effect's flag 3 (0x007A0EE3), before the handler dispatch, so a
/// type with a handler (alpha, 10) does it too. The removal of the effect with flag 3 takes every entry of the holder off
/// (0x007A0928).
#[test]
fn apply_effect_0x007a0e30_camera_follow_puts_the_holder_on_the_follow_list() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_logged(
        &mut world,
        c,
        held(1014, DURATION_PERMANENT, 0, c, 1),
        Some(&FollowRows),
    );
    assert_eq!(world.interface.camera_followed, [c]);
    assert_eq!(world.get(c).unwrap().effects[0].marks.get(3), Some(&1));
    hold_logged(&mut world, c, held(10, DURATION_PERMANENT, 0, c, 2), Some(&FollowRows));
    assert_eq!(world.interface.camera_followed, [c, c]);
    assert_eq!(world.get(c).unwrap().effects[1].marks.get(3), Some(&1));
    Functions::new(&mut world).remove_effect(c, 1);
    assert!(world.interface.camera_followed.is_empty());
}

/// `CameraControllerBase::SetObjectFollowed` (0x007EED00) with follow set: `push_back` (CALL 0x00698C30 at 0x007EED0F), the
/// id after those already on the list.
#[test]
fn set_object_followed_0x007eed00_puts_the_id_at_the_lists_end() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let other = creature(&mut world, "keeper");
    world.interface.camera_followed.push(other);
    hold_logged(
        &mut world,
        c,
        held(1014, DURATION_PERMANENT, 0, c, 1),
        Some(&FollowRows),
    );
    assert_eq!(world.interface.camera_followed, [other, c]);
}

/// `push_back` makes no check (0x007EED0F): an id followed twice is listed twice.
#[test]
fn set_object_followed_0x007eed00_lists_an_id_followed_twice_twice() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_logged(
        &mut world,
        c,
        held(1014, DURATION_PERMANENT, 0, c, 1),
        Some(&FollowRows),
    );
    hold_logged(
        &mut world,
        c,
        held(1014, DURATION_PERMANENT, 0, c, 2),
        Some(&FollowRows),
    );
    assert_eq!(world.interface.camera_followed, [c, c]);
}

/// With follow clear, `ListRemoveValue` (CALL 0x00745230 at 0x007EED1C, `std::list::remove`) takes every copy of the id
/// off; the other ids stay, in their order.
#[test]
fn set_object_followed_0x007eed00_unfollowing_takes_every_copy_off() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let (a, b) = (creature(&mut world, "keeper"), creature(&mut world, "keeper"));
    hold_logged(
        &mut world,
        c,
        held(1014, DURATION_PERMANENT, 0, c, 1),
        Some(&FollowRows),
    );
    world.interface.camera_followed = vec![a, c, b, c];
    Functions::new(&mut world).remove_effect(c, 1);
    assert_eq!(world.interface.camera_followed, [a, b]);
}

/// With follow clear, a list without the id, or empty (0x00745234 skips it), is left as it is.
#[test]
fn set_object_followed_0x007eed00_unfollowing_an_id_not_listed_changes_nothing() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let other = creature(&mut world, "keeper");
    hold_logged(
        &mut world,
        c,
        held(1014, DURATION_PERMANENT, 0, c, 1),
        Some(&FollowRows),
    );
    hold_logged(
        &mut world,
        c,
        held(1014, DURATION_PERMANENT, 0, c, 2),
        Some(&FollowRows),
    );
    world.interface.camera_followed = vec![other];
    Functions::new(&mut world).remove_effect(c, 1);
    assert_eq!(world.interface.camera_followed, [other]);
    world.interface.camera_followed.clear();
    Functions::new(&mut world).remove_effect(c, 2);
    assert!(world.interface.camera_followed.is_empty());
}

/// A row without CameraFollow (the JZ at 0x007A0EB8): the holder is not followed and flag 3 stays clear.
#[test]
fn apply_effect_0x007a0e30_without_camera_follow_the_holder_is_not_followed() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_logged(
        &mut world,
        c,
        held(1015, DURATION_PERMANENT, 0, c, 1),
        Some(&FollowRows),
    );
    hold_logged(&mut world, c, held(1014, DURATION_PERMANENT, 0, c, 2), None);
    assert!(world.interface.camera_followed.is_empty());
    assert!(world.get(c).unwrap().effects.iter().all(|e| e.marks.get(3) != Some(&1)));
}

/// A type with a handler (1, 2, 4..11) answers the handler's result at once (CALL EDX at 0x007A0F18, JMP 0x007A12C0): an
/// alpha effect under the death duration (priority 999) raises no APPLY_EFFECT and queues no ExecuteEffect, as it does not
/// reach the slot 0x1C call at 0x007A129E; it still holds.
#[test]
fn apply_effect_0x007a0e30_a_handled_type_is_applied_by_its_handler_alone() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let log = hold_logged(&mut world, c, held(10, DURATION_DEATH, 0, c, 1), None);
    assert!(log.is_empty(), "{log:?}");
    assert!(!execute_effect_queued(&world, c));
    assert!(!world.get(c).unwrap().effects[0].invalid);
}

/// Within the ability's Distance and a metre (3.0 m against 2.1 + 1.0, the compare at 0x007A1089), and not outranked, a sync
/// effect is not refused: its APPLY_EFFECT is raised (0x007A110F) and it holds.
#[test]
fn apply_effect_0x007a0e30_a_sync_effect_within_distance_and_a_metre_is_applied() {
    let mut world = World::default();
    let spider = creature(&mut world, "keeper");
    let hero = creature(&mut world, "keeper");
    world.get_mut(hero).unwrap().position = Vec3::new(0.0, 3.0, 0.0);
    let log = apply_sync(&mut world, spider, hero, 1042, hero, DURATION_PERMANENT);
    assert_eq!(log.first(), Some(&EVENT_APPLY.to_string()), "{log:?}");
    assert!(
        world
            .get(hero)
            .unwrap()
            .effects
            .iter()
            .any(|e| e.kind == 1042 && !e.invalid)
    );
}

/// `RaiseApplyEffect` (0x007A110F) is called for a valid effect of a type without a handler whatever the events byte, and
/// runs the script only while it is on (0x0079FEB2): applied again with the events off, no APPLY_EFFECT; with them on, one.
#[test]
fn apply_effect_0x007a0e30_raises_apply_effect_only_while_the_events_are_on() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let log = hold_logged(&mut world, c, held(1014, DURATION_PERMANENT, 0, c, 1), None);
    assert_eq!(log.first(), Some(&EVENT_APPLY.to_string()));
    assert!(apply_all_logged(&mut world, c, false).is_empty());
    assert_eq!(
        apply_all_logged(&mut world, c, true).first(),
        Some(&EVENT_APPLY.to_string())
    );
    assert!(!world.get(c).unwrap().effects[0].invalid);
}

/// The upkeep sum after the raise (0x007A1114..0x007A11C9): the effect's own float 0 plus every listed upkeep effect's under
/// another id, handed to the holder's slot 0x80. The script's refusal is not tested again first, so a refused effect counts;
/// with the events off it is summed too, and an effect listed under its own id is not counted twice (0x007A119C).
#[test]
fn apply_effect_0x007a0e30_sums_the_upkeep_whether_refused_or_quiet() {
    let upkeep = |c: u32, id: i32, cost: f32| EffectData {
        floats: vec![cost],
        ..held(TYPE_UPKEEP, DURATION_PERMANENT, 0, c, id)
    };
    let mut world = World::default();
    let rejecter = creature(&mut world, "rejecter");
    world
        .get_mut(rejecter)
        .unwrap()
        .effects
        .push(upkeep(rejecter, 2, -30.0));
    hold_logged(&mut world, rejecter, upkeep(rejecter, 1, -20.0), None);
    let o = world.get(rejecter).unwrap();
    assert!(o.effects.iter().find(|e| e.id == 1).unwrap().invalid);
    assert_eq!(o.creature.ability_upkeep_cost, -50.0);
    let quiet = creature(&mut world, "keeper");
    world.get_mut(quiet).unwrap().effects.push(upkeep(quiet, 3, -20.0));
    apply_all_logged(&mut world, quiet, false);
    assert_eq!(world.get(quiet).unwrap().creature.ability_upkeep_cost, -20.0);
}

/// A sync-refused upkeep effect never reaches the raise or the sum (both gated on +0x48 at 0x007A1103): the holder's upkeep
/// cost is left as it was.
#[test]
fn apply_effect_0x007a0e30_a_sync_refused_upkeep_effect_leaves_the_upkeep_cost() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    // The holder shows an effect stronger (50) than the sync upkeep effect's priority (10).
    world.get_mut(c).unwrap().effects.push(EffectData {
        priority: 50,
        animation: 1,
        ..held(1014, DURATION_PERMANENT, 0, c, 1)
    });
    world.get_mut(c).unwrap().creature.ability_upkeep_cost = 7.0;
    let e = EffectData {
        priority: 10,
        animation: 5,
        floats: vec![-20.0],
        ..held(TYPE_UPKEEP, DURATION_PERMANENT, 90133, c, 2)
    };
    let log = hold_logged(&mut world, c, e, Some(&SyncRows));
    assert!(log.iter().all(|l| l != &EVENT_APPLY.to_string()), "{log:?}");
    let o = world.get(c).unwrap();
    assert!(o.effects.iter().find(|e| e.id == 2).unwrap().invalid);
    assert_eq!(o.creature.ability_upkeep_cost, 7.0);
}

/// A valid effect of a type without a handler goes to the holder's slot 0x1C (0x007A129E), which queues its ExecuteEffect;
/// one its script left invalid answers 3 at 0x007A1264 and is not queued.
#[test]
fn apply_effect_0x007a0e30_queues_a_valid_effect_and_not_one_its_script_refused() {
    let shown = |c: u32| EffectData {
        priority: 50,
        animation: 148,
        ..held(1014, DURATION_PERMANENT, 0, c, 1)
    };
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    hold_logged(&mut world, keeper, shown(keeper), None);
    assert!(execute_effect_queued(&world, keeper));
    let rejecter = creature(&mut world, "rejecter");
    hold_logged(&mut world, rejecter, shown(rejecter), None);
    assert!(world.get(rejecter).unwrap().effects[0].invalid);
    assert!(!execute_effect_queued(&world, rejecter));
}

/// A listed sync effect that is its holder's top effect, applied again (`ApplyAllEffects`), is compared with itself: the top's
/// priority is not below its own (`JL` at 0x007A0F67 not taken), so it is marked invalid (0x007A0F6D), its creator's effects of
/// the ability by that creator are removed (0x007A0FCC) and no APPLY_EFFECT is raised.
#[test]
fn apply_effect_0x007a0e30_a_listed_top_sync_effect_applied_again_outranks_itself() {
    let mut world = World::default();
    let spider = creature(&mut world, "keeper");
    let hero = creature(&mut world, "keeper");
    world.get_mut(spider).unwrap().effects.push(EffectData {
        priority: 10,
        animation: 2019,
        ..held(1043, DURATION_PERMANENT, 90133, spider, 2)
    });
    world.get_mut(hero).unwrap().effects.push(EffectData {
        priority: 10,
        animation: 2055,
        ..held(1042, DURATION_PERMANENT, 90133, spider, 1)
    });
    let mut scripts = table();
    let mut functions = Functions::new(&mut world);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&SyncRows);
    super::apply_all_effects(&mut functions, hero, true);
    let log = functions.log;
    assert!(log.iter().all(|l| l != &EVENT_APPLY.to_string()), "{log:?}");
    assert!(world.get(hero).unwrap().effects[0].invalid);
    assert!(effect_on(&world, spider).iter().all(|e| e.kind != 1043));
}

/// A TEMPORARY effect's clip lengthens it unless the clip loops, which the clip node's own flag in the creature's tree says
/// before the table's `Type` bit (`CCObject::IsAnimationLooping` 0x00695390).
#[test]
fn a_temporary_effect_is_lengthened_by_its_clip_unless_the_clips_own_node_loops() {
    struct Looping;
    impl crate::world::game::Data for Looping {
        fn m2da_int(&self, table: i32, column: &str, row: i32, f: &str) -> Option<i32> {
            OverwhelmRows.m2da_int(table, column, row, f)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == 0 && column == "AnimName").then(|| format!("anim{row}"))
        }
        fn animation_length(&self, a: i32, g: i32, row: i32) -> Option<f32> {
            OverwhelmRows.animation_length(a, g, row)
        }
        fn clip_loops(&self, _: i32, _: i32, _: i32) -> crate::animation::ClipNodeLoops {
            Some(Some(true))
        }
    }
    let mut world = World::default();
    let caster = creature(&mut world, "keeper");
    apply_with_data(
        &mut world,
        caster,
        caster,
        OVERWHELMING,
        DURATION_TEMPORARY,
        2.0,
        Some(&OverwhelmRows),
    );
    let lengthened = world.get(caster).unwrap().effects[0].duration;
    world.get_mut(caster).unwrap().effects.clear();
    apply_with_data(
        &mut world,
        caster,
        caster,
        OVERWHELMING,
        DURATION_TEMPORARY,
        2.0,
        Some(&Looping),
    );
    let kept = world.get(caster).unwrap().effects[0].duration;
    assert!(lengthened > kept && (kept - 2.0).abs() < 1e-5, "{lengthened} {kept}");
}

/// The manager's screen-shake handler answers 1 for an effect that is not temporary, which marks it invalid though the manager
/// lists it all the same (0x007A0E30's handler exit, `ApplyCameraShake`; `AddEffect` 0x007A1920).
#[test]
fn a_screen_shake_not_temporary_is_listed_invalid() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    apply_with_data(&mut world, c, c, 6, DURATION_PERMANENT, 0.0, None);
    apply_with_data(&mut world, c, c, 6, DURATION_TEMPORARY, 1.0, None);
    let held: Vec<bool> = world.get(c).unwrap().effects.iter().map(|e| e.invalid).collect();
    assert_eq!(held, [true, false]);
}

/// A real death runs the holder's death hook too (slot 0x78 from the health handler, `SEffectsHolder_OnDeath` 0x006B3620): its
/// look-at back to neutral and its movement stopped are the host's, from the notice.
#[test]
fn a_real_death_notifies_the_holders_death_hook() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    Functions::new(&mut world).drop_dying_health(c);
    assert!(world.creature_dead(c));
    assert_eq!(world.death_notices, [c]);
}

/// A SimulateDeath tells the holder's death hook once, while no simulated death is held (0x007A0E30: `HasSimulateDeath` and
/// `HasTopDeathEffect` both false), so a creature playing dead is not hard-stopped again by a second one.
#[test]
fn a_simulated_death_notifies_the_holders_death_hook_once() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    apply_with_data(&mut world, c, c, TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0.0, None);
    apply_with_data(&mut world, c, c, TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0.0, None);
    assert_eq!(world.death_notices, [c]);
}

/// `CGameEffect::ReadEffectRow` 0x00A650C0 (`JL` at 0x00A650E2, CALL at 0x00A6533E): a new effect of a type of 12 and up has its row's Priority,
/// Animation and Flags; a native type (0 to 11) none of them, its handler setting what it sets (the paralysis's 0xFF and 998).
#[test]
fn read_effect_row_0x00a650c0_reads_the_row_only_for_a_scripted_type() {
    struct Row;
    impl crate::world::game::Data for Row {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 136)
                .then_some(match column {
                    "Priority" => 7,
                    "Animation" => 8,
                    "Flags" => 9,
                    _ => 0,
                })
                .filter(|_| row != 0)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }
    let mut world = World::default();
    let mut f = Functions::new(&mut world);
    f.data = Some(&Row);
    let native = f.new_effect(9, 0);
    assert_eq!((native.priority, native.animation, native.flags), (0, 0, 0));
    let scripted = f.new_effect(1500, 0);
    assert_eq!((scripted.priority, scripted.animation, scripted.flags), (7, 8, 9));
    assert_eq!(animation_priority(&native), 0);
    assert_eq!(animation_priority(&scripted), 7);
}

/// A hero falling stays selected and controlled until the DEATH event is raised, when the party's Deselect passes control on
/// (sub-action 51 after its event, 0x007AAC10 -> `CCParty::Deselect` 0x00639DB0), and the corpse's physics body is let go then
/// (`DestroyPhysicsController`), not before.
#[test]
fn a_selected_hero_stays_selected_until_the_death_event_is_raised() {
    use crate::game::combat::tests::call;
    let mut world = World::default();
    let hero = world.hero();
    world.party_state.selection.clear();
    crate::game::party::membership::join_new_game(&mut world);
    let friend = world.add(ObjectType::Creature, "friend", "", world.module(), Vec3::ZERO);
    call(
        &mut world,
        hero,
        706,
        &[
            Value::Object(friend),
            Value::Int(crate::game::party::membership::ACTIVE),
        ],
    );
    assert_eq!(crate::game::party::selection::selection(&world), [hero]);
    let mut functions = Functions::new(&mut world);
    functions.apply_death_effect(hero);
    world.now += 0.5;
    expire(&mut world);
    assert!(world.is_dead(hero));
    assert_eq!(
        crate::game::party::selection::selection(&world),
        [hero],
        "still selected through the fall"
    );
    assert!(world.physics_released.is_empty());
    world.now += DEATH_DELAY;
    expire(&mut world);
    assert_eq!(crate::game::party::selection::selection(&world), [friend]);
    assert_eq!(world.physics_released, [hero]);
}

/// A movement rate effect sets its holder's speed multiplier to the product of the valid movement rate (9) and debuff (11)
/// effects' multipliers, and taking one off recomputes it without that one (`ApplyMovementRate` 0x007A0610,
/// `RemoveMovementRate` 0x007A0690, `GetEffectFloatProduct` 0x0079F910): a haste and a slow cancel, and none left is 1.0.
#[test]
fn movement_rate_effects_multiply_into_the_speed_multiplier() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let rate = |kind: i32, id: i32, factor: f32| {
        let mut e = held(kind, DURATION_PERMANENT, 0, c, id);
        e.engine.floats = vec![0.0, factor];
        e
    };
    let speed = |w: &World| w.get(c).unwrap().creature.speed_multiplier;
    Functions::new(&mut world).hold_effect(c, rate(9, 1, 1.5));
    assert_eq!(speed(&world), Some(1.5));
    Functions::new(&mut world).hold_effect(c, rate(11, 2, 0.5));
    assert_eq!(speed(&world), Some(0.75));
    Functions::new(&mut world).remove_effect(c, 1);
    assert_eq!(speed(&world), Some(0.5));
    Functions::new(&mut world).remove_effect(c, 2);
    assert_eq!(speed(&world), Some(1.0));
}

/// Given a movement rate effect with factor f on a creature, the speed its controller wants is the table speed plus the
/// catch-up, times f; with several, times their product; with one removed, times the product without it
/// (`MovementController::GetSpeed` 0x00A63120 multiplies its +0xD4 in at 0x00A6319D; `CCCreature::SetMovementSpeedMultiplier`
/// 0x006A3700, the effects holder's slot 0x58, stores the product there from `ApplyMovementRate` 0x007A0610 and
/// `RemoveMovementRate` 0x007A0690).
#[test]
fn get_speed_0x00a63120_a_movement_rate_effect_multiplies_the_speed_a_creature_moves_at() {
    const RUN: f32 = 4.0;
    const CATCH_UP: f32 = 1.0;
    let mut world = World::default();
    let c = creature(&mut world, "");
    let rate = |kind: i32, id: i32, factor: f32| {
        let mut e = held(kind, DURATION_PERMANENT, 0, c, id);
        e.engine.floats = vec![0.0, factor];
        e
    };
    let speed = |w: &World| crate::ai::movement::get_speed(w, c, RUN);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(near(speed(&world), RUN), "no effect: the table speed");
    Functions::new(&mut world).hold_effect(c, rate(9, 1, 1.5));
    assert!(near(speed(&world), RUN * 1.5), "a haste: {}", speed(&world));
    Functions::new(&mut world).hold_effect(c, rate(11, 2, 0.5));
    assert!(
        near(speed(&world), RUN * 1.5 * 0.5),
        "a haste and a slow: {}",
        speed(&world)
    );
    // The catch-up is added before the multiplier (0x00A63195, then 0x00A631A4).
    world.party_state.catch_up.insert(c, CATCH_UP);
    assert!(near(speed(&world), (RUN + CATCH_UP) * 1.5 * 0.5), "{}", speed(&world));
    world.party_state.catch_up.remove(&c);
    Functions::new(&mut world).remove_effect(c, 1);
    assert!(near(speed(&world), RUN * 0.5), "the haste removed: {}", speed(&world));
    Functions::new(&mut world).remove_effect(c, 2);
    assert!(near(speed(&world), RUN), "none left: {}", speed(&world));
}

/// A movement rate effect's product is handed to the holder's slot 0x58, which for anything but a creature is the base's
/// empty slot (`ret 4`, 0x00455850): a placeable's held movement rate effects leave it as it was, its speed multiplier unset
/// and its fade untouched.
#[test]
fn a_placeables_movement_rate_slot_changes_nothing() {
    let mut world = World::default();
    let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    let fade = world.get(p).unwrap().fade_scale;
    let mut e = held(9, DURATION_PERMANENT, 0, p, 1);
    e.engine.floats = vec![0.0, 1.5];
    Functions::new(&mut world).hold_effect(p, e);
    let o = world.get(p).unwrap();
    assert_eq!(o.creature.speed_multiplier, None);
    assert_eq!(o.fade_scale, fade);
    assert_eq!(o.effects.len(), 1, "the effect is held all the same");
    assert!(!o.effects[0].invalid);
    Functions::new(&mut world).remove_effect(p, 1);
    assert_eq!(world.get(p).unwrap().creature.speed_multiplier, None);
}

/// The empty slot (0x00455850) ignores its argument: whatever product the placeable's movement rate and debuff effects
/// make (a haste, a slow, a zero, a negative), its speed multiplier stays unset.
#[test]
fn a_placeables_movement_rate_slot_ignores_the_rate() {
    let mut world = World::default();
    let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    for (id, (kind, factor)) in [(9, 2.0), (11, 0.5), (9, 0.0), (11, -3.0)].into_iter().enumerate() {
        let mut e = held(kind, DURATION_PERMANENT, 0, p, id as i32 + 1);
        e.engine.floats = vec![0.0, factor];
        Functions::new(&mut world).hold_effect(p, e);
        assert_eq!(world.get(p).unwrap().creature.speed_multiplier, None, "factor {factor}");
    }
}

/// Alpha effects scale the holder's fade the same way (`ApplyAlpha` 0x007A06F0, `RemoveAlpha` 0x0079FA30), and an invalid one
/// no longer counts.
#[test]
fn alpha_effects_multiply_into_the_fade_scale() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let alpha = |id: i32, factor: f32| {
        let mut e = held(10, DURATION_PERMANENT, 0, c, id);
        e.engine.floats = vec![0.0, factor];
        e
    };
    Functions::new(&mut world).hold_effect(c, alpha(1, 0.5));
    Functions::new(&mut world).hold_effect(c, alpha(2, 0.5));
    assert_eq!(world.get(c).unwrap().fade_scale, 0.25);
    Functions::new(&mut world).remove_effect(c, 2);
    assert_eq!(world.get(c).unwrap().fade_scale, 0.5);
    Functions::new(&mut world).remove_effect(c, 1);
    assert_eq!(world.get(c).unwrap().fade_scale, 1.0);
}

/// `EffectsManager::ApplyCameraShake` (0x0079F308..0x0079F318): a temporary camera shake is handed to its holder's slot
/// 0x48 (`CCObject::ApplyCameraShake` 0x00695FE0) with the effect itself: the host's queue gets the holder and the
/// effect, its length and floats as applied.
#[test]
fn apply_camera_shake_0x0079f300_hands_a_temporary_shake_to_its_holder() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut shake = held(super::manager::TYPE_CAMERA_SHAKE, DURATION_TEMPORARY, 0, c, 2);
    shake.duration = 1.5;
    shake.floats = vec![1.0, 2.0, 0.5, 0.25];
    Functions::new(&mut world).hold_effect(c, shake);
    assert_eq!(world.camera_shakes.len(), 1);
    let (holder, effect) = &world.camera_shakes[0];
    assert_eq!(*holder, c);
    assert_eq!(effect.id, 2);
    assert_eq!(effect.duration, 1.5);
    assert_eq!(effect.floats, vec![1.0, 2.0, 0.5, 0.25]);
}

/// `ApplyCameraShake` answers 0 for a temporary shake (`XOR EAX, EAX` at 0x0079F31A): the effect stays valid and is
/// listed on its holder.
#[test]
fn apply_camera_shake_0x0079f300_a_temporary_shake_stays_valid_and_listed() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut shake = held(super::manager::TYPE_CAMERA_SHAKE, DURATION_TEMPORARY, 0, c, 2);
    shake.duration = 1.0;
    Functions::new(&mut world).hold_effect(c, shake);
    let effects = &world.get(c).unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].id, 2);
    assert!(!effects[0].invalid);
}

/// `ApplyCameraShake` (JNZ 0x0079F30C) answers 1 for a shake of any duration type but temporary, so the apply marks it
/// invalid (`EffectsManager::AddEffect` 0x007A1920) and lists it all the same.
#[test]
fn apply_camera_shake_0x0079f300_a_shake_not_temporary_is_listed_invalid() {
    for duration_type in [DURATION_PERMANENT, DURATION_INSTANT] {
        let mut world = World::default();
        let c = creature(&mut world, "");
        Functions::new(&mut world).hold_effect(c, held(super::manager::TYPE_CAMERA_SHAKE, duration_type, 0, c, 1));
        let effects = &world.get(c).unwrap().effects;
        assert_eq!(effects.len(), 1, "duration type {duration_type}");
        assert!(effects[0].invalid, "duration type {duration_type}");
    }
}

/// `ApplyCameraShake` (JNZ 0x0079F30C to 0x0079F31F): a shake that is not temporary never reaches the holder's slot 0x48,
/// so no shake starts.
#[test]
fn apply_camera_shake_0x0079f300_a_shake_not_temporary_starts_no_shake() {
    for duration_type in [DURATION_PERMANENT, DURATION_INSTANT] {
        let mut world = World::default();
        let c = creature(&mut world, "");
        let mut shake = held(super::manager::TYPE_CAMERA_SHAKE, duration_type, 0, c, 1);
        shake.duration = 1.0;
        shake.floats = vec![1.0, 1.0, 1.0, 1.0];
        Functions::new(&mut world).hold_effect(c, shake);
        assert!(world.camera_shakes.is_empty(), "duration type {duration_type}");
    }
}

/// The manager's walk takes the effects that pass every matcher, and the empty filter all of them (`MatchesAll` 0x00A64770);
/// `RemoveAllEffectsAndDropQuiet` (0x007A16F0) empties the list, protected effects too, and raises no REMOVE_EFFECT.
#[test]
fn the_walk_matches_all_its_matchers_and_a_quiet_drop_empties_the_holder() {
    use super::manager::{Callback, EffectFilter, Test};
    let mut world = World::default();
    let c = creature(&mut world, "");
    for (id, kind, duration) in [
        (1, 1014, DURATION_PERMANENT),
        (2, 1014, DURATION_INNATE),
        (3, 1015, DURATION_PERMANENT),
    ] {
        Functions::new(&mut world).hold_effect(c, held(kind, duration, 0, c, id));
    }
    let ids = |w: &World| w.get(c).unwrap().effects.iter().map(|e| e.id).collect::<Vec<_>>();
    let filter = EffectFilter::default()
        .require(Test::Type(1014))
        .exclude(Test::DurationType(DURATION_INNATE));
    Functions::new(&mut world).for_each_matching_effect(c, &filter, Callback::RemoveAndDrop, true);
    assert_eq!(ids(&world), vec![2, 3]);
    Functions::new(&mut world).remove_all_effects_and_drop_quiet(c);
    assert!(ids(&world).is_empty());
    // Kept by RemoveEffectKeep: the handler runs and the effect stays listed and valid.
    Functions::new(&mut world).hold_effect(c, held(1014, DURATION_PERMANENT, 0, c, 4));
    Functions::new(&mut world).remove_all_effects_keep(c);
    assert_eq!(ids(&world), vec![4]);
    assert!(!world.get(c).unwrap().effects[0].invalid);
}

/// `RemoveEffectKeep` (0x007A0C50) runs `EffectsManager::RemoveEffect` (0x007A08E0) too: an effect with its flag 3 set that is
/// kept still takes its holder off the camera's follow list (0x007A0928), the effect staying held.
#[test]
fn a_kept_effect_with_its_flag_3_takes_its_holder_off_the_camera_follow() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
    world.get_mut(keeper).unwrap().effects[0].marks = vec![0, 0, 0, 1];
    world.interface.camera_followed.push(keeper);
    Functions::new(&mut world).remove_all_effects_keep(keeper);
    assert!(world.interface.camera_followed.is_empty());
    assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
}

/// Sub-action 51's start row (`CSSubActionHandler::ExecuteEffect` 0x007AAC10 at 0x007AACFD, `SkipToStateLoop` 0x00696060): a
/// creature already in the effect's animation state goes straight to its loop, unless the effect's flag 0 asks for the clip
/// itself; one in another state plays the clip from its start.
#[test]
fn an_effect_shown_in_its_own_state_starts_at_its_loop() {
    struct Rows;
    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (column, row) {
                ("State", 2019 | 2020 | 2053) => Some(2),
                ("TransitionTo", 2019) => Some(2020),
                ("Type", 2020) => Some(1),
                _ => OverwhelmRows.m2da_int(table, column, row, ""),
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }
    let mut world = World::default();
    let c = creature(&mut world, "c");
    world.get_mut(c).unwrap().effects.push(EffectData {
        kind: OVERWHELMING,
        animation: 2019,
        priority: 10,
        ..Default::default()
    });
    assert_eq!(
        effect_start_row(&world, c, &Rows, 2053),
        Some(2020),
        "same state: its loop"
    );
    assert_eq!(
        effect_start_row(&world, c, &Rows, 1),
        Some(2019),
        "another state: the clip"
    );
    world.get_mut(c).unwrap().effects[0].marks = vec![1];
    assert_eq!(
        effect_start_row(&world, c, &Rows, 2053),
        Some(2019),
        "flag 0 set: the clip itself"
    );
}

/// A creature's effects age only in its own update (`CCCreature::Update` 0x006BE4B0, `AgeEffect` 0x007A0B10): a conversation's
/// participant keeps an effect past its end and loses it at its first update after; an inactive creature's effects do not
/// age at all (`SetActive` sets its timer again on reactivation), so the time it spent inactive is added to their ends.
#[test]
fn effects_age_in_their_creatures_own_update() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.set_dead_for_test(c, false);
    world.get_mut(c).unwrap().effects.push(EffectData {
        id: 1,
        ends: Some(1.0),
        ..EffectData::default()
    });
    world.now = 2.0;
    world.frozen.insert(c);
    expire(&mut world);
    assert_eq!(world.get(c).unwrap().effects.len(), 1, "a participant's effect waits");
    world.frozen.clear();
    expire(&mut world);
    assert!(
        world.get(c).unwrap().effects.is_empty(),
        "and ends at its first update after"
    );
    world.get_mut(c).unwrap().effects.push(EffectData {
        id: 2,
        ends: Some(3.0),
        ..EffectData::default()
    });
    world.get_mut(c).unwrap().active = false;
    hold_inactive_effects(&mut world, 5.0);
    world.now = 7.0;
    world.get_mut(c).unwrap().active = true;
    expire(&mut world);
    assert_eq!(
        world.get(c).unwrap().effects[0].ends,
        Some(8.0),
        "five inactive seconds added"
    );
    assert_eq!(world.get(c).unwrap().effects.len(), 1);
}
/// `GetEffects` (712) of every effect on an object, as a script asks it (`ScriptCommand::GetEffectsOrHasEffects` 0x00673D70).
fn get_effects(world: &mut World, o: u32) -> usize {
    let int = |i| Op::Const(Value::Int(i));
    let ops = vec![
        int(-1),
        int(0),
        Op::Const(Value::Object(OBJECT_INVALID)),
        int(0),
        int(0),
        Op::Const(Value::Object(o)),
        Op::Action {
            command: GET_EFFECTS,
            args: 6,
        },
        Op::Retn,
    ];
    match &run(world, o, ops)[..] {
        [Value::Array(_, held)] => held.len(),
        other => panic!("{other:?}"),
    }
}

/// `EffectsManager::AddEffect` (0x007A1920) lists every effect it is given, and `AgeEffect` (0x007A0B10) drops at the holder's
/// next update, silently, each one that does not hold: one of type 0, refused at the apply's entry (0x007A0E58: invalid,
/// answer 3, no APPLY_EFFECT); one its script marked invalid; and an instant one, applied and gone. Scripts never see the
/// invalid ones (`CollectMatchingEffects` 0x00A64950 with includeInvalid 0), and a holder whose update is held keeps them.
#[test]
fn every_effect_is_listed_and_what_does_not_hold_goes_at_the_holders_next_age() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    let rejecter = creature(&mut world, "rejecter");
    assert!(
        apply(&mut world, keeper, keeper, 0, 3, 0.0).is_empty(),
        "type 0 raises nothing"
    );
    assert_eq!(apply(&mut world, keeper, rejecter, TYPE_DAMAGE, 3, 0.0)[0], "33");
    apply(&mut world, keeper, keeper, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
    let listed = |w: &World, o: u32| w.get(o).unwrap().effects.len();
    assert_eq!((listed(&world, keeper), listed(&world, rejecter)), (2, 1));
    assert!(world.get(keeper).unwrap().effects[0].invalid && world.get(rejecter).unwrap().effects[0].invalid);
    // GetEffects passes over the invalid ones: the keeper's instant damage alone is seen until it ages.
    assert_eq!(
        (get_effects(&mut world, keeper), get_effects(&mut world, rejecter)),
        (1, 0)
    );
    // The rejecter's update is held (a conversation's freeze): its list stands until it updates.
    world.frozen.insert(rejecter);
    assert!(
        expire(&mut world).is_empty(),
        "no REMOVE_EFFECT for an effect dropped by its age"
    );
    assert_eq!((listed(&world, keeper), listed(&world, rejecter)), (0, 1));
    world.frozen.remove(&rejecter);
    assert!(expire(&mut world).is_empty());
    assert_eq!(listed(&world, rejecter), 0);
}

/// AddEffect's refusal of a second death (0x007A1920, `CollectMatchingEffects(…, 6)` with includeInvalid 0) counts only a
/// valid death effect: one listed invalid does not stop the next.
#[test]
fn a_death_listed_invalid_does_not_refuse_the_next() {
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let victim = creature(&mut world, "rejecter");
    apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0);
    assert!(world.get(victim).unwrap().effects.iter().all(|e| e.invalid));
    world.get_mut(victim).unwrap().script = "keeper".into();
    assert_eq!(
        apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0)[0],
        "33",
        "applied: its APPLY_EFFECT runs"
    );
    assert!(
        world
            .get(victim)
            .unwrap()
            .effects
            .iter()
            .any(|e| e.kind == TYPE_DEATH && !e.invalid)
    );
}

/// A death's step and its DEATH belong to its ExecuteEffect (sub-action 51, 0x007AAC10): a clear that takes the command
/// before DEATH leaves the death waiting, with no DEATH however long; the creature's update queues the command again for the
/// death on top (0x006BE6FF) and its first tick starts the step afresh, which the host plays again (`death_restarts`). DEATH
/// is raised once: the death effect keeps that it was (its flag 3, 0x007AB42A), so a command begun again after it raises
/// none. A creature whose update is held (a conversation's freeze) gets its DEATH at its first update after.
#[test]
fn a_deaths_command_cleared_before_death_waits_for_it_and_death_comes_once() {
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let victim = creature(&mut world, "keeper");
    world.now = 1.0;
    apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0);
    world.start_next(victim);
    expire(&mut world);
    world.clear_all_commands(victim);
    world.now = 1.0 + 10.0 * DEATH_DELAY;
    assert!(expire(&mut world).is_empty(), "no DEATH with its command gone");
    assert!(update_execute_effect(&mut world, victim));
    world.start_next(victim);
    assert_eq!(std::mem::take(&mut world.death_restarts), [victim]);
    assert!(expire(&mut world).is_empty(), "the step starts afresh");
    world.now += DEATH_DELAY;
    world.frozen.insert(victim);
    assert!(expire(&mut world).is_empty(), "held: no DEATH");
    world.frozen.remove(&victim);
    assert_eq!(expire(&mut world).first().map(String::as_str), Some("4"));
    // Cleared and begun again after its DEATH: none more.
    world.clear_all_commands(victim);
    assert!(update_execute_effect(&mut world, victim));
    world.start_next(victim);
    assert!(world.death_restarts.is_empty() && world.dying.is_empty());
    world.now += 10.0;
    assert!(expire(&mut world).iter().all(|l| l != "4"));
}

/// The animation table's rows the first tick of a death reads: Die (250) and Dead (3) of one lying state, Dead looping, Die
/// going on to it; the pause (1) of none, and a row (10) of state 1.
struct DeathStates;

impl crate::world::game::Data for DeathStates {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (0, "State", 250 | 3) => Some(2),
            (0, "State", 10) => Some(1),
            (0, "Type", 3) => Some(1),
            (0, "TransitionTo", 250) => Some(3),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// Sub-action 51's first tick (`CSSubActionHandler::ExecuteEffect` 0x007AAC10): a standing creature plays its death's row
/// at 2.5 for its step, at -3.0 for the appearance 0x4E29; one already lying in the row's state goes to the state's loop
/// (`SkipToStateLoop` 0x00696060) and is finished at once; an effect whose flag 0 is set plays nothing, and the flag is
/// cleared.
#[test]
fn a_deaths_first_tick_skips_to_the_loop_for_a_creature_already_down() {
    use super::death::{DeathPlay, death_step};
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.get_mut(c).unwrap().effects.push(EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        animation: 250,
        engine: EngineArguments {
            ints: vec![0, 0, 0, 1],
            ..Default::default()
        },
        ..Default::default()
    });
    let rows = DeathStates;
    assert_eq!(death_step(&mut world, &rows, c, 1), Some((250, DeathPlay::Once)));
    assert_eq!(death_step(&mut world, &rows, c, 3), Some((3, DeathPlay::Loop)));
    world.get_mut(c).unwrap().appearance = 0x4E29;
    assert_eq!(death_step(&mut world, &rows, c, 1), Some((250, DeathPlay::OnceShort)));
    world.get_mut(c).unwrap().effects[0].marks = vec![1];
    assert_eq!(death_step(&mut world, &rows, c, 3), Some((250, DeathPlay::Held)));
    assert_eq!(
        death_step(&mut world, &rows, c, 1),
        Some((250, DeathPlay::OnceShort)),
        "the flag cleared"
    );
    // Effects disabling movement (GetEffectsFlags & 5) on a creature in a state-1 row: Dead at once (0x007AB09F).
    world.get_mut(c).unwrap().effects[0].flags = 1;
    assert_eq!(death_step(&mut world, &rows, c, 10), Some((3, DeathPlay::Loop)));
}

/// `ReplayEffectAnimation` (0x006964D0), as a release runs it: the top effect's animation on along TransitionTo to its loop,
/// played; with no effect animation the pause only when asked (the spawn-dead variable set), else nothing.
#[test]
fn a_release_replays_the_top_effects_loop_or_the_pause_when_asked() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let rows = DeathStates;
    let mut f = Functions::new(&mut world);
    f.data = Some(&rows);
    assert_eq!(f.replay_effect_animation(c, false), None);
    assert_eq!(f.replay_effect_animation(c, true), Some(1));
    f.world.get_mut(c).unwrap().effects.push(EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        animation: 250,
        ..Default::default()
    });
    assert_eq!(f.replay_effect_animation(c, false), Some(3), "Die on to Dead, the loop");
}

/// `EffectsManager::RemoveEffect` (0x007A0928): an effect with its flag 3 set (a death's, once DEATH was raised) takes its holder
/// off the explore camera's follow list as it is removed.
#[test]
fn a_removed_effect_with_its_flag_3_takes_its_holder_off_the_camera_follow() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
    world.get_mut(keeper).unwrap().effects[0].marks = vec![0, 0, 0, 1];
    world.interface.camera_followed.push(keeper);
    Functions::new(&mut world).remove_effects_where(keeper, |_| true);
    assert!(world.interface.camera_followed.is_empty());
}

/// `SEffectsHolder::ApplyAllEffects` (0x007A17D0) with 0 (every caller: 0x0069AA02, 0x006978FE, 0x006BE0AF) applies a scripted
/// effect again without its APPLY_EFFECT (`RaiseApplyEffect` 0x0079FEB2 tests the events byte); with 1 the event is raised.
#[test]
fn applying_all_effects_again_raises_no_apply_effect_with_the_events_off() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    assert!(
        !apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0).is_empty(),
        "the first apply raises it"
    );
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    super::apply::apply_all_effects(&mut f, keeper, false);
    assert!(f.log.is_empty(), "{:?}", f.log);
    super::apply::apply_all_effects(&mut f, keeper, true);
    assert!(!f.log.is_empty(), "the events on raise it again");
    assert_eq!(
        f.world.get(keeper).unwrap().effects.len(),
        1,
        "the list is the same one"
    );
}

/// `SEffectsHolder::ApplyAllEffects` (0x007A17D0) hands the holder to `EffectsManager::ApplyAllEffects` (PUSH ESI at 0x007A17E3,
/// CALL 0x007A1650 at 0x007A17E6): every effect it lists is applied again, each one's visual started (0x0079FC10), with the
/// events byte its argument 0 (0x007A17E0) so no APPLY_EFFECT is raised.
#[test]
fn apply_all_effects_0x007a17d0_applies_every_effect_of_the_holder_with_the_events_off() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let other = creature(&mut world, "keeper");
    hold_scripted(&mut world, c, 10);
    hold_scripted(&mut world, c, 20);
    hold_scripted(&mut world, other, 30);
    world.applied_visuals.clear();
    let log = apply_all_logged(&mut world, c, false);
    assert!(log.is_empty(), "{log:?}");
    let ids: Vec<i32> = world.get(c).unwrap().effects.iter().map(|e| e.id).collect();
    assert_eq!(
        world.applied_visuals,
        [(c, ids[0], 10), (c, ids[1], 20)],
        "the holder's own, in order"
    );
}

/// After the walk the events byte is 1 again (MOV byte ptr [ESI + 0x4], 0x1 at 0x007A17EB): an effect applied to the holder
/// later raises its APPLY_EFFECT.
#[test]
fn apply_all_effects_0x007a17d0_puts_the_events_back_on_after() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    hold_scripted(&mut world, c, 0);
    assert!(apply_all_logged(&mut world, c, false).is_empty());
    let log = hold_scripted(&mut world, c, 0);
    assert_eq!(log.first(), Some(&EVENT_APPLY.to_string()), "{log:?}");
}

/// `ApplyEffect` (0x007A0E30 at 0x007A0E58): an effect already invalid is left alone, and a rejecting script is not asked.
#[test]
fn applying_all_effects_leaves_an_invalid_effect_as_it_is() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    let mut stale = held(1014, DURATION_PERMANENT, 0, keeper, 1);
    stale.invalid = true;
    world.get_mut(keeper).unwrap().effects.push(stale.clone());
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    super::apply::apply_all_effects(&mut f, keeper, true);
    assert!(f.log.is_empty());
    assert_eq!(f.world.get(keeper).unwrap().effects, vec![stale]);
}

/// `EffectsManager::ApplyAllEffects` (0x007A1650) walks with an empty matcher (0x007A16A2) and `ApplyEffect` as the callback
/// (PUSH 0x7A0E30 at 0x007A1699): every listed effect is applied once, in the list's order. With the events on, each scripted
/// effect's APPLY_EFFECT is raised once, the list's first effect first whatever its id.
#[test]
fn apply_all_effects_0x007a1650_applies_every_listed_effect_once_in_order() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    world.get_mut(c).unwrap().effects = vec![
        held(1014, DURATION_PERMANENT, 0, c, 7),
        held(1015, DURATION_PERMANENT, 0, c, 3),
    ]
    .into();
    let log = apply_all_logged(&mut world, c, true);
    // The handler prints five lines an event: the event's type, the effect's type, its integer 0, its id, the holder's has-effects.
    let raised: Vec<[&str; 3]> = log
        .chunks(5)
        .map(|l| [l[0].as_str(), l[1].as_str(), l[3].as_str()])
        .collect();
    let apply = EVENT_APPLY.to_string();
    assert_eq!(
        raised,
        [[apply.as_str(), "1014", "7"], [apply.as_str(), "1015", "3"]],
        "{log:?}"
    );
}

/// `EffectsManager::ApplyAllEffects` (0x007A1650): `ApplyEffect` answers 0 or 3 for a listed effect, never the drop (1), so
/// the walk (0x0079F5D0) takes none off: a scripted effect, a native one (alpha) and a visual effect all stay listed, in order.
#[test]
fn apply_all_effects_0x007a1650_keeps_every_effect_listed() {
    let mut world = World::default();
    let c = creature(&mut world, "keeper");
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, 3);
    vfx.ints = vec![77];
    world.get_mut(c).unwrap().effects = vec![
        held(1014, DURATION_PERMANENT, 0, c, 1),
        held(10, DURATION_PERMANENT, 0, c, 2),
        vfx,
    ]
    .into();
    apply_all_logged(&mut world, c, false);
    let listed: Vec<(i32, bool)> = world
        .get(c)
        .unwrap()
        .effects
        .iter()
        .map(|e| (e.id, e.invalid))
        .collect();
    assert_eq!(listed, [(1, false), (2, false), (3, false)]);
}

/// After its walk `ApplyAllEffects` runs the holder's slot 0x34 once, whatever the walk did (CALL EAX at 0x007A16C5): a
/// creature's effects are marked dirty (`CCCreature::MarkEffectsDirty` 0x0069EB30), one with no effect listed too.
#[test]
fn apply_all_effects_0x007a1650_marks_the_holders_effects_dirty() {
    let mut world = World::default();
    let bare = creature(&mut world, "keeper");
    let holding = creature(&mut world, "keeper");
    world
        .get_mut(holding)
        .unwrap()
        .effects
        .push(held(1014, DURATION_PERMANENT, 0, holding, 1));
    for c in [bare, holding] {
        world.get_mut(c).unwrap().creature.timers.effects_dirty = false;
        apply_all_logged(&mut world, c, false);
        assert!(world.get(c).unwrap().creature.timers.effects_dirty, "creature {c}");
    }
}

/// `ApplyVisualEffect` (0x007A00A0): a visual made (+0x74 not -1) is not made again, a stopped one is (`RemoveVisualEffect`
/// 0x007A0150 put the handle back to -1), so the round trip of a hide (`SEffectsHolder::RemoveAllEffects` 0x007A1710) and a show
/// (0x007A17D0) starts the visual once.
#[test]
fn a_visual_stopped_by_remove_all_effects_starts_again_at_the_next_apply_all_and_not_twice() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, 1);
    vfx.ints = vec![77];
    Functions::new(&mut world).hold_effect(c, vfx);
    assert_eq!(world.applied_visuals, [(c, 1, 77)]);
    world.applied_visuals.clear();
    // Made already: nothing.
    super::apply::apply_all_effects(&mut Functions::new(&mut world), c, false);
    assert!(world.applied_visuals.is_empty());
    // Stopped, the effect stays listed and valid.
    Functions::new(&mut world).remove_all_effects_keep(c);
    let e = world.get(c).unwrap().effects[0].clone();
    assert!(e.visual_stopped && !e.invalid);
    assert_eq!(e.visual_row(), None, "the host draws nothing of it");
    super::apply::apply_all_effects(&mut Functions::new(&mut world), c, false);
    assert_eq!(world.applied_visuals, [(c, 1, 77)]);
    assert!(!world.get(c).unwrap().effects[0].visual_stopped);
    world.applied_visuals.clear();
    super::apply::apply_all_effects(&mut Functions::new(&mut world), c, false);
    assert!(world.applied_visuals.is_empty());
}

/// 0x007A00BC: an innate visual effect (duration type 5, type 4) is not made while the holder's top effect is a death.
#[test]
fn an_innate_visual_is_not_made_again_under_a_death() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut crust = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 1);
    crust.visual_stopped = true;
    crust.ints = vec![77];
    let death = held(TYPE_DEATH, DURATION_DEATH, 0, c, 2);
    world.get_mut(c).unwrap().effects = vec![crust, death].into();
    super::apply::apply_all_effects(&mut Functions::new(&mut world), c, false);
    assert!(world.get(c).unwrap().effects[0].visual_stopped);
    assert!(world.applied_visuals.is_empty());
}

/// Fixture: the row of the visual effects table the visual tests' effects show.
const VISUAL_ROW: i32 = 77;
/// Fixture: a model level above the instant visual's limit (`INSTANT_VISUAL_LAST_LEVEL`).
const FAR_LEVEL: i32 = INSTANT_VISUAL_LAST_LEVEL + 1;
/// Fixture: the id of the first effect a visual test holds.
const FIRST_ID: i32 = 1;
/// Fixture: the id of the second effect a visual test holds.
const SECOND_ID: i32 = 2;

/// `ApplyVisualEffect` (0x007A00A0) answers 1 at 0x007A00E4 when `ShouldStartEffectVisual` refuses, 3 at 0x007A00B4 for a visual made,
/// and makes the visual otherwise.
#[test]
fn apply_visual_effect_answers_by_its_branches() {
    use super::apply::{VisualApplied, apply_visual_effect};
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.model_levels.insert(c, FAR_LEVEL);
    let mut instant = held(TYPE_VISUAL_EFFECT, DURATION_INSTANT, 0, c, FIRST_ID);
    instant.ints = vec![VISUAL_ROW];
    assert_eq!(apply_visual_effect(&world, c, &mut instant), VisualApplied::Refused);
    assert_eq!(instant.visual_row(), None);
    let mut permanent = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, SECOND_ID);
    permanent.ints = vec![VISUAL_ROW];
    assert_eq!(
        apply_visual_effect(&world, c, &mut permanent),
        VisualApplied::Answered(true)
    );
    assert_eq!(permanent.visual_row(), Some(VISUAL_ROW));
    assert_eq!(apply_visual_effect(&world, c, &mut permanent), VisualApplied::Kept);
}

/// `ApplyVisualEffect` (0x007A00A0): the death refusal (an innate effect while the holder's top effect is a death, 0x007A00D6) is for
/// type 4 only (`+0x24 == 4` at 0x007A00C9): an innate type 2, the loot shimmer, goes on to make its visual.
#[test]
fn apply_visual_effect_0x007a00a0_refuses_under_a_death_only_a_type_4() {
    use super::apply::{VISUAL_HANDLER_TYPES, VisualApplied, apply_visual_effect};
    // The manager's type 2 (the loot shimmer), the first of the types whose handler makes a visual.
    let [type_2, _] = VISUAL_HANDLER_TYPES;
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.get_mut(c).unwrap().effects = vec![held(TYPE_DEATH, DURATION_DEATH, 0, c, FIRST_ID)].into();
    let mut four = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, SECOND_ID);
    four.ints = vec![VISUAL_ROW];
    assert_eq!(
        apply_visual_effect(&world, c, &mut four),
        VisualApplied::Answered(false)
    );
    let mut two = held(type_2, DURATION_INNATE, 0, c, SECOND_ID);
    two.ints = vec![VISUAL_ROW];
    assert_eq!(apply_visual_effect(&world, c, &mut two), VisualApplied::Answered(true));
}

/// `ApplyVisualEffect` (0x007A00A0) making a visual: the effect's int 0 into engine int 2 (0x007A00F5), the holder's id into
/// object 0 (0x007A0119), the fitted byte +0x50 cleared (0x007A0104); the answer 0.
#[test]
fn apply_visual_effect_0x007a00a0_writes_the_row_the_holder_and_clears_the_fit() {
    use super::apply::{VisualApplied, apply_visual_effect};
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, FIRST_ID);
    e.ints = vec![VISUAL_ROW];
    e.visual_fitted = true;
    assert_eq!(apply_visual_effect(&world, c, &mut e), VisualApplied::Answered(true));
    assert_eq!(e.engine.ints.get(2), Some(&VISUAL_ROW));
    assert_eq!(e.objects.first(), Some(&c));
    assert!(!e.visual_fitted && !e.visual_stopped);
}

/// A visual made already (+0x74 not -1, 0x007A00B4) answers 3 and is left as it is: no row, object or fit written.
#[test]
fn apply_visual_effect_0x007a00a0_leaves_a_made_visual_alone() {
    use super::apply::{VisualApplied, apply_visual_effect};
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, FIRST_ID);
    e.ints = vec![VISUAL_ROW];
    apply_visual_effect(&world, c, &mut e);
    e.visual_fitted = true;
    e.ints = vec![VISUAL_ROW + 1];
    assert_eq!(apply_visual_effect(&world, c, &mut e), VisualApplied::Kept);
    assert_eq!(e.engine.ints.get(2), Some(&VISUAL_ROW));
    assert!(e.visual_fitted, "+0x50 not cleared");
}

/// The death refusal is for an innate (duration type 5) type 4 alone (0x007A00BA): a permanent visual effect under a death
/// is made; and it asks for a valid death on top (`HasTopDeathEffect(0)` 0x0079F4A0): an invalid top death refuses nothing.
#[test]
fn apply_visual_effect_0x007a00a0_refuses_under_a_valid_top_death_only_an_innate_one() {
    use super::apply::{VisualApplied, apply_visual_effect};
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.get_mut(c).unwrap().effects = vec![held(TYPE_DEATH, DURATION_DEATH, 0, c, FIRST_ID)].into();
    let mut permanent = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, SECOND_ID);
    permanent.ints = vec![VISUAL_ROW];
    assert_eq!(
        apply_visual_effect(&world, c, &mut permanent),
        VisualApplied::Answered(true)
    );
    let mut innate = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, SECOND_ID);
    innate.ints = vec![VISUAL_ROW];
    assert_eq!(
        apply_visual_effect(&world, c, &mut innate),
        VisualApplied::Answered(false)
    );
    assert_eq!(innate.engine.ints.get(2).copied().unwrap_or(0), 0, "nothing made");
    world.get_mut(c).unwrap().effects[0].invalid = true;
    assert_eq!(
        apply_visual_effect(&world, c, &mut innate),
        VisualApplied::Answered(true)
    );
}

/// `ShouldStartEffectVisual` (0x007C4A60) refusing (an INSTANT effect on a holder of a model level above
/// `INSTANT_VISUAL_LAST_LEVEL`) answers 1 (0x007A0133) and writes nothing; at that level or below the visual is made.
#[test]
fn apply_visual_effect_0x007a00a0_refused_by_should_start_writes_nothing() {
    use super::apply::{VisualApplied, apply_visual_effect};
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.model_levels.insert(c, INSTANT_VISUAL_LAST_LEVEL + 1);
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_INSTANT, 0, c, FIRST_ID);
    e.ints = vec![VISUAL_ROW];
    assert_eq!(apply_visual_effect(&world, c, &mut e), VisualApplied::Refused);
    assert_eq!(e.engine.ints.get(2).copied().unwrap_or(0), 0);
    assert!(e.objects.is_empty());
    world.model_levels.insert(c, INSTANT_VISUAL_LAST_LEVEL);
    assert_eq!(apply_visual_effect(&world, c, &mut e), VisualApplied::Answered(true));
}

/// A visual stopped (its handle back to -1, `RemoveVisualEffect` 0x007A0150) is made again by the next apply: not `Kept`.
#[test]
fn apply_visual_effect_0x007a00a0_makes_a_stopped_visual_again() {
    use super::apply::{VisualApplied, apply_visual_effect};
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, FIRST_ID);
    e.ints = vec![VISUAL_ROW];
    apply_visual_effect(&world, c, &mut e);
    e.visual_stopped = true;
    assert_eq!(apply_visual_effect(&world, c, &mut e), VisualApplied::Answered(true));
    assert!(!e.visual_stopped);
    assert_eq!(e.visual_row(), Some(VISUAL_ROW));
}

/// `CCObject::SetActive` (0x00698CD0): a change to inactive runs slot 0x8C (`StopAllEffectVisuals` 0x007A0750, 0x00698E35), so a
/// visual effect's visual is stopped and the effect stays listed; the object is handed the far band (slot 0x144, 0x00698DE9); the
/// activation's `ResumeEffects` (0x00698E22) starts the visual again.
#[test]
fn set_active_stops_the_visuals_of_a_deactivated_holder_and_resumes_them() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, FIRST_ID);
    vfx.ints = vec![VISUAL_ROW];
    Functions::new(&mut world).hold_effect(c, vfx);
    let started = [(c, FIRST_ID, VISUAL_ROW)];
    assert_eq!(world.applied_visuals, started);
    world.applied_visuals.clear();
    world.set_active(c, false);
    let e = world.get(c).unwrap().effects[0].clone();
    assert!(e.visual_stopped && !e.invalid);
    assert_eq!(
        crate::rendering::lod_band::band(&world, c),
        Some(crate::world::objects::scene::DEACTIVATED_BAND)
    );
    world.set_active(c, true);
    super::apply_requested_effects(&mut Functions::new(&mut world));
    assert_eq!(world.applied_visuals, started);
}

/// `EffectsManager::IsVisualUnstarted` (0x0079F330): an effect with no visual (+0x74 -1, 0x0079F33B) is not held back, so an
/// INSTANT one is dropped at its holder's first age; a permanent one beside it stays.
#[test]
fn is_visual_unstarted_0x0079f330_an_instant_effect_without_a_visual_is_dropped_at_its_first_age() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.get_mut(c).unwrap().effects = vec![
        held(1014, DURATION_INSTANT, 0, c, 1),
        held(1014, DURATION_PERMANENT, 0, c, 2),
    ]
    .into();
    expire(&mut world);
    let ids: Vec<i32> = world.get(c).unwrap().effects.iter().map(|e| e.id).collect();
    assert_eq!(ids, [2]);
}

/// `EffectsManager::IsVisualUnstarted` (0x0079F330): a visual made (its row in engine int 2) whose handle the manager no
/// longer finds (Find answers 0, 0x0079F34C) answers false: the INSTANT effect is not held back and goes at that age.
#[test]
fn is_visual_unstarted_0x0079f330_a_visual_not_found_does_not_hold_the_effect_back() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut e = held(1014, DURATION_INSTANT, 0, c, 1);
    e.engine.ints = vec![0, 0, 3006];
    world.get_mut(c).unwrap().effects = vec![e].into();
    expire(&mut world);
    assert!(effect_on(&world, c).is_empty());
}

/// A creature holding a temporary effect of 4 s (ability 7) applied at time 0: its end on the world clock, as the apply sets
/// it (`now + duration`, apply.rs).
fn timed_holder(world: &mut World) -> u32 {
    let c = creature(world, "");
    let mut timed = held(1014, DURATION_TEMPORARY, 7, c, 1);
    timed.duration = 4.0;
    timed.ends = Some(4.0);
    world.get_mut(c).unwrap().effects = vec![timed].into();
    c
}

/// `CGameEffect::AddElapsed` (0x0079F2A0, ADD at 0x0079F2A7): each age adds the time passed to the elapsed time, so 1 s
/// into 4 the effect is held with 3 s left.
#[test]
fn add_elapsed_0x0079f2a0_the_time_passed_is_taken_from_the_time_left() {
    let mut world = World::default();
    let c = timed_holder(&mut world);
    world.now = 1.0;
    expire(&mut world);
    let effects = &world.get(c).unwrap().effects;
    assert_eq!(effects.len(), 1);
    let icons = crate::gui::views::effect_icons(effects, world.now, |_| false);
    assert_eq!(icons[0].remaining_ms, 3000);
    assert!((icons[0].remaining_percent - 0.75).abs() < 1e-6);
}

/// `CGameEffect::AddElapsed` (0x0079F2A0, JGE at 0x0079F2AE, the duration stored at 0x0079F2B0): a step past the duration
/// leaves the elapsed time at the duration, so the time left reads 0, never below.
#[test]
fn add_elapsed_0x0079f2a0_caps_the_elapsed_time_at_the_duration() {
    let mut world = World::default();
    let c = timed_holder(&mut world);
    world.now = 10.0;
    let icons = crate::gui::views::effect_icons(&world.get(c).unwrap().effects, world.now, |_| false);
    assert_eq!(icons[0].remaining_ms, 0);
    assert_eq!(icons[0].remaining_percent, 0.0);
}

/// `CGameEffect::AddElapsed` (0x0079F2A0, the sum stored at 0x0079F2B6 when equal): an elapsed time that reaches the duration
/// exactly is the end `AgeEffect` (0x007A0B10) tests for, as is one capped there; just short of it the effect stays.
#[test]
fn add_elapsed_0x0079f2a0_an_effect_ends_when_the_elapsed_time_reaches_the_duration() {
    let mut world = World::default();
    let c = timed_holder(&mut world);
    world.now = 3.5;
    expire(&mut world);
    assert_eq!(world.get(c).unwrap().effects.len(), 1);
    world.now = 4.0;
    expire(&mut world);
    assert!(effect_on(&world, c).is_empty());
    let past = timed_holder(&mut world);
    world.now = 9.0;
    expire(&mut world);
    assert!(world.get(past).unwrap().effects.is_empty());
}

/// `ApplyEffect` is not the effect's add: a timed effect's end is not set again (the age counts its time), and the death
/// handler's dying (sub-action 51's DEATH) is not queued again, while its crust is stopped again (0x007A12E0's walk).
#[test]
fn applying_again_keeps_the_end_time_and_queues_no_second_dying() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut timed = held(1014, DURATION_TEMPORARY, 0, c, 1);
    timed.ends = Some(5.0);
    let death = held(TYPE_DEATH, DURATION_DEATH, 0, c, 2);
    let mut crust = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 3);
    crust.ints = vec![77];
    // Its visual made (the row in engine int 2, `ApplyVisualEffect` 0x007A00A0), so the death's walk has one to stop (0x007A0162).
    crust.engine.ints = vec![0, 0, 77];
    world.get_mut(c).unwrap().effects = vec![timed, death, crust].into();
    world.now = 3.0;
    super::apply::apply_all_effects(&mut Functions::new(&mut world), c, false);
    let o = world.get(c).unwrap();
    assert_eq!(o.effects[0].ends, Some(5.0));
    assert!(o.effects[2].visual_stopped);
    assert!(world.dying.is_empty());
}

/// A timed effect (duration type 2) with an animation is lengthened by its clip at each apply (0x007A0E30, +0x2C added to at 0x007A1203): its
/// end moves by the clip and is not set again from now.
#[test]
fn a_temporary_effect_with_a_clip_ends_later_by_the_clip_at_each_apply_again() {
    struct Clips;
    impl crate::world::game::Data for Clips {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn animation_length(&self, _: i32, _: i32, _: i32) -> Option<f32> {
            Some(2.0)
        }
    }
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut knock = held(1014, DURATION_TEMPORARY, 0, c, 1);
    knock.animation = 148;
    knock.priority = 981;
    knock.duration = 0.5;
    knock.ends = Some(10.5);
    world.get_mut(c).unwrap().effects = vec![knock].into();
    world.now = 4.0;
    let mut f = Functions::new(&mut world);
    f.data = Some(&Clips);
    super::apply::apply_all_effects(&mut f, c, false);
    let e = &f.world.get(c).unwrap().effects[0];
    assert_eq!((e.duration, e.ends), (2.5, Some(12.5)));
}

/// `CCObject::ResumeEffects` (0x006978F0, from `SetActive` 0x00698E22): an object activated has its effects asked to be applied
/// again; one already active does not.
#[test]
fn an_activation_asks_for_the_effects_to_be_applied_again() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.set_active(c, false);
    world.effects_requests.clear();
    world.set_active(c, true);
    assert!(world.effects_requests.contains(&(c, HolderEffects::Resume)));
    world.effects_requests.clear();
    world.set_active(c, true);
    assert!(
        world.effects_requests.is_empty(),
        "the byte did not change (0x00698E22 is behind bVar5)"
    );
}

/// A permanent visual effect (type 4) of row 77 on a holder, made as its add makes it.
fn hold_visual(world: &mut World, holder: u32, id: i32) {
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, holder, id);
    vfx.ints = vec![77];
    Functions::new(world).hold_effect(holder, vfx);
}

/// Whether the visual of a holder's first effect is stopped.
fn stopped(world: &World, holder: u32) -> bool {
    world.get(holder).unwrap().effects[0].visual_stopped
}

fn drain(world: &mut World) {
    super::apply_requested_effects(&mut Functions::new(world));
}

/// `CCCreature::SetEffectsActive` (0x006A0F10), a cutscene actor's hide and show (`EC::Cutscene::Actor::SetVisible`, CALLs at 0x007D43D6
/// and 0x007D43BA): the creature's own holder and the holders of the items in slots 0 to 0x13 get `RemoveAllEffects` (slot 0x18) on a
/// hide and `ApplyAllEffects` (slot 0x14) on a show; an item past slot 0x13 is not walked.
#[test]
fn set_effects_active_0x006a0f10_takes_off_and_applies_the_creatures_and_its_items_effects() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let area = world.get(c).unwrap().area;
    let worn = world.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let beyond = world.add(ObjectType::Item, "j", "j", area, Vec3::ZERO);
    world.get_mut(c).unwrap().equipped.extend([(3, worn), (0x14, beyond)]);
    for (holder, id) in [(c, 1), (worn, 2), (beyond, 3)] {
        hold_visual(&mut world, holder, id);
    }
    super::set_effects_active(&mut world, c, false);
    drain(&mut world);
    assert!(
        stopped(&world, c) && stopped(&world, worn),
        "the hide stops the visuals"
    );
    assert!(!stopped(&world, beyond), "slot 0x14 is past the loop's bound");
    world.applied_visuals.clear();
    super::set_effects_active(&mut world, c, true);
    drain(&mut world);
    assert!(!stopped(&world, c) && !stopped(&world, worn));
    assert_eq!(
        world.applied_visuals,
        [(c, 1, 77), (worn, 2, 77)],
        "the creature's, then its items'"
    );
}

/// `SetEffectsActive` (0x006A0F10) with `run` false: the creature's own holder gets slot 0x18 first (0x006A0F60), then each item in
/// slot order (0x006A0F8C); the effects stay held (`RemoveAllEffects` 0x007A1710 takes none off the list).
#[test]
fn set_effects_active_0x006a0f10_false_removes_the_creature_first_then_its_items_and_keeps_them() {
    let mut world = World::default();
    let (c, a, b) = wearing_two(&mut world);
    hold_visual(&mut world, c, 4);
    super::set_effects_active(&mut world, c, false);
    assert_eq!(
        world.effects_requests,
        [
            (c, HolderEffects::Remove),
            (a, HolderEffects::Remove),
            (b, HolderEffects::Remove)
        ]
    );
    drain(&mut world);
    for holder in [c, a, b] {
        assert!(stopped(&world, holder), "the remove handlers ran");
        let o = world.get(holder).unwrap();
        assert_eq!(o.effects.len(), 1, "the effect is kept");
        assert!(!o.effects[0].invalid, "not ended");
    }
}

/// With `run` true the creature's own holder gets slot 0x14 with 0 first (0x006A0F24..0x006A0F26), then each item in slot order
/// (0x006A0F4C..0x006A0F4E): a hidden creature's and items' visuals are made again, the creature's first.
#[test]
fn set_effects_active_0x006a0f10_true_applies_the_creature_first_then_its_items() {
    let mut world = World::default();
    let (c, a, b) = wearing_two(&mut world);
    hold_visual(&mut world, c, 4);
    super::set_effects_active(&mut world, c, false);
    drain(&mut world);
    world.applied_visuals.clear();
    super::set_effects_active(&mut world, c, true);
    assert_eq!(
        world.effects_requests,
        [
            (c, HolderEffects::Apply),
            (a, HolderEffects::Apply),
            (b, HolderEffects::Apply)
        ]
    );
    drain(&mut world);
    assert!(!stopped(&world, c) && !stopped(&world, a) && !stopped(&world, b));
    assert_eq!(world.applied_visuals, [(c, 4, 77), (a, 1, 77), (b, 2, 77)]);
}

/// An empty slot is skipped (`ItemIn` null, JZ at 0x006A0F42 and 0x006A0F82); a creature with nothing equipped asks only of itself.
#[test]
fn set_effects_active_0x006a0f10_skips_the_empty_slots() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    for run in [false, true] {
        super::set_effects_active(&mut world, c, run);
    }
    assert_eq!(
        world.effects_requests,
        [(c, HolderEffects::Remove), (c, HolderEffects::Apply)]
    );
}

/// Only the active set's slots 0 to 0x13 are walked (`SlotItemLocation::ItemIn` 0x007F4EA0, the bound at 0x006A0F53): a weapon
/// of a set not active, and an item past slot 0x13, keep their effects running.
#[test]
fn set_effects_active_0x006a0f10_leaves_the_sets_not_active_and_the_slots_past_0x13() {
    let mut world = World::default();
    let (c, a, b) = wearing_two(&mut world);
    let area = world.get(c).unwrap().area;
    let spare = world.add(ObjectType::Item, "s", "s", area, Vec3::ZERO);
    let beyond = world.add(ObjectType::Item, "t", "t", area, Vec3::ZERO);
    world.get_mut(c).unwrap().weapon_sets.insert((1, 0), spare);
    world.get_mut(c).unwrap().equipped.insert(0x14, beyond);
    hold_visual(&mut world, spare, 3);
    hold_visual(&mut world, beyond, 5);
    super::set_effects_active(&mut world, c, false);
    assert_eq!(
        world.effects_requests,
        [
            (c, HolderEffects::Remove),
            (a, HolderEffects::Remove),
            (b, HolderEffects::Remove)
        ]
    );
    drain(&mut world);
    assert!(!stopped(&world, spare) && !stopped(&world, beyond));
}

/// A creature wearing items in slots 1 and 4 (2 and 3 empty), each with a visual effect of its own (ids 1 and 2).
fn wearing_two(world: &mut World) -> (u32, u32, u32) {
    let c = creature(world, "");
    let area = world.get(c).unwrap().area;
    let a = world.add(ObjectType::Item, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Item, "b", "b", area, Vec3::ZERO);
    world.get_mut(c).unwrap().equipped.extend([(4, b), (1, a)]);
    hold_visual(world, a, 1);
    hold_visual(world, b, 2);
    world.applied_visuals.clear();
    (c, a, b)
}

/// `CCCreature::SetEquippedItemsEffectsActive` (0x006A00D0) with `active` true: each equipped item's holder gets slot 0x14 with 0
/// (`ApplyAllEffects` 0x007A17D0, 0x006A0116), in slot order; the empty slots between are skipped (JZ at 0x006A0109).
#[test]
fn set_equipped_items_effects_active_true_applies_each_equipped_items_effects() {
    let mut world = World::default();
    let (c, a, b) = wearing_two(&mut world);
    super::set_equipped_items_effects_active(&mut Functions::new(&mut world), c, false);
    world.applied_visuals.clear();
    super::set_equipped_items_effects_active(&mut Functions::new(&mut world), c, true);
    assert!(!stopped(&world, a) && !stopped(&world, b));
    assert_eq!(
        world.applied_visuals,
        [(a, 1, 77), (b, 2, 77)],
        "slot 1's item, then slot 4's"
    );
}

/// With `active` false each equipped item's holder gets slot 0x18 (`RemoveAllEffects` 0x007A1710, 0x006A014E): the handlers run
/// (the visuals stop) and the effects stay held.
#[test]
fn set_equipped_items_effects_active_false_removes_and_keeps_each_items_effects() {
    let mut world = World::default();
    let (c, a, b) = wearing_two(&mut world);
    super::set_equipped_items_effects_active(&mut Functions::new(&mut world), c, false);
    assert!(stopped(&world, a) && stopped(&world, b), "the remove handlers ran");
    for item in [a, b] {
        assert_eq!(world.get(item).unwrap().effects.len(), 1, "the effect is kept");
    }
}

/// Only the active set is walked: the equipment's count and items are its +0x24 location's (`Equipment::GetItemCount` 0x00797100,
/// `Equipment::GetItemAt` 0x00797C00), so a weapon of a set not active keeps its effects running.
#[test]
fn set_equipped_items_effects_active_leaves_the_weapon_sets_not_active() {
    let mut world = World::default();
    let (c, _, _) = wearing_two(&mut world);
    let area = world.get(c).unwrap().area;
    let spare = world.add(ObjectType::Item, "s", "s", area, Vec3::ZERO);
    world.get_mut(c).unwrap().weapon_sets.insert((1, 0), spare);
    hold_visual(&mut world, spare, 3);
    super::set_equipped_items_effects_active(&mut Functions::new(&mut world), c, false);
    assert!(!stopped(&world, spare));
    super::request_equipped_items_effects_active(&mut world, c, false);
    assert!(!world.effects_requests.iter().any(|&(o, _)| o == spare));
}

/// The creature's own holder is not touched (no call through its +0x70, unlike `SetEffectsActive` 0x006A0F10).
#[test]
fn set_equipped_items_effects_active_leaves_the_creatures_own_effects() {
    let mut world = World::default();
    let (c, _, _) = wearing_two(&mut world);
    hold_visual(&mut world, c, 4);
    super::set_equipped_items_effects_active(&mut Functions::new(&mut world), c, false);
    assert!(!stopped(&world, c));
    super::request_equipped_items_effects_active(&mut world, c, false);
    assert!(!world.effects_requests.iter().any(|&(o, _)| o == c));
}

/// A creature with nothing equipped: a count of 0 leaves at once (0x006A00F4, 0x006A0127).
#[test]
fn set_equipped_items_effects_active_with_nothing_equipped_does_nothing() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_visual(&mut world, c, 1);
    world.applied_visuals.clear();
    for active in [false, true] {
        super::set_equipped_items_effects_active(&mut Functions::new(&mut world), c, active);
        super::request_equipped_items_effects_active(&mut world, c, active);
    }
    assert!(world.effects_requests.is_empty());
    assert!(world.applied_visuals.is_empty());
    assert!(!stopped(&world, c));
}

/// The host's form asks the same of each item, in slot order: `Remove` (slot 0x18) on a hide, `Apply` (slot 0x14) on a show, and
/// done it does what the direct call does.
#[test]
fn request_equipped_items_effects_active_asks_each_items_holder_in_slot_order() {
    let mut world = World::default();
    let (c, a, b) = wearing_two(&mut world);
    super::request_equipped_items_effects_active(&mut world, c, false);
    assert_eq!(
        world.effects_requests,
        [(a, HolderEffects::Remove), (b, HolderEffects::Remove)]
    );
    drain(&mut world);
    assert!(stopped(&world, a) && stopped(&world, b));
    super::request_equipped_items_effects_active(&mut world, c, true);
    assert_eq!(
        world.effects_requests,
        [(a, HolderEffects::Apply), (b, HolderEffects::Apply)]
    );
    drain(&mut world);
    assert!(!stopped(&world, a) && !stopped(&world, b));
}

/// The requests are done in the order asked: a hide and a show asked together leave the effects shown.
#[test]
fn effect_requests_are_done_in_the_order_asked() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_visual(&mut world, c, 1);
    super::set_effects_active(&mut world, c, false);
    super::set_effects_active(&mut world, c, true);
    assert_eq!(
        world.effects_requests,
        [(c, HolderEffects::Remove), (c, HolderEffects::Apply)]
    );
    drain(&mut world);
    assert!(!stopped(&world, c));
    assert!(world.effects_requests.is_empty());
}

/// Looping animation rows for `ReplayEffectAnimation`: the Animations table's `Type` bit 0 (worksheet 0, `AnimTypeHasFlag`
/// 0x005CA610).
struct Loops;

impl crate::world::game::Data for Loops {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 0 && column == "Type" && row == 148).then_some(1)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `CCObject::ResumeEffects` (0x006978F0): after the apply (CALL at 0x006978FE), `ReplayEffectAnimation(0)` (CALL at 0x00697904) hands the
/// top effect's looping animation to the host, and `QueueExecuteEffect` (CALL at 0x0069791F) queues its ExecuteEffect; an object with no top
/// effect gets neither.
#[test]
fn resume_effects_0x006978f0_replays_the_top_effects_animation_and_queues_its_execute_effect() {
    let mut world = World::default();
    let bare = creature(&mut world, "");
    let c = creature(&mut world, "");
    let mut stun = held(1014, DURATION_PERMANENT, 0, c, 1);
    stun.animation = 148;
    stun.priority = 981;
    world.get_mut(c).unwrap().effects = vec![stun].into();
    super::request_resume_effects(&mut world, bare);
    super::request_resume_effects(&mut world, c);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Loops);
    super::apply_requested_effects(&mut f);
    assert_eq!(world.effect_animation_replays, [(c, 148)]);
    let queued = |w: &World, o: u32| {
        let o = w.get(o).unwrap();
        o.current
            .iter()
            .chain(o.commands.iter())
            .any(|x| x.kind == EXECUTE_EFFECT)
    };
    assert!(queued(&world, c));
    assert!(!queued(&world, bare));
}

/// How many ExecuteEffect commands an object has, current or queued.
fn execute_effects(world: &World, object: u32) -> usize {
    let o = world.get(object).unwrap();
    o.current
        .iter()
        .chain(o.commands.iter())
        .filter(|x| x.kind == EXECUTE_EFFECT)
        .count()
}

/// `CCObject::ResumeEffects` (0x006978F0): slot 0x14 with 0 (PUSH 0x0 at 0x006978FC, `ApplyAllEffects` 0x007A17D0, CALL at
/// 0x006978FE) applies the effects again with the events off. A scripted effect raises no APPLY_EFFECT, and a visual stopped
/// by the deactivation (`StopAllEffectVisuals` 0x007A0750) is made again.
#[test]
fn resume_effects_0x006978f0_applies_the_effects_again_with_the_events_off() {
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    assert!(!apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0).is_empty());
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, keeper, SECOND_ID);
    vfx.ints = vec![VISUAL_ROW];
    Functions::new(&mut world).hold_effect(keeper, vfx);
    super::apply::stop_all_effect_visuals(&mut world, keeper);
    world.applied_visuals.clear();
    super::request_resume_effects(&mut world, keeper);
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    super::apply_requested_effects(&mut f);
    assert!(f.log.is_empty(), "no APPLY_EFFECT: {:?}", f.log);
    assert_eq!(f.world.applied_visuals, [(keeper, SECOND_ID, VISUAL_ROW)]);
    assert_eq!(f.world.get(keeper).unwrap().effects.len(), 2);
}

/// `CCObject::ResumeEffects` (0x006978F0) calls `ReplayEffectAnimation` with playPause 0 (PUSH 0x0 at 0x00697900): with no top
/// effect animation, nothing is played, not the pause.
#[test]
fn resume_effects_0x006978f0_replays_no_pause_without_a_top_animation() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.get_mut(c).unwrap().effects = vec![held(1014, DURATION_PERMANENT, 0, c, FIRST_ID)].into();
    super::request_resume_effects(&mut world, c);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Loops);
    super::apply_requested_effects(&mut f);
    assert!(world.effect_animation_replays.is_empty());
}

/// `CCObject::ResumeEffects` (0x006978F0, 0x0069790F to 0x0069791F) queues the top effect's ExecuteEffect (`QueueExecuteEffect`
/// 0x00695F20) when the top is invalid too, and without looking for one already queued. The invalid effect is not applied
/// again (0x007A0E58), so only the tail queues.
#[test]
fn resume_effects_0x006978f0_queues_an_invalid_top_even_with_one_queued() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut stun = held(1014, DURATION_PERMANENT, 0, c, FIRST_ID);
    stun.animation = 148;
    stun.priority = 981;
    stun.invalid = true;
    world.get_mut(c).unwrap().effects = vec![stun].into();
    world
        .get_mut(c)
        .unwrap()
        .commands
        .push_back(crate::game::commands::CommandData {
            kind: EXECUTE_EFFECT,
            is_static: true,
            ..crate::game::commands::CommandData::default()
        });
    super::request_resume_effects(&mut world, c);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Loops);
    super::apply_requested_effects(&mut f);
    assert_eq!(execute_effects(&world, c), 2);
}

/// `CCObject::ResumeEffects` (0x006978F0): the apply (0x006978FE) comes before the queue (0x0069791F). The apply's slot 0x1C
/// (`QueueEffectAnimation` 0x006977C0) queues an ExecuteEffect for the valid top while there is none, and then the tail queues
/// its own without looking. Had the tail come first, the apply would have found one and queued nothing.
#[test]
fn resume_effects_0x006978f0_applies_before_it_queues() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut stun = held(1014, DURATION_PERMANENT, 0, c, FIRST_ID);
    stun.animation = 148;
    stun.priority = 981;
    world.get_mut(c).unwrap().effects = vec![stun].into();
    super::request_resume_effects(&mut world, c);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Loops);
    super::apply_requested_effects(&mut f);
    assert_eq!(world.effect_animation_replays, [(c, 148)]);
    assert_eq!(execute_effects(&world, c), 2);
}

/// `EffectsHolder::ShouldStartEffectVisual` (0x007C4A60): only an INSTANT effect on a holder above model level 2 is refused.
#[test]
fn should_start_effect_visual_refuses_an_instant_above_level_2() {
    assert!(should_start_effect_visual(DURATION_INSTANT, INSTANT_VISUAL_LAST_LEVEL));
    assert!(!should_start_effect_visual(
        DURATION_INSTANT,
        INSTANT_VISUAL_LAST_LEVEL + 1
    ));
    // A model-less holder answers -1 (0x00695DE0).
    assert!(should_start_effect_visual(DURATION_INSTANT, -1));
    // Any other duration type is never refused.
    assert!(should_start_effect_visual(
        DURATION_TEMPORARY,
        INSTANT_VISUAL_LAST_LEVEL + 1
    ));
}

/// Fixture: a visual row `StartEffectVisual`'s tests carry in engine int 2.
const START_ROW: i32 = 90139;

/// An effect carrying `row` in its engine int 2, invalid as given.
fn with_start_row(row: i32, invalid: bool) -> EffectData {
    EffectData {
        invalid,
        engine: EngineArguments {
            ints: vec![0, 0, row],
            ..Default::default()
        },
        ..Default::default()
    }
}

/// `EffectsManager::StartEffectVisual` (0x0079FC10): a valid effect with a row above 0, not refused, has its visual made of that
/// row, and its engine int 2 is left as it was (no `SetInteger` on the path 0x0079FC69..0x0079FCD3).
#[test]
fn start_effect_visual_makes_the_row_and_keeps_engine_int_2() {
    let mut e = with_start_row(START_ROW, false);
    assert_eq!(e.start_effect_visual(false), Some(START_ROW));
    assert_eq!(e.engine.ints[START_VISUAL_INT], START_ROW);
    // A row of 1 is above 0 (`JLE` at 0x0079FC4B).
    let mut one = with_start_row(1, false);
    assert_eq!(one.start_effect_visual(false), Some(1));
    assert_eq!(one.engine.ints[START_VISUAL_INT], 1);
}

/// 0x0079FC4B: a row of 0 or less (an unset engine int 2 reads 0) makes nothing and writes engine int 2 as 0 (0x0079FCDB).
#[test]
fn start_effect_visual_clears_a_row_of_0_or_less() {
    for row in [0, -1] {
        let mut e = with_start_row(row, false);
        assert_eq!(e.start_effect_visual(false), None);
        assert_eq!(e.engine.ints[START_VISUAL_INT], 0);
    }
    let mut unset = EffectData::default();
    assert_eq!(unset.start_effect_visual(false), None);
    assert_eq!(unset.engine.ints.get(START_VISUAL_INT), Some(&0));
}

/// 0x0079FC55: an invalid effect (+0x48 set) makes nothing even with a row above 0, and its engine int 2 is written 0.
#[test]
fn start_effect_visual_clears_an_invalid_effects_row() {
    let mut e = with_start_row(START_ROW, true);
    assert_eq!(e.start_effect_visual(false), None);
    assert_eq!(e.engine.ints[START_VISUAL_INT], 0);
}

/// 0x0079FC67: `ShouldStartEffectVisual`'s refusal (an INSTANT effect above model level 2) makes nothing and writes engine int 2 as
/// 0; what it lets through (another duration type, level 2 or less, no model) makes the row.
#[test]
fn start_effect_visual_clears_the_row_should_start_effect_visual_refuses() {
    let refused = !should_start_effect_visual(DURATION_INSTANT, INSTANT_VISUAL_LAST_LEVEL + 1);
    let mut e = with_start_row(START_ROW, false);
    assert_eq!(e.start_effect_visual(refused), None);
    assert_eq!(e.engine.ints[START_VISUAL_INT], 0);
    for (duration_type, level) in [
        (DURATION_INSTANT, INSTANT_VISUAL_LAST_LEVEL),
        (DURATION_INSTANT, -1),
        (DURATION_TEMPORARY, INSTANT_VISUAL_LAST_LEVEL + 1),
    ] {
        let refused = !should_start_effect_visual(duration_type, level);
        let mut e = with_start_row(START_ROW, false);
        assert_eq!(e.start_effect_visual(refused), Some(START_ROW));
        assert_eq!(e.engine.ints[START_VISUAL_INT], START_ROW);
    }
}

/// A scripted effect's apply ends in `StartEffectVisual` (`RaiseApplyEffect` 0x0079FE90, the call at 0x007A0078), which asks
/// `ShouldStartEffectVisual` of the holder's model level (CALL 0x0079FC5D): an INSTANT one on a holder above level 2 is listed with
/// its engine int 2 written 0; at level 2, or a temporary one above it, keeps its row.
#[test]
fn a_scripted_instant_above_level_2_has_its_engine_int_2_cleared() {
    /// Fixture: a scripted type (above the native ones), _EffectDOT's.
    const TYPE_DOT: i32 = 1017;
    let listed_row = |level: i32, duration_type: i32| {
        let mut world = World::default();
        let c = creature(&mut world, "");
        world.model_levels.insert(c, level);
        let e = EffectData {
            kind: TYPE_DOT,
            duration_type,
            ..with_start_row(START_ROW, false)
        };
        Functions::new(&mut world).hold_effect(c, e);
        let o = world.get(c).unwrap();
        o.effects[0].engine.ints[START_VISUAL_INT]
    };
    assert_eq!(listed_row(FAR_LEVEL, DURATION_INSTANT), 0);
    assert_eq!(listed_row(INSTANT_VISUAL_LAST_LEVEL, DURATION_INSTANT), START_ROW);
    assert_eq!(listed_row(FAR_LEVEL, DURATION_TEMPORARY), START_ROW);
}

/// The paralysis handler (`ApplyParalyze` 0x007A05B0) calls `StartEffectVisual` (CALL 0x007A05D7) whatever the duration type: an
/// INSTANT paralysis on a holder above level 2 has its engine int 2 written 0 (0x0079FC67); a temporary one there keeps its row
/// and its picture is handed to the host.
#[test]
fn a_paralysis_above_level_2_has_its_engine_int_2_cleared_only_when_instant() {
    let listed = |duration_type: i32| {
        let mut world = World::default();
        let c = creature(&mut world, "");
        world.model_levels.insert(c, FAR_LEVEL);
        let e = EffectData {
            id: FIRST_ID,
            kind: TYPE_PARALYZE,
            duration_type,
            duration: 5.0,
            ..with_start_row(START_ROW, false)
        };
        Functions::new(&mut world).hold_effect(c, e);
        let row = world.get(c).unwrap().effects[0].engine.ints[START_VISUAL_INT];
        (row, world.applied_visuals.iter().map(|v| v.2).collect::<Vec<_>>())
    };
    assert_eq!(listed(DURATION_INSTANT), (0, vec![]));
    assert_eq!(listed(DURATION_TEMPORARY), (START_ROW, vec![START_ROW]));
}

/// A paralysis held as `hold_effect` (`EffectsManager::AddEffect` 0x007A1920) lists it, after the handler's apply.
fn held_paralysis(e: EffectData) -> (World, u32) {
    let mut world = World::default();
    let c = creature(&mut world, "");
    Functions::new(&mut world).hold_effect(c, e);
    (world, c)
}

/// `ApplyParalyze` (0x007A05B0) writes the effect's flags (+0x3C) as 0xFF (0x007A05C9) over whatever it carried.
#[test]
fn apply_paralyze_0x007a05b0_sets_the_flags_to_0xff() {
    for flags in [0, 1, 0x100] {
        let mut e = held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, 0, FIRST_ID);
        e.flags = flags;
        e.duration = 5.0;
        let (world, c) = held_paralysis(e);
        assert_eq!(world.get(c).unwrap().effects[0].flags, PARALYZE_FLAGS, "flags {flags}");
    }
}

/// `ApplyParalyze` (0x007A05B0) writes the effect's priority (+0x38) as 998 (0x007A05D0) over whatever it carried, so it is the
/// creature's top effect over one of lower priority.
#[test]
fn apply_paralyze_0x007a05b0_sets_the_priority_to_998() {
    for priority in [0, 5, 999] {
        let mut e = held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, 0, FIRST_ID);
        e.priority = priority;
        e.duration = 5.0;
        let (world, c) = held_paralysis(e);
        let listed = &world.get(c).unwrap().effects[0];
        assert_eq!(listed.priority, PARALYZE_PRIORITY, "priority {priority}");
        assert_eq!(animation_priority(listed), PARALYZE_PRIORITY);
    }
}

/// `ApplyParalyze` (0x007A05B0) ends in the holder's slot 0x1C (CALL EDX at 0x007A05E4), after the priority is written: a
/// paralysis that came with priority 0 queues its ExecuteEffect all the same.
#[test]
fn apply_paralyze_0x007a05b0_queues_its_execute_effect_with_the_priority_it_wrote() {
    let mut e = held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, 0, FIRST_ID);
    e.duration = 5.0;
    let (world, c) = held_paralysis(e);
    assert!(execute_effect_queued(&world, c));
    assert_eq!(execute_effects(&world, c), 1);
}

/// The handler's answer ends the apply (JMP 0x007A12C0 after the table call at 0x007A0F18): an INSTANT paralysis with an
/// animation is not made TEMPORARY by the apply's clip step (0x007A11DC..0x007A1225), which a type without a handler takes.
#[test]
fn apply_paralyze_0x007a05b0_skips_the_applys_clip_step() {
    let mut e = held(TYPE_PARALYZE, DURATION_INSTANT, 0, 0, FIRST_ID);
    e.animation = 148;
    let (world, c) = held_paralysis(e);
    let listed = &world.get(c).unwrap().effects[0];
    assert_eq!(listed.duration_type, DURATION_INSTANT);
    assert_eq!(listed.duration, 0.0);
}

/// `ApplyParalyze` (0x007A05B0) answers 0 (0x007A05E7), so `AddEffect` (0x007A1920) lists it valid, its end time set from its
/// duration; the handler raises no APPLY_EFFECT (a native type's handler stands for the event).
#[test]
fn apply_paralyze_0x007a05b0_answers_0_and_the_paralysis_stands() {
    let mut world = World::default();
    world.now = 2.0;
    let c = creature(&mut world, "keeper");
    let mut e = held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, c, FIRST_ID);
    e.duration = 5.0;
    let log = hold_logged(&mut world, c, e, None);
    assert!(!log.contains(&EVENT_APPLY.to_string()), "{log:?}");
    let listed = &world.get(c).unwrap().effects[0];
    assert!(!listed.invalid);
    assert_eq!(listed.ends, Some(7.0));
}

/// A scripted effect left invalid by its APPLY_EFFECT still reaches `StartEffectVisual` (0x007A0078 follows the event whatever
/// it left), and its engine int 2 is written 0 there (0x0079FC55).
#[test]
fn a_scripted_effect_invalid_after_its_event_has_its_engine_int_2_cleared() {
    const TYPE_DOT: i32 = 1017;
    let mut world = World::default();
    // The holder's script refuses its APPLY_EFFECT (`SetIsCurrentEffectValid(FALSE)`).
    let c = creature(&mut world, "rejecter");
    let mut scripts = table();
    let mut f = Functions::new(&mut world);
    f.scripts = Some(&mut scripts);
    let e = EffectData {
        kind: TYPE_DOT,
        duration_type: DURATION_TEMPORARY,
        ..with_start_row(START_ROW, false)
    };
    f.hold_effect(c, e);
    let o = world.get(c).unwrap();
    assert_eq!(o.effects[0].engine.ints[START_VISUAL_INT], 0);
    assert!(world.applied_visuals.is_empty());
}

/// The visual made for a held scripted effect is its row, with the scale and tint `GetVisualParams` (0x0079F540) reads from it,
/// handed to the host as the effect's picture (its handle kept at +0x74, 0x0079FCBA).
#[test]
fn a_scripted_effects_visual_is_made_of_its_row_scale_and_tint() {
    const TYPE_DOT: i32 = 1017;
    let mut world = World::default();
    let c = creature(&mut world, "");
    let e = EffectData {
        id: FIRST_ID,
        kind: TYPE_DOT,
        duration_type: DURATION_TEMPORARY,
        engine: EngineArguments {
            ints: vec![0, 0, START_ROW, 0, 1],
            floats: vec![0.0, 0.0, 0.0, 2.0],
            vectors: vec![Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::new(0.5, 0.25, 1.0)],
            ..Default::default()
        },
        ..Default::default()
    };
    Functions::new(&mut world).hold_effect(c, e);
    let o = world.get(c).unwrap();
    let id = o.effects[0].id;
    assert_eq!(world.applied_visuals, [(c, id, START_ROW)]);
    assert_eq!(o.effects[0].visual_row(), Some(START_ROW));
    assert_eq!(o.effects[0].visual_scale(), 2.0);
    assert_eq!(o.effects[0].visual_tint(), Some([0.5, 0.25, 1.0, 1.0]));
}

/// Fixture: where the wide-model test's creature stands along the path, the path's end, the frame and the time flown, in m, m, s, s.
const HALFWAY: f32 = 10.0;
/// Fixture: where the path ends, m.
const PATH_END: f32 = 20.0;
/// Fixture: one frame, s.
const FRAME: f64 = 0.05;
/// Fixture: how long the flight is run, s.
const FLOWN: f64 = 3.0;
/// Fixture: where the hero stands, clear of the path.
const APART: Vec3 = Vec3::new(100.0, 100.0, 0.0);
/// Fixture: the prj_base row of a model as narrow as a script's.
const NARROW_ROW: i32 = 7;
/// Fixture: the rays a step casts for a narrow model and for a wide one (the step's own and a pair across it).
const NARROW_RAYS: usize = 1;
/// Fixture: the same for a wide model.
const WIDE_RAYS: usize = 3;

/// The dynamic part's `RaycastObjectIds` (0x00648FC0) under mask 0x20002 along the step (0x007E8D71), and, for a model wider
/// than 0.1 (0x007E8D87), two more shifted across it by the width (0x007E8DA5, 0x007E8DFB): a creature only the shifted rays
/// reach is struck, and a narrow model casts the one ray.
#[test]
fn sweep_collision_casts_two_side_rays_for_a_wide_model() {
    for (row, rays, expect_struck) in [(NARROW_ROW, NARROW_RAYS, false), (WIDE_ROW, WIDE_RAYS, true)] {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        world.get_mut(hero).unwrap().position = APART;
        let trap = world.add(ObjectType::Placeable, "trap", "t", area, Vec3::ZERO);
        // Beside the path by the width: the step's own ray misses it, a side ray meets it.
        let beside = world.add(ObjectType::Creature, "b", "b", area, Vec3::new(WIDE, HALFWAY, 0.0));
        let mut f = Functions::new(&mut world);
        f.data = Some(&Projectiles);
        f.fire_projectile(
            row,
            Vec3::ZERO,
            Vec3::new(0.0, PATH_END, 0.0),
            OBJECT_INVALID,
            0,
            false,
            trap,
        );
        let asked = std::cell::RefCell::new(Vec::new());
        world.now += FRAME;
        crate::game::effects::projectiles::fly_projectiles(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| {
            Vec::new()
        });
        while world.now < FLOWN {
            world.now += FRAME;
            let mut objects = creature_shapes(&asked);
            crate::game::effects::projectiles::fly_projectiles(&mut world, &mut |_, _, _| None, &mut objects);
        }
        assert_eq!(asked.borrow().len() % rays, 0);
        assert!(
            asked
                .borrow()
                .iter()
                .all(|r| r.2 == crate::game::effects::projectiles::DYNAMIC_MASK)
        );
        let mut got = Vec::new();
        while let Some(q) = world.next_due() {
            // The landing's object 1 is the record's target, -1 (0x007E88A8), not one struck.
            got.extend(q.event.objects.iter().skip(1).copied().filter(|&o| o != OBJECT_INVALID));
        }
        assert_eq!(got, if expect_struck { vec![beside] } else { vec![] });
    }
}

/// Fixture: a scale a script gave the visual (engine float 3).
const FIXTURE_SCALE: f32 = 2.5;
/// Fixture: a tint a script gave the visual (engine vector 3).
const FIXTURE_TINT: [f32; 3] = [0.25, 0.5, 0.75];

#[test]
fn get_visual_params_scale_is_float_3_or_one_below_1e_6() {
    // 0x0079F582 (GetFloat(3)), the FCOMP against 1e-6 at 0x0079F592.
    let with = |floats: Vec<f32>| EffectData {
        engine: EngineArguments {
            floats,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(with(vec![0.0, 0.0, 0.0, FIXTURE_SCALE]).visual_scale(), FIXTURE_SCALE);
    assert_eq!(with(vec![0.0, 0.0, 0.0, 0.0]).visual_scale(), 1.0);
    /// Fixture: a scale below 1e-6 that is not 0.
    const NEGATIVE_SCALE: f32 = -2.0;
    assert_eq!(with(vec![0.0, 0.0, 0.0, NEGATIVE_SCALE]).visual_scale(), 1.0);
    assert_eq!(with(Vec::new()).visual_scale(), 1.0);
}

#[test]
fn get_visual_params_tint_is_vector_3_with_w_one_when_int_4_is_set() {
    // The branch at 0x0079F55B, SetFromVector3W (0x004D4E90).
    let with = |tint_flag: i32| EffectData {
        engine: EngineArguments {
            ints: vec![0, 0, 0, 0, tint_flag],
            vectors: vec![Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::from_array(FIXTURE_TINT)],
            ..Default::default()
        },
        ..Default::default()
    };
    let [r, g, b] = FIXTURE_TINT;
    assert_eq!(with(1).visual_tint(), Some([r, g, b, 1.0]));
    assert_eq!(with(0).visual_tint(), None);
    assert_eq!(EffectData::default().visual_tint(), None);
}

/// `EffectsManager::RemoveEffect` (0x007A08E0) with the type-4 handler `RemoveVisualEffect` (0x007A0150): the picture of an effect
/// taken off is stopped, and the host is handed that stop at the removal, not left to find it gone.
#[test]
fn remove_effect_0x007a08e0_hands_the_host_the_pictures_stop() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, 1);
    vfx.ints = vec![VISUAL_ROW];
    Functions::new(&mut world).hold_effect(c, vfx);
    assert_eq!(world.applied_visuals, [(c, 1, VISUAL_ROW)]);
    assert!(world.pictures.stops.is_empty());
    Functions::new(&mut world).remove_effect(c, 1);
    assert_eq!(world.pictures.stops, [(c, 1, false)]);
}

/// `RemoveVisualEffect` (0x007A0150): a visual made (+0x74 not -1) has its picture removed (slot 0x44, 0x007A0176) and its handle put
/// back to -1 (0x007A017E): stopped, the effect listed and valid; with the keep byte clear the removal is not immediate.
#[test]
fn remove_visual_effect_0x007a0150_stops_a_made_visual_and_keeps_the_effect() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_visual(&mut world, c, FIRST_ID);
    super::apply::remove_visual_effect(&mut world, c, FIRST_ID);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, false)]);
    let o = world.get(c).unwrap();
    assert_eq!(o.effects.len(), 1);
    assert!(o.effects[0].visual_stopped && !o.effects[0].invalid);
}

/// No visual made (+0x74 -1, JZ at 0x007A0162): nothing removed, nothing handed to the host; a second call on a stopped one is
/// the same.
#[test]
fn remove_visual_effect_0x007a0150_leaves_an_effect_with_no_visual_made() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut unmade = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, FIRST_ID);
    unmade.ints = vec![VISUAL_ROW];
    world.get_mut(c).unwrap().effects.push(unmade);
    super::apply::remove_visual_effect(&mut world, c, FIRST_ID);
    assert!(world.pictures.stops.is_empty());
    assert!(!world.get(c).unwrap().effects[0].visual_stopped);
    hold_visual(&mut world, c, SECOND_ID);
    super::apply::remove_visual_effect(&mut world, c, SECOND_ID);
    super::apply::remove_visual_effect(&mut world, c, SECOND_ID);
    assert_eq!(world.pictures.stops, [(c, SECOND_ID, false)]);
    // Neither path takes an effect off the list or writes its invalid word (+0x48).
    let effects = &world.get(c).unwrap().effects;
    assert_eq!(effects.len(), 2);
    assert!(effects.iter().all(|e| !e.invalid));
}

/// `RemoveAllEffects` (0x007A1710) sets the keep byte (+5, 0x007A171F) round its walk, so the type-4 handler's removal is immediate
/// (0x007A0169: the picture destroyed, no cessation); the byte is 0 after (0x007A1730), so a later stop plays its cessation.
#[test]
fn remove_visual_effect_0x007a0150_is_immediate_under_remove_all_effects_and_not_after() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_visual(&mut world, c, FIRST_ID);
    Functions::new(&mut world).remove_all_effects_keep(c);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, true)]);
    world.pictures.stops.clear();
    super::apply::apply_all_effects(&mut Functions::new(&mut world), c, false);
    super::apply::stop_all_effect_visuals(&mut world, c);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, false)]);
}

/// A cutscene actor's hide (`SetEffectsActive(false)` 0x006A0F10, slot 0x18 = `RemoveAllEffects`) destroys its and its items'
/// pictures at once.
#[test]
fn remove_visual_effect_0x007a0150_a_cutscene_hide_destroys_the_pictures_at_once() {
    let mut world = World::default();
    let (c, a, b) = wearing_two(&mut world);
    hold_visual(&mut world, c, 4);
    super::set_effects_active(&mut world, c, false);
    drain(&mut world);
    assert_eq!(world.pictures.stops, [(c, 4, true), (a, 1, true), (b, 2, true)]);
}

/// RemoveItemVisualEffect and RemoveAllItemVisualEffects (0x006747F0, 0x006748E0) set the item's keep byte (+0x75) round their
/// walk (0x006748B1, 0x00674953): the item's pictures go at once. The byte is 0 after (0x006748BE), so a script's later removal of
/// another of its effects plays the cessation.
#[test]
fn remove_visual_effect_0x007a0150_is_immediate_for_the_item_visual_removals() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let area = world.get(c).unwrap().area;
    let item = world.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    world.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(
        &crate::game::items::ItemTemplate::default(),
    ));
    for id in [FIRST_ID, SECOND_ID, 3] {
        hold_visual(&mut world, item, id);
    }
    Functions::new(&mut world).remove_item_visual_effects(item, Some(FIRST_ID));
    assert_eq!(world.pictures.stops, [(item, FIRST_ID, true)]);
    world.pictures.stops.clear();
    Functions::new(&mut world).remove_effect(item, SECOND_ID);
    assert_eq!(world.pictures.stops, [(item, SECOND_ID, false)]);
    world.pictures.stops.clear();
    Functions::new(&mut world).remove_item_visual_effects(item, None);
    assert_eq!(world.pictures.stops, [(item, 3, true)]);
}

/// An item in the creature's area holding visual effects (type 4, permanent) of the ids given.
fn item_holding_visuals(world: &mut World, ids: &[i32]) -> u32 {
    let c = creature(world, "");
    let area = world.get(c).unwrap().area;
    let item = world.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    world.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(
        &crate::game::items::ItemTemplate::default(),
    ));
    for &id in ids {
        hold_visual(world, item, id);
    }
    item
}

fn ids_on(world: &World, holder: u32) -> Vec<i32> {
    world.get(holder).unwrap().effects.iter().map(|e| e.id).collect()
}

/// REMOVEITEMVFX (0x006747F0) pops the object first (StackPopObject at 0x0067481F), the id second (StackPopInteger at
/// 0x0067484B), and pushes nothing.
#[test]
fn remove_item_vfx_0x006747f0_pops_the_item_then_the_id() {
    let mut world = World::default();
    let item = item_holding_visuals(&mut world, &[FIRST_ID, SECOND_ID]);
    let left = call(
        &mut world,
        item,
        crate::scripting::commands::names::REMOVE_ITEM_VISUAL_EFFECT,
        &[O(item), I(SECOND_ID)],
    );
    assert!(left.is_empty());
    assert_eq!(ids_on(&world, item), [FIRST_ID]);
}

/// REMOVEITEMVFX (0x006747F0): a failed pop (the `JZ` at 0x00674852 to 0x00674828) answers the error before anything is
/// removed.
#[test]
fn remove_item_vfx_0x006747f0_fails_without_its_id_and_removes_nothing() {
    let mut world = World::default();
    let item = item_holding_visuals(&mut world, &[FIRST_ID]);
    let ops = vec![
        Op::Const(O(item)),
        Op::Action {
            command: crate::scripting::commands::names::REMOVE_ITEM_VISUAL_EFFECT,
            args: 2,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = item;
    assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
    assert_eq!(ids_on(&world, item), [FIRST_ID]);
    assert!(world.pictures.stops.is_empty());
}

/// REMOVEITEMVFX (0x006747F0): `GetItemById` (0x005D5870) answers null for what is no item (the `JZ` at 0x00674868): a
/// creature's visual effect of that id stays, and an id no object has is passed over.
#[test]
fn remove_item_vfx_0x006747f0_removes_nothing_from_what_is_no_item() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_visual(&mut world, c, FIRST_ID);
    Functions::new(&mut world).remove_item_visual_effects(c, Some(FIRST_ID));
    Functions::new(&mut world).remove_item_visual_effects(0xDEAD, Some(FIRST_ID));
    assert_eq!(ids_on(&world, c), [FIRST_ID]);
    assert!(world.pictures.stops.is_empty());
}

/// REMOVEITEMVFX (0x006747F0): the filter is `TypeIs(4)` (0x0067486C) and `IdIs(id)` (0x00674891): another type of that id
/// stays, another id stays, and the visual's row (its integer) is not the id asked.
#[test]
fn remove_item_vfx_0x006747f0_removes_only_the_visual_effect_of_that_id() {
    let mut world = World::default();
    let item = item_holding_visuals(&mut world, &[FIRST_ID, SECOND_ID]);
    let other = held(super::apply::TYPE_2, DURATION_PERMANENT, 0, item, 3);
    Functions::new(&mut world).hold_effect(item, other);
    // hold_visual's row is 77: no effect has that id.
    Functions::new(&mut world).remove_item_visual_effects(item, Some(77));
    assert_eq!(ids_on(&world, item), [FIRST_ID, SECOND_ID, 3]);
    Functions::new(&mut world).remove_item_visual_effects(item, Some(3));
    assert_eq!(ids_on(&world, item), [FIRST_ID, SECOND_ID, 3]);
    Functions::new(&mut world).remove_item_visual_effects(item, Some(FIRST_ID));
    assert_eq!(ids_on(&world, item), [SECOND_ID, 3]);
}

/// REMOVEITEMVFX (0x006747F0): each matched effect goes through `EndEffect` (0x007A0A90, by `RemoveMatchingEffects`
/// 0x007A0C90): off the item's list, its visual handler (`RemoveVisualEffect` 0x007A0150) stopping its picture.
#[test]
fn remove_item_vfx_0x006747f0_ends_the_effect_and_stops_its_visual() {
    let mut world = World::default();
    let item = item_holding_visuals(&mut world, &[FIRST_ID]);
    Functions::new(&mut world).remove_item_visual_effects(item, Some(FIRST_ID));
    assert!(ids_on(&world, item).is_empty());
    assert_eq!(world.pictures.stops, [(item, FIRST_ID, true)]);
}

/// REMOVEITEMVFX (0x006747F0) passes includeProtected 0 (`PUSH 0x0` at 0x006748A7): `RemoveMatchingEffects` (0x007A0C90)
/// spares a visual effect of that id that is equipped, innate or the death's.
#[test]
fn remove_item_vfx_0x006747f0_spares_a_protected_visual_effect() {
    for duration in [DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH] {
        let mut world = World::default();
        let item = item_holding_visuals(&mut world, &[]);
        let e = held(TYPE_VISUAL_EFFECT, duration, 0, item, FIRST_ID);
        world.get_mut(item).unwrap().effects.push(e);
        Functions::new(&mut world).remove_item_visual_effects(item, Some(FIRST_ID));
        let effects = &world.get(item).unwrap().effects;
        assert_eq!(effects.len(), 1, "duration {duration}");
        assert!(!effects[0].invalid, "duration {duration}");
    }
}

/// REMOVEALLITEMVFXS (0x006748E0) pops the object alone (StackPopObject at 0x0067490F) and pushes nothing; a cell under it
/// is left as it was.
#[test]
fn remove_all_item_vfxs_0x006748e0_pops_only_the_item() {
    let mut world = World::default();
    let item = item_holding_visuals(&mut world, &[FIRST_ID, SECOND_ID]);
    let ops = vec![
        Op::Const(I(42)),
        Op::Const(O(item)),
        Op::Action {
            command: crate::scripting::commands::names::REMOVE_ALL_ITEM_VISUAL_EFFECTS,
            args: 1,
        },
        Op::Retn,
    ];
    assert_eq!(run(&mut world, item, ops), [I(42)]);
    assert!(ids_on(&world, item).is_empty());
}

/// REMOVEALLITEMVFXS (0x006748E0): a failed pop (the `JNZ` at 0x00674916 not taken, 0x00674918) answers the error and
/// removes nothing.
#[test]
fn remove_all_item_vfxs_0x006748e0_fails_without_its_object_and_removes_nothing() {
    let mut world = World::default();
    let item = item_holding_visuals(&mut world, &[FIRST_ID]);
    let ops = vec![
        Op::Const(I(FIRST_ID)),
        Op::Action {
            command: crate::scripting::commands::names::REMOVE_ALL_ITEM_VISUAL_EFFECTS,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = item;
    assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
    assert_eq!(ids_on(&world, item), [FIRST_ID]);
    assert!(world.pictures.stops.is_empty());
}

/// REMOVEALLITEMVFXS (0x006748E0): `GetItemById` (0x005D5870) answers null for what is no item (the `JZ` at 0x00674944): a
/// creature's visual effects stay, and an id no object has is passed over.
#[test]
fn remove_all_item_vfxs_0x006748e0_removes_nothing_from_what_is_no_item() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_visual(&mut world, c, FIRST_ID);
    hold_visual(&mut world, c, SECOND_ID);
    Functions::new(&mut world).remove_item_visual_effects(c, None);
    Functions::new(&mut world).remove_item_visual_effects(0xDEAD, None);
    assert_eq!(ids_on(&world, c), [FIRST_ID, SECOND_ID]);
    assert!(world.pictures.stops.is_empty());
}

/// REMOVEALLITEMVFXS (0x006748E0): the filter is `TypeIs(4)` alone (`MakeEffectFilter` at 0x00674957): every visual effect
/// goes, whatever its id; an effect of another type stays.
#[test]
fn remove_all_item_vfxs_0x006748e0_removes_every_visual_effect_and_no_other_type() {
    let mut world = World::default();
    let item = item_holding_visuals(&mut world, &[FIRST_ID, SECOND_ID, 7]);
    let other = held(super::apply::TYPE_2, DURATION_PERMANENT, 0, item, 3);
    Functions::new(&mut world).hold_effect(item, other);
    Functions::new(&mut world).remove_item_visual_effects(item, None);
    assert_eq!(ids_on(&world, item), [3]);
}

/// REMOVEALLITEMVFXS (0x006748E0): each matched effect goes through `EndEffect` (0x007A0A90, by `RemoveMatchingEffects`
/// 0x007A0C90): off the item's list, its picture stopped (`RemoveVisualEffect` 0x007A0150).
#[test]
fn remove_all_item_vfxs_0x006748e0_ends_each_effect_and_stops_its_visual() {
    let mut world = World::default();
    let item = item_holding_visuals(&mut world, &[FIRST_ID, SECOND_ID]);
    Functions::new(&mut world).remove_item_visual_effects(item, None);
    assert!(ids_on(&world, item).is_empty());
    let mut stops = world.pictures.stops.clone();
    stops.sort();
    assert_eq!(stops, [(item, FIRST_ID, true), (item, SECOND_ID, true)]);
}

/// REMOVEALLITEMVFXS (0x006748E0) passes includeProtected 0 (`PUSH 0x0` at 0x0067495C): `RemoveMatchingEffects`
/// (0x007A0C90) spares the equipped, innate and death visual effects, and ends the permanent one beside them.
#[test]
fn remove_all_item_vfxs_0x006748e0_spares_the_protected_visual_effects() {
    let mut world = World::default();
    let item = item_holding_visuals(&mut world, &[FIRST_ID]);
    for (id, duration) in [(4, DURATION_EQUIPPED), (5, DURATION_INNATE), (6, DURATION_DEATH)] {
        let e = held(TYPE_VISUAL_EFFECT, duration, 0, item, id);
        world.get_mut(item).unwrap().effects.push(e);
    }
    Functions::new(&mut world).remove_item_visual_effects(item, None);
    assert_eq!(ids_on(&world, item), [4, 5, 6]);
    assert!(world.get(item).unwrap().effects.iter().all(|e| !e.invalid));
}

/// With the keep byte clear the death's stop of the crust (`ApplyDeathEffectHandler` 0x007A12E0, the callback 0x007A0C50's type-4
/// handler) is not immediate: the crust's cessation plays.
#[test]
fn remove_visual_effect_0x007a0150_the_deaths_stop_of_the_crust_plays_its_cessation() {
    let mut world = World::default();
    let killer = creature(&mut world, "");
    let c = creature(&mut world, "");
    let mut crust = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, FIRST_ID);
    crust.ints = vec![VISUAL_ROW];
    Functions::new(&mut world).hold_effect(c, crust);
    Functions::new(&mut world).apply_death_natively(c, killer);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, false)]);
}

/// The effect stays listed and valid (the handle alone reset, 0x007A017E): the next apply makes its visual again (0x007A00A0).
#[test]
fn remove_visual_effect_0x007a0150_a_stopped_visual_is_made_again_by_the_next_apply() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_visual(&mut world, c, FIRST_ID);
    super::apply::remove_visual_effect(&mut world, c, FIRST_ID);
    world.applied_visuals.clear();
    super::apply::apply_all_effects(&mut Functions::new(&mut world), c, false);
    assert_eq!(world.applied_visuals, [(c, FIRST_ID, 77)]);
    assert!(!world.get(c).unwrap().effects[0].visual_stopped);
}

/// `SEffectsHolder::StopAllEffectVisuals` (0x007A0750): a picture stopped while its effect stays listed is handed to the host
/// once, and a second stop of the same stopped picture hands nothing.
#[test]
fn stop_all_effect_visuals_0x007a0750_hands_each_stop_once() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, 1);
    vfx.ints = vec![VISUAL_ROW];
    Functions::new(&mut world).hold_effect(c, vfx);
    super::apply::stop_all_effect_visuals(&mut world, c);
    assert_eq!(world.pictures.stops, [(c, 1, false)]);
    super::apply::stop_all_effect_visuals(&mut world, c);
    assert_eq!(world.pictures.stops, [(c, 1, false)]);
}

/// Fixture: a scripted effect type (above the native ones), whose apply reaches `StartEffectVisual` (0x0079FC10).
const SCRIPTED_TYPE: i32 = 1017;

/// Lists on `holder` a permanent effect of `kind` whose visual `StartEffectVisual` made of [`START_ROW`] (engine int 2).
fn hold_started_visual(world: &mut World, holder: u32, kind: i32, id: i32) {
    let mut e = held(kind, DURATION_PERMANENT, 0, holder, id);
    e.engine.ints = vec![0, 0, START_ROW];
    world.get_mut(holder).unwrap().effects.push(e);
}

/// `StopAllEffectVisuals` (0x007A0750): the walk (CALL 0x0079F5D0 at 0x007A07CD) gives each valid effect to `RemoveVisualEffectKeep`
/// (0x007A0210): each made visual stopped and handed to the host once, in list order; the callback answers 3 (0x007A021F), so
/// every effect stays listed and valid.
#[test]
fn stop_all_effect_visuals_0x007a0750_stops_each_valid_visual_and_keeps_every_effect() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_visual(&mut world, c, FIRST_ID);
    hold_visual(&mut world, c, SECOND_ID);
    super::apply::stop_all_effect_visuals(&mut world, c);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, false), (c, SECOND_ID, false)]);
    let effects = &world.get(c).unwrap().effects;
    assert_eq!(effects.len(), 2);
    assert!(effects.iter().all(|e| e.visual_stopped && !e.invalid));
}

/// `RemoveVisualEffect` (0x007A0150) tests only the handle (+0x74, 0x007A0162), not the type: a scripted type's visual made by
/// `StartEffectVisual` (0x0079FC10) is stopped as a visual effect's is.
#[test]
fn stop_all_effect_visuals_0x007a0750_stops_a_scripted_types_visual_too() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
    super::apply::stop_all_effect_visuals(&mut world, c);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, false)]);
    let e = &world.get(c).unwrap().effects[0];
    assert!(e.visual_stopped && !e.invalid);
}

/// The one matcher is `InvalidWordIs` with 0 (0x007A079E..0x007A07B3): an effect marked invalid is not given to the callback, so
/// its visual is neither stopped nor handed.
#[test]
fn stop_all_effect_visuals_0x007a0750_passes_over_an_invalid_effect() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, SECOND_ID);
    world.get_mut(c).unwrap().effects[0].invalid = true;
    super::apply::stop_all_effect_visuals(&mut world, c);
    assert_eq!(world.pictures.stops, [(c, SECOND_ID, false)]);
    let effects = &world.get(c).unwrap().effects;
    assert!(!effects[0].visual_stopped && effects[1].visual_stopped);
}

/// No visual made (+0x74 -1, JZ at 0x007A0162) is left alone: a movement rate (type 9, whose apply never makes a handle) carrying
/// an engine int 2, and a visual effect not started yet. Nothing is handed to the host.
#[test]
fn stop_all_effect_visuals_0x007a0750_leaves_an_effect_with_no_visual_made() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_started_visual(&mut world, c, super::manager::TYPE_MOVEMENT_RATE, FIRST_ID);
    let mut unmade = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, SECOND_ID);
    unmade.ints = vec![VISUAL_ROW];
    world.get_mut(c).unwrap().effects.push(unmade);
    super::apply::stop_all_effect_visuals(&mut world, c);
    assert!(world.pictures.stops.is_empty());
    assert!(world.get(c).unwrap().effects.iter().all(|e| !e.visual_stopped));
}

/// The stop is immediate as the holder's keep byte (+5) is set (`RemoveVisualEffect` 0x007A0169, handed to slot 0x44).
#[test]
fn stop_all_effect_visuals_0x007a0750_is_immediate_under_the_keep_byte() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
    let mut f = Functions::new(&mut world);
    super::apply::keeping(&mut f, c, |f| super::apply::stop_all_effect_visuals(f.world, c));
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, true)]);
}

/// A scripted type's visual stopped here is made again by `ResumeEffects` (0x006978F0): its apply reaches `StartEffectVisual`
/// (0x0079FC10), which makes a new visual through the holder's slot 0x40 with no test of the old handle (+0x74 read at 0x0079FC9B
/// only to pass it on), so the row is handed to the host.
#[test]
fn stop_all_effect_visuals_0x007a0750_a_scripted_visual_is_made_again_by_resume_effects() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    hold_started_visual(&mut world, c, SCRIPTED_TYPE, FIRST_ID);
    super::apply::stop_all_effect_visuals(&mut world, c);
    world.applied_visuals.clear();
    super::request_resume_effects(&mut world, c);
    drain(&mut world);
    assert_eq!(world.applied_visuals, [(c, FIRST_ID, START_ROW)]);
    let e = &world.get(c).unwrap().effects[0];
    assert!(!e.visual_stopped && !e.invalid);
}

/// `CCObject::RemoveVisualEffects` (0x006978C0, the deactivation's slot 0x8C): `StopAllEffectVisuals` (0x007A0750, CALL at
/// 0x006978C6) stops the visual of each valid effect once, and the effects stay listed and valid. An effect marked invalid is
/// passed over.
#[test]
fn remove_visual_effects_0x006978c0_stops_each_valid_visual_once_and_keeps_the_effects() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    for id in [FIRST_ID, SECOND_ID] {
        let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, id);
        vfx.ints = vec![VISUAL_ROW];
        Functions::new(&mut world).hold_effect(c, vfx);
    }
    world.get_mut(c).unwrap().effects[1].invalid = true;
    world.set_active(c, false);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, false)]);
    let effects = &world.get(c).unwrap().effects;
    assert_eq!(effects.len(), 2);
    assert!(effects[0].visual_stopped && !effects[0].invalid);
    assert!(!effects[1].visual_stopped);
}

/// `CCObject::RemoveVisualEffects` (0x006978C0): `RemoveEffectsOfObject(id, 0)` (0x0079EC20, PUSH 0x0 at 0x006978D3) ends the
/// object's client effects at once, with no cessation. The host is handed the object's change to inactive, not the graceful
/// removal a destroyed object's effects get (0x0069A440, `vfx_removals`). The effects of another object are left alone.
#[test]
fn remove_visual_effects_0x006978c0_ends_the_objects_client_effects_not_gracefully() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let other = creature(&mut world, "");
    world.set_active(c, false);
    assert_eq!(world.pictures.activity, [(c, false)]);
    assert!(world.vfx_removals.is_empty());
    assert!(!world.pictures.activity.iter().any(|&(o, _)| o == other));
}

/// `CCObject::RemoveVisualEffects` (0x006978C0) runs from `SetActive` (0x00698CD0, slot 0x8C at 0x00698E35) only for a change to
/// inactive. Within it, the holder's stop (0x006978C6) comes before the manager's removal (0x006978DD), and the deactivation's
/// `ClearAllCommands` follows. A second deactivation changes nothing, so it hands neither a stop nor a removal.
#[test]
fn remove_visual_effects_0x006978c0_runs_once_per_deactivation() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, FIRST_ID);
    vfx.ints = vec![VISUAL_ROW];
    Functions::new(&mut world).hold_effect(c, vfx);
    world.set_active(c, false);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, false)]);
    assert_eq!(world.pictures.activity, [(c, false)]);
    world.set_active(c, false);
    assert_eq!(world.pictures.stops, [(c, FIRST_ID, false)]);
    assert_eq!(world.pictures.activity, [(c, false)]);
}

/// `CCObject::SetActive` (0x00698CD0): a change of an object's activity is handed to the host (its pictures off, or made again
/// by `ResumeEffects` 0x006978F0); setting it to what it is hands nothing.
#[test]
fn set_active_0x00698cd0_hands_the_host_each_change() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    world.get_mut(c).unwrap().active = true;
    assert!(!crate::world::state::object::set_object_active(&mut world, c, true));
    assert!(world.pictures.activity.is_empty());
    assert!(crate::world::state::object::set_object_active(&mut world, c, false));
    assert!(crate::world::state::object::set_object_active(&mut world, c, true));
    assert_eq!(world.pictures.activity, [(c, false), (c, true)]);
}

/// apr_base's `BCanBleed` for `CCCreature::CanBleed` (0x006A3A30): appearance 1 reads 0, appearance 2 reads 1; any other
/// appearance, table or column reads nothing.
struct Bleeding;

impl crate::world::game::Data for Bleeding {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != crate::TABLE_APPEARANCE || column != "BCanBleed" {
            return None;
        }
        match row {
            1 => Some(0),
            2 => Some(1),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// A creature of the appearance given, its decapitation's blood event run with [`Bleeding`].
fn decapitate_vfx(appearance: i32) -> (World, u32) {
    let mut world = World::default();
    let module = world.module();
    let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    world.get_mut(c).unwrap().appearance = appearance;
    let mut f = Functions::new(&mut world);
    f.data = Some(&Bleeding);
    on_anim_event_decapitate_vfx(&mut f, c);
    (world, c)
}

/// `OnAnimEventDecapitateVFX` 0x006A5C10: `CanBleed` true (0x006A5C3E) places the row 0x402 (0x006A5C59) on the creature's
/// own id (0x006A5C61), once (`VfxManager::Get` 0x006A5C79, `Place` 0x006A5C80).
#[test]
fn on_anim_event_decapitate_vfx_places_the_blood_on_a_creature_that_bleeds() {
    let (world, c) = decapitate_vfx(2);
    assert_eq!(DECAPITATE_BLOOD_VFX, 0x402);
    assert_eq!(world.vfx_places, [(c, DECAPITATE_BLOOD_VFX)]);
}

/// 0x006A5C3E: `CanBleed` false jumps to 0x006A5CB2, past every `VfxManager` call: nothing placed.
#[test]
fn on_anim_event_decapitate_vfx_places_nothing_on_a_creature_that_cannot_bleed() {
    let (world, _) = decapitate_vfx(1);
    assert!(world.vfx_places.is_empty());
}

/// `CanBleed` 0x006A3A30 sets its output to 1 (0x006A3A55) before the table's slot 0x28 call (0x006A3A6A) for the column
/// 0x423AD260, so an appearance with no row in the fixture's table answers that 1, bleeds and has the blood placed.
#[test]
fn on_anim_event_decapitate_vfx_places_the_blood_on_an_appearance_with_no_row() {
    let (world, c) = decapitate_vfx(9);
    assert_eq!(world.vfx_places, [(c, DECAPITATE_BLOOD_VFX)]);
}

/// 0x006A5C10 calls only `CanBleed`, the id's `Get`, `VfxManager::Get`/`Place` and the request's free: no effect is made,
/// so none goes on the creature or to the instant visuals.
#[test]
fn on_anim_event_decapitate_vfx_makes_no_effect() {
    let (world, c) = decapitate_vfx(2);
    assert!(world.instant_visuals.is_empty());
    assert!(effect_on(&world, c).is_empty());
}

/// A creature of the appearance given, a deathblow's blood event of the text given run on it with [`Bleeding`]; the
/// other is a second creature beside it. Answers the world, the creature and the other.
fn deathblow_damage(appearance: i32, text: &str) -> (World, u32, u32) {
    let mut world = World::default();
    let module = world.module();
    let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "o", "o", module, Vec3::ZERO);
    world.get_mut(c).unwrap().appearance = appearance;
    let mut f = Functions::new(&mut world);
    f.data = Some(&Bleeding);
    on_anim_event_deathblow_damage(&mut f, c, text);
    (world, c, other)
}

/// The rows of the instant visuals handed to the host, by target.
fn instant_rows(world: &World) -> Vec<(u32, i32)> {
    world.instant_visuals.iter().map(|(o, e)| (*o, e.ints[0])).collect()
}

/// `OnAnimEventDeathblowDamage` 0x006A62F0: the row starts at 0x3F7 (0x006A6336) and a text that parses to 0 keeps it
/// (`JZ` at 0x006A635D): empty, words, or "0".
#[test]
fn on_anim_event_deathblow_damage_defaults_to_row_0x3f7() {
    assert_eq!(DEATHBLOW_BLOOD_EFFECT, 0x3F7);
    for text in ["", "blood", "0"] {
        let (world, c, _) = deathblow_damage(2, text);
        assert_eq!(instant_rows(&world), [(c, DEATHBLOW_BLOOD_EFFECT)], "{text:?}");
    }
}

/// 0x006A635F: a non-zero parse (`ForScript_StringToInt` 0x004C0950, `wcstol` base 0) is the row, a hex text too.
#[test]
fn on_anim_event_deathblow_damage_takes_a_non_zero_row_from_the_text() {
    let (world, c, _) = deathblow_damage(2, "12");
    assert_eq!(instant_rows(&world), [(c, 12)]);
    let (world, c, _) = deathblow_damage(2, "0x10");
    assert_eq!(instant_rows(&world), [(c, 16)]);
}

/// 0x006A638C: the type-4 constructor; 0x006A63AC duration type 1; 0x006A63BB duration 0; 0x006A63B3 `SetInteger(0, row)`.
#[test]
fn on_anim_event_deathblow_damage_makes_an_instant_visual_effect() {
    let (world, c, _) = deathblow_damage(2, "12");
    let (target, e) = &world.instant_visuals[0];
    assert_eq!(*target, c);
    assert_eq!(e.kind, TYPE_VISUAL_EFFECT);
    assert_eq!(e.duration_type, DURATION_INSTANT);
    assert_eq!(e.duration, 0.0);
    assert_eq!(e.ints.first(), Some(&12));
}

/// 0x006A63C2/0x006A63C9: the creator is the creature's own id; 0x006A63D5: the effect goes in the creature's own holder
/// (this+0x70), listed there as every added effect is, and not on another creature.
#[test]
fn on_anim_event_deathblow_damage_is_the_creatures_own_on_itself() {
    let (world, c, other) = deathblow_damage(2, "");
    assert_eq!(world.instant_visuals[0].1.creator, c);
    let held = effect_on(&world, c);
    assert_eq!(held.len(), 1);
    assert_eq!((held[0].kind, held[0].creator), (TYPE_VISUAL_EFFECT, c));
    assert!(effect_on(&world, other).is_empty());
}

/// 0x006A632E: `CanBleed` false jumps to the end, 0x006A63DA: no effect, whatever the text.
#[test]
fn on_anim_event_deathblow_damage_gives_nothing_to_a_creature_that_cannot_bleed() {
    for text in ["", "12"] {
        let (world, c, _) = deathblow_damage(1, text);
        assert!(world.instant_visuals.is_empty());
        assert!(effect_on(&world, c).is_empty());
    }
}

/// `CanBleed` 0x006A3A30 sets its output to 1 (0x006A3A55) before the table's slot 0x28 call (0x006A3A6A), so an appearance
/// with no row in the fixture's table answers that 1, bleeds and gets the blood.
#[test]
fn on_anim_event_deathblow_damage_bleeds_on_an_appearance_with_no_row() {
    let (world, c, _) = deathblow_damage(9, "");
    assert_eq!(instant_rows(&world), [(c, DEATHBLOW_BLOOD_EFFECT)]);
}

/// `CGameEffect::ReadFromSave` (0x00A656F0) takes the time index as saved (0x40EA into +0x30, 0x00A657AA): how far into
/// its duration the effect is, so a temporary one has the duration less that left from the load.
#[test]
fn read_from_save_a_temporary_effect_has_its_duration_less_its_time_index_left() {
    assert_eq!(
        EffectData::loaded_ends(DURATION_TEMPORARY, 10.0, 4.0, 100.0),
        Some(106.0)
    );
    assert_eq!(
        EffectData::loaded_ends(DURATION_TEMPORARY, 10.0, 0.0, 100.0),
        Some(110.0)
    );
}

/// A time index at or past the duration (+0x30 against +0x2C) leaves nothing: the effect is due at the load, never
/// before it.
#[test]
fn read_from_save_a_temporary_effect_past_its_duration_is_due_at_the_load() {
    assert_eq!(
        EffectData::loaded_ends(DURATION_TEMPORARY, 10.0, 10.0, 100.0),
        Some(100.0)
    );
    assert_eq!(
        EffectData::loaded_ends(DURATION_TEMPORARY, 10.0, 25.0, 100.0),
        Some(100.0)
    );
}

/// Only a temporary effect runs out: any other duration type read back (0x40E7 into +0x28) has no end, whatever its
/// duration and time index.
#[test]
fn read_from_save_an_effect_not_temporary_has_no_end() {
    for kind in [DURATION_INSTANT, DURATION_PERMANENT, DURATION_INNATE, DURATION_DEATH] {
        assert_eq!(
            EffectData::loaded_ends(kind, 10.0, 4.0, 100.0),
            None,
            "duration type {kind}"
        );
    }
}

/// The time index read back is the one the save was written with: an effect loaded and saved again at the same
/// moment gives the same time index (`CGameEffect::WriteToSave` 0x00A65490 writes +0x30 as 0x40EA).
#[test]
fn read_from_save_the_time_index_read_is_the_one_written_back() {
    let e = EffectData {
        duration_type: DURATION_TEMPORARY,
        duration: 10.0,
        ends: EffectData::loaded_ends(DURATION_TEMPORARY, 10.0, 4.0, 100.0),
        ..Default::default()
    };
    assert_eq!(e.saved_time_index(100.0), 4.0);
}

/// Fixture: vfx_base's Priority by row ID, read by its column hash (`CCVisualEffect::GetRowPriority` 0x007E9CA0).
struct Priorities(Vec<(i32, i32)>);

impl crate::world::game::Data for Priorities {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn m2da_int_hashed(&self, table: i32, column: i32, row: i32) -> Option<i32> {
        use crate::rendering::emitter::{PRIORITY_HASH, VISUAL_EFFECTS};
        self.0
            .iter()
            .find(|&&(id, _)| table == VISUAL_EFFECTS && column as u32 == PRIORITY_HASH && id == row)
            .map(|&(_, p)| p)
    }
}

/// A visual effect of this id whose visual is made from `row` (its engine int 2, the one `VfxIs` and the Priority read).
fn top_candidate(id: i32, row: i32) -> EffectData {
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, OBJECT_INVALID, id);
    e.engine.ints = vec![0, 0, row];
    e
}

/// A creature listing these effects, in this order.
fn listing(world: &mut World, effects: Vec<EffectData>) -> u32 {
    let c = creature(world, "");
    world.get_mut(c).unwrap().effects = effects.into();
    c
}

/// The effect of `id` on the holder's list.
fn listed_effect(world: &World, holder: u32, id: i32) -> EffectData {
    world
        .get(holder)
        .unwrap()
        .effects
        .iter()
        .find(|e| e.id == id)
        .unwrap()
        .clone()
}

/// 0x0079F7D8: a holder with no effect list (no such object) has nothing chosen.
#[test]
fn select_top_effect_visual_0x0079f7a0_a_holder_with_no_list_chooses_nothing() {
    let world = World::default();
    let data = Priorities(vec![(5, 10)]);
    assert_eq!(select_top_effect_visual(&data, &world, 9_999, None, false), None);
}

/// 0x0079F7E8: `VfxIs` 0 with expected byte 1: an effect whose engine int 2 is 0 is no candidate, whatever row 0's Priority.
#[test]
fn select_top_effect_visual_0x0079f7a0_passes_over_an_effect_without_a_visual_row() {
    let mut world = World::default();
    let data = Priorities(vec![(0, 900), (5, 10)]);
    let c = listing(
        &mut world,
        vec![top_candidate(FIRST_ID, 0), top_candidate(SECOND_ID, 5)],
    );
    assert_eq!(select_top_effect_visual(&data, &world, c, None, false), Some(SECOND_ID));
}

/// 0x0079F80B: `InvalidWordIs` 0 required: an invalid effect still listed is no candidate.
#[test]
fn select_top_effect_visual_0x0079f7a0_passes_over_an_invalid_effect() {
    let mut world = World::default();
    let data = Priorities(vec![(9, 900), (5, 10)]);
    let mut invalid = top_candidate(FIRST_ID, 9);
    invalid.invalid = true;
    let c = listing(&mut world, vec![invalid, top_candidate(SECOND_ID, 5)]);
    assert_eq!(select_top_effect_visual(&data, &world, c, None, false), Some(SECOND_ID));
}

/// 0x0079F82D..0x0079F84E: flag clear, the effect given is passed over by its id (`IdIs`, expected byte 1), the highest
/// though it is; with no effect given it is chosen.
#[test]
fn select_top_effect_visual_0x0079f7a0_flag_clear_passes_over_the_effect_given() {
    let mut world = World::default();
    let data = Priorities(vec![(9, 900), (5, 10)]);
    let c = listing(
        &mut world,
        vec![top_candidate(FIRST_ID, 9), top_candidate(SECOND_ID, 5)],
    );
    let given = listed_effect(&world, c, FIRST_ID);
    assert_eq!(
        select_top_effect_visual(&data, &world, c, Some(&given), false),
        Some(SECOND_ID)
    );
    assert_eq!(select_top_effect_visual(&data, &world, c, None, false), Some(FIRST_ID));
}

/// 0x0079F86C..0x0079F883: flag set, the baseline is the given effect's own Priority: it and its equals and lowers are not
/// chosen, a strictly higher one is.
#[test]
fn select_top_effect_visual_0x0079f7a0_flag_set_takes_the_effects_priority_as_baseline() {
    let mut world = World::default();
    let data = Priorities(vec![(5, 500), (4, 400), (6, 600)]);
    let c = listing(
        &mut world,
        vec![
            top_candidate(FIRST_ID, 5),
            top_candidate(SECOND_ID, 5),
            top_candidate(3, 4),
        ],
    );
    let given = listed_effect(&world, c, FIRST_ID);
    assert_eq!(select_top_effect_visual(&data, &world, c, Some(&given), true), None);
    world.get_mut(c).unwrap().effects.push(top_candidate(4, 6));
    assert_eq!(select_top_effect_visual(&data, &world, c, Some(&given), true), Some(4));
    // Without the flag the same effects choose from 0, the given one passed over.
    assert_eq!(select_top_effect_visual(&data, &world, c, Some(&given), false), Some(4));
}

/// 0x0079F7D4: flag clear or no effect, the baseline is 0: a Priority of 0 or below is never chosen.
#[test]
fn select_top_effect_visual_0x0079f7a0_a_priority_of_0_or_below_is_never_chosen() {
    let mut world = World::default();
    let data = Priorities(vec![(5, 0), (6, -3)]);
    let c = listing(
        &mut world,
        vec![top_candidate(FIRST_ID, 5), top_candidate(SECOND_ID, 6)],
    );
    assert_eq!(select_top_effect_visual(&data, &world, c, None, false), None);
    assert_eq!(select_top_effect_visual(&data, &world, c, None, true), None);
    let given = listed_effect(&world, c, FIRST_ID);
    assert_eq!(select_top_effect_visual(&data, &world, c, Some(&given), false), None);
}

/// 0x0079F8A8..0x0079F8B3: the Priority is vfx_base's of the row in engine int 2, not the script's int 0; a row the table
/// lacks counts as 0.
#[test]
fn select_top_effect_visual_0x0079f7a0_ranks_by_the_priority_of_engine_int_2() {
    let mut world = World::default();
    let data = Priorities(vec![(5, 10), (6, 20), (9, 900)]);
    let mut script_row_high = top_candidate(FIRST_ID, 5);
    script_row_high.ints = vec![9];
    let c = listing(
        &mut world,
        vec![script_row_high, top_candidate(SECOND_ID, 6), top_candidate(3, 77)],
    );
    assert_eq!(select_top_effect_visual(&data, &world, c, None, false), Some(SECOND_ID));
    let lacking = listing(&mut world, vec![top_candidate(FIRST_ID, 77)]);
    assert_eq!(select_top_effect_visual(&data, &world, lacking, None, false), None);
}

/// `JLE` at 0x0079F8BD: the highest is chosen, the first of equals in list order.
#[test]
fn select_top_effect_visual_0x0079f7a0_chooses_the_first_of_the_highest() {
    let mut world = World::default();
    let data = Priorities(vec![(5, 500), (4, 100)]);
    let c = listing(
        &mut world,
        vec![
            top_candidate(3, 4),
            top_candidate(SECOND_ID, 5),
            top_candidate(FIRST_ID, 5),
        ],
    );
    assert_eq!(select_top_effect_visual(&data, &world, c, None, false), Some(SECOND_ID));
}

/// 0x0079F8D2 with 0x0079ECB4: the top whose visual is not made (+0x74 -1) lays nothing, and still keeps a lower one from
/// being chosen.
#[test]
fn select_top_effect_visual_0x0079f7a0_a_top_without_its_visual_lays_nothing() {
    let mut world = World::default();
    let data = Priorities(vec![(9, 900), (5, 500)]);
    let mut stopped = top_candidate(FIRST_ID, 9);
    stopped.visual_stopped = true;
    let c = listing(&mut world, vec![stopped, top_candidate(SECOND_ID, 5)]);
    assert_eq!(select_top_effect_visual(&data, &world, c, None, false), None);
}

/// JZ at 0x0079F8D0: with no candidate above the baseline nothing is chosen, so nothing is laid.
#[test]
fn select_top_effect_visual_0x0079f7a0_no_candidate_chooses_nothing() {
    let mut world = World::default();
    let data = Priorities(vec![(5, 500)]);
    let empty = listing(&mut world, Vec::new());
    assert_eq!(select_top_effect_visual(&data, &world, empty, None, false), None);
    let c = listing(&mut world, vec![top_candidate(FIRST_ID, 5)]);
    let given = listed_effect(&world, c, FIRST_ID);
    assert_eq!(select_top_effect_visual(&data, &world, c, Some(&given), false), None);
    assert_eq!(select_top_effect_visual(&data, &world, c, Some(&given), true), None);
}

/// 0x0079F85F..0x0079F8EF: the choice reads the list and changes nothing on it.
#[test]
fn select_top_effect_visual_0x0079f7a0_leaves_the_list_as_it_was() {
    let mut world = World::default();
    let data = Priorities(vec![(5, 500), (6, 600)]);
    let mut invalid = top_candidate(3, 6);
    invalid.invalid = true;
    let c = listing(
        &mut world,
        vec![top_candidate(FIRST_ID, 5), top_candidate(SECOND_ID, 6), invalid],
    );
    let before = world.get(c).unwrap().effects.clone();
    let given = listed_effect(&world, c, SECOND_ID);
    select_top_effect_visual(&data, &world, c, Some(&given), false);
    select_top_effect_visual(&data, &world, c, Some(&given), true);
    assert_eq!(world.get(c).unwrap().effects, before);
}

/// `RemoveVisualEffect` (0x007A0150) puts the handle to -1 (0x007A017E), then chooses with the flag clear (0x007A0185): the
/// effect whose visual was taken off is passed over and the next highest with its visual is chosen; a later choice not
/// passing over it is blocked by it, still listed with no visual.
#[test]
fn select_top_effect_visual_0x0079f7a0_after_remove_visual_effect_chooses_the_next() {
    let mut world = World::default();
    let data = Priorities(vec![(VISUAL_ROW, 900), (5, 500)]);
    let c = creature(&mut world, "");
    hold_visual(&mut world, c, FIRST_ID);
    world.get_mut(c).unwrap().effects.push(top_candidate(SECOND_ID, 5));
    assert_eq!(select_top_effect_visual(&data, &world, c, None, false), Some(FIRST_ID));
    super::apply::remove_visual_effect(&mut world, c, FIRST_ID);
    let removed = listed_effect(&world, c, FIRST_ID);
    assert_eq!(
        select_top_effect_visual(&data, &world, c, Some(&removed), false),
        Some(SECOND_ID)
    );
    assert_eq!(select_top_effect_visual(&data, &world, c, None, false), None);
}

/// Fixture: a visual effect whose engine flag [`HELD`] is `value`.
fn visual_flagged(value: i32) -> EffectData {
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, 0, 5, 1);
    put(&mut e.marks, HELD, 0, value);
    e
}

/// `IsHeldOrNonVisualEffect` (0x0079F380): a visual effect whose engine flag 5 is 1 is held (0x0079F3A0 to 0x0079F3A7).
#[test]
fn is_held_or_non_visual_effect_0x0079f380_a_visual_effect_with_flag_5_set_is_held() {
    assert!(visual_flagged(1).is_held_or_non_visual_effect());
}

/// 0x0079F392 `CMP EAX,1; SETZ`: flag 5 of any value but 1 is not held, so the visual effect answers false (0x0079F3A2).
#[test]
fn is_held_or_non_visual_effect_0x0079f380_flag_5_other_than_one_is_not_held() {
    for value in [0, 2, 5, -1] {
        assert!(
            !visual_flagged(value).is_held_or_non_visual_effect(),
            "flag 5 of {value}"
        );
    }
}

/// `CDataArrays::GetFlag` (0x00A5A280) reads 0 for a list that is missing or ends before index 5 (0x00A5A2A9), so a visual
/// effect whose flags never reached it answers false.
#[test]
fn is_held_or_non_visual_effect_0x0079f380_a_flag_never_set_reads_zero() {
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, 0, 5, 1);
    assert!(!e.is_held_or_non_visual_effect(), "no flags at all");
    e.marks = vec![1; HELD];
    assert!(!e.is_held_or_non_visual_effect(), "flags 0 to 4 set, 5 past the end");
}

/// 0x0079F39C: an effect of any type but 4 answers true, whatever its flag 5 holds.
#[test]
fn is_held_or_non_visual_effect_0x0079f380_any_other_type_answers_true() {
    for kind in [TYPE_AOE, TYPE_PARALYZE, TYPE_SIMULATE_DEATH, 1013] {
        for value in [0, 1] {
            let mut e = visual_flagged(value);
            e.kind = kind;
            assert!(e.is_held_or_non_visual_effect(), "type {kind}, flag 5 of {value}");
        }
        let bare = held(kind, DURATION_TEMPORARY, 0, 5, 1);
        assert!(bare.is_held_or_non_visual_effect(), "type {kind} with no flags");
    }
}

/// 0x0079F38A `LEA ECX,[EAX+0x54]`: only the engine's flag 5 is read; the engine int 5 (what [`EffectData::held`] reads) and
/// the script's ints do not make the effect held.
#[test]
fn is_held_or_non_visual_effect_0x0079f380_reads_the_engine_flag_not_the_engine_int() {
    let mut e = visual_flagged(0);
    put(&mut e.engine.ints, HELD, 0, 1);
    e.ints = vec![0, 0, 0, 0, 0, 1];
    assert!(e.held());
    assert!(!e.is_held_or_non_visual_effect());
}

/// `UseAbilityStart` (0x00743F50) sets the conjure effect's engine flag 5 to 1 (0x00744775), so `AgeEffect` (0x007A0B10) does
/// not fit its duration to its visual. Its visual started (`StartHeldVisualCallback` 0x0079F3B0 clears the int alone), it
/// stays held for the fit.
#[test]
fn is_held_or_non_visual_effect_0x0079f380_a_conjure_effect_is_held_for_the_fit() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let id = add_conjure_effect(&mut Functions::new(&mut world), c, 12, 0, 1500);
    let o = world.get_mut(c).unwrap();
    let e = o.effects.iter_mut().find(|e| e.id == id).expect("the conjure effect");
    assert!(e.is_held_or_non_visual_effect());
    put(&mut e.engine.ints, HELD, 0, 0);
    assert!(!e.held());
    assert!(e.is_held_or_non_visual_effect());
}

/// `VfxManager::CreateEffect` (0x0079E8A0), `CMP ESI,0x1; SETNZ AL; ADD EAX,0x1` at 0x0079E9C9-0x0079E9CF: held mode 1 (the
/// effect's engine int [`HELD`], which `GetVisualParams` 0x0079F540 passes) makes the effect in state 1 (+0x448), made and
/// not started, so no picture of its row plays; any other mode, 0 or 2, makes it in state 2 and its row shows.
#[test]
fn create_effect_0x0079e8a0_only_held_mode_one_makes_the_effect_unstarted() {
    for (mode, row) in [(0, Some(START_ROW)), (1, None), (2, Some(START_ROW))] {
        let mut e = with_start_row(START_ROW, false);
        e.kind = TYPE_VISUAL_EFFECT;
        put(&mut e.engine.ints, HELD, 0, mode);
        assert_eq!(e.held(), mode == 1, "mode {mode}");
        assert_eq!(e.visual_row(), row, "mode {mode}");
    }
}

/// An effects table whose `BConsiderHostile` is 1 for type 1058, -1 for 1059, 2 for 1060 and 0 for 1012; type 1061 has
/// other columns but no `BConsiderHostile`, and another table holds the column for 1012.
struct HostileRows;
impl crate::world::game::Data for HostileRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (TABLE_EFFECTS, "BConsiderHostile", 1058) => Some(1),
            (TABLE_EFFECTS, "BConsiderHostile", 1059) => Some(-1),
            (TABLE_EFFECTS, "BConsiderHostile", 1060) => Some(2),
            (TABLE_EFFECTS, "BConsiderHostile", 1012) => Some(0),
            (TABLE_EFFECTS, "IgnoreDeath", 1061) => Some(1),
            (_, "BConsiderHostile", 1012) if table != TABLE_EFFECTS => Some(1),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `CGameEffect::ConsidersHostile` 0x00A653B0: the effects table's (0x88) `BConsiderHostile` at the type's own row,
/// any value not 0 hostile (NEG/SBB/NEG at 0x00A653BC): 1, -1 and 2 alike.
#[test]
fn considers_hostile_0x00a653b0_is_any_nonzero_value_at_the_types_row() {
    assert!(considers_hostile(Some(&HostileRows), 1058));
    assert!(considers_hostile(Some(&HostileRows), 1059));
    assert!(considers_hostile(Some(&HostileRows), 1060));
}

/// A type whose `BConsiderHostile` is 0 is not hostile, though another table holds a 1 at its row.
#[test]
fn considers_hostile_0x00a653b0_a_zero_is_not_hostile() {
    assert!(!considers_hostile(Some(&HostileRows), 1012));
}

/// A type with no row, or a row with no `BConsiderHostile` cell, keeps the default 0 (`PUSH 0x0` at 0x00A653B0 into
/// `GetEffectsTableInt` 0x00A65260, read back at 0x00A65294): not hostile.
#[test]
fn considers_hostile_0x00a653b0_a_missing_row_or_cell_is_not_hostile() {
    assert!(!considers_hostile(Some(&HostileRows), 1061));
    assert!(!considers_hostile(Some(&HostileRows), 77));
}

/// With no rules or no effects table (JZ at 0x00A6526A and 0x00A6527B) every type is not hostile.
#[test]
fn considers_hostile_0x00a653b0_without_tables_is_not_hostile() {
    for kind in [1058, 1059, 1060, 1012] {
        assert!(!considers_hostile(None, kind));
    }
}

/// An effect of a scripted type (1014) with an animation row and `priority`, as `GetAnimationPriority` (0x00A65380) reads it.
fn animated(duration_type: i32, priority: i32) -> EffectData {
    EffectData {
        animation: 148,
        priority,
        ..held(1014, duration_type, 0, OBJECT_INVALID, FIRST_ID)
    }
}

/// An ExecuteEffect (32), static, so a hard clear leaves it.
fn execute_effect_command() -> crate::game::commands::CommandData {
    crate::game::commands::CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..Default::default()
    }
}

/// The holder's slot 0x1C (`QueueEffectAnimation` 0x006977C0) for `e` on `object`.
fn queue_effect_animation(world: &mut World, object: u32, e: &EffectData) {
    Functions::new(world).execute_effect(object, e);
}

/// `QueueEffectAnimation` (0x006977C0): an animation priority (0x00A65380) of 0 or less queues nothing (JLE at 0x00697807),
/// with no ExecuteEffect there and an INSTANT effect too: a priority of 0 or below, or a scripted type with no animation.
#[test]
fn queue_effect_animation_0x006977c0_no_priority_queues_nothing() {
    let mut world = World::default();
    let c = creature(&mut world, "");
    let no_row = EffectData {
        animation: 0,
        ..animated(DURATION_INSTANT, 5)
    };
    for e in [animated(DURATION_INSTANT, 0), animated(DURATION_TEMPORARY, -3), no_row] {
        assert!(animation_priority(&e) <= 0);
        queue_effect_animation(&mut world, c, &e);
        assert_eq!(execute_effects(&world, c), 0, "{e:?}");
    }
}

/// `QueueEffectAnimation` (0x006977C0): a priority above 0 with no ExecuteEffect current or queued (0x0073C650(0x20)
/// answering 0, the JZ at 0x00697817) queues one (0x00695F20), whatever the duration type and with no top effect at all;
/// a death (duration type 6) ranks 999 by `GetAnimationPriority`'s own rule.
#[test]
fn queue_effect_animation_0x006977c0_queues_one_where_there_is_none() {
    for e in [
        animated(DURATION_TEMPORARY, 3),
        animated(DURATION_PERMANENT, 3),
        animated(DURATION_INSTANT, 3),
        animated(DURATION_DEATH, 0),
    ] {
        let mut world = World::default();
        let c = creature(&mut world, "");
        // A top effect above it changes nothing here.
        world.get_mut(c).unwrap().effects = vec![animated(DURATION_PERMANENT, 2000)].into();
        queue_effect_animation(&mut world, c, &e);
        assert_eq!(execute_effects(&world, c), 1, "{e:?}");
        let o = world.get(c).unwrap();
        assert_eq!(
            o.commands.front().map(|q| (q.kind, q.is_static)),
            Some((EXECUTE_EFFECT, true))
        );
        // And with no effect on the list at all.
        let mut world = World::default();
        let c = creature(&mut world, "");
        queue_effect_animation(&mut world, c, &e);
        assert_eq!(execute_effects(&world, c), 1, "{e:?} with no top");
    }
}

/// `QueueEffectAnimation` (0x006977C0): with an ExecuteEffect current or queued, an effect that is not INSTANT (+0x28 != 1,
/// the JNZ at 0x006977E4) queues no other, even far above the top effect.
#[test]
fn queue_effect_animation_0x006977c0_one_there_blocks_an_effect_not_instant() {
    for queued in [false, true] {
        let mut world = World::default();
        let c = creature(&mut world, "");
        let o = world.get_mut(c).unwrap();
        o.effects = vec![animated(DURATION_PERMANENT, 1)].into();
        if queued {
            o.commands.push_back(execute_effect_command());
        } else {
            o.current = Some(execute_effect_command());
        }
        for duration_type in [DURATION_TEMPORARY, DURATION_PERMANENT] {
            queue_effect_animation(&mut world, c, &animated(duration_type, 500));
            assert_eq!(execute_effects(&world, c), 1, "queued {queued}, type {duration_type}");
        }
    }
}

/// `QueueEffectAnimation` (0x006977C0): with an ExecuteEffect current or queued, an INSTANT effect whose priority is equal to
/// or above the top effect's (`CMP EAX, EBP; JGE` at 0x006977F7: equal counts) queues another; one below it queues nothing.
#[test]
fn queue_effect_animation_0x006977c0_an_instant_at_or_above_the_top_queues_another() {
    for (priority, queues) in [(5, true), (6, true), (4, false)] {
        for queued in [false, true] {
            let mut world = World::default();
            let c = creature(&mut world, "");
            let o = world.get_mut(c).unwrap();
            o.effects = vec![animated(DURATION_PERMANENT, 5)].into();
            if queued {
                o.commands.push_back(execute_effect_command());
            } else {
                o.current = Some(execute_effect_command());
            }
            queue_effect_animation(&mut world, c, &animated(DURATION_INSTANT, priority));
            let want = if queues { 2 } else { 1 };
            assert_eq!(execute_effects(&world, c), want, "priority {priority}, queued {queued}");
        }
    }
}

/// `QueueEffectAnimation` (0x006977C0): with an ExecuteEffect there and no top effect (`SafePointer::Get` 0x004621C0 answering
/// null, the JZ at 0x006977DA), even an INSTANT effect queues nothing. An effect on the list with no priority is no top.
#[test]
fn queue_effect_animation_0x006977c0_no_top_blocks_even_an_instant() {
    for effects in [vec![], vec![animated(DURATION_PERMANENT, 0)]] {
        let mut world = World::default();
        let c = creature(&mut world, "");
        let o = world.get_mut(c).unwrap();
        o.effects = effects.into();
        o.current = Some(execute_effect_command());
        queue_effect_animation(&mut world, c, &animated(DURATION_INSTANT, 50));
        assert_eq!(execute_effects(&world, c), 1);
    }
}

/// `QueueEffectAnimation` (0x006977C0) is CCObject's, with no test of the object's type: a placeable queues the ExecuteEffect
/// as a creature does.
#[test]
fn queue_effect_animation_0x006977c0_any_object_queues_it() {
    let mut world = World::default();
    let module = world.module();
    let p = world.add(ObjectType::Placeable, "p", "p", module, Vec3::ZERO);
    queue_effect_animation(&mut world, p, &animated(DURATION_TEMPORARY, 3));
    assert_eq!(execute_effects(&world, p), 1);
}

/// A creature in an area, holding a visual effect of row 7 (id 1).
fn holder_of_a_visual() -> (World, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let mut e = held(crate::game::effects::TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, 1);
    e.ints = vec![7];
    world.get_mut(c).unwrap().effects.push(e);
    (world, c)
}

/// `CCObject::SEffectsHolder_CreateVisual` (0x00697830): an object with no area (slot 0xA0 null, 0x0069786C) makes no
/// picture of an effect it holds, though its graphics are placed.
#[test]
fn s_effects_holder_create_visual_0x00697830_an_object_with_no_area_makes_none() {
    let (mut world, c) = holder_of_a_visual();
    assert!(s_effects_holder_create_visual(&world, c, true));
    world.get_mut(c).unwrap().area = OBJECT_INVALID;
    assert!(!s_effects_holder_create_visual(&world, c, true));
    // `CCObject::GetArea` (0x00695CD0) asks the object its area id names for its slot 8, which only an area answers.
    let other = world.add(ObjectType::Creature, "d", "d", OBJECT_INVALID, Vec3::ZERO);
    world.get_mut(c).unwrap().area = other;
    assert!(!s_effects_holder_create_visual(&world, c, true));
}

/// 0x00697830 for an item: its slot 0xA0 is `CCItem::GetArea` (0x00753030), which asks its holder's slot 0xA0 and never
/// reads the item's own area id. A held item makes its picture where its holder is in an area, whatever its own area
/// id names; an item nobody holds (0x0075303B), one in the party's pool (no game object, 0x0075304E) or one whose
/// holder is in no area makes none.
#[test]
fn s_effects_holder_create_visual_0x00697830_an_items_area_is_its_holders() {
    let (mut world, c) = holder_of_a_visual();
    let area = world.get(c).unwrap().area;
    let item = world.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
        base_item: 1,
        stack: 1,
        ..Default::default()
    });
    data.owner = c;
    world.get_mut(item).unwrap().item = Some(data);
    assert!(s_effects_holder_create_visual(&world, item, true));
    assert!(!s_effects_holder_create_visual(&world, item, false));
    // The holder in no area: none, though the item's own area id names one.
    world.get_mut(item).unwrap().area = area;
    world.get_mut(c).unwrap().area = OBJECT_INVALID;
    assert!(!s_effects_holder_create_visual(&world, item, true));
    world.get_mut(c).unwrap().area = area;
    let party = world.party();
    world.get_mut(item).unwrap().item.as_mut().unwrap().owner = party;
    assert!(!s_effects_holder_create_visual(&world, item, true));
    world.get_mut(item).unwrap().item.as_mut().unwrap().owner = OBJECT_INVALID;
    assert!(!s_effects_holder_create_visual(&world, item, true));
}

/// 0x00697830: an object whose graphics are not placed (`HasAnimationModel` 0x00694FC0 false, slot +0x14 zero; 0x00697879)
/// makes no picture; once they are placed it does, of each effect it holds (`held_pictures`).
#[test]
fn s_effects_holder_create_visual_0x00697830_waits_for_the_graphics() {
    let (world, c) = holder_of_a_visual();
    assert!(!s_effects_holder_create_visual(&world, c, false));
    assert!(s_effects_holder_create_visual(&world, c, true));
    assert_eq!(held_pictures(&world, c), [(1, 7)]);
}

/// 0x00697830: the picture is made on the object itself, its own id the owner (0x0069788B), so the object's removal
/// (0x0079EC20) ends it and its area's does not; it is placed at no location (0x00697887).
#[test]
fn s_effects_holder_create_visual_0x00697830_makes_the_object_the_owner() {
    use crate::rendering::visual_effect::{EffectObjects, ModelOf, model_object_id};
    let (world, c) = holder_of_a_visual();
    let area = world.get(c).unwrap().area;
    assert!(s_effects_holder_create_visual(&world, c, true));
    let e = EffectObjects::create(c, false, model_object_id(c, ModelOf::Own));
    assert_eq!(e.owner, Some(c));
    assert!(e.is_of(c));
    assert!(!e.is_of(area));
}

/// `EffectsManager::EndEffect` (0x007A0A90) answers 3 on a holder whose immediate byte (+5) is clear (the test at 0x007A0AC1),
/// so the walk of `RemoveMatchingEffects` (0x007A0C90) takes nothing off the list: an effect a script removes outside its
/// holder's update is invalid from then on and stays listed until that holder's next update drops it (`AgeEffect` 0x007A0B10,
/// the answer 1 for +0x48 == 1). Meanwhile the scripts' queries pass over it (`CollectMatchingEffects` 0x00A64950 with
/// includeInvalid 0, `EffectList::GetEffectFlags` 0x00A646E0), and the list's top animation effect, which only the list's
/// own removal finds again (`EffectList::RemoveEffect` 0x00A64840), is still the ended one.
#[test]
fn end_effect_0x007a0a90_an_effect_a_script_removes_owns_the_animation_until_the_holders_next_update() {
    use crate::scripting::commands::names::GET_EFFECTS_FLAGS;
    const LOW: i32 = 1;
    const TOP: i32 = 2;
    let mut world = World::default();
    let keeper = creature(&mut world, "keeper");
    let animated = |id: i32, priority: i32, flags: i32| EffectData {
        animation: 148,
        priority,
        flags,
        ..held(TYPE_DAMAGE, DURATION_PERMANENT, 0, keeper, id)
    };
    world.get_mut(keeper).unwrap().effects = vec![
        animated(LOW, 5, FLAG_DISABLE_SKILLS),
        animated(TOP, 9, FLAG_DISABLE_COMBAT),
    ]
    .into();
    let owner = |w: &World| animation::top_animation_effect(w.get(keeper).unwrap()).map(|e| e.id);
    let seen = |w: &mut World| collected(w, keeper, 0, 0, OBJECT_INVALID, 0, -1);
    let flags = |w: &mut World| call(w, keeper, GET_EFFECTS_FLAGS, &[O(keeper)]);
    assert_eq!(owner(&world), Some(TOP));
    assert_eq!(seen(&mut world), [LOW, TOP]);
    // RemoveEffect(keeper, the top effect), from a script: its REMOVE_EFFECT runs.
    let handle = Value::Engine(Engine {
        kind: EFFECT,
        id: world.keep(EngineData::Effect(EffectData {
            id: TOP,
            ..EffectData::default()
        })),
    });
    let log = run_with(
        &mut world,
        keeper,
        vec![
            Op::Const(handle),
            Op::Const(Value::Object(keeper)),
            Op::Action {
                command: REMOVE_EFFECT,
                args: 2,
            },
            Op::Retn,
        ],
    );
    assert_eq!(log[0], EVENT_REMOVE.to_string());
    // Between the removal and the holder's update: no script sees it, and it still owns the animation.
    assert_eq!(seen(&mut world), [LOW]);
    assert_eq!(flags(&mut world), [I(FLAG_DISABLE_SKILLS)]);
    assert_eq!(
        owner(&world),
        Some(TOP),
        "the top is found again only when the list drops the effect"
    );
    // The holder's update drops it, silently, and the top is found again.
    assert!(expire(&mut world).is_empty(), "no second REMOVE_EFFECT");
    assert_eq!(listed_ids(&world, keeper), [LOW]);
    assert_eq!(owner(&world), Some(LOW));
}

/// `EffectsManager::Update` (0x007A1500) walks the holder's list with no matcher and `AgeEffect` (0x007A0B10) does all of one
/// effect's update at its turn: a temporary effect whose time is up is ended at its own place in the list (`EndEffect`, CALL
/// at 0x007A0BAC), so its REMOVE_EFFECT runs while an instant effect listed after it is still there (that one's own turn
/// drops it, 0x007A0C02) and after an instant effect listed before it has gone. The handler's GetHasEffects says which.
#[test]
fn age_effect_0x007a0b10_an_ending_effects_remove_effect_sees_the_instant_effects_listed_after_it() {
    const ENDING: i32 = 1;
    let has_effects_in_remove_effect = |instant_before: bool, instant_after: bool| {
        let mut world = World::default();
        let keeper = creature(&mut world, "keeper");
        let mut due = held(TYPE_DAMAGE, DURATION_TEMPORARY, 0, keeper, ENDING);
        due.ends = Some(world.now);
        let mut effects = Vec::new();
        if instant_before {
            effects.push(held(TYPE_DAMAGE, DURATION_INSTANT, 0, keeper, 2));
        }
        effects.push(due);
        if instant_after {
            effects.push(held(TYPE_DAMAGE, DURATION_INSTANT, 0, keeper, 3));
        }
        world.get_mut(keeper).unwrap().effects = effects.into();
        let log = expire(&mut world);
        assert_eq!(log[0], EVENT_REMOVE.to_string());
        assert!(
            listed_ids(&world, keeper).is_empty(),
            "all three gone in the one update"
        );
        // The keeper's handler prints GetHasEffects(OBJECT_SELF) last.
        log.last().unwrap().clone()
    };
    assert_eq!(
        has_effects_in_remove_effect(false, true),
        "1",
        "an instant effect after it is still listed"
    );
    assert_eq!(
        has_effects_in_remove_effect(true, false),
        "0",
        "one before it was dropped at its own turn"
    );
    assert_eq!(has_effects_in_remove_effect(false, false), "0");
}
