//! Totals and multipliers contributed by listed effects.

use super::*;

fn apply_upkeep(w: &mut World, c: u32, cost: f32) {
    let e = made(w, None, c, TYPE_UPKEEP);
    let e = set(w, c, SET_EFFECT_FLOAT, e, 0, Value::Float(cost));
    apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
}

/// Upkeep is the sum of script float 0 for valid effects of type 1016. Vanilla's removal loop at 0x007A09B2 counts
/// effects already ended but still listed, which leaves a stale cost after consecutive removals (#523).
#[test]
fn upkeep_effects_give_the_creature_the_sum_of_their_cost() {
    let (mut w, c) = holder("");
    let cost = |w: &World| upkeep_of(w, c);
    apply_upkeep(&mut w, c, -20.0);
    assert_eq!(cost(&w), -20.0, "the first costs its own");
    apply_upkeep(&mut w, c, -30.0);
    assert_eq!(cost(&w), -50.0, "a second adds its own");
    apply_kind(&mut w, None, c, 1014, DURATION_PERMANENT, 0.0);
    assert_eq!(cost(&w), -50.0, "another type changes nothing");
    let first = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, first);
    assert_eq!(cost(&w), -30.0, "the removed one's left out");
    let second = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, second);
    assert_eq!(list_of(&w, c).with_invalid().iter().filter(|e| e.invalid).count(), 2);
    assert_eq!(cost(&w), 0.0, "both ended effects stop costing before cleanup");
    update(&mut w, None, c);
    assert!(list_of(&w, c).with_invalid().iter().all(|e| e.kind != TYPE_UPKEEP));
    assert_eq!(cost(&w), 0.0, "cleanup leaves the cost at zero");

    {
        // The applied effect's own cost first, then the listed ones in their order.
        let (mut w, c) = holder("");
        apply_upkeep(&mut w, c, 0.1);
        apply_upkeep(&mut w, c, 0.1);
        apply_upkeep(&mut w, c, 0.6);
        assert_eq!(
            upkeep_of(&w, c),
            (0.6_f32 + 0.1) + 0.1,
            "the new one's own, then the listed in order"
        );
    }
}

#[test]
fn applying_upkeep_skips_ended_effects_waiting_for_cleanup() {
    let (mut w, c) = holder("");
    apply_upkeep(&mut w, c, -20.0);
    apply_upkeep(&mut w, c, -30.0);
    let first = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, first);
    assert!(list_of(&w, c).with_invalid().iter().any(|e| e.invalid));
    apply_upkeep(&mut w, c, -10.0);
    assert_eq!(upkeep_of(&w, c), -40.0);
}

#[test]
fn refused_upkeep_leaves_the_existing_cost() {
    let with_cost = |c: u32, id: i32, cost: f32| EffectData {
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            floats: vec![cost],
            ..Default::default()
        }),
        ..held(TYPE_UPKEEP, DURATION_PERMANENT, 0, c, id)
    };
    let mut w = World::default();
    let rejecter = drawn(&mut w, "rejecter");
    w.effects_mut(rejecter).unwrap().push(with_cost(rejecter, 2, -30.0));
    applied_again(&mut w, rejecter);
    assert_eq!(upkeep_of(&w, rejecter), -30.0, "the reapplied effect costs once");
    hand(&mut w, None, rejecter, with_cost(rejecter, 1, -20.0));
    assert!(w.effects(rejecter).unwrap().iter().find(|e| e.id == 1).unwrap().invalid);
    assert_eq!(upkeep_of(&w, rejecter), -30.0, "only the existing effect costs");
    applied_again(&mut w, rejecter);
    assert_eq!(upkeep_of(&w, rejecter), -30.0, "the listed refusal still costs nothing");

    let c = drawn(&mut w, "keeper");
    hand(&mut w, None, c, with_cost(c, 1, -30.0));
    let instant = EffectData {
        duration_type: DURATION_INSTANT,
        priority: 10,
        animation: 5,
        ..with_cost(c, 2, -20.0)
    };
    hand(&mut w, None, c, instant);
    assert!(w.effects(c).unwrap().iter().find(|e| e.id == 2).unwrap().invalid);
    assert_eq!(upkeep_of(&w, c), -30.0, "the refused instant animation adds no cost");

    // A sync upkeep effect refused under a stronger top effect never reaches the sum (0x007A1103).
    let c = drawn(&mut w, "keeper");
    w.effects_mut(c).unwrap().push(EffectData {
        priority: 50,
        animation: 1,
        ..held(1014, DURATION_PERMANENT, 0, c, 1)
    });
    w.creature_data_mut(c).ability_upkeep_cost = 7.0;
    let e = EffectData {
        priority: 10,
        animation: 5,
        ability: 90133,
        ..with_cost(c, 2, -20.0)
    };
    let log = hand(&mut w, Some(&SYNC_ROWS), c, e);
    assert!(log.iter().all(|l| l != APPLY_EFFECT), "{log:?}");
    assert!(w.effects(c).unwrap().iter().find(|e| e.id == 2).unwrap().invalid);
    assert_eq!(
        w.creature_data(c).ability_upkeep_cost,
        7.0,
        "a sync refusal leaves the cost"
    );
}

/// When a movement rate effect (9 or 11) is applied or removed, the effects holder shall immediately give the
/// creature's speed the product of its valid ones' engine float 1. [`GetEffectFloatProduct` 0x0079F910,
/// `ApplyMovementRate` 0x007A0610, `RemoveMovementRate` 0x007A0690; `MovementController::GetSpeed` 0x00A63120]
#[test]
fn movement_rate_effects_multiply_the_creatures_speed() {
    // What the creature's controller moves at: the table speed plus the catch-up, times the product (0x00A63195,
    // 0x00A6319D, 0x00A631A4).
    const RUN: f32 = 4.0;
    const CATCH_UP: f32 = 1.0;
    /// The creature's appearance runs at [`RUN`].
    const RUNS: Tables = Tables {
        floats: &[(crate::tables::apr_base::ID, "Game_RunSpeed", ANY, RUN)],
        ..Tables::NONE
    };

    let factor = |w: &mut World, c: u32, kind: i32, by: f32| {
        let e = made(w, None, c, kind);
        let e = set(w, c, SET_EFFECT_ENGINE_FLOAT, e, 1, Value::Float(by));
        apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
    };
    let (mut w, c) = holder("");
    let speed = |w: &World| speed_of(w, c);
    factor(&mut w, c, TYPE_MOVEMENT_RATE, 1.5);
    assert_eq!(speed(&w), Some(1.5));
    factor(&mut w, c, TYPE_MOVEMENT_RATE_DEBUFF, 0.5);
    assert_eq!(speed(&w), Some(0.75), "both types in one product");
    remove_kind(&mut w, c, TYPE_MOVEMENT_RATE);
    assert_eq!(speed(&w), Some(0.5), "without the removed one");
    remove_kind(&mut w, c, TYPE_MOVEMENT_RATE_DEBUFF);
    assert_eq!(speed(&w), Some(1.0));

    let mut w = World::default();
    let c = drawn(&mut w, "");
    let rate = |kind: i32, id: i32, by: f32| {
        let mut e = held(kind, DURATION_PERMANENT, 0, c, id);
        e.engine.set_floats(vec![0.0, by]);
        e
    };
    let moves = |w: &World| crate::ai::movement::get_speed(w, &RUNS, c, crate::ai::movement::SpeedColumn::Run);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(near(moves(&w), RUN), "no effect: the table speed");
    hand(&mut w, None, c, rate(TYPE_MOVEMENT_RATE, 1, 1.5));
    assert!(near(moves(&w), RUN * 1.5), "a haste: {}", moves(&w));
    hand(&mut w, None, c, rate(TYPE_MOVEMENT_RATE_DEBUFF, 2, 0.5));
    assert!(near(moves(&w), RUN * 1.5 * 0.5), "a haste and a slow: {}", moves(&w));
    w.party_state_mut().catch_up.insert(c, CATCH_UP);
    assert!(
        near(moves(&w), (RUN + CATCH_UP) * 1.5 * 0.5),
        "the catch-up before the product: {}",
        moves(&w)
    );
    w.party_state_mut().catch_up.remove(&c);
    removed(&mut w, c, 1);
    assert!(near(moves(&w), RUN * 0.5), "the haste removed: {}", moves(&w));
    removed(&mut w, c, 2);
    assert!(near(moves(&w), RUN), "none left: {}", moves(&w));
}

/// When an alpha effect (10) is applied or removed, the effects holder shall immediately give the holder's fade the
/// product of its valid ones' engine float 1, a missing float reading 0. [`ApplyAlpha` 0x007A06F0, `RemoveAlpha`
/// 0x0079FA30, `GetEffectFloatProduct` 0x0079F910]
#[test]
fn alpha_effects_multiply_the_holders_fade() {
    struct Case {
        case: &'static str,
        placeable: bool,
        held_effects: Vec<EffectData>,
        handed: EffectData,
        fade: f32,
    }

    let factor = |w: &mut World, c: u32, by: f32| {
        let e = made(w, None, c, TYPE_ALPHA);
        let e = set(w, c, SET_EFFECT_ENGINE_FLOAT, e, 1, Value::Float(by));
        apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
    };
    let (mut w, c) = holder("");
    factor(&mut w, c, 0.5);
    factor(&mut w, c, 0.5);
    assert_eq!(fade_of(&w, c), 0.25, "two in one product");
    let first = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, first);
    assert_eq!(fade_of(&w, c), 0.5, "without the removed one");
    remove_kind(&mut w, c, TYPE_ALPHA);
    assert_eq!(fade_of(&w, c), 1.0, "none left");

    let alpha = |id: i32, floats: &[f32], invalid: bool| {
        let mut e = fx(id, TYPE_ALPHA, DURATION_PERMANENT);
        e.engine.set_floats(floats.to_vec());
        e.invalid = invalid;
        e
    };
    let other = |id: i32, kind: i32| {
        let mut e = fx(id, kind, DURATION_PERMANENT);
        e.engine.set_floats(vec![0.0, 0.25]);
        e
    };
    let ended_and_others = vec![
        alpha(2, &[0.0, 0.25], true),
        other(3, TYPE_MOVEMENT_RATE),
        other(4, TYPE_MOVEMENT_RATE_DEBUFF),
    ];
    #[rustfmt::skip]
    let cases: [Case; 4] = [
        Case { case: "ended alphas and other types add nothing", placeable: false, held_effects: ended_and_others, handed: alpha(1, &[0.0, 0.5], false), fade: 0.5 },
        Case { case: "one with no engine floats fades out", placeable: false, held_effects: vec![alpha(1, &[0.0, 0.5], false)], handed: alpha(2, &[], false), fade: 0.0 },
        Case { case: "engine float 0 alone is no factor", placeable: false, held_effects: vec![alpha(1, &[0.0, 0.5], false)], handed: alpha(2, &[0.5], false), fade: 0.0 },
        Case { case: "a placeable fades as a creature does", placeable: true, held_effects: vec![], handed: alpha(1, &[0.0, 0.5], false), fade: 0.5 },
    ];
    for Case {
        case,
        placeable,
        held_effects,
        handed,
        fade,
    } in cases
    {
        let (mut w, area) = world();
        let o = if placeable {
            let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
            w.activity_mut(p).unwrap().active = true;
            p
        } else {
            creature(&mut w, area, 0, Vec3::ZERO)
        };
        *w.effects_mut(o).unwrap() = held_effects.into();
        hand(&mut w, None, o, handed);
        assert_eq!(fade_of(&w, o), fade, "{case}");
        assert_eq!(speed_of(&w, o), None, "{case}: the speed left alone");
    }
}

/// If a movement rate effect's holder is not a creature, then the effects holder shall never change the holder's
/// speed or fade for it. [the holder's slot 0x58: `CCCreature::SetMovementSpeedMultiplier` 0x006A3700, the base's empty
/// slot 0x00455850 elsewhere; CALL EDX at 0x007A067A and 0x007A06E0]
#[test]
fn a_placeables_movement_rate_effects_change_nothing() {
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.activity_mut(p).unwrap().active = true;
    let fade = fade_of(&w, p);
    let rate = |id: i32, kind: i32, by: f32| {
        let mut e = held(kind, DURATION_PERMANENT, 0, p, id);
        e.engine.set_floats(vec![0.0, by]);
        e
    };
    // (case, the effect handed)
    let cases = [
        ("a haste", rate(1, TYPE_MOVEMENT_RATE, 1.5)),
        ("a slow", rate(2, TYPE_MOVEMENT_RATE_DEBUFF, 0.5)),
        ("a negative debuff", rate(3, TYPE_MOVEMENT_RATE_DEBUFF, -3.0)),
    ];
    for (case, e) in cases {
        hand(&mut w, None, p, e);
        assert_eq!(
            (
                w.creature(p).and_then(|c| c.speed_multiplier),
                w.model_state(p).unwrap().fade_scale
            ),
            (None, fade),
            "{case}"
        );
    }
    assert!(list_of(&w, p).iter().all(|e| !e.invalid), "held all the same");
    removed(&mut w, p, 1);
    assert_eq!(speed_of(&w, p), None, "removed");
}
