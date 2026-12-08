//! Scripted application targets and property modifiers.

use super::*;
use crate::game::effects::modify_property::ALL_ATTRIBUTES;
use crate::scripting::commands::names::{
    APPLY_EFFECT_MODIFY_PROPERTY, EFFECT_MODIFY_PROPERTY, ENGINE_APPLY_EFFECT_AT_LOCATION,
    ENGINE_APPLY_EFFECT_ON_PARTY, REMOVE_EFFECT_MODIFY_PROPERTY, SET_FOLLOWER_STATE,
};
use crate::scripting::value::Engine;
use crate::world::properties::{BASE, MODIFIER, TOTAL};
use crate::world::state::engine_structures::EngineData;

/// The engine's type 1, whose handlers do nothing (`ReturnZero` 0x007A185D on apply, `ReturnTrue` 0x007A1867 on
/// remove).
const TYPE_ONE: i32 = 1;

/// When a script applies an effect on an object, the effect commands shall immediately list it on a creature,
/// placeable or area of effect, and on no other object. [ApplyEffectOnObject 0x0065CA20: 0x0065CAFB-0x0065CB07]
#[test]
fn an_effect_on_an_object_is_listed_on_a_creature_placeable_or_area_of_effect() {
    struct Case {
        case: &'static str,
        target: u32,
        listed_on: bool,
    }

    let mut w = World::default();
    let keeper = drawn(&mut w, "keeper");
    let bare = drawn(&mut w, "");
    let module = w.module();
    let chest = w.add(ObjectType::Placeable, "p", "", module, Vec3::ZERO);
    let sword = w.add(ObjectType::Item, "i", "", module, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "wp", "", module, Vec3::ZERO);
    let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "", module, Vec3::ZERO);
    #[rustfmt::skip]
    let cases: [Case; 6] = [
        Case { case: "a creature with no script, nothing run", target: bare, listed_on: true },
        Case { case: "a placeable", target: chest, listed_on: true },
        Case { case: "an area of effect", target: aoe, listed_on: true },
        Case { case: "an item", target: sword, listed_on: false },
        Case { case: "the module", target: module, listed_on: false },
        Case { case: "a waypoint", target: wp, listed_on: false },
    ];
    for Case {
        case,
        target,
        listed_on,
    } in cases
    {
        let log = apply_by(&mut w, None, keeper, target, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
        assert!(log.is_empty(), "{case}: {log:?}");
        assert_eq!(list_of(&w, target).len(), usize::from(listed_on), "{case}");
    }
}

/// When a script applies an effect at a location, the effect commands shall immediately list it on the location's area,
/// created by the creator given or by the area. [ApplyEffectAtLocation 0x0065C830: vector 1 the location's orientation
/// vector, 0x0065C9AF; the row: a creator in another area lists it nowhere]
#[test]
fn an_effect_at_a_location_is_listed_on_its_area() {
    let (mut w, area, c, far) = apart();
    let e = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    let at = || {
        crate::game::commands::script_commands::location_value(crate::game::commands::Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 90.0,
            orientation: None,
        })
    };
    let l = at();
    cmd(
        &mut w,
        None,
        c,
        ENGINE_APPLY_EFFECT_AT_LOCATION,
        &[I(3), e.clone(), l, F(0.0), O(far), I(0)],
    );
    assert!(effect_on(&w, area).is_empty(), "a creator in another area: dropped");
    let l = at();
    cmd(
        &mut w,
        None,
        c,
        ENGINE_APPLY_EFFECT_AT_LOCATION,
        &[I(3), e, l, F(0.0), O(OBJECT_INVALID), I(4)],
    );
    let on = effect_on(&w, area);
    assert_eq!(
        (on[0].creator, on[0].ability),
        (area, 4),
        "no creator: the area is the creator"
    );
    assert_eq!(
        on[0].script.vectors()[0],
        Vec3::new(1.0, 2.0, 3.0),
        "vector 0 the position"
    );
    // A facing of 90's orientation vector is (-1, 0, 0).
    let v = on[0].script.vectors()[1];
    assert!(
        (v.x + 1.0).abs() < 1e-5 && v.y.abs() < 1e-5 && v.z == 0.0,
        "vector 1 the orientation: {v:?}"
    );
    // A location with an orientation of its own: SetVector(0) at 0x0065C986 and SetVector(1) at 0x0065C9AF write the
    // position and that orientation as given, the two vectors alone.
    let e = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    let l = crate::game::commands::script_commands::location_value(crate::game::commands::Location {
        area,
        position: Vec3::new(4.0, 5.0, 6.0),
        facing: 90.0,
        orientation: Some(Vec3::new(0.6, -0.8, 0.0)),
    });
    cmd(
        &mut w,
        None,
        c,
        ENGINE_APPLY_EFFECT_AT_LOCATION,
        &[I(3), e, l, F(0.0), O(area), I(0)],
    );
    let on = effect_on(&w, area);
    assert_eq!(
        on.last().unwrap().script.vectors(),
        [Vec3::new(4.0, 5.0, 6.0), Vec3::new(0.6, -0.8, 0.0)],
        "the position and the orientation given"
    );
}

/// When a script applies an effect, the effect commands shall immediately keep a duration type of 1 to 4 or 6 and
/// store any other as permanent (3), a temporary one alone keeping its seconds as milliseconds.
/// [`CGameEffect::Prepare` 0x0065C760: 0x0065C767 to 0x0065C783, 0x0065C78F]
#[test]
fn an_applied_effects_duration_type_is_prepared() {
    struct Case {
        case: &'static str,
        given: i32,
        stored: (i32, i32),
    }
    #[rustfmt::skip]
    let cases: [Case; 10] = [
        Case { case: "-1 is made permanent", given: -1, stored: (DURATION_PERMANENT, 0) },
        Case { case: "0 is made permanent", given: 0, stored: (DURATION_PERMANENT, 0) },
        Case { case: "instant is kept", given: DURATION_INSTANT, stored: (DURATION_INSTANT, 0) },
        Case { case: "temporary is kept with its seconds", given: DURATION_TEMPORARY, stored: (DURATION_TEMPORARY, 9000) },
        Case { case: "permanent is kept, its seconds not", given: DURATION_PERMANENT, stored: (DURATION_PERMANENT, 0) },
        Case { case: "4 is kept", given: DURATION_4, stored: (DURATION_4, 0) },
        Case { case: "innate is made permanent", given: DURATION_INNATE, stored: (DURATION_PERMANENT, 0) },
        Case { case: "death is kept", given: DURATION_DEATH, stored: (DURATION_DEATH, 0) },
        Case { case: "7 is made permanent", given: 7, stored: (DURATION_PERMANENT, 0) },
        Case { case: "100 is made permanent", given: 100, stored: (DURATION_PERMANENT, 0) },
    ];
    for Case { case, given, stored } in cases {
        let (mut w, c) = holder("");
        apply_kind(&mut w, None, c, TYPE_DAMAGE, given, 9.0);
        let e = &list_of(&w, c)[0];
        assert_eq!((e.duration_type, e.duration_ms), stored, "{case}");
    }
}

/// When a script applies an effect on the party, the effect commands shall immediately list it, one id, on each
/// active member, the creator left out when asked. [ApplyEffectOnParty 0x00672200]
#[test]
fn an_effect_on_the_party_is_listed_on_each_active_member() {
    let mut w = World::default();
    let hero = w.hero();
    let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
    let pooled = w.add(ObjectType::Creature, "p", "", w.module(), Vec3::ZERO);
    cmd(&mut w, None, hero, SET_FOLLOWER_STATE, &[O(a), I(1)]);
    cmd(&mut w, None, hero, SET_FOLLOWER_STATE, &[O(pooled), I(2)]);
    let e = cmd(&mut w, None, hero, EFFECT, &[I(BARE)]).0.remove(0);
    cmd(
        &mut w,
        None,
        hero,
        ENGINE_APPLY_EFFECT_ON_PARTY,
        &[I(0), e.clone(), F(9.0), O(hero), I(7), I(1)],
    );
    assert!(effect_on(&w, hero).is_empty(), "the creator left out");
    assert!(effect_on(&w, pooled).is_empty(), "a member not active");
    let on = effect_on(&w, a);
    assert_eq!(
        (on[0].duration_type, on[0].duration_ms, on[0].ability),
        (3, 0, 7),
        "prepared"
    );
    cmd(
        &mut w,
        None,
        hero,
        ENGINE_APPLY_EFFECT_ON_PARTY,
        &[I(2), e, F(9.0), O(hero), I(7), I(0)],
    );
    let (h, a2) = (effect_on(&w, hero), effect_on(&w, a));
    assert_eq!(
        (h[0].id, a2[1].id, h[0].duration_ms),
        (a2[0].id, h[0].id, 9000),
        "not left out: one id"
    );
    // A creator outside the party.
    let mut w = World::default();
    let hero = w.hero();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let e = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    cmd(
        &mut w,
        None,
        c,
        ENGINE_APPLY_EFFECT_ON_PARTY,
        &[I(3), e, F(0.0), O(c), I(0), I(0)],
    );
    let on = &list_of(&w, hero);
    assert_eq!(
        (on.len(), on[0].kind, on[0].creator, on[0].id),
        (1, BARE, c, 1),
        "the hero, by a stranger"
    );
    assert!(effect_on(&w, c).is_empty(), "the stranger is no member");
}

/// When a script applies EffectModifyProperty, the effect commands shall immediately add each pair's amount to the
/// property's modifier, all attributes' for -1000, and its removal shall take it off.
/// [`ScriptCommand::EffectModifyProperty` 0x00662BB0; `ApplyOrRemoveEffectModifyProperty` 0x0066B3C0: the amounts
/// negated for the removal (0x357), -1000 (0xFFFFFC18) the five attributes and the sixth]
#[test]
fn a_modify_property_effect_moves_the_properties_modifier_until_it_is_removed() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    world.properties_mut(c).unwrap().store(5, BASE, 10.0);
    // e = EffectModifyProperty(5, 2.0, -1000, 1.5, 0, 0.0); ApplyEffectModifyProperty(e).
    let stack = run(
        &mut world,
        None,
        c,
        vec![
            Op::Const(F(0.0)),
            Op::Const(I(0)),
            Op::Const(F(1.5)),
            Op::Const(I(ALL_ATTRIBUTES)),
            Op::Const(F(2.0)),
            Op::Const(I(5)),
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
    )
    .0;
    assert_eq!(
        effect_of(&stack[0]).script.ints(),
        [5],
        "the constructor keeps -1000 out: it is above 0 for none"
    );
    let o = world.properties(c).unwrap();
    let total = o.value(5, TOTAL);
    assert_eq!((o.value(5, MODIFIER), total), (2.0, 12.0), "one property");
    let mut all = effect_of(&stack[0]);
    all.script.push_int(ALL_ATTRIBUTES);
    all.script.push_float(1.5);
    let all = Value::Engine(Engine::new(EFFECT_KIND, EngineData::Effect(all)));
    let one = |command: u16, e: Value| vec![Op::Const(e), Op::Action { command, args: 1 }, Op::Retn];
    run(&mut world, None, c, one(APPLY_EFFECT_MODIFY_PROPERTY, all.clone()));
    let p = world.properties(c).unwrap();
    assert_eq!(
        (p.value(5, MODIFIER), p.value(1, MODIFIER), p.value(6, MODIFIER)),
        (5.5, 1.5, 1.5),
        "all attributes"
    );
    run(&mut world, None, c, one(REMOVE_EFFECT_MODIFY_PROPERTY, all));
    run(
        &mut world,
        None,
        c,
        one(REMOVE_EFFECT_MODIFY_PROPERTY, stack[0].clone()),
    );
    let o = world.properties(c).unwrap();
    assert_eq!(
        (o.value(5, MODIFIER), o.value(5, TOTAL), o.value(1, MODIFIER)),
        (0.0, 10.0, 0.0),
        "both removed: back where they were"
    );
    // The removal adds each change negated (`CMP [ESP+0x28],0x357` at 0x0066B4BE, FCHS at 0x0066B4CC..0x0066B4E0),
    // every pair, with no apply before it: the modifiers go below 0, and the apply after takes them back to 0.
    let d = world.add(ObjectType::Creature, "d", "d", world.module(), Vec3::ZERO);
    let mut three = effect_of(&stack[0]);
    for (property, amount) in [(6, 3.0), (9, 4.0)] {
        three.script.push_int(property);
        three.script.push_float(amount);
    }
    assert_eq!(
        (three.script.ints(), three.script.floats()),
        (&[5, 6, 9][..], &[2.0, 3.0, 4.0][..])
    );
    let three = Value::Engine(Engine::new(EFFECT_KIND, EngineData::Effect(three)));
    let modifiers = |w: &World| [5, 6, 9].map(|p| w.property(d, p, MODIFIER));
    run(&mut world, None, d, one(REMOVE_EFFECT_MODIFY_PROPERTY, three.clone()));
    assert_eq!(modifiers(&world), [-2.0, -3.0, -4.0], "removed with no apply: negated");
    run(&mut world, None, d, one(APPLY_EFFECT_MODIFY_PROPERTY, three));
    assert_eq!(modifiers(&world), [0.0, 0.0, 0.0], "then applied: back to 0");
}

/// When an effect of type 1 is applied and removed, the effects holder shall list it valid and take it off, making no
/// visual and queuing no command. [`InitHandlerTables` 0x007A1820: `ReturnZero` 0x007A185D, `ReturnTrue` 0x007A1867]
#[test]
fn a_type_1_effect_is_held_and_removed_with_nothing_done() {
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    w.visuals_mut().forget_shown();
    hand(&mut w, None, c, held(TYPE_ONE, DURATION_PERMANENT, 0, c, 1));
    assert!(!w.effects(c).unwrap()[0].invalid, "listed valid");
    assert!(
        w.orders(c).unwrap().current.is_none() && w.orders(c).unwrap().commands.is_empty(),
        "no command"
    );
    assert!(w.visuals().shown().is_empty(), "no visual");
    removed(&mut w, c, 1);
    assert!(effect_on(&w, c).is_empty(), "removed");
    assert!(w.visuals().stops().is_empty(), "no visual to stop");
}
