use super::*;
use crate::game::effects::Visual;

/// The visual effects' row these tests' innate visuals show.
const CRUST: i32 = 77;

/// An effect of `kind` and `duration_type` whose visual is made from [`CRUST`], with id `id`.
fn made_visual(kind: i32, duration_type: i32, c: u32, id: i32) -> EffectData {
    let mut e = held(kind, duration_type, 0, c, id);
    e.engine.set_ints(vec![0, 0, CRUST]);
    e.visual = Visual::Made;
    e
}

/// An effect of `kind` and `duration_type` with no visual made yet, its script row [`CRUST`].
fn unmade_visual(kind: i32, duration_type: i32, c: u32, id: i32) -> EffectData {
    let mut e = held(kind, duration_type, 0, c, id);
    e.script.set_ints(vec![CRUST]);
    e.visual = Visual::None;
    e
}

/// When a dead creature's health rises above 0, the creature shall immediately remove its innate interactive-marker
/// effects (type 2, duration type 5), and no other. [OnHealthChanged 0x006BC4B0: RemoveInnateType2Effects 0x0069B830 at
/// 0x006BC638]
#[test]
fn a_revive_removes_the_innate_interactive_markers() {
    struct Case {
        case: &'static str,
        simulate: bool,
        ids: &'static [i32],
    }
    #[rustfmt::skip]
    const CASES: [Case; 2] = [
        Case { case: "a revive", simulate: false, ids: &[2, 3] },
        Case { case: "under a held simulated death too", simulate: true, ids: &[2, 3, 4] },
    ];
    for Case { case, simulate, ids } in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        *w.effects_mut(c).unwrap() = vec![
            held(2, DURATION_INNATE, 0, c, 1),
            held(2, DURATION_TEMPORARY, 0, c, 2),
            held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 3),
        ]
        .into();
        if simulate {
            simulating(&mut w, c, 4);
        }
        w.set_dead_for_test(c, true);
        rule(&mut w, None, |f| {
            crate::world::creature::life::set_property(
                &mut f.game,
                c,
                crate::game::combat::HEALTH,
                crate::world::properties::CURRENT,
                1.0,
            );
        });
        let valid: Vec<_> = effect_on(&w, c).iter().map(|e| e.id).collect();
        assert_eq!(valid, ids, "{case}");
    }
}

/// When a script removes effects from a creature, the effects manager shall never end its death effect: only its health
/// rising does. [RemoveMatchingEffects 0x007A0C90 spares duration type 6; RemoveDeathEffects 0x007A0D30, the holder's
/// slot 21, from OnHealthChanged 0x006BC4B0]
#[test]
fn a_death_effect_goes_only_by_the_creatures_health_rising() {
    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    write_health(&mut w, c, 0.0);
    assert_eq!(deaths(&w, c), 1, "health reaching 0 adds the death effect");
    remove_kind(&mut w, c, 0);
    remove_kind(&mut w, c, TYPE_DEATH);
    for handle in get_effects(&mut w, c) {
        remove_handle(&mut w, c, handle);
    }
    assert_eq!(deaths(&w, c), 1, "no removal takes it");
    write_health(&mut w, c, 20.0);
    assert_eq!(deaths(&w, c), 0);
}

/// When a creature's health rises above 0 under its death effect, the effects manager shall immediately run
/// REMOVE_EFFECT (34) on its script with the death effect, invalid in it. [RemoveDeathEffectHandler 0x007A1410,
/// RaiseRemoveEffect at 0x007A1442; EndEffect 0x007A0A90 marks it first]
#[test]
fn a_deaths_removal_runs_remove_effect_with_the_death_invalid() {
    let (mut w, c) = holder("keeper");
    write_health(&mut w, c, 20.0);
    write_health(&mut w, c, 0.0);
    let id = the_death(&w, c).id.to_string();
    let log = write_health(&mut w, c, 20.0);
    // The event's type, the effect's type, its integer 0, its id; GetHasEffects passes over it, the only effect.
    assert_eq!(log.len(), 5, "{log:?}");
    assert_eq!(log[..2], [REMOVE_EFFECT_EVENT, "7"]);
    assert_eq!(log[3..], [id.as_str(), "0"]);
}

/// When a death effect stands on its holder, the effects manager shall immediately have the host stop the visual of
/// each valid innate (5) visual effect (type 4), every effect kept listed and valid. [ApplyDeathEffectHandler
/// 0x007A12E0: the matchers 0x007A137D-0x007A13D2 ANDed 0x00A64770, callback 0x007A0C50 answering 3; RemoveVisualEffect
/// 0x007A0150]
#[test]
fn a_standing_death_stops_the_innate_visuals() {
    struct Case {
        case: &'static str,
        before: fn(u32) -> EffectData,
        stops: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 5] = [
        Case { case: "a valid innate visual", before: |c| made_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1), stops: true },
        Case { case: "an invalid innate visual", before: |c| invalid(made_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1)), stops: false },
        Case { case: "a temporary visual", before: |c| made_visual(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, c, 1), stops: false },
        Case { case: "a permanent visual", before: |c| made_visual(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, c, 1), stops: false },
        Case { case: "an innate effect of another type", before: |c| made_visual(1014, DURATION_INNATE, c, 1), stops: false },
    ];
    for Case { case, before, stops } in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        let e = before(c);
        let kept = (e.id, e.invalid);
        *w.effects_mut(c).unwrap() = vec![e].into();
        give_death(&mut w, c, vec![3, 1]);
        let faded: &[(u32, i32, bool)] = if stops { &[(c, 1, false)] } else { &[] };
        assert_eq!(w.visuals().stops(), faded, "{case}: stopped with its fade");
        let first = &list_of(&w, c)[0];
        assert_eq!((first.id, first.invalid), kept, "{case}: kept listed as it was");
    }
    // The creature's own death, its health reaching 0: the innate visual stopped with its fade, the lasting one shown.
    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    apply_visual(&mut w, c, VISUAL, DURATION_PERMANENT);
    let ids: Vec<i32> = list_of(&w, c).with_invalid().iter().map(|e| e.id).collect();
    let [innate, permanent] = ids[..] else {
        panic!("{ids:?}")
    };
    write_health(&mut w, c, 0.0);
    assert_eq!(w.visuals().stops(), [(c, innate, false)], "the innate one's, faded");
    let kept: Vec<(i32, bool, bool)> = list_of(&w, c)
        .with_invalid()
        .iter()
        .filter(|e| e.kind == TYPE_VISUAL_EFFECT)
        .map(|e| (e.id, e.invalid, e.visual.is_made()))
        .collect();
    assert_eq!(
        kept,
        [(innate, false, false), (permanent, false, true)],
        "both kept, the lasting one shown"
    );
}

/// When a death effect is removed, the effects manager shall immediately make again the visual of each valid innate (5)
/// visual effect (type 4), and of no other effect. [RemoveDeathEffectHandler 0x007A1410: the matchers
/// 0x007A1460-0x007A14BC, the apply 0x007A0E30 as callback at 0x007A14C1; ApplyVisualEffect 0x007A00A0]
#[test]
fn a_deaths_removal_makes_the_innate_visuals_again() {
    const DEATH_ID: i32 = 4;
    struct Case {
        case: &'static str,
        beside: fn(u32) -> EffectData,
        made: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "a valid innate visual", beside: |c| unmade_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1), made: true },
        Case { case: "an invalid innate visual", beside: |c| invalid(unmade_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1)), made: false },
        Case { case: "a temporary visual", beside: |c| unmade_visual(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, c, 1), made: false },
        Case { case: "an innate interactive marker", beside: |c| unmade_visual(2, DURATION_INNATE, c, 1), made: false },
    ];
    // (removal, how the death is removed)
    const REMOVALS: [(&str, fn(&mut World, u32)); 2] = [
        ("its removal", |w, c| {
            rule(w, None, |f| {
                crate::game::effects::life::remove_effect(&mut f.game, c, DEATH_ID);
            });
        }),
        ("a quiet removal", |w, c| {
            rule(w, None, |f| {
                crate::game::effects::suspend::remove_all_effects_and_drop_quiet(&mut f.game, c);
            });
        }),
    ];
    for (removal, remove) in REMOVALS {
        for Case { case, beside, made } in CASES {
            let mut w = World::default();
            w.interface_mut().loot_shimmer = true;
            let c = drawn(&mut w, "");
            let death = held(TYPE_DEATH, DURATION_DEATH, 0, c, DEATH_ID);
            // The death first: a quiet removal walks the list in order, so the effect beside it is still valid.
            *w.effects_mut(c).unwrap() = vec![death, beside(c)].into();
            remove(&mut w, c);
            let expected = if made { vec![(c, 1, CRUST)] } else { Vec::new() };
            assert_eq!(w.visuals().shown(), expected, "{removal}, {case}");
        }
    }
}

/// If a death is removed with the holder's events off (a quiet removal), then the effects manager shall never run
/// REMOVE_EFFECT or APPLY_EFFECT for it or for the visuals it makes again. [RaiseRemoveEffect tests +4 at 0x007A0852;
/// RemoveAllEffectsAndDropQuiet 0x007A16F0; ApplyEffect 0x007A0E30 reads +4]
#[test]
fn a_quiet_removal_of_a_death_runs_no_event() {
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    let crust = unmade_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1);
    *w.effects_mut(c).unwrap() = vec![held(TYPE_DEATH, DURATION_DEATH, 0, c, 4), crust].into();
    let log = rule(&mut w, None, |f| {
        crate::game::effects::suspend::remove_all_effects_and_drop_quiet(&mut f.game, c);
    })
    .1;
    assert!(log.is_empty(), "no event: {log:?}");
    assert!(effect_on(&w, c).is_empty(), "dropped");
}

/// Reviving a creature during its pending death delay cancels its `Deaths::dying` record so advancing past the
/// original death deadline neither zeroes its health nor fires `EVENT_TYPE_DEATH`.
#[test]
fn reviving_during_death_delay_cancels_pending_death() {
    let (mut w, c) = holder("keeper");
    write_health(&mut w, c, 20.0);
    write_health(&mut w, c, 0.0);
    assert!(
        w.deaths().dying.iter().any(|d| d.creature == c),
        "death effect schedules pending death"
    );

    // Revive while the death delay is still pending.
    write_health(&mut w, c, 20.0);
    assert!(
        !w.deaths().dying.iter().any(|d| d.creature == c),
        "removing the last valid death effect must cancel pending death"
    );
    assert!(!w.creature_dead(c));

    // Advance past DEATH_DELAY and run effect/death expiry: creature stays alive with full health and no DEATH event.
    w.advance_clock(crate::game::effects::death::DEATH_DELAY + 1.0);
    let mut game = crate::game::Game::bare(&mut w);
    crate::game::effects::age::expire_effects_in(&mut game);
    assert!(!w.creature_dead(c), "revived creature must not be killed again");
    assert_eq!(w.health_of(c), 20);
}
