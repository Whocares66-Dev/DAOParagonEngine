use super::*;
use crate::game::commands::WAIT;
use crate::game::effects::death::{DIE_ANIMATION, death_placement, death_shown, get_death_animation};

/// When the death animation of a row is asked, the death sub-action shall immediately answer table 102's (sync) or
/// 103's (unsync) cell in CastAnim (the cast byte) or React, a 0 or missing cell being Die. [GetDeathAnimation
/// 0x005CA740: 0x005CA75C, 0x005CA775, 0x005CA796, 0x005CA79A; with no tables at all 0, 0x005CA751]
#[test]
fn the_death_animation_is_the_death_tables_cell_or_die() {
    const CELLS: Tables = Tables {
        ints: &[
            (102, "React", 3, 321),
            (102, "CastAnim", 3, 107),
            (102, "React", 4, 321),
            (103, "React", 3, 260),
            (103, "CastAnim", 3, 108),
            (103, "React", 5, 5),
            (103, "React", 6, -4),
            (103, "React", 7, 0),
            (103, "CastAnim", 8, 9),
        ],
        ..Tables::NONE
    };
    struct Case {
        case: &'static str,
        tables: Option<&'static Tables>,
        row: i32,
        unsync: bool,
        cast: bool,
        answer: i32,
    }
    #[rustfmt::skip]
    const CASES: [Case; 14] = [
        Case { case: "sync, React", tables: Some(&CELLS), row: 3, unsync: false, cast: false, answer: 321 },
        Case { case: "unsync, React", tables: Some(&CELLS), row: 3, unsync: true, cast: false, answer: 260 },
        Case { case: "sync, the cast byte's CastAnim", tables: Some(&CELLS), row: 3, unsync: false, cast: true, answer: 107 },
        Case { case: "unsync, the cast byte's CastAnim", tables: Some(&CELLS), row: 3, unsync: true, cast: true, answer: 108 },
        Case { case: "a positive cell is the answer", tables: Some(&CELLS), row: 5, unsync: true, cast: false, answer: 5 },
        Case { case: "a negative cell is the answer", tables: Some(&CELLS), row: 6, unsync: true, cast: false, answer: -4 },
        Case { case: "a 0 cell is Die", tables: Some(&CELLS), row: 7, unsync: true, cast: false, answer: DIE_ANIMATION },
        Case { case: "a cell of the other column only is Die", tables: Some(&CELLS), row: 8, unsync: true, cast: false, answer: DIE_ANIMATION },
        Case { case: "a row with no cell is Die", tables: Some(&CELLS), row: 9, unsync: true, cast: false, answer: DIE_ANIMATION },
        Case { case: "the sync table without the unsync row is Die", tables: Some(&CELLS), row: 5, unsync: false, cast: false, answer: DIE_ANIMATION },
        Case { case: "a deathblow's cast without CastAnim is Die, not React", tables: Some(&CELLS), row: 4, unsync: false, cast: true, answer: DIE_ANIMATION },
        Case { case: "no table at hand is Die", tables: Some(&Tables::NONE), row: 1, unsync: false, cast: true, answer: DIE_ANIMATION },
        Case { case: "no tables at all answer 0, sync", tables: None, row: 3, unsync: false, cast: false, answer: 0 },
        Case { case: "no tables at all answer 0, unsync cast", tables: None, row: 3, unsync: true, cast: true, answer: 0 },
    ];
    for Case {
        case,
        tables,
        row,
        unsync,
        cast,
        answer,
    } in CASES
    {
        let data = tables.map(|t| t as &dyn Data);
        assert_eq!(
            get_death_animation(data.unwrap_or(&crate::game::NO_TABLES), row, unsync, cast),
            answer,
            "{case}"
        );
    }
}

/// When a death effect is applied, the effects manager shall immediately make it of the death duration (6) and of
/// animation priority 999, whatever it was given. [ApplyDeathEffectHandler 0x007A12E0: 0x007A131F, 0x007A1326]
#[test]
fn an_applied_death_is_of_the_death_duration_and_priority_999() {
    // (case, how the death is given)
    const CASES: [(&str, fn(&mut World, u32)); 2] = [
        ("a script's permanent death of priority 5", |w, c| {
            _ = give_death(w, c, vec![3, 1]);
        }),
        ("the creature's own at health 0", |w, c| _ = own_death(w, c)),
    ];
    for (case, give) in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        give(&mut w, c);
        let e = the_death(&w, c);
        assert_eq!(
            (e.duration_type, e.priority),
            (DURATION_DEATH, DEATH_PRIORITY),
            "{case}"
        );
    }
}

/// When a death effect is applied, the effects manager shall immediately take as its animation its row's (script int 0)
/// React in the sync table when its script int 1 is not 0, else in the unsync one. [ApplyDeathEffectHandler 0x007A12E0:
/// 0x007A132D-0x007A1358; GetDeathAnimation 0x005CA740]
#[test]
fn an_applied_deaths_animation_is_its_rows_react() {
    struct Case {
        case: &'static str,
        ints: &'static [i32],
        animation: i32,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "a sync death, table 102", ints: &[3, 1], animation: 321 },
        Case { case: "an unsync death, table 103", ints: &[3, 0], animation: 261 },
        Case { case: "any int 1 but 0 is sync", ints: &[1, 2], animation: 322 },
        Case { case: "a row with no cell is Die", ints: &[5, 0], animation: DIE_ANIMATION },
    ];
    for Case { case, ints, animation } in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        give_death(&mut w, c, ints.to_vec());
        assert_eq!(the_death(&w, c).animation, animation, "{case}");
    }
}

/// When a death effect is applied, the effects manager shall immediately set its engine int 3, which a save writes, to
/// 1 when its script int 1 is 0 (an unsync death), and write none for a sync one. [ApplyDeathEffectHandler 0x007A12E0:
/// 0x007A135D, JZ 0x007A1369; GetInteger 0x00A5A220 reads a missing int as 0]
#[test]
fn an_unsync_death_is_marked_in_its_engine_int_3() {
    struct Case {
        case: &'static str,
        give: fn(&mut World, u32),
        int3: Option<i32>,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "int 1 is 0", give: |w, c| _ = give_death(w, c, vec![3, 0]), int3: Some(1) },
        Case { case: "int 1 is missing", give: |w, c| _ = give_death(w, c, vec![3]), int3: Some(1) },
        Case { case: "the creature's own, int 0 alone", give: |w, c| _ = own_death(w, c), int3: Some(1) },
        Case { case: "a sync death", give: |w, c| _ = give_death(w, c, vec![3, 1]), int3: None },
    ];
    for Case { case, give, int3 } in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        give(&mut w, c);
        assert_eq!(the_death(&w, c).engine.ints().get(3).copied(), int3, "{case}");
    }
}

/// When the host asks how a creature's death is shown, the effects holder shall immediately answer its first valid
/// death effect's animation and whether it is sync: engine int 3 not 1 and script int 1 not 0. [ExecuteEffect
/// 0x007AAC10, its GetInteger(3) at 0x007AB1B7; ApplyDeathEffectHandler 0x007A12E0]
#[test]
fn a_deaths_show_is_its_animation_and_whether_it_is_sync() {
    // (case, how the death is given by the attacker to the target, the answer)
    type Give = fn(&mut World, u32, u32);
    struct Case {
        case: &'static str,
        give: Give,
        answer: Option<(i32, bool)>,
    }
    #[rustfmt::skip]
    const CASES: [Case; 6] = [
        Case { case: "a deathblow with a row is sync", give: |w, a, t| deathblow(w, a, t, 3, 0), answer: Some((321, true)) },
        Case { case: "a deathblow without a row is unsync", give: |w, a, t| deathblow(w, a, t, 0, 0), answer: Some((260, false)) },
        Case { case: "a blow at a large creature's spot is unsync", give: |w, a, t| deathblow(w, a, t, 3, 1), answer: Some((321, false)) },
        Case { case: "a death from before the handler's mark is told by int 1", give: |w, _, t| kept_death(w, t), answer: Some((250, false)) },
        Case { case: "an invalid death answers none", give: |w, _, t| invalid_death(w, t), answer: None },
        Case { case: "no death answers none", give: |_, _, _| {}, answer: None },
    ];
    for Case { case, give, answer } in CASES {
        let mut w = World::default();
        let attacker = drawn(&mut w, "");
        let target = drawn(&mut w, "keeper");
        give(&mut w, attacker, target);
        assert_eq!(death_shown(&w, target), answer, "{case}");
    }
}

/// A deathblow's kill with the death tables at hand.
fn deathblow(w: &mut World, attacker: u32, target: u32, row: i32, placement: i32) {
    rule(w, Some(&DEATH_ROWS), |f| {
        crate::game::effects::death::deathblow_death(&mut f.game, attacker, target, row, placement);
    });
}

/// A death effect a save of an older Paragon keeps: animation 250, script int 0 alone, no engine int 3.
fn kept_death(w: &mut World, c: u32) {
    let script = DataArrays::from(Lists {
        ints: vec![1],
        ..Lists::default()
    });
    let death = EffectData {
        kind: TYPE_DEATH,
        animation: 250,
        script,
        ..EffectData::default()
    };
    w.effects_mut(c).unwrap().push(death);
}

/// When the host asks where a death places its creature, the effects holder shall immediately answer none for a
/// creature with no valid death effect or with an unsync one. [PlayEffectOneShotPlaced 0x007A7290 is the sync death's
/// alone; SyncEffectPlacement 0x007A6DA0]
#[test]
fn an_unsync_death_places_its_creature_nowhere() {
    let (mut w, killer, v) = victim();
    assert_eq!(death_placement(&w, &DEATH_ROWS, v), None, "no death effect");
    apply_by(&mut w, None, killer, v, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    assert_eq!(death_placement(&w, &DEATH_ROWS, v), None, "an unsync death");
}

/// When a deathblow kills, the effects holder shall immediately apply to the target a death effect created by the
/// attacker, its script ints the row and 1, or 1 and 0 without a row. [CommandDeathBlow's start 0x00745E10:
/// 0x007461A6-0x00746234]
#[test]
fn a_deathblow_applies_a_death_created_by_the_attacker() {
    struct Case {
        case: &'static str,
        row: i32,
        ints: &'static [i32],
    }
    const CASES: [Case; 2] = [
        Case {
            case: "with a row",
            row: 3,
            ints: &[3, 1],
        },
        Case {
            case: "without a row",
            row: 0,
            ints: &[1, 0],
        },
    ];
    for Case { case, row, ints } in CASES {
        let mut w = World::default();
        let attacker = drawn(&mut w, "");
        let target = drawn(&mut w, "keeper");
        let log = rule(&mut w, Some(&DEATH_ROWS), |f| {
            crate::game::effects::death::deathblow_death(&mut f.game, attacker, target, row, 0);
        })
        .1;
        assert_eq!(
            log.first().map(String::as_str),
            Some(APPLY_EFFECT),
            "{case}: APPLY_EFFECT"
        );
        let e = the_death(&w, target);
        assert_eq!(
            (e.creator, e.script.ints(), e.invalid),
            (attacker, ints, false),
            "{case}"
        );
    }
}

/// When a creature's health reaches 0, the effects holder shall immediately apply to it a death effect of its own (its
/// creator), script int 0 alone at 1, its APPLY_EFFECT run. [SEffectsHolder::ApplyDeathEffect 0x007A1A40: 0x007A1AB4;
/// OnHealthChanged 0x006BC4B0 at 0x006BC512]
#[test]
fn health_reaching_0_applies_the_creatures_own_death() {
    let (mut w, c) = holder("keeper");
    write_health(&mut w, c, 20.0);
    let log = write_health(&mut w, c, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"]);
    let death = the_death(&w, c);
    assert_eq!(
        (death.creator, death.script.ints(), death.invalid),
        (c, &[1][..], false)
    );
}

/// If a holder lists a valid death-duration effect, then the effects manager shall immediately list another
/// death-duration effect invalid, with no apply and no event. [EffectsManager::AddEffect 0x007A1920: 0x007A1975,
/// CollectMatchingEffects 0x00A64950 at 0x007A19A3, 0x007A19F0, 0x007A19FA]
#[test]
fn a_second_death_duration_effect_is_listed_invalid_unapplied() {
    // (case, what the holder is given first, the second effect given: what the scripts printed, whether it is applied)
    type Give = fn(&mut World, u32) -> Vec<String>;
    struct Case {
        case: &'static str,
        first: Give,
        second: Give,
        applied: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 5] = [
        Case { case: "a second death", first: apply_death_kind, second: apply_death_kind, applied: false },
        Case { case: "another type of the death duration", first: |w, c| hold(w, c, 1014, DURATION_DEATH), second: |w, c| hold(w, c, 1015, DURATION_DEATH), applied: false },
        Case { case: "a second deathblow", first: blow, second: blow, applied: false },
        Case { case: "another duration beside a death", first: |w, c| hold(w, c, 1014, DURATION_DEATH), second: |w, c| hold(w, c, 1015, DURATION_PERMANENT), applied: true },
        Case { case: "a death listed invalid does not count", first: refused_death, second: apply_death_kind, applied: true },
    ];
    for Case {
        case,
        first,
        second,
        applied,
    } in CASES
    {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        first(&mut w, c);
        let log = second(&mut w, c);
        assert_eq!(
            log.first().map(String::as_str) == Some(APPLY_EFFECT),
            applied,
            "{case}: {log:?}"
        );
        let last = list_of(&w, c).iter().last().unwrap().invalid;
        assert_eq!(last, !applied, "{case}: listed, invalid unless applied");
    }
}

/// `ApplyEffectOnObject` of a death effect on `c` by itself: what the scripts printed.
fn apply_death_kind(w: &mut World, c: u32) -> Vec<String> {
    apply_kind(w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0)
}

/// An effect of `kind` and `duration_type` handed to `c` by the effects manager's add: what the scripts printed.
fn hold(w: &mut World, c: u32, kind: i32, duration_type: i32) -> Vec<String> {
    let id = list_of(w, c).iter().count() as i32 + 1;
    hand(w, None, c, held(kind, duration_type, 0, c, id))
}

/// A deathblow on `c` by a second creature: what the scripts printed.
fn blow(w: &mut World, c: u32) -> Vec<String> {
    let attacker = drawn(w, "");
    rule(w, None, |f| {
        crate::game::effects::death::deathblow_death(&mut f.game, attacker, c, 3, 0);
    })
    .1
}

/// A death the holder's script refuses (its script made the rejecter for the apply, then the keeper again).
fn refused_death(w: &mut World, c: u32) -> Vec<String> {
    w.script_state_mut(c).unwrap().script = "rejecter".into();
    let log = apply_death_kind(w, c);
    w.script_state_mut(c).unwrap().script = "keeper".into();
    log
}

/// If the holder's script marks its death effect invalid in APPLY_EFFECT, then the effects manager shall immediately
/// refuse it: no innate visual stopped, no death animation queued, no dying begun. [ApplyDeathEffectHandler 0x007A12E0,
/// the test at 0x007A137B]
#[test]
fn a_death_its_script_refuses_stops_nothing_and_queues_nothing() {
    let (mut w, c) = holder("rejecter");
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    assert_eq!(held_pictures(&w, c).len(), 1);
    let log = apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"]);
    assert_eq!(listed(&w, c)[1], (TYPE_DEATH, true));
    assert_eq!(deaths(&w, c), 0);
    assert_eq!(held_pictures(&w, c).len(), 1, "the innate visual is not stopped");
    assert!(!animation_queued(&w, c));
    assert!(w.deaths().dying.is_empty(), "no dying begun");
}

/// When a script applies a death effect to an immortal creature, the creature shall immediately be made mortal, its
/// health's minimum 0. [ApplyEffectOnObject 0x0065CA20]
#[test]
fn a_death_makes_an_immortal_creature_mortal() {
    // (case, how the creature is made immortal)
    const CASES: [(&str, fn(&mut World, u32)); 2] = [
        ("by SetImmortal", |w, c| {
            crate::world::creature::immortal::set_immortal(w, c, 1);
        }),
        ("by its immortal word", |w, c| {
            w.standing_mut(c).unwrap().protection.immortal = 1;
        }),
    ];
    for (case, immortal) in CASES {
        let (mut w, killer, v) = victim();
        immortal(&mut w, v);
        apply_by(&mut w, None, killer, v, TYPE_DEATH, DURATION_PERMANENT, 0.0);
        assert_eq!(crate::world::creature::immortal::is_immortal(&w, v), 0, "{case}");
        let minimum = w.properties(v).unwrap().minimum_current(crate::game::combat::HEALTH);
        assert_eq!(minimum, 0.0, "{case}");
    }
}

/// When a death effect stands on its holder, the effects manager shall immediately queue in front its static
/// ExecuteEffect with no data, the queue and the command under way dropped. [ApplyDeathEffectHandler 0x007A12E0 at
/// 0x007A13EC, QueueEffectAnimation 0x006977C0, QueueExecuteEffect 0x00695F20 (data for an instant one alone,
/// 0x00695F71)]
#[test]
fn a_standing_death_queues_its_execute_effect_alone() {
    // (case, the holder given the death)
    const CASES: [(&str, fn(&mut World) -> u32); 2] = [("a creature busy waiting", busy), ("a placeable", placeable)];
    for (case, make) in CASES {
        let mut w = World::default();
        // commands.gda's add behaviour of ExecuteEffect (row 32: a hard clear), which `QueueExecuteEffect` reads.
        crate::test_support::install_scripts(
            &mut w,
            crate::test_support::NoScript,
            Some(&crate::game::commands::queue::CommandsGda),
        );
        let killer = drawn(&mut w, "");
        let h = make(&mut w);
        apply_by(&mut w, None, killer, h, TYPE_DEATH, DURATION_PERMANENT, 0.0);
        let o = w.orders(h).unwrap();
        assert!(
            w.orders(h).unwrap().current.is_none(),
            "{case}: the command under way dropped"
        );
        let queued: Vec<_> = o
            .commands
            .iter()
            .map(|c| (c.kind, c.is_static, c.ints.len() + c.objects.len()))
            .collect();
        assert_eq!(queued, [(EXECUTE_EFFECT, true, 0)], "{case}");
    }
}

/// A creature waiting, with a second wait queued.
fn busy(w: &mut World) -> u32 {
    let c = drawn(w, "keeper");
    for _ in 0..2 {
        let wait = CommandData {
            kind: WAIT,
            floats: vec![1.0],
            ..Default::default()
        };
        w.add_command(c, wait);
    }
    w.start_next(c, &crate::game::NoTables);
    c
}
