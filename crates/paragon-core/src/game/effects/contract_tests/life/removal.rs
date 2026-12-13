//! The effects manager's removal filters and list walk.

use super::*;
use crate::game::effects::DURATION_EQUIPPED;
use crate::game::effects::life::Notify;
use crate::game::effects::manager::Callback;

/// When a rule removes an effect by its id, the effects manager shall immediately end the valid effect of that id,
/// duration types 4, 5 and 6 spared, leaving it listed invalid. [`RemoveMatchingEffects` 0x007A0C90 with `IdIs`
/// 0x006517B0; `EndEffect` 0x007A0A90: 0x007A0A9D]
#[test]
fn a_removal_by_id_ends_the_valid_effect_of_that_id() {
    struct Case {
        name: String,
        held_effects: Vec<EffectData>,
        after: Vec<(i32, bool)>,
        told: bool,
    }

    const ASKED: i32 = 1;
    const OTHER: i32 = 2;
    let ended_already = EffectData {
        invalid: true,
        ..fx(ASKED, BARE, DURATION_PERMANENT)
    };
    let two = vec![fx(ASKED, BARE, DURATION_TEMPORARY), fx(OTHER, BARE, DURATION_PERMANENT)];
    #[rustfmt::skip]
    let mut cases: Vec<Case> = vec![
        Case { name: "the effect of the id is ended, the others left".to_string(), held_effects: two, after: vec![(ASKED, false), (OTHER, true)], told: true },
        Case { name: "type 3 is the scripts' at its removal".to_string(), held_effects: vec![fx(ASKED, 3, 3)], after: vec![(ASKED, false)], told: true },
        Case { name: "one ended already is not ended again".to_string(), held_effects: vec![ended_already], after: vec![(ASKED, false)], told: false },
        Case { name: "an id not held changes nothing".to_string(), held_effects: vec![fx(OTHER, BARE, 3)], after: vec![(OTHER, true)], told: false },
    ];
    for engine_type in [1, 2, 4, 6, 8, 9, 10, 11] {
        cases.push(Case {
            name: format!("the engine's type {engine_type} is ended and tells no script"),
            held_effects: vec![fx(ASKED, engine_type, DURATION_TEMPORARY)],
            after: vec![(ASKED, false)],
            told: false,
        });
    }
    for (duration_type, what) in [
        (DURATION_EQUIPPED, "equipped"),
        (DURATION_INNATE, "innate"),
        (DURATION_DEATH, "death"),
    ] {
        cases.push(Case {
            name: format!("an effect of the {what} duration type is spared"),
            held_effects: vec![fx(ASKED, TYPE_VISUAL_EFFECT, duration_type)],
            after: vec![(ASKED, true)],
            told: false,
        });
    }
    for Case {
        name,
        held_effects,
        after,
        told,
    } in cases
    {
        let (mut w, c) = holder("keeper");
        *w.effects_mut(c).unwrap() = held_effects.into();
        let log = rule(&mut w, None, |f| {
            crate::game::effects::life::remove_effect_by_id(&mut f.game, c, ASKED);
        })
        .1;
        assert_eq!(ids_valid(&w, c), after, "{name}");
        let expected: &[&str] = if told { &[REMOVE_EFFECT_EVENT] } else { &[] };
        assert_eq!(events(&log), expected, "{name}: the script");
    }
}

/// When a rule removes an effect by its id and the holder lists copies of it, the effects manager shall immediately
/// end each copy the filter passes on its own and stop that copy's visual, leaving a copy of duration type 4, 5 or 6
/// valid with its visual beside an ended one. [`SEffectsHolder::RemoveEffectById` 0x007A1740 through
/// `RemoveMatchingEffects` 0x007A0C90; `ForEachMatchingEffect` 0x0079F5D0 walks the list's pointers; `EndEffect`
/// 0x007A0A90 and `RemoveVisualEffect` 0x007A0150 are given the effect itself, 0x007A017E clearing its own handle]
#[test]
fn a_removal_by_id_ends_each_copy_of_the_id_on_its_own() {
    const ID: i32 = 1;
    const T: i32 = DURATION_TEMPORARY;
    const E: i32 = DURATION_EQUIPPED;
    struct Case {
        case: &'static str,
        durations: &'static [i32],
        /// Each copy after, in list order: (valid, its visual made).
        after: &'static [(bool, bool)],
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "an equipped copy listed first: the timed one after it ends", durations: &[E, T], after: &[(true, true), (false, false)] },
        Case { case: "an equipped copy listed last: the timed one before it ends", durations: &[T, E], after: &[(false, false), (true, true)] },
        Case { case: "two timed copies: both end", durations: &[T, T], after: &[(false, false), (false, false)] },
    ];
    for Case { case, durations, after } in cases {
        let (mut w, c) = holder("");
        let copies: Vec<EffectData> = durations
            .iter()
            .map(|&duration_type| EffectData {
                visual: crate::game::effects::Visual::Made,
                ..fx(ID, TYPE_VISUAL_EFFECT, duration_type)
            })
            .collect();
        *w.effects_mut(c).unwrap() = copies.into();
        rule(&mut w, None, |f| {
            crate::game::effects::life::remove_effect_by_id(&mut f.game, c, ID);
        });
        let got: Vec<(bool, bool)> = w
            .effects(c)
            .unwrap()
            .with_invalid()
            .iter()
            .map(|e| (!e.invalid, e.visual.is_made()))
            .collect();
        assert_eq!(got, after, "{case}");
    }
}

/// When a holder's walk removes its effects and keeps them listed, the effects manager shall immediately stop the
/// visual of each copy of an id, both copies staying listed and valid. [`ForEachMatchingEffect` 0x0079F5D0 walks the
/// list's pointers, each once; `RemoveEffectKeep` 0x007A0C50; `RemoveVisualEffect` 0x007A0150]
#[test]
fn a_kept_removal_stops_the_visual_of_each_copy() {
    const ID: i32 = 1;
    let (mut w, c) = holder("");
    let copy = EffectData {
        visual: crate::game::effects::Visual::Made,
        ..fx(ID, TYPE_VISUAL_EFFECT, DURATION_TEMPORARY)
    };
    *w.effects_mut(c).unwrap() = vec![copy.clone(), copy].into();
    rule(&mut w, None, |f| {
        crate::game::effects::manager::for_each_matching_effect(
            &mut f.game,
            c,
            &|_| true,
            Callback::RemoveKeep,
            Notify::Told,
        );
    });
    let got: Vec<(bool, bool)> = w
        .effects(c)
        .unwrap()
        .with_invalid()
        .iter()
        .map(|e| (!e.invalid, e.visual.is_made()))
        .collect();
    assert_eq!(got, [(true, false), (true, false)]);
}

#[test]
fn removal_tests_each_valid_effect_once_in_order_across_the_snapshot() {
    let (mut w, c) = holder("");
    let invalid = EffectData {
        invalid: true,
        ..fx(2, BARE, DURATION_TEMPORARY)
    };
    *w.effects_mut(c).unwrap() = vec![
        fx(1, 1, DURATION_TEMPORARY),
        invalid,
        fx(3, BARE, DURATION_EQUIPPED),
        fx(4, BARE, DURATION_TEMPORARY), // This scripted removal starts the snapshot walk.
        fx(5, BARE, DURATION_INNATE),
        fx(6, BARE, DURATION_DEATH),
        fx(7, BARE, DURATION_PERMANENT),
    ]
    .into();
    let calls = std::cell::RefCell::new(Vec::new());
    rule(&mut w, None, |f| {
        crate::game::effects::life::remove_effects_where(&mut f.game, c, |e| {
            calls.borrow_mut().push(e.id);
            true
        });
    });
    assert_eq!(calls.into_inner(), [1, 3, 4, 5, 6, 7]);
    assert_eq!(
        ids_valid(&w, c),
        [
            (1, false),
            (2, false),
            (3, true),
            (4, false),
            (5, true),
            (6, true),
            (7, false)
        ]
    );
}

type Filter = fn(&EffectData) -> bool;

/// When a rule removes the effects a filter picks, the effects manager shall immediately end each valid effect that
/// passes every test of the filter, sparing duration types 4, 5 and 6 unless asked. [`RemoveMatchingEffects`
/// 0x007A0C90, 0x007A0AF0; `MatchesAll` 0x00A64770; `TypeIs` 0x00651810, `IdIs` 0x006517B0, `DurationTypeIs`
/// 0x00695400]
#[test]
fn a_filtered_removal_ends_each_valid_effect_every_test_passes() {
    struct Case {
        case: &'static str,
        held_effects: &'static [(i32, i32, i32)],
        filter: Filter,
        include_protected: bool,
        ended: &'static [i32],
    }

    const T: i32 = DURATION_TEMPORARY;
    let id_2: Filter = |e| e.id == 2;
    let id_7: Filter = |e| e.id == 7;
    let type_1014: Filter = |e| e.kind == 1014;
    let not_1014: Filter = |e| e.kind != 1014;
    let temporary: Filter = |e| e.duration_type == T;
    let neither: Filter = |e| !matches!(e.duration_type, DURATION_INSTANT | DURATION_PERMANENT);
    let all: Filter = |_| true;
    #[rustfmt::skip]
    let cases: [Case; 11] = [
        Case { case: "the id asked", held_effects: &[(1, 1013, T), (2, 1013, T)], filter: id_2, include_protected: false, ended: &[2] },
        Case { case: "an id one off is not it", held_effects: &[(6, 1013, T), (8, 1013, T)], filter: id_7, include_protected: false, ended: &[] },
        Case { case: "a type that is the id asked is no id", held_effects: &[(6, 7, T)], filter: id_7, include_protected: false, ended: &[] },
        Case { case: "the type asked, not its neighbours", held_effects: &[(1, 1013, T), (2, 1014, T), (3, 1015, T)], filter: type_1014, include_protected: false, ended: &[2] },
        Case { case: "an excluded type is spared", held_effects: &[(1, 1013, T), (2, 1014, T)], filter: not_1014, include_protected: false, ended: &[1] },
        Case { case: "the duration type asked", held_effects: &[(1, 1013, T), (2, 1013, 3)], filter: temporary, include_protected: false, ended: &[1] },
        Case { case: "excluded duration types are spared", held_effects: &[(1, 1013, 1), (2, 1013, T), (3, 1013, 3)], filter: neither, include_protected: false, ended: &[2] },
        Case { case: "the protected are spared unless asked", held_effects: &[(1, 1013, 4), (2, 1013, 5), (3, 1013, 6), (4, 1013, T)], filter: all, include_protected: false, ended: &[4] },
        Case { case: "asked, the protected are ended too", held_effects: &[(1, 1013, 4), (2, 1013, 5), (3, 1013, 6)], filter: all, include_protected: true, ended: &[1, 2, 3] },
        Case { case: "asked, what the caller's filter refuses stays", held_effects: &[(1, 1013, T), (2, 1013, T), (3, 1013, 4)], filter: id_2, include_protected: true, ended: &[2] },
        Case { case: "not asked, what the filter refuses stays", held_effects: &[(1, 1013, T), (2, 1013, T), (3, 1013, 4)], filter: id_2, include_protected: false, ended: &[2] },
    ];
    for Case {
        case,
        held_effects,
        filter,
        include_protected,
        ended,
    } in cases
    {
        let (mut w, c) = holder("");
        let list: Vec<EffectData> = held_effects.iter().map(|&(id, kind, dt)| fx(id, kind, dt)).collect();
        *w.effects_mut(c).unwrap() = list.into();
        rule(&mut w, None, |f| {
            crate::game::effects::life::remove_matching_effects(&mut f.game, c, &filter, include_protected);
        });
        let after: Vec<(i32, bool)> = held_effects
            .iter()
            .map(|&(id, _, _)| (id, !ended.contains(&id)))
            .collect();
        assert_eq!(ids_valid(&w, c), after, "{case}");
    }
}

/// A case of the walk: the alphas' validity, the filter, the step at each match; then the list after as (id, valid),
/// the fade, and whether the holder was told its effects changed (none where the case does not ask it).
struct Walk {
    case: &'static str,
    validity: &'static [bool],
    filter: Filter,
    step: Callback,
    after: &'static [(i32, bool)],
    fade: f32,
    changed: Option<bool>,
}

/// When a rule walks the effects a filter picks, the effects manager shall immediately take off the list each one its
/// step is done with, ending it first if valid. [`ForEachMatchingEffect` 0x0079F5D0: 0x0079F630..0x0079F686, JZ
/// 0x0079F683, JNZ 0x0079F673, CALL 0x0079F67C, BL at 0x0079F681 and 0x0079F688, CALL 0x0079F694 (the holder told once
/// if any went); `RemoveEffectAndDrop` 0x007A0C20: 0x007A0C2F, 0x007A0C3B, 0x007A0C3D]
#[test]
fn the_walk_drops_each_match_its_step_is_done_with() {
    use Callback::{Apply, RemoveAndDrop, RemoveKeep};
    let all: Filter = |_| true;
    let not_2: Filter = |e| e.id != 2;
    let id_9: Filter = |e| e.id == 9;
    let ended: Filter = |e| e.invalid;
    let valid: Filter = |e| !e.invalid;
    #[rustfmt::skip]
    let cases = [
        Walk { case: "a valid one is ended and dropped", validity: &[true], filter: all, step: RemoveAndDrop, after: &[], fade: 1.0, changed: Some(true) },
        Walk { case: "an ended one is dropped, its handler not run again", validity: &[false], filter: all, step: RemoveAndDrop, after: &[], fade: 0.5, changed: Some(true) },
        Walk { case: "an ended and a valid one go", validity: &[false, true], filter: all, step: RemoveAndDrop, after: &[], fade: 1.0, changed: Some(true) },
        Walk { case: "one the filter refuses stays", validity: &[true, true, true], filter: not_2, step: RemoveAndDrop, after: &[(2, true)], fade: 0.5, changed: Some(true) },
        Walk { case: "a filter refusing all changes nothing", validity: &[true, true], filter: id_9, step: RemoveAndDrop, after: &[(1, true), (2, true)], fade: 0.5, changed: Some(false) },
        Walk { case: "no effects: nothing done", validity: &[], filter: all, step: RemoveAndDrop, after: &[], fade: 0.5, changed: Some(false) },
        Walk { case: "the invalid word set picks an ended one", validity: &[false, true], filter: ended, step: RemoveAndDrop, after: &[(2, true)], fade: 0.5, changed: Some(true) },
        Walk { case: "the invalid word clear picks a valid one", validity: &[false, true], filter: valid, step: RemoveAndDrop, after: &[(1, false)], fade: 1.0, changed: Some(true) },
        Walk { case: "an apply's step keeps it listed", validity: &[true], filter: all, step: Apply, after: &[(1, true)], fade: 0.5, changed: None },
        Walk { case: "a kept removal keeps it listed, valid", validity: &[true], filter: all, step: RemoveKeep, after: &[(1, true)], fade: 1.0, changed: Some(true) },
    ];
    for Walk {
        case,
        validity,
        filter,
        step,
        after,
        fade,
        changed,
    } in cases
    {
        let (mut w, c) = alphas(validity);
        rule(&mut w, None, |f| {
            crate::game::effects::manager::for_each_matching_effect(&mut f.game, c, &filter, step, Notify::Told);
        });
        assert_eq!(ids_valid(&w, c), after, "{case}");
        assert_eq!(w.model_state(c).unwrap().fade_scale, fade, "{case}: the fade");
        if let Some(changed) = changed {
            assert_eq!(
                w.creature_data(c).timers.effects_dirty,
                changed,
                "{case}: the holder told"
            );
        }
    }
}

/// If a walk's earlier step leaves a later effect outside the walk's filter, then the effects manager shall never drop
/// that effect in the walk: it stays listed and valid, its visual told to the host once. [`MatchesAll` CALL 0x0079F659
/// inside the loop; `RemoveDeathEffectHandler` 0x007A1410 starting the innate visual again]
#[test]
fn the_walk_tests_each_effect_when_it_reaches_it() {
    let mut w = World::default();
    // The hero in the same area, as for any creature whose visuals are made (`ShouldStartEffectVisual`'s level).
    let (hero, module) = (w.hero(), w.module());
    w.put_in_area(hero, module);
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    let death = EffectData {
        creator: c,
        ..fx(4, TYPE_DEATH, DURATION_DEATH)
    };
    let crust = EffectData {
        creator: c,
        visual: crate::game::effects::Visual::None,
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![VISUAL],
            ..Default::default()
        }),
        ..fx(1, TYPE_VISUAL_EFFECT, DURATION_INNATE)
    };
    *w.effects_mut(c).unwrap() = vec![death, crust].into();
    let stopped = |e: &EffectData| e.kind == TYPE_DEATH || !e.visual.is_made();
    rule(&mut w, None, |f| {
        crate::game::effects::manager::for_each_matching_effect(
            &mut f.game,
            c,
            &stopped,
            Callback::RemoveAndDrop,
            Notify::Quiet,
        );
    });
    assert_eq!(
        w.visuals().shown(),
        [(c, 1, VISUAL)],
        "the death's end showed the crust"
    );
    assert_eq!(ids_valid(&w, c), [(1, true)], "so the crust no longer passed: it stays");
}

/// When a holder is emptied quietly, the effects manager shall immediately take every effect off its list, the
/// protected too, running each valid one's handler and no REMOVE_EFFECT. [`RemoveAllEffectsAndDropQuiet` 0x007A16F0;
/// `RemoveAllEffectsAndDrop` 0x007A1570 with `RemoveEffectAndDrop` 0x007A0C20]
#[test]
fn a_quiet_drop_empties_the_holder() {
    struct Case {
        case: &'static str,
        validity: &'static [bool],
        fade: f32,
    }

    let protected = [DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH, DURATION_TEMPORARY];
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "valid ones' handlers run", validity: &[true, true, true, true], fade: 1.0 },
        Case { case: "ended ones' handlers are not run again", validity: &[false, false], fade: 0.5 },
    ];
    for Case { case, validity, fade } in cases {
        let (mut w, c) = alphas(validity);
        for (e, dt) in w.effects_mut(c).unwrap().iter_mut().zip(protected) {
            e.duration_type = dt;
        }
        rule(&mut w, None, |f| {
            crate::game::effects::suspend::remove_all_effects_and_drop_quiet(&mut f.game, c);
        });
        assert!(ids_valid(&w, c).is_empty(), "{case}");
        assert_eq!(fade_of(&w, c), fade, "{case}");
    }
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    let log = rule(&mut w, None, |f| {
        crate::game::effects::suspend::remove_all_effects_and_drop_quiet(&mut f.game, c);
    })
    .1;
    assert!(log.is_empty(), "no REMOVE_EFFECT: {log:?}");
    assert!(list_of(&w, c).is_empty(), "an innate one too");
}
